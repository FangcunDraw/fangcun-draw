//! Generation settings live with the drawing's local marks, outside its saved data.
use super::{panel_params, restore_settings, App, GenParams, Mode, SourceImage};
use crate::i18n::tr;
use crate::ui::{btn_icons::Ib, tips::RichTip};
use egui::Ui;

#[derive(PartialEq)]
struct Entry {
    params: GenParams,
    negative: String,
    vector_style: Option<usize>,
    seed: Option<u64>,
    locked: bool,
    references: Vec<SourceImage>,
    auto_place: bool,
}

impl Entry {
    fn bytes(&self) -> usize {
        self.params
            .source
            .iter()
            .chain(&self.references)
            .fold(0usize, |n, image| n.saturating_add(image.png.len()))
    }
}

#[derive(Default)]
pub(crate) struct History {
    entries: Vec<Entry>,
    confirm: Option<usize>,
}

pub(crate) fn record(app: &mut App) {
    let s = &app.ai_image;
    if s.comparing() || s.mode == Mode::Draw || !app.has_document() {
        return;
    }
    let mut params = panel_params(app);
    if !params.custom {
        params.endpoint.clear();
    }
    if app.ai_image_prefs().is_none() {
        return;
    }
    if params.endpoint.contains(['@', '?', '#']) {
        return;
    }
    let entry = Entry {
        params,
        negative: s.negative_prompt.text.clone(),
        vector_style: s.vector_style,
        seed: s.seed,
        locked: s.seed_locked,
        references: s.references.clone(),
        auto_place: s.auto_place,
    };
    let h = &mut app.ai_result_marks.history;
    h.confirm = None;
    const LIMIT: usize = 64 * 1024 * 1024;
    if entry.bytes() > LIMIT {
        return;
    }
    h.entries.retain(|old| old != &entry);
    h.entries.insert(0, entry);
    h.entries.truncate(20);
    let mut bytes = 0usize;
    h.entries.retain(|e| {
        bytes = bytes.saturating_add(e.bytes());
        bytes <= LIMIT
    });
}

fn restore(app: &mut App, index: usize) -> bool {
    if app.ai_image.busy() || app.ai_image.comparing() {
        return false;
    }
    let h = &mut app.ai_result_marks.history;
    if h.confirm.take() != Some(index) {
        return false;
    }
    let Some(e) = h.entries.get(index) else {
        return false;
    };
    let params = e.params.clone();
    let s = &mut app.ai_image;
    s.negative_prompt.text.clone_from(&e.negative);
    s.vector_style = e.vector_style;
    s.seed = e.seed;
    s.seed_locked = e.locked;
    s.references.clone_from(&e.references);
    s.auto_place = e.auto_place;
    s.folded = false;
    restore_settings(app, &params);
    true
}

pub(crate) fn show(app: &mut App, ui: &mut Ui) -> bool {
    render(app, ui, false)
}

fn render(app: &mut App, ui: &mut Ui, expanded: bool) -> bool {
    let h = &mut app.ai_result_marks.history;
    if app.ai_image.busy() || app.ai_image.comparing() || h.entries.is_empty() {
        h.confirm = None;
        return false;
    }
    let mut selected = None;
    let response = egui::CollapsingHeader::new(tr("aigen.history"))
        .id_salt(("generation_history", app.engine.instance()))
        .default_open(expanded)
        .show(ui, |ui| {
            for (i, e) in h.entries.iter().enumerate() {
                ui.push_id(i, |ui| {
                    let p = &e.params;
                    let words = if p.mode == Mode::Remix {
                        &p.remix_prompt
                    } else {
                        &p.prompt
                    };
                    ui.add(egui::Label::new(words.as_str()).truncate())
                        .on_hover_text(words.as_str());
                    ui.add(
                        egui::Label::new(format!(
                            "{} · {} · {} × {}",
                            p.model,
                            tr(p.aspect.key()),
                            p.count,
                            tr(p.resolution.key())
                        ))
                        .wrap(),
                    );
                    if h.confirm == Some(i) {
                        ui.label(tr("aigen.history_confirm"));
                        ui.horizontal_wrapped(|ui| {
                            if ui
                                .add(Ib::new("dialog.cancel"))
                                .rich_tip(tr("dialog.cancel"))
                                .clicked()
                            {
                                h.confirm = None;
                            }
                            if ui
                                .add(Ib::new("dialog.ok"))
                                .rich_tip(tr("aigen.history_restore"))
                                .clicked()
                            {
                                selected = Some(i);
                            }
                        });
                    } else if ui
                        .add(Ib::new("menu.edit.undo"))
                        .rich_tip(tr("aigen.history_restore"))
                        .clicked()
                    {
                        h.confirm = Some(i);
                    }
                    ui.separator();
                });
            }
        });
    if response.body_response.is_none() {
        h.confirm = None;
    }
    selected.is_some_and(|i| restore(app, i))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn history_requires_confirmation_and_stays_with_the_drawing() {
        let mut app = App::headless();
        app.ai_image_set_provider(crate::ai_image::ImageProvider::Gemini);
        app.ai_image.prompt = "Paper boats".into();
        app.ai_image.count = 3;
        app.ai_image.seed = Some(42);
        app.ai_image.seed_locked = true;
        app.ai_image.negative_prompt.text = "rain".into();
        app.ai_image.references.push(SourceImage {
            png: vec![1],
            width: 1,
            height: 1,
            shape: None,
        });
        let original = panel_params(&app);
        record(&mut app);
        record(&mut app);
        assert_eq!(app.ai_result_marks.history.entries.len(), 1);
        app.new_document();
        assert!(app.ai_result_marks.history.entries.is_empty());
        app.switch_document(0);
        let revision = app.engine.revision();
        app.ai_image.prompt = "draft".into();
        app.ai_image.count = 1;
        app.ai_image.seed = None;
        app.ai_image.references.clear();
        app.ai_image.negative_prompt.text.clear();
        assert!(!restore(&mut app, 0));
        assert_eq!(app.ai_image.prompt, "draft");
        app.ai_result_marks.history.confirm = Some(0);
        assert!(restore(&mut app, 0));
        assert_eq!(panel_params(&app), original);
        assert_eq!(app.ai_image.references.len(), 1);
        assert_eq!(app.ai_image.seed, Some(42));
        assert_eq!(app.ai_image.negative_prompt.text, "rain");
        assert!(app.ai_image.sent.is_empty());
        assert_eq!(app.engine.revision(), revision);
    }
    #[test]
    fn newest_twenty_orders_fit_a_narrow_panel() {
        let mut app = App::headless();
        app.ai_image_set_provider(crate::ai_image::ImageProvider::Gemini);
        for n in 0..23 {
            app.ai_image.prompt = n.to_string();
            record(&mut app);
        }
        let entries = &app.ai_result_marks.history.entries;
        assert_eq!(entries.len(), 20);
        assert_eq!(entries[0].params.prompt, "22");
        assert_eq!(entries[19].params.prompt, "3");
        let ctx = crate::theme::ui_context();
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            ui.set_width(180.);
            assert!(!render(&mut app, ui, true));
            assert!(ui.min_rect().width() <= 181.);
        });
        out.textures_delta.clear();
    }
}
