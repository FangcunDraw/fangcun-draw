//! Local next steps in the image panel. Generation stays on the footer.
use super::{tr, App, ImageStatus, Mode, RichText, RichTip, Sense, Tokens, Ui};
use crate::ai_empty_state::{EmptyReason, Facts, QuickAction};
use crate::ui::btn_icons::{draw_b, Ib, B};
use crate::ui::dialogs::OptionsPage;
use egui::{vec2, Id};

pub(super) fn reason(app: &App, mode: Mode, ready: bool) -> Option<EmptyReason> {
    let image = &app.ai_image;
    if image.busy()
        || !image.results.is_empty()
        || !app.ai_result_marks.store.is_empty()
        || !app.ai_candidates.is_empty()
        || matches!(
            image.status,
            ImageStatus::Waiting { .. } | ImageStatus::Failed(_)
        )
    {
        return None;
    }
    let prompt = if mode == Mode::Remix {
        &image.remix_prompt
    } else {
        &image.prompt
    };
    Facts {
        provider_configured: ready,
        prompt_empty: prompt.trim().is_empty(),
        results_empty: true,
        first_use: false,
    }
    .reason()
}

fn action(ui: &mut Ui, key: &str, primary: bool) -> bool {
    let text = tr(key);
    let mut label = RichText::new(&text);
    if primary {
        label = label.strong().color(crate::theme::link_color());
    }
    let response = ui.add(Ib::with_text(key, label).min_size(vec2(0., 26.)));
    crate::ui::keyboard_actions::mark(ui, &response);
    response.rich_tip(text).clicked()
}

fn focus_prompt(ui: &Ui) {
    ui.data_mut(|d| d.insert_temp(Id::new("aigen_prompt").with("guide_focus"), true));
    ui.ctx().request_repaint();
}

pub(super) fn show(app: &mut App, ui: &mut Ui, mode: Mode, ready: bool) -> bool {
    let Some(reason) = reason(app, mode, ready) else {
        return false;
    };
    let (icon, note) = match reason {
        EmptyReason::NoProvider if !app.ai_features_on() => (B::Plug, "ai.empty.off"),
        EmptyReason::NoProvider => (B::Plug, "ai.empty.connect"),
        EmptyReason::NoPrompt => (B::Pencil, "ai.empty.describe"),
        EmptyReason::NoResults => (B::Picture, "ai.empty.review"),
        EmptyReason::FirstUse => return false,
    };
    ui.push_id(("image_guide", reason), |ui| {
        super::notice_frame(Tokens::border())
            .fill(Tokens::field())
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal_top(|ui| {
                    let (rect, _) = ui.allocate_exact_size(vec2(20., 20.), Sense::hover());
                    draw_b(
                        ui.painter(),
                        rect.shrink(1.),
                        icon,
                        crate::theme::link_color(),
                    );
                    ui.add(egui::Label::new(RichText::new(tr(reason.title_key())).strong()).wrap());
                });
                ui.add(
                    egui::Label::new(RichText::new(tr(note)).size(12.).color(Tokens::text_dim()))
                        .wrap(),
                );
                ui.horizontal_wrapped(|ui| {
                    if reason == EmptyReason::NoProvider {
                        if action(ui, QuickAction::ConfigureProvider.label_key(), true) {
                            let page = if app.ai_features_on() {
                                OptionsPage::AiService
                            } else {
                                OptionsPage::AiGeneral
                            };
                            crate::ui::ai_ui::open_options(app, page);
                        }
                    } else if reason == EmptyReason::NoPrompt {
                        if action(ui, QuickAction::InsertExample.label_key(), true) {
                            if mode == Mode::Remix {
                                app.ai_image.remix_prompt = tr("ai.empty.remix_example");
                            } else {
                                app.ai_image.prompt = tr("ai.empty.example");
                            }
                            focus_prompt(ui);
                        }
                    } else if action(ui, "ai.empty.edit", true) {
                        focus_prompt(ui);
                    }

                    if reason == EmptyReason::NoPrompt {
                        if action(ui, "ai.empty.write", false) {
                            focus_prompt(ui);
                        }
                    } else if reason == EmptyReason::NoResults && mode == Mode::Create {
                        if action(ui, QuickAction::OpenPresets.label_key(), false) {
                            let id = Id::new("aigen_presets_open");
                            ui.data_mut(|d| {
                                d.insert_temp(id, true);
                                d.insert_temp(id.with("guide_focus"), true);
                            });
                            ui.ctx().request_repaint();
                        }
                    } else if action(ui, "ai.empty.help", false) {
                        app.ai_image.info = true;
                    }
                });
            });
    });
    true
}

#[test]
fn empty_guide_yields_to_reopened_favorites_and_ratings() {
    let mut app = App::headless();
    app.ai_image.results.clear();
    app.ai_candidates.clear();
    app.ai_image.prompt.clear();
    let id = crate::ai_result_marks::picture_id(b"offline example");
    assert!(reason(&app, Mode::Create, true).is_some());
    app.ai_result_marks.store.set_rating(&id, 4).expect("rating");
    assert_eq!(reason(&app, Mode::Create, true), None);
    app.ai_result_marks.store.toggle_favorite(&id).expect("star");
    assert_eq!(reason(&app, Mode::Create, false), None);
    app.ai_result_marks.store.clear();
    assert!(reason(&app, Mode::Create, true).is_some());
}
