//! A local first-run tour. It observes this frame's controls without
//! changing the workspace, opening a drawing or invoking the controls.
use super::{
    bars::Bar,
    btn_icons::{self, B},
    menus, tabs,
    tips::RichTip,
};
use crate::{
    app::App,
    i18n::tr,
    onboarding::{Facts, Onboarding, OnboardingStep, Requirement},
    settings::Settings,
    theme::{Tokens, link_color},
};
use egui::{
    Align2, Color32, Context, FontId, Id, Key, Modifiers, Rect, Sense, Stroke, StrokeKind, Ui,
    pos2, vec2,
};

fn id() -> Id {
    Id::new("first_run_tour")
}

#[derive(Clone)]
struct Run {
    model: Onboarding,
    invoker: Option<Id>,
}

pub(crate) fn startup(ctx: &Context, settings: &Settings) {
    let typing_check = cfg!(target_os = "android") && crate::soft_keyboard::check::active();
    startup_for(ctx, settings, typing_check);
}

fn startup_for(ctx: &Context, settings: &Settings, typing_check: bool) {
    // The emulator taps the canvas. The tour intercepts that tap before
    // the editor sees it, independently of the welcome screen and dialogs.
    // Leave the tour pending for a normal launch.
    if settings.onboarding_pending && !typing_check {
        replay(ctx);
    }
}

pub(super) fn replay(ctx: &Context) {
    let steps = [
        ("file", "tour.file", "tour.file_body", None),
        (
            "tools",
            "tour.tools",
            "tour.tools_body",
            Some(Requirement::CapabilityAvailable),
        ),
        ("tabs", "tour.tabs", "tour.tabs_body", None),
        ("help", "tour.help", "tour.help_body", None),
    ]
    .into_iter()
    .map(|(key, title, body, requires)| {
        OnboardingStep::new(key, tr(title), tr(body), true, requires)
    })
    .collect::<Result<Vec<_>, _>>();
    let Ok(model) = steps.and_then(Onboarding::from_steps) else {
        return;
    };
    let invoker = ctx.memory(|m| m.focused());
    ctx.data_mut(|d| d.insert_temp(id(), Some(Run { model, invoker })));
    ctx.request_repaint();
}

fn ready(app: &App) -> bool {
    matches!(app.dialog, super::dialogs::Dialog::None)
        && !app.macros.modal()
        && !app.command_search.open
        && !app.fullscreen_preview
        && app.print_preview.is_none()
        && app.pixel_edit.is_none()
}

pub(super) struct Cover {
    run: Run,
    input: egui::InputState,
}

/// Raw shortcuts and canvas gestures run before widgets. Give those
/// handlers an empty input frame, then let the modal see the real one.
pub(super) fn begin(app: &App, ctx: &Context) -> Option<Box<Cover>> {
    if !ready(app) {
        return None;
    }
    let run = ctx.data_mut(|d| d.remove_temp::<Option<Run>>(id()))??;
    if ctx.memory(|m| m.top_modal_layer().is_some_and(|l| l.id != id()))
        || egui::Popup::is_any_open(ctx)
    {
        ctx.data_mut(|d| d.insert_temp(id(), Some(run)));
        return None;
    }
    ctx.memory_mut(|m| {
        m.move_focus(egui::FocusDirection::None);
        if let Some(saved) = run.invoker {
            m.surrender_focus(saved);
        }
    });
    // Raw file drops and the already decoded touch/zoom state live
    // outside the event list. Give the editor a fresh pass with only
    // viewport and timing data, retaining the real state for the tour.
    let options = ctx.options(|o| o.input_options);
    let input = ctx.input_mut(|i| {
        let raw = egui::RawInput {
            viewport_id: i.raw.viewport_id,
            viewports: i.raw.viewports.clone(),
            screen_rect: Some(i.viewport_rect()),
            safe_area_insets: Some(i.safe_area_insets()),
            max_texture_side: Some(i.max_texture_side),
            time: Some(i.time),
            predicted_dt: i.predicted_dt,
            focused: i.focused,
            system_theme: i.raw.system_theme,
            ..Default::default()
        };
        let mut empty =
            egui::InputState::default().begin_pass(raw, false, i.pixels_per_point, options);
        empty.stable_dt = i.stable_dt;
        empty.unstable_dt = i.unstable_dt;
        std::mem::replace(i, empty)
    });
    Some(Box::new(Cover { run, input }))
}

