//! Transient feedback for completed operations. Keep diagnostics in the
//! status bar. Only localised, shareable summaries reach the live region.
use super::btn_icons::{draw_b, B};
use super::dialogs::{Dialog, OptionsPage};
use super::panel_components::SectionCard;
use super::tips::RichTip;
use crate::app::App;
use crate::i18n::{is_rtl, tr, trf};
use crate::theme::{self, Tokens};
use egui::{accesskit, pos2, vec2, Color32, Context, Id, Rect, Sense, Ui};
use std::time::Duration;

const LIMIT: usize = 3;
const HEIGHT: f32 = 84.;
const GAP: f32 = 8.;
const FADE: f64 = 0.16;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Notice {
    Saved,
    Backup,
    MissingFolder,
    SaveFailed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Level {
    Success,
    Info,
    Warning,
    Error,
}

impl Notice {
    fn details(self) -> (Level, &'static str) {
        match self {
            Self::Saved => (Level::Success, "fc_file.saved"),
            Self::Backup => (Level::Info, "status.auto_backup_saved"),
            Self::MissingFolder => (Level::Warning, "dialog.no_such_folder"),
            Self::SaveFailed => (Level::Error, "toast.save_failed"),
        }
    }

    fn action(self) -> Option<(&'static str, OptionsPage)> {
        match self {
            Self::Backup => Some(("toast.backup_settings", OptionsPage::Save)),
            _ => None,
        }
    }

    fn id(self) -> Id {
        Id::new(("notification", self))
    }
}

impl Level {
    fn lifetime(self) -> Option<f64> {
        match self {
            Self::Success => Some(3.),
            Self::Info => Some(6.),
            Self::Warning => Some(8.),
            Self::Error => None,
        }
    }

    fn title(self) -> String {
        tr(match self {
            Self::Success => "toast.success",
            Self::Info => "toast.info",
            Self::Warning => "toast.warning",
            Self::Error => "toast.error",
        })
    }

    fn icon(self, ui: &Ui, rect: Rect) {
        let p = ui.painter();
        match self {
            Self::Success => draw_b(p, rect, B::Check, Tokens::success()),
            Self::Info => super::menu_glyphs::draw(
                p, rect, super::menu_glyphs::Glyph::Info, Tokens::info(),
            ),
            Self::Warning => {
                let c = rect.center();
                p.add(egui::Shape::convex_polygon(
                    vec![rect.center_top(), rect.right_bottom(), rect.left_bottom()],
                    Tokens::warning(),
                    egui::Stroke::NONE,
                ));
                p.line_segment(
                    [c - vec2(0., 2.), c + vec2(0., 3.)],
                    egui::Stroke::new(2., Tokens::panel()),
                );
                p.circle_filled(c + vec2(0., 6.), 1., Tokens::panel());
            }
            Self::Error => {
                p.circle_stroke(rect.center(), 9., egui::Stroke::new(1.5, Tokens::error()));
                draw_b(p, rect.shrink(2.), B::Cross, Tokens::error());
            }
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct Toast {
    notice: Notice,
    count: u16,
    age: f64,
    last: Option<f64>,
}

impl Toast {
    /// Only count time actually visible, never time behind a dialog, with
    /// the pointer over the card or while a keyboard action has focus.
    fn advance(&mut self, now: f64, paused: bool) -> Option<f64> {
        if let Some(last) = self.last {
            self.age += (now - last).max(0.);
        }
        self.last = (!paused).then_some(now);
        self.notice.details().0.lifetime().map(|ttl| ttl - self.age)
    }
}

#[derive(Default)]
pub(crate) struct Notifications {
    // One area per occupied slot. Removing a card never shifts a sibling
    // under the pointer or leaves a transparent input blocker behind.
    slots: [Option<Toast>; LIMIT],
}

impl Notifications {
    pub(crate) fn post(&mut self, notice: Notice) {
        if let Some(old) = self.slots.iter_mut().flatten().find(|t| t.notice == notice) {
            old.count = old.count.saturating_add(1);
            return; // A burst must not restart the clock or the animation.
        }
        self.insert(Toast { notice, count: 1, age: 0., last: None }, LIMIT);
    }

    fn insert(&mut self, item: Toast, capacity: usize) {
        let slot = self.slots.iter_mut().take(capacity)
            .min_by_key(|slot| slot.as_ref().map(|t| t.notice.details().0));
        if let Some(slot) = slot {
            if slot.is_none_or(|old| old.notice.details().0 < item.notice.details().0) {
                *slot = Some(item);
            }
        }
    }

    fn fit(&mut self, capacity: usize) {
        for index in capacity..LIMIT {
            if let Some(item) = self.slots.get_mut(index).and_then(Option::take) {
                self.insert(item, capacity);
            }
        }
    }

    fn pause(&mut self) {
        for toast in self.slots.iter_mut().flatten() {
            toast.last = None;
        }
    }
}

impl App {
    /// The status bar keeps the path or diagnostic. The transient overlay
    /// gets only the outcome, even if the user has switched drawings.
    pub(crate) fn save_status(&mut self, path: &std::path::Path, result: &Result<(), String>) {
        self.status = match result {
            Ok(()) => {
                self.notifications.post(Notice::Saved);
                trf("status.saved", &[("p", &path.display().to_string())])
            }
            Err(e) => {
                self.notifications.post(Notice::SaveFailed);
                trf("status.save_failed", &[("e", e)])
            }
        };
    }

    /// Typed, recent and explicitly chosen destinations use the same warning.
    pub(crate) fn notify_missing_export_folder(&mut self) {
        self.status = tr("dialog.no_such_folder");
        self.notifications.post(Notice::MissingFolder);
    }

    pub(crate) fn notify_backup_saved(&mut self) {
        self.status = tr("status.auto_backup_saved");
        self.notifications.post(Notice::Backup);
    }
}

pub(super) fn is_area(id: Id) -> bool {
    [Notice::Saved, Notice::Backup, Notice::MissingFolder, Notice::SaveFailed]
        .into_iter().any(|notice| notice.id() == id)
}

fn blocked(app: &App, ctx: &Context) -> bool {
    app.fullscreen_preview || app.print_preview.is_some() || !matches!(app.dialog, Dialog::None)
        || app.macros.modal() || app.command_search.open || super::stars_show::playing(ctx)
        || super::update_card::visible(app) || egui::Popup::is_any_open(ctx)
        || ctx.memory(|m| m.top_modal_layer().is_some())
}

/// Plain Tab belongs to the drawing. Explicitly enter or cycle cards, then
/// use the window's normal Tab, Shift+Tab and activation keys.
pub(super) fn focus_shortcut(app: &App, ctx: &Context) {
    if app.notifications.slots.iter().all(Option::is_none)
        || !ctx.input(|i| i.key_pressed(egui::Key::N))
        || ctx.text_edit_focused() || app.text_edit.is_some() || app.table_edit.is_some()
        || blocked(app, ctx) || super::keynav::takes_keys(ctx)
        || app.shortcut_editor.capture.is_some()
        || crate::shortcuts::taken_by_other(&app.settings.shortcuts, "Ctrl+Alt+N", "toast.focus")
    {
        return;
    }
    let focused = ctx.memory(|m| m.focused());
    let mut first = None;
    let mut next = None;
    let mut after = false;
    for item in app.notifications.slots.iter().flatten() {
        let id = item.notice.id();
        let dismiss = id.with("dismiss");
        let action = id.with("action");
        let target = if item.notice.action().is_some() { action } else { dismiss };
        first.get_or_insert(target);
        if after {
            next = Some(target);
            break;
        }
        after = focused == Some(dismiss) || focused == Some(action);
    }
    if let Some(target) = next.or(first) {
        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND | egui::Modifiers::ALT, egui::Key::N)) {
            ctx.memory_mut(|m| m.request_focus(target));
        }
    }
}

fn room(app: &App, ctx: &Context) -> Rect {
    let safe = ctx.content_rect();
    let drawing = if app.has_document() && !app.show_welcome && !app.page_sorter {
        app.canvas_rect.intersect(safe)
    } else {
        safe
    };
    let area = if drawing.width() >= 180. && drawing.height() >= HEIGHT + 2. * GAP {
        drawing
    } else {
        safe
    };
    area.shrink(GAP)
}

pub(super) fn show(app: &mut App, ctx: &Context, tour_visible: bool) {
    if app.notifications.slots.iter().all(Option::is_none) {
        return;
    }
    // The tour takes the frame's input before other UI runs. Hidden time
    // must not spend the user's remaining time to act on a notification.
    if tour_visible {
        app.notifications.pause();
        return;
    }
    let area = room(app, ctx);
    if area.width() < 120. || area.height() < HEIGHT || blocked(app, ctx) {
        app.notifications.pause();
        return;
    }
    let capacity = ((area.height() * 0.5 / (HEIGHT + GAP)) as usize).clamp(1, LIMIT);
    app.notifications.fit(capacity);
    let now = ctx.input(|i| i.time);
    let animate = super::panel_motion::enabled(ctx);
    let rtl = is_rtl();
    let width = area.width().min(320.);
    let x = if rtl { area.left() } else { area.right() - width };
    let mut open = None;
    for (index, slot) in app.notifications.slots.iter_mut().enumerate() {
        let Some(item) = slot else { continue };
        let id = item.notice.id();
        let y = area.bottom() - HEIGHT - index as f32 * (HEIGHT + GAP);
        let rect = Rect::from_min_size(pos2(x, y), vec2(width, HEIGHT));
        let held = ctx.pointer_hover_pos().is_some_and(|p| rect.contains(p))
            || ctx.memory(|m| m.has_focus(id.with("dismiss")) || m.has_focus(id.with("action")));
        let left = item.advance(now, held);
        if left.is_some_and(|t| t <= 0.) {
            *slot = None;
            ctx.request_repaint();
            continue;
        }
        let mut opacity = 1.;
        if !held {
            let fade = if animate { FADE } else { 0. };
            if animate && (item.age < FADE || left.is_some_and(|t| t < FADE)) {
                opacity = (0.55 + 0.45 * (item.age.min(left.unwrap_or(FADE)) / FADE)) as f32;
                ctx.request_repaint();
            } else if let Some(seconds) = left {
                ctx.request_repaint_after(Duration::from_secs_f64((seconds - fade).max(0.)));
            }
        }
        let close = egui::Area::new(id)
            .order(egui::Order::Foreground)
            .movable(false)
            .fixed_pos(rect.min)
            .constrain(false)
            .default_size(rect.size())
            .fade_in(false)
            .show(ctx, |ui| {
                ui.set_max_size(rect.size());
                ui.multiply_opacity(opacity);
                let frame = SectionCard::frame();
                let size = rect.size() - frame.total_margin().sum();
                frame.show(ui, |ui| {
                    let (inner, _) = ui.allocate_exact_size(size, Sense::hover());
                    card(ui, inner, item, &mut open)
                }).inner
            }).inner;
        if close {
            *slot = None;
            ctx.request_repaint();
        }
    }
    if let Some(page) = open {
        app.open_options_page(page);
    }
}

fn card(ui: &mut Ui, rect: Rect, item: &Toast, open: &mut Option<OptionsPage>) -> bool {
    let (level, key) = item.notice.details();
    let id = item.notice.id();
    let rtl = is_rtl();
    let title = level.title();
    let body = tr(key);
    let summary = trf("toast.summary", &[("title", &title), ("body", &body)]);
    ui.ctx().accesskit_node_builder(id.with("status"), |node| {
        node.set_role(accesskit::Role::Status);
        node.set_live(accesskit::Live::Polite);
        node.set_label(summary.clone());
    });
    let action = item.notice.action();
    let height = super::chrome::FIELD_H;
    // A backup uses its message as the heading. Give it two lines while
    // reserving a full button below, even at 180 logical points.
    let head_h = if action.is_some() { rect.height() - height - 4. } else { height };
    let top = Rect::from_min_size(rect.min, vec2(rect.width(), head_h));
    let edge = |left: bool, size: f32| {
        let x = if left != rtl { top.left() + size / 2. } else { top.right() - size / 2. };
        Rect::from_center_size(pos2(x, top.center().y), egui::Vec2::splat(size))
    };
    level.icon(ui, edge(true, 20.));
    let button = edge(false, height);
    let dismiss = ui.interact(button, id.with("dismiss"), Sense::click());
    let name = tr("toast.dismiss");
    dismiss.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, dismiss.enabled(), &name));
    theme::paint_icon_button(ui.painter(), button, dismiss.hovered() || dismiss.has_focus(), false);
    draw_b(ui.painter(), button.shrink(5.), B::Cross, Tokens::text());
    if dismiss.rich_tip(name).clicked() {
        return true;
    }
    let mut heading = if action.is_some() { body.clone() } else { title };
    if item.count > 1 {
        heading = trf("toast.repeat", &[("label", &heading), ("n", &item.count.to_string())]);
    }
    let label = top.shrink2(vec2(height + 2., 0.));
    let rows = if action.is_some() { 2 } else { 1 };
    line(ui, label, heading, theme::bold(13.), Tokens::text(), rows);
    let bottom = Rect::from_min_max(pos2(rect.left(), top.bottom() + 4.), rect.max);
    if let Some((key, page)) = action {
        let name = tr(key);
        let target = ui.interact(bottom, id.with("action"), Sense::click());
        target.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, target.enabled(), &name));
        let ink = theme::panel_button(ui, &target, true, false);
        line(ui, bottom.shrink(4.), name.clone(), theme::bold(13.), ink, 1);
        if target.rich_tip(name).clicked() {
            *open = Some(page);
            return true;
        }
    } else {
        line(ui, bottom, body, egui::FontId::proportional(13.), Tokens::text(), 2);
    }
    ui.interact(label, id.with("summary"), Sense::hover()).on_hover_text(summary);
    false
}

