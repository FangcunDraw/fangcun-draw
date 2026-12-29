//! E92. A compact view of common options. Both views edit the same snapshot,
//! so OK, Cancel and switching to a full editor share their normal behaviour.
use super::{chrome, tr, App, Context, DesktopOnly, OptionsPage, RichTip, Startup, Tokens, Ui, Units};
use crate::settings::Settings;
use crate::settings_nav::{self, SettingsCategory, SettingsItem, SettingsItemId, SettingsLayout, SettingsNav};
use crate::ui::btn_icons::{draw_b, Ib, B};
use crate::ui::keynav::ComboBox;
use egui::{Id, Rect};

#[derive(Clone, Default)]
struct State {
    nav: SettingsNav,
    query: String,
    jump: Option<SettingsItemId>,
}

fn state_id() -> Id {
    Id::new("options.quick_settings")
}

pub(super) fn active(ctx: &Context) -> bool {
    ctx.data(|d| d.get_temp::<State>(state_id()).is_some())
}

pub(super) fn close(ctx: &Context) {
    ctx.data_mut(|d| d.remove::<State>(state_id()));
}

pub(super) fn entry(ui: &mut Ui, rect: Rect) {
    if ui.put(rect, Ib::with_text("dimension.options", tr("settings.cards")))
        .rich_tip(tr("settings.cards_tip")).clicked()
    {
        ui.data_mut(|d| d.insert_temp(state_id(), State::default()));
        ui.ctx().request_repaint();
    }
}

fn available(item: &SettingsItem) -> bool {
    match item.id.as_str() {
        "show_splash" | "splash_seconds" => DesktopOnly::Splash.shown(),
        "hardware_acceleration" | "gpu_effects" => DesktopOnly::HardwareAcceleration.shown(),
        _ => true,
    }
}

impl State {
    fn matches(&self) -> Vec<&'static SettingsItem> {
        let query = self.query.trim().to_lowercase();
        let ids = if query.is_empty() {
            self.nav.items_in(self.nav.selected_category())
        } else {
            let Ok(found) = self.nav.search(&query) else {
                return Vec::new();
            };
            let mut ids = Vec::with_capacity(found.matched_count());
            for group in found.groups() {
                ids.extend(group.matches().iter().map(|m| m.item()));
            }
            ids
        };
        settings_nav::all_items()
            .iter()
            .filter(|item| {
                available(item)
                    && (ids.contains(&item.id)
                        || (!query.is_empty()
                            && (tr(item.label_i18n).to_lowercase().contains(&query)
                                || item.category.label().to_lowercase().contains(&query)
                                || tr(item.category.i18n_key()).to_lowercase().contains(&query))))
            })
            .collect()
    }

    fn locate(&mut self, id: SettingsItemId) {
        if let Some((category, _)) = self.nav.locate(id) {
            self.nav.select(category);
            self.query.clear();
            self.jump = Some(id);
        }
    }
}

/// Restore one preference from Settings::default. Three values are mirrored
/// by App::sync_settings, so change their live copies before that next sync.
fn reset(app: &mut App, id: SettingsItemId) -> bool {
    let Ok(target) = SettingsNav::new().reset_target(id) else { return false };
    if !target.resettable {
        return false;
    }
    let defaults = Settings::default();
    let s = &mut app.settings;
    macro_rules! fields {
        ($($field:ident),+) => {
            match id.as_str() {
                $(stringify!($field) => s.$field = defaults.$field,)+
                "shortcuts" => {
                    s.shortcuts = defaults.shortcuts;
                    crate::shortcuts::set_close_quit_keys(&mut s.shortcuts, s.close_quit_keys);
                }
                "hardware_acceleration" => {
                    if s.hardware_acceleration != defaults.hardware_acceleration {
                        s.hardware_acceleration = defaults.hardware_acceleration;
                        s.working_renderer.clear();
                    }
                }
                "show_welcome_on_start" => {
                    s.startup = defaults.startup;
                    s.show_welcome_on_start = defaults.show_welcome_on_start;
                }
                "desktop_rgb" => {
                    s.desktop_custom = defaults.desktop_custom;
                    s.desktop_rgb = defaults.desktop_rgb;
                }
                "units" => {
                    s.units = defaults.units;
                    app.units = Units::from_id(&s.units);
                }
                "nudge_mm" => {
                    s.nudge_mm = defaults.nudge_mm;
                    app.nudge_mm = s.nudge_mm;
                }
                "duplicate_offset_mm" => {
                    let [x, y] = defaults.duplicate_offset_mm;
                    s.duplicate_offset_mm = [x, y];
                    app.duplicate_offset = tracedraw_core::geometry::Vec2::new(x, y);
                }
                _ => return false,
            }
        };
    }
    fields!(
        language, interface_terms, show_splash, splash_seconds, assistant_panel,
        show_new_document_dialog, recent_documents, macros_keep_going,
        gpu_effects, ui_size, sharp_ui, symbol_handles_blue,
        tall_number_boxes, value_bars, graduated_sliders, help_strip, effect_rows_alike,
        super_nudge_mm, micro_nudge_mm, wheel_zooms, similar_tolerance, crop_picture_pixels,
        outline_units, default_dpi, show_scrollbars, node_shortcuts,
        text_shortcuts, effect_shortcuts
    );
    true
}

