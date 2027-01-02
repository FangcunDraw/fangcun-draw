use super::{card, secondary_button, tr, App, BadgeState, RichTip, Ui};
use crate::ui::dialogs::{Dialog, OptionsPage};

fn jump(app: &App) -> egui::Id {
    egui::Id::new(("assistant_connections_jump", app.engine.instance()))
}

pub(super) fn requested(app: &App, ui: &Ui) -> bool {
    ui.data_mut(|d| d.remove_temp::<bool>(jump(app)))
        .unwrap_or(false)
}

pub(crate) fn request_connections(app: &App, ui: &Ui) {
    ui.data_mut(|d| d.insert_temp(jump(app), true));
    ui.ctx().request_repaint();
}

fn activate(app: &mut App, ui: &Ui, key: &str) {
    match key {
        "conn.title" => request_connections(app, ui),
        "dialog.plugins" => app.dialog = Dialog::Plugins,
        "options.appearance" => crate::ui::ai_ui::open_options(app, OptionsPage::Appearance),
        _ => unreachable!(),
    }
}

pub(super) fn show(app: &mut App, ui: &mut Ui, badges: &BadgeState) {
    card(ui, |ui| {
        let configured = crate::i18n::trf(
            "assistant.badge_connections_desc",
            &[
                ("ready", &badges.connections_ready.to_string()),
                ("total", &badges.connections_total.to_string()),
            ],
        );
        let installed = crate::i18n::trf(
            "assistant.installed_count",
            &[("count", &app.settings.plugins.len().to_string())],
        );
        for (key, summary) in [
            ("conn.title", configured),
            ("dialog.plugins", installed),
            ("options.appearance", tr(crate::theme::theme().key())),
        ] {
            ui.push_id(key, |ui| {
                let title = tr(key);
                let font = egui::TextStyle::Button.resolve(ui.style());
                let label = super::shorten(&title, (ui.available_width() - 44.).max(1.), &font, ui);
                if secondary_button(
                    ui,
                    true,
                    "preflight.show_settings",
                    egui::RichText::new(label).font(font),
                    28.,
                )
                .rich_tip(title)
                .clicked()
                {
                    activate(app, ui, key);
                }
                ui.add(egui::Label::new(egui::RichText::new(summary).small()).wrap());
            });
        }
    });
}

#[test]
fn narrow_shortcuts_keep_the_document_and_do_not_start_checks() {
    let mut app = App::headless();
    let rev = app.engine.revision();
    let ctx = crate::theme::ui_context();
    let badges = super::badge_state(&app);
    for width in [180., 240., 340.] {
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(width, 640.),
                )),
                ..Default::default()
            },
            |ui| {
                show(&mut app, ui, &badges);
                assert!(ui.min_rect().width() <= width + 1.);
            },
        );
        out.textures_delta.clear();
    }
    assert_eq!(rev, app.engine.revision());
    assert!(!app.assistant_capabilities.busy());
}

#[test]
fn shortcuts_route_to_their_destinations_once() {
    let mut app = App::headless();
    let ctx = crate::theme::ui_context();
    let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
        activate(&mut app, ui, "conn.title");
        assert!(requested(&app, ui));
        assert!(!requested(&app, ui));
        activate(&mut app, ui, "dialog.plugins");
        assert!(matches!(app.dialog, Dialog::Plugins));
        activate(&mut app, ui, "options.appearance");
        assert!(matches!(app.dialog, Dialog::Options));
        assert_eq!(app.options_page, OptionsPage::Appearance);
    });
    out.textures_delta.clear();
}
