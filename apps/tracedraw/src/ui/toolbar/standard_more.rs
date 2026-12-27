//! Overflow of the standard toolbar. Draw the same commands in both places,
//! including split buttons and changes to the user's order and shortcuts.

use super::{describe_toolbar_button, draw_item, icons, std_btn, std_frame, std_icon, toolbar_accessible_name};
use crate::app::App;
use crate::i18n::tr;
use crate::theme::Tokens;
use crate::ui::bar_items::{self, ItemBar, SEP};
use crate::ui::keynav;
use crate::ui::tips::RichTip;
use egui::{Id, Popup, Rect, Response, Sense, Ui, Vec2};

const BAR: &str = "standard_more";

/// Use the menu's resolved binding, including explicitly removed keys.
/// A translated title may omit the key, spell it differently, or put it
/// in parentheses without a space. Only use that suffix to find the name.
pub(super) fn shortcut_title(id: &str, key: &str) -> String {
    let title = tr(key);
    let command = match id {
        "options" => "menu.tools.options_app",
        _ => match bar_items::menu_command(id) {
            Some(command) => command,
            None => return crate::shortcuts::shown_in(title),
        },
    };
    let source = crate::i18n::english(key).unwrap_or_default();
    let suffix = source.strip_suffix(')').and_then(|s| s.rsplit_once('('));
    let default = match id {
        "grid" => "Ctrl+'",
        "guidelines" => "Ctrl+;",
        "zoom_in" => "Ctrl++",
        "zoom_out" => "Ctrl+-",
        "zoom_fit" => "F4",
        _ => suffix.map_or("", |(_, key)| key),
    };
    let name = if suffix.is_some() {
        title.strip_suffix(')').and_then(|s| s.rsplit_once('('))
            .map_or(title.as_str(), |(s, _)| s.trim_end())
    } else {
        &title
    };
    let keys = crate::ui::menus::invoke::shown_shortcut(command, default);
    if keys.is_empty() { name.to_owned() } else { format!("{name} ({keys})") }
}

pub(super) fn shortcut_tip(id: &str, key: &str) -> String {
    format!("{}\n{}", shortcut_title(id, key), tr(&format!("{key}_desc")))
}

/// Width before the next gap. A split button and its arrow always move
/// together; a zoom field also includes its two one-point frame strokes.
fn width(app: &App, ui: &Ui, id: &str) -> f32 {
    let text = |s| ui.painter().layout_no_wrap(s, egui::FontId::proportional(13.0), Tokens::text()).size().x;
    match id {
        SEP => 9.0,
        "open" | "undo" | "redo" => std_btn() + 14.0 + ui.spacing().item_spacing.x,
        "options" | "launch" => std_btn() + 11.0,
        "zoom_levels" => if app.drawing_shown() { 109.0 } else { 0.0 },
        "snap_to" => (text(tr("menu.view.snap_to")) + 28.0).max(86.0),
        "ai" => text(tr("toolbar.ai_generate")) + 52.0,
        "shift" | "ctrl" | "alt" => 0.0,
        _ if id.starts_with("menu.") && !crate::ui::menus::has_menu_picture(id) => {
            text(crate::macros::command_name(id).map_or_else(|| tr(id), |(name, _)| name)) + 12.0
        }
        _ => std_btn(),
    }
}

/// Keep the longest prefix of whole controls, never a trailing separator.
/// Reserve the More button only if the full bar cannot fit.
fn split(app: &App, ui: &Ui, items: &[&str], room: f32) -> Option<usize> {
    let gap = ui.spacing().item_spacing.x;
    let mut used = 0.0;
    let mut end = 0;
    for (i, &id) in items.iter().enumerate() {
        let w = width(app, ui, id);
        if w == 0.0 { continue; }
        used += w + gap;
        if used - gap > room { return Some(end); }
        if id != SEP && used + std_btn() <= room {
            end = i + 1;
        }
    }
    None
}