fn apply_reset(app: &mut App, ui: &Ui, id: SettingsItemId) {
    if !reset(app, id) {
        return;
    }
    match id.as_str() {
        "language" => {
            let language = crate::i18n::startup_language_here(&app.settings.language);
            #[cfg(not(target_arch = "wasm32"))]
            let current = crate::i18n::language();
            crate::i18n::set_language(language);
            #[cfg(not(target_arch = "wasm32"))]
            crate::theme::language_changed(ui.ctx(), &current, language);
        }
        "interface_terms" => crate::i18n::set_terms(&app.settings.interface_terms),
        _ => {}
    }
    ui.ctx().request_repaint();
}

fn open_editor(app: &mut App, id: SettingsItemId) {
    let (page, key) = match id.as_str() {
        "language" => (OptionsPage::GlobalGeneral, "options.language"),
        "interface_terms" => {
            app.settings.options_advanced = true;
            (OptionsPage::GlobalGeneral, "options.interface_terms")
        }
        "ui_size" => (OptionsPage::Appearance, "options.ui_size"),
        "assistant_panel" => (OptionsPage::General, "options.assistant_panel"),
        "shortcuts" | "node_shortcuts" | "text_shortcuts" | "effect_shortcuts" => {
            let table = match id.as_str() {
                "node_shortcuts" => 1,
                "text_shortcuts" => 2,
                "effect_shortcuts" => 3,
                _ => 0,
            };
            app.shortcut_editor = super::ShortcutEditor {
                node_table: table != 0,
                table: table.max(1),
                keys_tab: true,
                ..Default::default()
            };
            (OptionsPage::Commands, "options.shortcut_table")
        }
        _ => return,
    };
    super::open_at_setting(app, page, 0, key);
}

fn switch<'a>(s: &'a mut Settings, id: &str) -> Option<&'a mut bool> {
    macro_rules! switches {
        ($($field:ident),+) => {
            match id {
                $(stringify!($field) => Some(&mut s.$field),)+
                _ => None,
            }
        };
    }
    switches!(
        show_splash, show_new_document_dialog, macros_keep_going, hardware_acceleration,
        gpu_effects, sharp_ui, symbol_handles_blue, tall_number_boxes, value_bars,
        graduated_sliders, help_strip, effect_rows_alike, wheel_zooms,
        crop_picture_pixels, show_scrollbars
    )
}