pub(super) fn end(app: &mut App, ctx: &Context, cover: Option<Box<Cover>>) {
    let resume = id().with("resume");
    let Some(cover) = cover else {
        // egui still treats the previous modal as active while drawing
        // this frame. Restore focus only after the editor has drawn.
        if let Some(Some(saved)) = ctx.data_mut(|d| d.remove_temp::<Option<Id>>(resume)) {
            if ready(app) && ctx.viewport(|v| v.this_pass.widgets.contains(saved)) {
                ctx.memory_mut(|m| m.request_focus(saved));
            }
        }
        return;
    };
    let Cover { mut run, input } = *cover;
    ctx.input_mut(|i| *i = input);
    if ready(app) {
        let screen = ctx.content_rect();
        let area = egui::Area::new(id())
            .order(egui::Order::Foreground)
            .sense(Sense::hover())
            .fixed_pos(screen.min)
            .default_size(screen.size())
            .constrain(false)
            .fade_in(false);
        egui::Modal::new(id())
            .area(area)
            .frame(egui::Frame::NONE)
            .backdrop_color(Color32::TRANSPARENT)
            .show(ctx, |ui| {
                ui.set_min_size(screen.size());
                ui.set_clip_rect(screen);
                overlay(ui, &mut run.model, screen);
            });
    }
    if run.model.is_complete() {
        // Existing desktop and browser settings autosave persists this.
        app.settings.onboarding_pending = false;
        ctx.memory_mut(|m| m.stop_text_input());
        ctx.data_mut(|d| d.insert_temp(resume, run.invoker));
        ctx.request_repaint();
    } else {
        ctx.data_mut(|d| d.insert_temp(id(), Some(run)));
    }
}

fn widget(ctx: &Context, id: Id, screen: Rect) -> Option<Rect> {
    let rect = ctx
        .viewport(|v| v.this_pass.widgets.get(id).map(|w| w.interact_rect))?
        .intersect(screen);
    (rect.is_finite() && rect.is_positive()).then_some(rect)
}

fn toolbox(ctx: &Context, screen: Rect) -> Option<Rect> {
    let mut r = widget(
        ctx,
        Id::new(("bar_background", Bar::Toolbox.salt())),
        screen,
    )?;
    // Spotlight the first few tools, not the entire height of the window.
    r.max = r.max.min(r.min + vec2(104., 104.));
    Some(r)
}

fn target(ctx: &Context, key: &str, tools: Option<Rect>, screen: Rect) -> Rect {
    let titles = ctx.data(|d| d.get_temp::<(Vec<Rect>, usize)>(Id::new(menus::MENU_BAR_LAYOUT)));
    let titles = titles
        .as_ref()
        .map(|(v, _)| v.as_slice())
        .unwrap_or_default();
    let rect = match key {
        "tools" => tools,
        "tabs" => widget(ctx, Id::new(tabs::WELCOME_TAB), screen)
            .or_else(|| widget(ctx, Id::new("doc_tabs_list"), screen)),
        // Help is the last menu. When collapsed its entry is inside More.
        "help" => titles.last().copied(),
        _ => titles.first().copied(),
    };
    let rect = rect
        .or_else(|| widget(ctx, Id::new("menu_bar_background"), screen))
        .unwrap_or_else(|| Rect::from_min_size(screen.min, vec2(screen.width(), 24.)));
    rect.expand(3.).intersect(screen)
}

/// Prefer the bottom drawer on narrow screens. A bar docked there leaves
/// room above it instead. Neither the card nor its buttons cover the target.
fn card_rect(screen: Rect, spot: Rect) -> Rect {
    let narrow = screen.width() < 480.;
    let room = screen.shrink(6.);
    let width = room.width().min(if narrow { 480. } else { 330. });
    let height = if width < 230. { 206. } else { 164. };
    let above = (spot.top() - 8. - room.top()).max(0.);
    let below = (room.bottom() - spot.bottom() - 8.).max(0.);
    let top = below < height && above > below;
    let h = height.min(if top { above } else { below });
    let x =
        (spot.center().x - width * 0.5).clamp(room.left(), (room.right() - width).max(room.left()));
    let y = if top {
        spot.top() - 8. - h
    } else if narrow {
        room.bottom() - h
    } else {
        spot.bottom() + 8.
    };
    Rect::from_min_size(pos2(x, y), vec2(width, h))
}