/// The normal row, including its drag targets, still handles customization.
/// Phones keep the finger-sliding toolbar. The outer sliding strip gives its
/// child a very wide layout rectangle; its clip is the actual room.
pub(super) fn draw(app: &mut App, ui: &mut Ui) -> bool {
    if crate::ui::phone::phone() || bar_items::customizing(app, ui.ctx()) {
        return false;
    }
    let bar = ItemBar::Standard;
    let changed = app.settings.bar_items.get(bar.id()).cloned();
    let custom;
    let items = if let Some(ref list) = changed {
        custom = list.iter().map(String::as_str).collect::<Vec<_>>();
        custom.as_slice()
    } else {
        bar.defaults()
    };
    let start = ui.cursor().left();
    let room = ui.available_width().min(ui.clip_rect().right() - start).max(0.0);
    let Some(end) = split(app, ui, items, room) else { return false };
    let (shown, hidden) = items.split_at(end);
    let gap = ui.spacing().item_spacing.x;
    let mut rects = Vec::with_capacity(end);
    for id in shown {
        let left = ui.cursor().left();
        draw_item(app, ui, bar.id(), id);
        let mut rect = ui.min_rect();
        rect.min.x = left;
        rect.max.x = (ui.cursor().left() - gap).max(left);
        rects.push(rect);
    }
    let remaining = (start + room - ui.cursor().left()).max(0.0);
    more(app, ui, hidden, remaining.min(std_btn()));
    app.bar_slots.push(bar_items::Slot {
        bar, rect: ui.min_rect(), items: rects, vertical: false,
    });
    true
}

pub(super) fn in_menu(ui: &Ui) -> bool {
    ui.layer_id().id == Id::new(BAR)
}

/// Standard buttons become labelled rows, with the same icons, enabled
/// states, toggles and handlers. Leave room for a separate history arrow.
pub(super) fn action(
    ui: &mut Ui, action: icons::Action, tip: &str, enabled: bool, pressed: bool, list: bool,
) -> Response {
    use icons::Action::{Open, Redo, Undo};
    let split = matches!(action, Open | Undo | Redo);
    let extra = if split { 14.0 + ui.spacing().item_spacing.x } else { 0.0 };
    let size = Vec2::new((ui.available_width() - extra).max(std_btn()), std_btn());
    let (rect, response) = ui.allocate_exact_size(size, if enabled { Sense::click() } else { Sense::hover() });
    std_frame(ui, rect, enabled && response.hovered(), pressed);
    describe_toolbar_button(ui, &response, tip, enabled);
    super::describe_toggle(&response, action, pressed);
    let center = egui::pos2(rect.left() + std_btn() * 0.5, rect.center().y);
    let icon = Rect::from_center_size(center, Vec2::splat(std_icon()));
    let ink = if enabled { Tokens::text() } else { Tokens::text_dim() };
    icons::draw_action(ui.painter(), icon, action, if enabled { Tokens::icon() } else { Tokens::icon_off() });
    let left = rect.left() + std_btn() + 3.0;
    let right = rect.right() - if list { 16.0 } else { 3.0 };
    let mut label = egui::text::LayoutJob::simple_singleline(
        toolbar_accessible_name(tip).to_owned(), egui::FontId::proportional(13.0), ink,
    );
    label.wrap = egui::text::TextWrapping::truncate_at_width((right - left).max(1.0));
    let text = ui.painter().layout_job(label);
    ui.painter().galley(egui::pos2(left, center.y - text.size().y * 0.5), text, ink);
    if list {
        let c = egui::pos2(rect.right() - 8.0, center.y);
        ui.painter().add(egui::epaint::PathShape::convex_polygon(
            vec![
                c + Vec2::new(-4.0, -2.0),
                c + Vec2::new(4.0, -2.0),
                c + Vec2::new(0.0, 2.5),
            ],
            ink,
            egui::Stroke::NONE,
        ));
    } else if response.clicked() {
        ui.close_kind(egui::UiKind::Menu);
    }
    response.rich_tip(tip)
}

/// egui stores only one open popup. While a nested list owns that slot,
/// keep drawing its anchor in the More menu so the list stays interactive.
fn nested_list(ctx: &egui::Context) -> bool {
    [
        Id::new(("open_recent_menu", BAR)),
        Id::new(("undo", "list_menu", BAR)),
        Id::new(("redo", "list_menu", BAR)),
        Id::new(("snap_to_menu", BAR)),
        Id::new(("options_button_menu", BAR)),
        Id::new(("launch_menu", BAR)),
        Id::new(("standard_more_zoom", "levels")),
        Id::new("ai_menu"),
    ].iter().any(|id| Popup::is_id_open(ctx, *id))
}

