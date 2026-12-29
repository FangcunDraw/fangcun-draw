use super::{card, secondary_button, shorten, tr, App, RichTip, SectionId, Ui};
use crate::ui::coach::CoachState;

#[derive(Clone, Copy)]
enum Path {
    Example,
    Settings,
    Guide,
}

fn activate(app: &mut App, path: Path) -> bool {
    match path {
        Path::Example => {
            let templates = crate::templates::built_in();
            if let Some(example) = templates
                .iter()
                .find(|t| t.category == crate::templates::Category::Posters)
            {
                crate::ui::welcome::open_template(app, example);
            } else {
                app.open_template_dialog();
            }
        }
        Path::Settings => return true,
        Path::Guide => {
            let mut coach = CoachState::from_settings(&app.settings);
            coach.replay();
            coach.save(&mut app.settings);
            app.assistant_panel
                .folded_sections
                .unfold(SectionId::Instruction);
        }
    }
    false
}

fn paths(ui: &mut Ui, drawing: bool, connected_or_busy: bool) -> Option<Path> {
    if drawing && connected_or_busy {
        return None;
    }
    let mut chosen = None;
    for (path, icon, key) in [
        (
            Path::Example,
            "welcome.new_from_template",
            "assistant.start_example",
        ),
        (
            Path::Settings,
            "preflight.show_settings",
            "assistant.start_setup",
        ),
        (Path::Guide, "coach.replay", "assistant.start_guide"),
    ] {
        ui.push_id(key, |ui| {
            card(ui, |ui| {
                let title = tr(key);
                let label = shorten(
                    &title,
                    (ui.available_width() - 44.).max(1.),
                    &egui::FontId::proportional(14.),
                    ui,
                );
                if secondary_button(ui, true, icon, label, 28.)
                    .rich_tip(title)
                    .clicked()
                {
                    chosen = Some(path);
                }
            });
        });
    }
    chosen
}

pub(super) fn show(app: &mut App, ui: &mut Ui, connected_or_busy: bool) -> bool {
    let drawing = app.drawing_shown() && !app.doc().pages.is_empty();
    paths(ui, drawing, connected_or_busy).is_some_and(|path| activate(app, path))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_states_fit_and_connected_drawing_skips_guidance() {
        for (drawing, connected) in [(false, false), (false, true), (true, false), (true, true)] {
            let ctx = crate::theme::ui_context();
            let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
                ui.set_width(180.);
                let before = ui.cursor().top();
                assert!(paths(ui, drawing, connected).is_none());
                assert_eq!(ui.cursor().top() > before, !(drawing && connected));
                assert!(ui.min_rect().width() <= 181.);
            });
            out.textures_delta.clear();
        }
    }

    #[test]
    fn routes_do_not_start_a_check_or_replace_the_original_drawing() {
        let mut app = App::headless();
        let original = app.engine.instance();
        assert!(activate(&mut app, Path::Settings));
        assert!(!app.assistant_capabilities.busy());
        assert!(!activate(&mut app, Path::Guide));
        assert_eq!(CoachState::from_settings(&app.settings).active(), Some(1));
        assert_eq!(app.engine.instance(), original);
        assert!(!activate(&mut app, Path::Example));
        assert_ne!(app.engine.instance(), original);
        app.switch_document(0);
        assert_eq!(app.engine.instance(), original);
    }
}