fn paint_cover(ui: &Ui, screen: Rect, spot: Rect, card: Rect) {
    let p = ui.painter();
    let (top, rest) = screen.split_top_bottom_at_y(spot.top());
    let (band, bottom) = rest.split_top_bottom_at_y(spot.bottom());
    let (left, rest) = band.split_left_right_at_x(spot.left());
    let (_, right) = rest.split_left_right_at_x(spot.right());
    for r in [top, left, right, bottom] {
        p.rect_filled(r, 0., Color32::from_black_alpha(142));
    }
    p.rect_stroke(spot, 4., Stroke::new(2., link_color()), StrokeKind::Inside);
    p.rect_filled(card, 10., Tokens::panel());
    p.rect_stroke(
        card,
        10.,
        Stroke::new(1., Tokens::window_border()),
        StrokeKind::Inside,
    );
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Action {
    Back,
    Next,
    Skip,
}

impl Action {
    fn id(self) -> Id {
        id().with(self as u8)
    }
}

fn button(ui: &mut Ui, rect: Rect, action: Action, last: bool) -> egui::Response {
    let (key, icon) = match action {
        Action::Back => ("tour.back", B::ArrowLeft),
        Action::Next if last => ("tour.finish", B::Check),
        Action::Next => ("tour.next", B::ArrowRight),
        Action::Skip => ("dialog.skip", B::Cross),
    };
    let label = tr(key);
    let tip = if action == Action::Skip {
        tr("tour.skip_tip")
    } else {
        label.clone()
    };
    let r = ui.interact(rect, action.id(), Sense::click()).rich_tip(tip);
    r.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, &label));
    let p = ui.painter().with_clip_rect(rect);
    let primary = action == Action::Next;
    let fill = if r.hovered() {
        Tokens::hovered_row()
    } else if primary {
        Tokens::selected_row()
    } else {
        Tokens::control_fill()
    };
    let color = if primary || r.hovered() {
        crate::theme::on_highlight()
    } else {
        Tokens::text()
    };
    p.rect_filled(rect, 6., fill);
    if primary || r.has_focus() {
        p.rect_stroke(
            rect,
            6.,
            Stroke::new(if r.has_focus() { 2. } else { 1. }, link_color()),
            StrokeKind::Inside,
        );
    }
    let text = p.layout_no_wrap(label, FontId::proportional(12.), color);
    let show = text.size().x + 26. <= rect.width();
    let x = rect.center().x - if show { (text.size().x + 4.) * 0.5 } else { 0. };
    btn_icons::draw_b(
        &p,
        Rect::from_center_size(pos2(x, rect.center().y), vec2(14., 14.)),
        icon,
        color,
    );
    if show {
        p.galley(
            pos2(x + 11., rect.center().y - text.size().y * 0.5),
            text,
            color,
        );
    }
    r
}

fn controls(ui: &mut Ui, card: Rect, first: bool, last: bool) -> Option<Action> {
    let actions: &[Action] = if first {
        &[Action::Skip, Action::Next]
    } else {
        &[Action::Skip, Action::Back, Action::Next]
    };
    let focus = ui.memory(|m| m.focused());
    let at = actions.iter().position(|a| Some(a.id()) == focus);
    let change = ui.input_mut(|i| {
        if i.consume_key(Modifiers::SHIFT, Key::Tab) {
            Some(actions.len() - 1)
        } else if i.consume_key(Modifiers::NONE, Key::Tab) {
            Some(1)
        } else {
            None
        }
    });
    if let Some(amount) = change {
        let to = (at.unwrap_or_default() + amount) % actions.len();
        if let Some(a) = actions.get(to) {
            ui.memory_mut(|m| m.request_focus(a.id()));
        }
    } else if at.is_none() {
        ui.memory_mut(|m| m.request_focus(Action::Next.id()));
    }
    let mut picked = ui.input_mut(|i| {
        if i.consume_key(Modifiers::NONE, Key::Escape) {
            Some(Action::Skip)
        } else if i.consume_key(Modifiers::NONE, Key::ArrowRight) {
            Some(Action::Next)
        } else if i.consume_key(Modifiers::NONE, Key::ArrowLeft) {
            Some(Action::Back)
        } else {
            None
        }
    });
    let span = (card.width() - 16.) / actions.len() as f32;
    for (i, &action) in actions.iter().enumerate() {
        let rect = Rect::from_min_size(
            pos2(card.left() + 11. + span * i as f32, card.bottom() - 40.),
            vec2(span - 6., 30.),
        );
        let response = button(ui, rect, action, last);
        if response.clicked() {
            picked = Some(action);
        }
    }
    picked
}