fn more(app: &mut App, ui: &mut Ui, items: &[&str], width: f32) {
    let id = Id::new(BAR);
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, std_btn()), Sense::hover());
    let button = ui.interact(rect, id.with("button"), Sense::click());
    let open = Popup::is_id_open(ui.ctx(), id);
    let nested = !open && Popup::is_any_open(ui.ctx()) && nested_list(ui.ctx());
    std_frame(ui, rect, button.hovered(), open || nested);
    let name = tr("toolbar.more");
    describe_toolbar_button(ui, &button, &name, true);
    let button = button.rich_tip(&name);
    for i in [-1.0, 0.0, 1.0] {
        let offset = i * (width / 5.0).min(6.0);
        ui.painter().circle_filled(rect.center() + Vec2::new(offset, 0.0), 1.8, Tokens::icon());
    }
    keynav::list_button_keys(ui.ctx(), &button, id);
    if button.clicked() && !button.clicked_by(egui::PointerButton::Primary) && !open {
        keynav::opened_by_keys(ui.ctx(), id);
    }
    let mut popup = Popup::menu(&button).id(id)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside);
    if nested { popup = popup.open(true); }
    popup.show(|ui| {
        let screen = ui.ctx().content_rect();
        ui.set_width((screen.width() - 24.0).clamp(110.0, 250.0));
        egui::ScrollArea::vertical()
            .max_height((screen.height() - std_btn() - 30.0).clamp(60.0, 500.0))
            .show(ui, |ui| {
                let mut group = "";
                for &item in items {
                    let title = match item {
                        SEP | "shift" | "ctrl" | "alt" => continue,
                        "zoom_levels" if !app.drawing_shown() => continue,
                        "new" | "open" | "save" | "git_pull" | "git_push" | "print" => "menu.file",
                        "cut" | "copy" | "paste" | "delete" | "undo" | "redo" => "menu.edit",
                        "import" | "export" | "publish_pdf" => "menu.file.export_group",
                        "fullscreen" | "rulers" | "grid" | "guidelines" | "snap_off" | "snap_to" => "menu.view",
                        _ if item.starts_with("zoom_") => "menu.view",
                        _ => "menu.tools",
                    };
                    if group != title {
                        if !group.is_empty() { ui.separator(); }
                        ui.strong(tr(title));
                        group = title;
                    }
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 1.0;
                        draw_item(app, ui, BAR, item);
                    });
                }
                keynav::scroll_into_view(ui);
            });
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Event, Key, Modifiers, Pos2};

    #[test]
    fn toolbar_shortcuts_follow_menu_defaults_and_reassignments() {
        crate::i18n::with_thread_language("en", check_menu_bindings);
    }

    fn check_menu_bindings() {
        use crate::ui::menus::invoke;
        invoke::set_bindings(&[]);
        for (id, key, command, default) in [
            ("grid", "toolbar.show_grid", "menu.view.document_grid", "Ctrl+'"),
            ("guidelines", "toolbar.show_guidelines", "menu.view.guidelines", "Ctrl+;"),
            ("options", "toolbar.options", "menu.tools.options_app", "Ctrl+J"),
            ("zoom_fit", "toolbar.zoom_to_fit", "menu.view.zoom_to_fit", "F4"),
            ("save", "toolbar.save", "menu.file.save", "Ctrl+S"),
        ] {
            let keys = invoke::shown_shortcut(command, default);
            assert!(shortcut_title(id, key).ends_with(&format!("({keys})")), "{id}");
        }
        // Reassign Save to the grid and remove the old Options binding.
        invoke::set_bindings(&[
            ("menu.file.save".into(), String::new()),
            ("menu.view.document_grid".into(), "Ctrl+S".into()),
            ("menu.tools.options_app".into(), "Alt+F3".into()),
        ]);
        assert_eq!(shortcut_title("save", "toolbar.save"), "Save");
        let moved = invoke::shown_shortcut("menu.view.document_grid", "");
        assert_eq!(shortcut_title("grid", "toolbar.show_grid"), format!("Show Grid ({moved})"));
        let options = invoke::shown_shortcut("menu.tools.options_app", "");
        assert_eq!(shortcut_title("options", "toolbar.options"), format!("Options ({options})"));
        crate::i18n::with_thread_language("ko", || {
            assert!(!shortcut_title("save", "toolbar.save").contains('('));
        });
        invoke::set_bindings(&[]);
    }

    fn bar(app: &mut App, ui: &mut Ui) {
        app.bar_slots.clear();
        let size = Vec2::new(ui.available_width(), std_btn() + 4.0);
        ui.allocate_ui(size, |ui| {
            crate::ui::overflow::row(ui, "standard", |ui| super::super::standard_toolbar(app, ui));
        });
    }

    #[test]
    fn ui_pr381_shots() {
        let mut app = App::headless();
        let ctx = crate::theme::ui_context();
        App::setup_context(&ctx);
        ctx.enable_accesskit();
        let id = Id::new(BAR);
        let button = id.with("button");
        let frame = |app: &mut App, width: f32, key: Option<Key>| {
            let mut input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(width.max(180.0), 640.0))),
                events: key.into_iter().map(|key| Event::Key {
                    key, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE,
                }).collect(),
                ..Default::default()
            };
            input.viewports.entry(egui::ViewportId::ROOT).or_default().monitor_size =
                Some(Vec2::new(1600.0, 900.0));
            let mut out = ctx.run_ui(input, |ui| {
                crate::ui::phone::update(ui.ctx());
                keynav::frame(ui.ctx(), false);
                ui.set_width(width);
                bar(app, ui);
                keynav::end_frame(ui.ctx());
            });
            out.textures_delta.clear();
            out.platform_output.accesskit_update.expect("accessibility tree").nodes
        };
        for width in [180.0, 260.0, 340.0, 640.0, 2048.0] {
            frame(&mut app, width, None);
            let nodes = frame(&mut app, width, None);
            let slot = app.bar_slots.first().expect("standard toolbar");
            assert!(slot.rect.right() <= width + 0.5, "{width}: {:?}", slot.rect);
            if width == 2048.0 {
                assert_eq!(slot.items.len(), ItemBar::Standard.defaults().len());
                assert!(ctx.read_response(button).is_none());
            } else {
                let more = ctx.read_response(button).expect("More button");
                assert!(more.interact_rect.contains_rect(more.rect));
                assert!(slot.items.iter().all(|r| r.right() <= more.rect.left()));
                assert!(nodes.iter().any(|(node_id, node)| {
                    *node_id == button.accesskit_id() && node.label() == Some(tr("toolbar.more").as_str())
                }));
            }
        }
        // Only New and More fit. Tab into More, open with the keyboard,
        // toggle the first hidden command once and return focus to More.
        let items = ["new", SEP, "grid", "rulers", "launch"].map(str::to_string).to_vec();
        bar_items::set_items(&mut app, ItemBar::Standard, items.clone());
        let width = std_btn() * 2.0 + 1.0;
        let step = |app: &mut App, key| {
            frame(app, width, key);
            for _ in 0..3 { frame(app, width, None); }
        };
        step(&mut app, None);
        for _ in 0..4 {
            step(&mut app, Some(Key::Tab));
            if ctx.memory(|m| m.has_focus(button)) { break; }
        }
        assert!(ctx.memory(|m| m.has_focus(button)));
        let grid = app.show_grid;
        step(&mut app, Some(Key::ArrowDown));
        assert!(Popup::is_id_open(&ctx, id));
        step(&mut app, Some(Key::Enter));
        assert_eq!(app.show_grid, !grid);
        assert!(!Popup::is_id_open(&ctx, id));
        assert!(ctx.memory(|m| m.has_focus(button)));
        step(&mut app, Some(Key::Space));
        assert!(Popup::is_id_open(&ctx, id));
        step(&mut app, Some(Key::Escape));
        assert!(!Popup::is_id_open(&ctx, id));
        assert_eq!(bar_items::items(&app, ItemBar::Standard), items);

        bar_items::set_items(&mut app, ItemBar::Standard,
            ItemBar::Standard.defaults().iter().map(|s| s.to_string()).collect());
        app.show_grid = true;
        crate::batch_shot::render("381", 340.0, 530.0, |ui| {
            Popup::open_id(ui.ctx(), id);
            bar(&mut app, ui);
        });
    }
}