fn edit(app: &mut App, ui: &mut Ui, item: &SettingsItem) -> bool {
    let key = item.id.as_str();
    let label = tr(item.label_i18n);
    let enabled = key != "gpu_effects" || app.settings.hardware_acceleration;
    if let Some(value) = switch(&mut app.settings, key) {
        let changed = ui
            .add_enabled(enabled, egui::Checkbox::new(value, label.clone()))
            .rich_tip(label.clone())
            .rich_disabled_tip(label)
            .changed();
        if key == "hardware_acceleration" {
            if changed {
                app.settings.working_renderer.clear();
            }
            ui.small(tr("options.restart_to_apply"));
        }
        return false;
    }
    let caption = ui.add(egui::Label::new(label.clone()).wrap());
    let s = &mut app.settings;
    let width = ui.available_width().min(250.);
    let combo = || ComboBox::from_id_salt("value").named(item.label_i18n).width(width).truncate();
    match key {
        "show_welcome_on_start" => {
            let mut startup = s.startup;
            combo().selected_text(tr(startup.key())).show_ui(ui, |ui| {
                for value in Startup::ALL {
                    ui.selectable_value(&mut startup, value, tr(value.key()));
                }
            }).response.rich_tip(label);
            if startup != s.startup {
                s.startup = startup;
                s.show_welcome_on_start = startup == Startup::WelcomeScreen;
            }
        }
        "units" | "outline_units" => {
            let mut unit = if key == "units" { app.units } else { Units::from_id(&s.outline_units) };
            let old = unit;
            combo().selected_text(unit.label()).show_ui(ui, |ui| {
                for value in Units::ALL {
                    ui.selectable_value(&mut unit, value, value.label());
                }
            }).response.rich_tip(label);
            if old != unit {
                if key == "units" {
                    app.units = unit;
                } else {
                    s.outline_units = unit.id().into();
                }
            }
        }
        "desktop_rgb" => {
            let mut rgb = s.desktop_rgb;
            if crate::ui::tips::tip_over(ui, label, |ui| super::rgb_button(ui, &mut rgb)) {
                s.desktop_rgb = rgb;
                s.desktop_custom = true;
            }
        }
        "duplicate_offset_mm" => {
            ui.horizontal_wrapped(|ui| {
                for (axis, value) in [("X", &mut app.duplicate_offset.x), ("Y", &mut app.duplicate_offset.y)] {
                    ui.add(egui::DragValue::new(value).speed(0.1).prefix(format!("{axis} ")).suffix(" mm"))
                        .labelled_by(caption.id)
                        .rich_tip(format!("{label} {axis}"));
                }
            });
        }
        "assistant_presets" | "plugins" => {
            let count = if key == "plugins" { s.plugins.len() } else { s.assistant_presets.len() };
            ui.small(format!("{count}  {}", tr("settings.safe_data")));
        }
        "language" | "interface_terms" | "ui_size" | "assistant_panel" | "shortcuts"
        | "node_shortcuts" | "text_shortcuts" | "effect_shortcuts" => {
            return ui.add(Ib::new("options.edit").small()).rich_tip(label).clicked();
        }
        _ => {
            let value = match key {
                "splash_seconds" => egui::DragValue::new(&mut s.splash_seconds)
                    .speed(0.1).range(0.0..=crate::settings::SPLASH_MAX_SECONDS).suffix(" s"),
                "recent_documents" => egui::DragValue::new(&mut s.recent_documents)
                    .range(1..=crate::settings::RECENT_DOCUMENTS_MAX),
                "similar_tolerance" => egui::DragValue::new(&mut s.similar_tolerance)
                    .range(0..=100).suffix(" %"),
                "default_dpi" => egui::DragValue::new(&mut s.default_dpi)
                    .range(36.0..=2400.0).suffix(" dpi"),
                "nudge_mm" | "super_nudge_mm" | "micro_nudge_mm" => {
                    let distance = match key {
                        "super_nudge_mm" => &mut s.super_nudge_mm,
                        "micro_nudge_mm" => &mut s.micro_nudge_mm,
                        _ => &mut app.nudge_mm,
                    };
                    egui::DragValue::new(distance).speed(0.01).range(0.0..=f64::MAX).suffix(" mm")
                }
                _ => return false,
            };
            // Opening the catalogue must never clamp an untouched setting.
            let enabled = key != "splash_seconds" || s.show_splash;
            ui.add_enabled(enabled, value.clamp_existing_to_range(false))
                .labelled_by(caption.id)
                .rich_tip(label.clone())
                .rich_disabled_tip(label);
        }
    }
    false
}

fn icon(ui: &mut Ui, rect: Rect, id: Id, picture: B, tip: String) -> bool {
    let response = ui.interact(rect, id, egui::Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(
        egui::WidgetType::Button, response.enabled(), &tip,
    ));
    crate::theme::paint_icon_button(ui.painter(), rect, response.hovered() || response.has_focus(), false);
    draw_b(ui.painter(), rect.shrink(5.), picture, Tokens::icon());
    response.rich_tip(tip).clicked()
}

fn navigation(state: &mut State, ui: &mut Ui, stacked: bool) {
    let selected = state.nav.selected_category();
    if state.query.trim().is_empty() && stacked {
        let label = tr(selected.i18n_key());
        ComboBox::from_id_salt("quick_category").named("options.command_category")
            .width(ui.available_width()).truncate().selected_text(label.clone())
            .show_ui(ui, |ui| {
                for category in SettingsCategory::ALL {
                    if ui.selectable_label(selected == category, tr(category.i18n_key())).clicked() {
                        state.nav.select(category);
                    }
                }
            }).response.rich_tip(label);
        return;
    }
    egui::ScrollArea::vertical().id_salt(("categories", &state.query))
        .auto_shrink([false, false]).show(ui, |ui| {
            if state.query.trim().is_empty() {
                for category in SettingsCategory::ALL {
                    let text = tr(category.i18n_key());
                    let response = ui.add_sized([ui.available_width(), 29.],
                        egui::Button::selectable(category == selected, text.clone()).truncate())
                        .rich_tip(text);
                    if response.clicked() {
                        state.nav.select(category);
                    }
                }
            } else {
                for item in state.matches() {
                    let text = tr(item.label_i18n);
                    let label = format!("{} · {text}", tr(item.category.i18n_key()));
                    if ui.add_sized([ui.available_width(), 24.],
                        egui::Button::selectable(false, text).truncate()).rich_tip(label).clicked() {
                        state.locate(item.id);
                        break;
                    }
                }
            }
        });
}