fn overlay(ui: &mut Ui, model: &mut Onboarding, screen: Rect) {
    let tools = toolbox(ui.ctx(), screen);
    let facts = Facts {
        capability_available: tools.is_some(),
        ..Facts::default()
    };
    let Some(step) = model.current(&facts) else {
        model.finish();
        return;
    };
    let spot = target(ui.ctx(), step.id.as_str(), tools, screen);
    let card = card_rect(screen, spot);
    let shown = model.steps().iter().filter(|s| s.is_displayable(&facts));
    let index = shown.clone().take_while(|s| s.id != step.id).count();
    let count = shown.count();
    let last = index + 1 == count;
    if screen.width() < 64. || card.height() < 50. {
        // Keep a way out even while the window is minimized.
        if ui.input(|i| i.key_pressed(Key::Escape)) {
            model.skip_all();
        }
        return;
    }
    paint_cover(ui, screen, spot, card);
    if card.height() >= 88. {
        let p = ui.painter();
        for n in 0..count {
            let center = card.min + vec2(16. + n as f32 * 13., 14.);
            if n == index {
                p.circle_filled(center, 4., link_color());
            } else {
                p.circle_stroke(center, 3., Stroke::new(1., Tokens::text_dim()));
            }
        }
        p.text(
            card.right_top() + vec2(-12., 14.),
            Align2::RIGHT_CENTER,
            format!("{} / {}", index + 1, count),
            FontId::proportional(12.),
            Tokens::text_dim(),
        );
        let body = Rect::from_min_max(card.min + vec2(12., 26.), card.max - vec2(12., 46.));
        let mut content = ui.new_child(egui::UiBuilder::new().max_rect(body));
        content.set_clip_rect(body);
        egui::ScrollArea::vertical()
            .id_salt(step.id.as_str())
            .max_height(body.height())
            .show(&mut content, |ui| {
                ui.label(
                    egui::RichText::new(&step.title)
                        .strong()
                        .size(16.)
                        .color(Tokens::text()),
                );
                ui.label(
                    egui::RichText::new(&step.body)
                        .size(13.)
                        .color(Tokens::text()),
                );
            });
    }
    #[cfg(test)]
    ui.data_mut(|d| d.insert_temp(id().with("layout"), (spot, card, index, count)));
    if let Some(action) = controls(ui, card, index == 0, last) {
        match action {
            Action::Back => model.back(&facts),
            Action::Next => model.next(&facts),
            Action::Skip => model.skip_all(),
        }
        ui.memory_mut(|m| m.request_focus(Action::Next.id()));
        ui.ctx().request_repaint();
    }
}

#[cfg(test)]
mod onboarding {
    use super::*;
    use egui::{Event, Pos2, RawInput};

    fn key(key: Key) -> Vec<Event> {
        [true, false]
            .map(|pressed| Event::Key {
                key,
                pressed,
                physical_key: None,
                modifiers: Modifiers::NONE,
                repeat: false,
            })
            .into()
    }

    fn layout(ctx: &Context) -> (Rect, Rect, usize, usize) {
        ctx.data(|d| d.get_temp(id().with("layout")))
            .expect("visible tour")
    }