fn line(ui: &Ui, rect: Rect, text: String, font: egui::FontId, ink: Color32, rows: usize) {
    let mut job = egui::text::LayoutJob::simple(text, font, ink, rect.width());
    job.wrap.max_rows = rows;
    let galley = ui.painter().layout_job(job);
    let align = if is_rtl() { egui::Align2::RIGHT_CENTER } else { egui::Align2::LEFT_CENTER };
    let at = align.align_size_within_rect(galley.size(), rect);
    ui.painter().with_clip_rect(rect).galley(at.min, galley, ink);
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Event, Key, Modifiers, Pos2, RawInput};

    #[test]
    fn bursts_do_not_restart_timers_or_displace_errors() {
        let mut q = Notifications::default();
        q.post(Notice::Saved);
        let saved = q.slots.iter_mut().flatten().next().unwrap();
        assert_eq!(saved.advance(10., false), Some(3.));
        assert_eq!(saved.advance(12., false), Some(1.));
        for _ in 0..100 {
            q.post(Notice::Saved);
        }
        assert_eq!(q.slots.iter().flatten().count(), 1);
        let saved = q.slots.iter_mut().flatten().next().unwrap();
        assert_eq!(saved.count, 101);
        assert_eq!(saved.advance(13., false), Some(0.));
        q.post(Notice::Backup);
        q.post(Notice::MissingFolder);
        q.post(Notice::SaveFailed);
        q.post(Notice::Saved);
        assert_eq!(q.slots.iter().flatten().count(), LIMIT);
        assert!(q.slots.iter().flatten().all(|item| item.notice != Notice::Saved));
        q.fit(1);
        assert_eq!(q.slots.iter().flatten().count(), 1);
        let error = q.slots.iter_mut().flatten().next().unwrap();
        assert_eq!(error.notice, Notice::SaveFailed);
        assert_eq!(error.advance(1., false), None);
        assert_eq!(error.advance(3600., false), None);
    }

    #[test]
    fn hovering_and_modal_time_do_not_consume_the_action() {
        let mut q = Notifications::default();
        q.post(Notice::Backup);
        let info = q.slots.iter_mut().flatten().next().unwrap();
        assert_eq!(info.advance(4., false), Some(6.));
        assert_eq!(info.advance(5., true), Some(5.));
        assert_eq!(info.advance(30., false), Some(5.));
        q.pause();
        let info = q.slots.iter_mut().flatten().next().unwrap();
        assert_eq!(info.advance(90., false), Some(5.));
        assert_eq!(info.advance(2., false), Some(5.));
        assert_eq!(info.advance(7., false), Some(0.));
    }

    #[test]
    fn a_tour_preserves_the_remaining_time_for_a_backup_action() {
        let mut app = App::headless();
        app.notify_backup_saved();
        let toast = app.notifications.slots.iter_mut().flatten().next().unwrap();
        assert_eq!(toast.advance(10., false), Some(6.));
        assert_eq!(toast.advance(12., false), Some(4.));
        show(&mut app, &theme::ui_context(), true);
        let toast = app.notifications.slots.iter_mut().flatten().next().unwrap();
        assert_eq!(toast.advance(190., false), Some(4.));
        assert_eq!(toast.advance(194., false), Some(0.));
    }

    fn frame(ctx: &Context, app: &mut App, width: f32, time: f64, events: Vec<Event>) -> egui::FullOutput {
        frame_at_scale(ctx, app, width, 1., time, events).0
    }

    fn frame_at_scale(
        ctx: &Context,
        app: &mut App,
        width: f32,
        scale: f32,
        time: f64,
        events: Vec<Event>,
    ) -> (egui::FullOutput, Option<(Rect, Rect)>) {
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(width, 620.));
        let mut input = RawInput {
            screen_rect: Some(screen),
            time: Some(time),
            events,
            ..Default::default()
        };
        // A zoom change rescales the previous viewport on the first pass.
        // Supply the display scale on every frame so sizing and hit testing
        // both use the requested logical bounds.
        let viewport = input.viewports.entry(egui::ViewportId::ROOT).or_default();
        viewport.native_pixels_per_point = Some(scale);
        let mut buttons = None;
        let mut output = ctx.run_ui(input, |ui| {
            assert_eq!(ui.ctx().content_rect(), screen);
            assert_eq!(ui.ctx().pixels_per_point(), scale);
            let before = ui.available_rect_before_wrap();
            focus_shortcut(app, ui.ctx());
            show(app, ui.ctx(), false);
            // Read this pass's rectangles before egui swaps the widget buffers.
            let id = Notice::Backup.id();
            buttons = ctx.read_response(id.with("action"))
                .zip(ctx.read_response(id.with("dismiss")))
                .map(|(action, dismiss)| (action.rect, dismiss.rect));
            assert_eq!(ui.available_rect_before_wrap(), before);
        });
        output.textures_delta.clear();
        (output, buttons)
    }

    #[test]
    fn save_details_stay_in_the_status_bar_and_neighbours_do_not_jump() {
        let ctx = theme::ui_context();
        ctx.enable_accesskit();
        let mut app = App::headless();
        let path = std::path::Path::new("private-drawing.tdraw");
        app.save_status(path, &Ok(()));
        assert!(app.status.contains("private-drawing"));
        app.notify_missing_export_folder();
        assert_eq!(app.status, tr("dialog.no_such_folder"));
        app.save_status(path, &Err("private-diagnostic".into()));
        let detail = app.status.clone();
        assert!(detail.contains("private-diagnostic"));
        frame(&ctx, &mut app, 340., 0., vec![]);
        let out = frame(&ctx, &mut app, 340., 0.1, vec![]);
        let tree = out.platform_output.accesskit_update.unwrap();
        assert!(tree.nodes.iter().any(|(_, n)| {
            n.role() == accesskit::Role::Status && n.live() == Some(accesskit::Live::Polite)
                && n.label().is_some_and(|text| text.contains(&tr("toast.save_failed")))
        }));
        assert!(tree.nodes.iter().all(|(_, n)| !n.label().unwrap_or_default().contains("private-")));
        let id = Notice::MissingFolder.id().with("dismiss");
        let before = ctx.read_response(id).unwrap().rect;
        frame(&ctx, &mut app, 340., 4., vec![]);
        assert_eq!(ctx.read_response(id).unwrap().rect, before);
        assert_eq!(app.notifications.slots.iter().flatten().count(), 2);
        frame(&ctx, &mut app, 340., 9., vec![]);
        assert_eq!(app.notifications.slots.iter().flatten().count(), 1);
        assert_eq!(app.status, detail);
        let pos = ctx.read_response(Notice::SaveFailed.id().with("dismiss")).unwrap().rect.center();
        for pressed in [true, false] {
            frame(&ctx, &mut app, 340., 10., vec![Event::PointerMoved(pos), Event::PointerButton {
                pos, pressed, button: egui::PointerButton::Primary, modifiers: Modifiers::NONE,
            }]);
        }
        assert!(app.notifications.slots.iter().all(Option::is_none));
        assert_eq!(app.status, detail);
    }

    fn key(key: Key, modifiers: Modifiers) -> Vec<Event> {
        [true, false].into_iter().map(|pressed| Event::Key {
            key, physical_key: None, pressed, repeat: false, modifiers,
        }).collect()
    }

    #[test]
    fn narrow_backup_button_supports_pointer_keyboard_and_accessible_names() {
        for (lang, scale, keyboard) in [("en", 1., false), ("zh-CN", 1.5, true), ("zh-TW", 2., false)] {
            crate::i18n::with_thread_language(lang, || {
                let ctx = theme::ui_context();
                ctx.enable_accesskit();
                let draw = |app: &mut App, time, events| {
                    frame_at_scale(&ctx, app, 180., scale, time, events)
                };
                let mut app = App::headless();
                app.notify_backup_saved();
                draw(&mut app, 0., vec![]);
                let (out, buttons) = draw(&mut app, 0.1, vec![]);
                assert_eq!(out.pixels_per_point, scale);
                let tree = out.platform_output.accesskit_update.unwrap();
                for name in ["toast.backup_settings", "toast.dismiss"] {
                    assert!(tree.nodes.iter().any(|(_, n)| n.label() == Some(tr(name).as_str())));
                }
                let id = Notice::Backup.id();
                let (action, dismiss) = buttons.unwrap();
                assert!(ctx.content_rect().contains_rect(action.union(dismiss)));
                assert!(!action.intersects(dismiss));
                assert_eq!(ctx.memory(|m| m.focused()), None);
                if keyboard {
                    draw(&mut app, 0.2, key(Key::N, Modifiers::COMMAND | Modifiers::ALT));
                    assert!(ctx.memory(|m| m.has_focus(id.with("action"))));
                    draw(&mut app, 1., key(Key::Enter, Modifiers::NONE));
                } else {
                    let pos = action.center();
                    for pressed in [true, false] {
                        draw(&mut app, 0.2, vec![Event::PointerMoved(pos), Event::PointerButton {
                            pos, pressed, button: egui::PointerButton::Primary, modifiers: Modifiers::NONE,
                        }]);
                    }
                }
                assert!(matches!(app.dialog, Dialog::Options));
                assert_eq!(app.options_page, OptionsPage::Save);
                assert!(app.notifications.slots.iter().all(Option::is_none));
            });
        }
    }

    #[test]
    fn notification_stack_shots() {
        for width in [180., 340.] {
            let mut app = App::headless();
            app.notify_backup_saved();
            app.notify_missing_export_folder();
            app.notifications.post(Notice::SaveFailed);
            crate::batch_shot::render(&format!("314-{width}"), width, 600., |ui| {
                show(&mut app, ui.ctx(), false);
            });
        }
    }
}