fn region(ui: &mut Ui, rect: Rect, add: impl FnOnce(&mut Ui)) {
    ui.scope_builder(egui::UiBuilder::new().max_rect(rect), |ui| {
        ui.set_clip_rect(ui.clip_rect().intersect(rect));
        add(ui);
    });
}

/// Return the existing Options dialog's OK and Cancel decisions.
pub(super) fn show(app: &mut App, ui: &mut Ui) -> (bool, bool) {
    let id = state_id();
    let mut state = ui.data_mut(|d| d.remove_temp::<State>(id)).unwrap_or_default();
    let body = ui.available_rect_before_wrap();
    let stacked = settings_nav::layout(body.width().round() as u32) == SettingsLayout::Stacked;
    let area = body.shrink(8.);
    let back = Rect::from_min_size(area.min, egui::Vec2::splat(26.));
    let leave = icon(ui, back, id.with("back"), B::ArrowLeft, tr("settings.back"));
    let search = Rect::from_min_max(
        back.right_top() + egui::vec2(5., 0.), egui::pos2(area.right(), back.bottom()),
    );
    let hint = tr("options.search_settings");
    ui.put(search, egui::TextEdit::singleline(&mut state.query)
        .id(id.with("search")).hint_text(hint.clone()).char_limit(settings_nav::MAX_QUERY_CHARS))
        .rich_tip(hint);
    let mut content = Rect::from_min_max(
        egui::pos2(area.left(), search.bottom() + 8.),
        egui::pos2(area.right(), area.bottom() - 36.),
    );
    let mut nav = content;
    let has_nav = state.query.trim().is_empty() || !state.matches().is_empty();
    if stacked && has_nav {
        let height = if state.query.trim().is_empty() { 28. } else { (content.height() * 0.3).min(100.) };
        nav.max.y = nav.top() + height;
        content.min.y = nav.bottom() + 6.;
    } else if has_nav {
        nav.max.x = nav.left() + 210.;
        content.min.x = nav.right() + 10.;
    }
    if has_nav {
        region(ui, nav, |ui| navigation(&mut state, ui, stacked));
    }
    let items = state.matches();
    let query = state.query.trim().to_lowercase();
    let index = (!query.is_empty()).then(|| super::cached_settings_index(app, ui.ctx()));
    let other: Vec<_> = index
        .iter()
        .flat_map(|entries| entries.iter())
        .filter(|e| tr(&e.key).to_lowercase().contains(&query))
        .collect();
    let mut editor = None;
    let mut full_editor = None;
    region(ui, content, |ui| {
        egui::ScrollArea::vertical()
            .id_salt(("quick_cards", state.nav.selected_category().id(), &state.query))
            .auto_shrink([false, false]).show(ui, |ui| {
                if items.is_empty() && other.is_empty() {
                    ui.add(egui::Label::new(tr("options.search_none")).wrap());
                }
                for item in items {
                    let selected = state.jump == Some(item.id);
                    let mut frame = chrome::panel().corner_radius(5.);
                    if selected {
                        frame = frame.stroke(egui::Stroke::new(1., Tokens::accent()));
                    }
                    let card = frame.show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.push_id(item.id, |ui| {
                            if item.resettable {
                                let top = ui.available_rect_before_wrap().right_top();
                                let button = Rect::from_min_size(top - egui::vec2(26., 0.), egui::Vec2::splat(26.));
                                let tip = format!("{}\n{}", tr(item.label_i18n), tr("settings.reset_item"));
                                if icon(ui, button, id.with(("reset", item.id)), B::Reset, tip) {
                                    apply_reset(app, ui, item.id);
                                }
                                ui.set_min_height(26.);
                                ui.set_max_width((ui.available_width() - 30.).max(1.));
                            }
                            if edit(app, ui, item) {
                                editor = Some(item.id);
                            }
                        });
                    });
                    if selected {
                        card.response.scroll_to_me(Some(egui::Align::Center));
                        state.jump = None;
                    }
                }
                if !other.is_empty() {
                    ui.strong(tr("settings.back"));
                    for entry in &other {
                        let label = tr(&entry.key);
                        let text = format!("{} · {label}", tr(entry.page.key()));
                        let response = ui.add_sized(
                            [ui.available_width(), 26.],
                            egui::Button::selectable(false, text).truncate(),
                        ).rich_tip_with(|| format!("{label}\n{}", super::setting_place(entry.page)));
                        #[cfg(test)]
                        if entry.page == OptionsPage::Save && entry.key == "options.auto_backup" {
                            super::remember_dialog_control(ui, "cards_backup", &response);
                        }
                        if response.clicked() {
                            full_editor = Some(*entry);
                        }
                    }
                }
            });
    });
    let half = ((area.width() - 6.) * 0.5).min(100.);
    let cancel_rect = Rect::from_min_size(area.max - egui::vec2(half, 27.), egui::vec2(half, 27.));
    let ok_rect = cancel_rect.translate(egui::vec2(-half - 6., 0.));
    let ok = ui.put(ok_rect, Ib::new("dialog.ok")).rich_tip(tr("dialog.ok")).clicked();
    let cancel = ui.put(cancel_rect, Ib::new("dialog.cancel")).rich_tip(tr("dialog.cancel")).clicked();
    if let Some(entry) = full_editor {
        ui.data_mut(|d| d.remove::<String>(super::search_text_id()));
        super::open_at_setting(app, entry.page, entry.tab, &entry.key);
    } else if let Some(item) = editor {
        ui.data_mut(|d| d.remove::<String>(super::search_text_id()));
        open_editor(app, item);
    } else if !leave && !ok && !cancel {
        ui.data_mut(|d| d.insert_temp(id, state));
    }
    (ok, cancel)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(key: &str) -> SettingsItemId {
        settings_nav::all_items()
            .iter()
            .find(|i| i.id.as_str() == key)
            .unwrap()
            .id
    }

    #[test]
    fn settings_cards_reset_preserves_siblings_through_save_and_cancel() {
        let mut app = App::headless();
        for entry in settings_nav::all_items() {
            assert_eq!(reset(&mut app, entry.id), entry.resettable, "{entry:?}");
        }
        app.nudge_mm = 6.5;
        app.settings.super_nudge_mm = 13.0;
        app.settings.text_shortcuts = vec![("example".into(), "T".into())];
        app.settings.node_shortcuts = vec![("other".into(), "N".into())];
        app.sync_settings();
        let snapshot = super::super::OptionsSnapshot::take(&app);
        assert!(reset(&mut app, item("text_shortcuts")));
        assert!(reset(&mut app, item("nudge_mm")));
        app.sync_settings();
        let stored: Settings = serde_json::from_str(&serde_json::to_string(&app.settings).unwrap()).unwrap();
        assert_eq!(stored.nudge_mm, Settings::default().nudge_mm);
        assert_eq!(stored.super_nudge_mm, 13.0);
        assert_eq!(stored.text_shortcuts, Settings::default().text_shortcuts);
        assert_eq!(stored.node_shortcuts, vec![("other".into(), "N".into())]);
        snapshot.restore(&mut app);
        assert_eq!(app.nudge_mm, 6.5);
        assert_eq!(app.settings.text_shortcuts, vec![("example".into(), "T".into())]);
    }

    #[test]
    fn settings_cards_renderer_and_shortcut_reset_keep_other_choices() {
        let mut app = App::headless();
        app.settings.hardware_acceleration = false;
        app.settings.working_renderer = "software".into();
        app.settings.gpu_adapter = "example".into();
        assert!(reset(&mut app, item("hardware_acceleration")));
        assert!(app.settings.hardware_acceleration);
        assert!(app.settings.working_renderer.is_empty());
        assert_eq!(app.settings.gpu_adapter, "example");
        app.settings.working_renderer = "cached".into();
        assert!(reset(&mut app, item("hardware_acceleration")));
        assert_eq!(app.settings.working_renderer, "cached");
        for enabled in [true, false] {
            app.settings.close_quit_keys = enabled;
            app.settings.shortcuts = vec![("example".into(), "Q".into())];
            assert!(reset(&mut app, item("shortcuts")));
            let mut expected = Vec::new();
            crate::shortcuts::set_close_quit_keys(&mut expected, enabled);
            assert_eq!(app.settings.shortcuts, expected);
            assert_eq!(app.settings.close_quit_keys, enabled);
        }
    }

    #[test]
    fn settings_cards_search_jumps_to_a_setting_outside_the_catalogue() {
        let mut app = App::headless();
        let ctx = crate::theme::ui_context();
        App::setup_context(&ctx);
        let state = State { query: tr("options.auto_backup"), ..Default::default() };
        ctx.data_mut(|d| d.insert_temp(state_id(), state));
        let mut frame = |events| {
            let mut out = ctx.run_ui(egui::RawInput {
                screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(320., 520.))),
                events,
                ..Default::default()
            }, |ui| {
                if active(&ctx) {
                    show(&mut app, ui);
                }
            });
            out.textures_delta.clear();
        };
        frame(Vec::new());
        frame(Vec::new());
        let id = Id::new(("options_dialog_test_control", "cards_backup"));
        let (row, clip) = ctx.data(|d| d.get_temp::<(Rect, Rect)>(id)).unwrap();
        let pos = row.center();
        assert!(clip.contains(pos));
        for pressed in [true, false] {
            frame(vec![
                egui::Event::PointerMoved(pos),
                egui::Event::PointerButton {
                    pos, button: egui::PointerButton::Primary, pressed, modifiers: Default::default(),
                },
            ]);
        }
        assert!(!active(&ctx));
        assert_eq!(app.options_page, OptionsPage::Save);
        assert_eq!(app.options_highlight.as_ref().unwrap().label, tr("options.auto_backup").trim());
    }

    #[test]
    fn settings_cards_localized_search_and_editor_target() {
        crate::i18n::with_thread_language("zh-CN", || {
            let mut state = State { query: "界面大小".into(), ..Default::default() };
            assert!(state.matches().iter().any(|i| i.id == item("ui_size")));
            state.locate(item("ui_size"));
            assert_eq!(state.nav.selected_category(), SettingsCategory::Appearance);
            assert!(state.query.is_empty());
            assert_eq!(state.jump, Some(item("ui_size")));
            let mut app = App::headless();
            open_editor(&mut app, item("ui_size"));
            assert_eq!(app.options_page, OptionsPage::Appearance);
            open_editor(&mut app, item("effect_shortcuts"));
            assert_eq!(app.options_page, OptionsPage::Commands);
            assert!(app.shortcut_editor.node_table);
            assert_eq!(app.shortcut_editor.table, 3);
            assert!(app.shortcut_editor.keys_tab);
        });
    }

    #[test]
    fn ui_pr357_shots() {
        let mut app = App::headless();
        let mut state = State { query: "NudGe_mm".into(), ..Default::default() };
        assert_eq!(state.matches().len(), 3);
        state.locate(item("nudge_mm"));
        assert_eq!(state.nav.selected_category(), SettingsCategory::Tools);
        state.jump = None;
        for width in [180., 320., 860.] {
            let ctx = crate::theme::ui_context();
            App::setup_context(&ctx);
            ctx.data_mut(|d| d.insert_temp(state_id(), state.clone()));
            app.nudge_mm = 6.5;
            app.settings.super_nudge_mm = 13.0;
            let mut frame = |events| {
                let input = egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(width, 600.))),
                    events,
                    ..Default::default()
                };
                let mut out = ctx.run_ui(input, |ui| {
                    assert_eq!(show(&mut app, ui), (false, false));
                    assert!(ui.min_rect().right() <= width + 1., "{width}: {:?}", ui.min_rect());
                });
                out.textures_delta.clear();
            };
            for _ in 0..3 {
                frame(Vec::new());
            }
            let button = ctx.read_response(state_id().with(("reset", item("nudge_mm")))).unwrap();
            let pos = button.rect.center();
            assert!(button.interact_rect.contains(pos));
            assert!(ctx.content_rect().contains_rect(button.rect));
            for pressed in [true, false] {
                frame(vec![
                    egui::Event::PointerMoved(pos),
                    egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: Default::default(),
                    }
                ]);
            }
            assert_eq!(app.nudge_mm, Settings::default().nudge_mm);
            assert_eq!(app.settings.super_nudge_mm, 13.0);
        }
        if std::env::var_os("FANGCUN_SHOTS").is_some() {
            crate::batch_shot::render("357", 830., 520., |ui| {
                ui.data_mut(|d| d.insert_temp(state_id(), state.clone()));
                show(&mut app, ui);
            });
        }
    }
}