    // Use a movable control and a focusable editor underneath the actual
    // modal so a leaked pointer or shortcut is observable.
    fn frame(ctx: &Context, app: &mut App, width: f32, x: f32, events: Vec<Event>) -> bool {
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(width, 520.));
        let mut acted = false;
        let mut out = ctx.run_ui(
            RawInput {
                screen_rect: Some(screen),
                events,
                ..Default::default()
            },
            |ui| {
                let cover = begin(app, ctx);
                let file = Rect::from_min_size(pos2(x, 10.), vec2(42., 24.));
                let welcome = Rect::from_min_size(pos2(14., 84.), vec2(98., 26.));
                let help = Rect::from_min_size(pos2(width - 60., 10.), vec2(44., 24.));
                ui.data_mut(|d| {
                    d.insert_temp(Id::new(menus::MENU_BAR_LAYOUT), (vec![file, help], 0usize))
                });
                ui.interact(welcome, Id::new(tabs::WELCOME_TAB), Sense::click());
                let editor = ui.interact(file, Id::new("editor"), Sense::click());
                acted |= editor.clicked() || ui.input(|i| i.key_pressed(Key::Delete));
                end(app, ctx, cover);
            },
        );
        out.textures_delta.clear();
        acted
    }

    #[test]
    #[cfg(not(target_arch = "wasm32"))]
    fn the_tour_hides_file_drops_and_decoded_touch_gestures_from_the_drawing() {
        #[derive(Debug)]
        struct Sample;
        impl egui::DroppedFile for Sample {
            fn path(&self) -> &std::path::Path {
                std::path::Path::new("tour-sample.svg")
            }
            fn bytes(&self) -> Result<Vec<u8>, String> {
                Err("not a real file".into())
            }
        }
        let mut app = App::headless();
        let ctx = crate::theme::ui_context();
        let pointer = pos2(50., 100.);
        // egui starts a pinch at the previous pass's pointer position.
        frame(
            &ctx,
            &mut app,
            320.,
            10.,
            vec![Event::PointerMoved(pointer)],
        );
        replay(&ctx);
        let finger = |id, x| Event::Touch {
            device_id: egui::TouchDeviceId(1),
            id: egui::TouchId(id),
            phase: egui::TouchPhase::Start,
            pos: pos2(x, 100.),
            force: None,
        };
        let input = RawInput {
            events: vec![finger(1, 50.), finger(2, 100.)],
            dropped_files: vec![std::sync::Arc::new(Sample)],
            hovered_files: vec![egui::HoveredFile::default()],
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(320., 520.))),
            ..Default::default()
        };
        let mut observed = false;
        let mut out = ctx.run_ui(input, |ui| {
            let real = ui.input(|i| {
                (
                    i.content_rect(),
                    i.raw.dropped_files.len(),
                    i.multi_touch().is_some(),
                )
            });
            observed |= real.1 == 1 && real.2;
            let cover = begin(&app, &ctx);
            assert!(cover.is_some());
            ui.input(|i| {
                assert_eq!(i.content_rect(), real.0);
                assert!(i.raw.dropped_files.is_empty() && i.raw.hovered_files.is_empty());
                assert!(i.multi_touch().is_none() && !i.any_touches());
            });
            end(&mut app, &ctx, cover);
            assert_eq!(
                ui.input(|i| (
                    i.content_rect(),
                    i.raw.dropped_files.len(),
                    i.multi_touch().is_some()
                )),
                real
            );
        });
        out.textures_delta.clear();
        assert!(observed);
    }

    #[test]
    fn typing_check_defers_the_first_run_tour_without_dismissing_it() {
        let mut app = App::headless();
        app.settings = Settings::first_run();
        // Use a fresh context for each launch, keeping the same settings.
        for typing in [true, false] {
            let ctx = crate::theme::ui_context();
            startup_for(&ctx, &app.settings, typing);
            for _ in 0..3 {
                frame(&ctx, &mut app, 320., 10., vec![]);
            }
            let pos = pos2(30., 20.);
            let mut clicked = false;
            for pressed in [true, false] {
                let events = vec![
                    Event::PointerMoved(pos),
                    Event::PointerButton {
                        pos,
                        pressed,
                        button: egui::PointerButton::Primary,
                        modifiers: Modifiers::NONE,
                    },
                ];
                clicked |= frame(&ctx, &mut app, 320., 10., events);
            }
            assert_eq!(clicked, typing);
            assert_eq!(frame(&ctx, &mut app, 320., 10., key(Key::Delete)), typing);
            assert!(app.settings.onboarding_pending);
        }
    }

    #[test]
    fn skip_remembers_the_choice_and_restores_keyboard_focus() {
        let ctx = crate::theme::ui_context();
        let mut app = App::headless();
        app.settings = Settings::first_run();
        frame(&ctx, &mut app, 320., 10., vec![]);
        ctx.memory_mut(|m| m.request_focus(Id::new("editor")));
        startup(&ctx, &app.settings);
        let render = |app: &mut App, events| frame(&ctx, app, 320., 10., events);
        for _ in 0..3 {
            assert!(!render(&mut app, vec![]));
        }
        assert!(!render(&mut app, key(Key::Delete)));
        let click = |app: &mut App, pos| {
            for pressed in [true, false] {
                assert!(!render(
                    app,
                    vec![
                        Event::PointerMoved(pos),
                        Event::PointerButton {
                            pos,
                            pressed,
                            button: egui::PointerButton::Primary,
                            modifiers: Modifiers::NONE,
                        }
                    ]
                ));
            }
            assert!(!render(app, vec![]));
        };
        click(&mut app, layout(&ctx).0.center());
        assert_eq!(layout(&ctx).2, 0);
        let pos = |action: Action| ctx.read_response(action.id()).unwrap().rect.center();
        click(&mut app, pos(Action::Next));
        assert_eq!(layout(&ctx).2, 1);
        click(&mut app, pos(Action::Back));
        assert_eq!(layout(&ctx).2, 0);
        click(&mut app, pos(Action::Skip));
        assert!(!app.settings.onboarding_pending);
        assert_eq!(ctx.memory(|m| m.focused()), Some(Id::new("editor")));
        assert!(render(&mut app, key(Key::Delete)));
        let saved: Settings =
            serde_json::from_str(&serde_json::to_string(&app.settings).unwrap()).unwrap();
        startup(&ctx, &saved);
        assert!(begin(&app, &ctx).is_none());
        assert!(menus::run_command(&mut app, &ctx, "menu.help.replay_tour"));
        render(&mut app, vec![]);
        assert_eq!(layout(&ctx).2, 0);
        render(&mut app, key(Key::Escape));
        assert!(begin(&app, &ctx).is_none());
    }

    #[test]
    fn ui_pr397_shots() {
        let mut app = App::headless();
        let ctx = crate::theme::ui_context();
        app.settings.onboarding_pending = true;
        startup(&ctx, &app.settings);
        for width in [180., 260., 340., 760.] {
            let window = Rect::from_min_size(Pos2::ZERO, vec2(width, 520.));
            let mut previous = None;
            for x in [8., width * 0.5] {
                for _ in 0..2 {
                    frame(&ctx, &mut app, width, x, vec![]);
                }
                let (spot, card, index, count) = layout(&ctx);
                assert_eq!((index, count), (0, 3));
                assert!(spot.contains(pos2(x + 21., 22.)));
                assert!(window.contains_rect(card) && window.contains_rect(spot));
                assert!(!card.intersects(spot));
                if width < 480. {
                    assert_eq!(card.bottom(), window.bottom() - 6.);
                }
                if let Some((old, old_card)) = previous {
                    assert_ne!(spot, old);
                    if width >= 480. {
                        assert_ne!(card, old_card);
                    }
                }
                previous = Some((spot, card));
            }
            for action in [Action::Next, Action::Skip] {
                let r = ctx.read_response(action.id()).unwrap();
                assert!(window.contains_rect(r.rect));
            }
        }
        let near_bottom = Rect::from_min_size(pos2(12., 402.), vec2(36., 90.));
        let window = Rect::from_min_size(Pos2::ZERO, vec2(320., 520.));
        let card = card_rect(window, near_bottom);
        assert!(window.contains_rect(card) && card.bottom() < near_bottom.top());
        let render = |app: &mut App, events| frame(&ctx, app, 320., 10., events);
        render(&mut app, key(Key::ArrowRight));
        render(&mut app, vec![]);
        assert_eq!(layout(&ctx).2, 1);
        render(&mut app, key(Key::ArrowLeft));
        render(&mut app, vec![]);
        assert_eq!(layout(&ctx).2, 0);
        render(&mut app, key(Key::Tab));
        assert_eq!(ctx.memory(|m| m.focused()), Some(Action::Skip.id()));
        for _ in 0..3 {
            render(&mut app, key(Key::ArrowRight));
        }
        assert!(!app.settings.onboarding_pending);
        assert!(begin(&app, &ctx).is_none());
        if std::env::var_os("FANGCUN_SHOTS").is_some() {
            app.show_toolbox = true;
            app.show_dockers = false;
            crate::batch_shot::render("397", 420., 620., |ui| {
                app.settings.ui_size = ui.ctx().zoom_factor();
                replay(ui.ctx());
                super::super::root(&mut app, ui);
            });
        }
    }
}
