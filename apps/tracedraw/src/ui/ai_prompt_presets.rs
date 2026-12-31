//! Local image prompts. The only effect of choosing one is editing the
//! prompt field. No action in this panel runs a command or a generation.
use crate::ui::panel_scroll::PanelScroll;
use crate::ai_image::{apply_prompt_preset, MAX_PROMPT};
use crate::app::App;
use crate::assistant::presets::{PresetError, PresetNotice, MAX_IMPORT_BYTES, MAX_INSTRUCTION_BYTES};
use crate::files::Dialog;
use crate::i18n::{tr, trf};
use crate::preset_manager::{
    images::Incoming, PresetManagerError as Error, SaveResult, MAX_PRESETS,
};
use crate::theme::Tokens;
use egui::{vec2, Button, Context, Id, RichText, Ui};

#[derive(Clone, Default)]
enum Mode {
    #[default]
    Save,
    Replace(String),
    Rename(String),
    Duplicate(String),
    Delete(String),
    Preview(Incoming, bool),
}

#[derive(Clone, Default)]
struct Editor {
    mode: Mode,
    name: String,
    note: String,
}

fn id() -> Id {
    Id::new("aigen_prompt_presets")
}

pub(super) fn toggle(ctx: &Context) {
    ctx.data_mut(|data| {
        if data.remove_temp::<Editor>(id()).is_none() {
            data.insert_temp(id(), Editor::default());
        }
    });
}

fn error_text(error: Error) -> String {
    use PresetError::*;
    match error {
        Error::Preset(InstructionEmpty) => tr("aiimg.need_prompt"),
        Error::Preset(InstructionTooLong | InstructionInvalid) => tr("aigen.preset_limit"),
        Error::Preset(TooMany) => trf("aigen.preset_capacity", &[("max", &MAX_PRESETS.to_string())]),
        Error::Preset(DuplicateName) => tr("aigen.preset_taken"),
        Error::Preset(BadJson) | Error::NotFound => tr("aigen.preset_format"),
        Error::Preset(other) => tr(other.key()),
    }
}

impl Editor {
    fn preview(app: &App, bytes: &[u8]) -> Self {
        let mut state = Self::default();
        if bytes.is_empty() {
            state.note = PresetNotice::ReadFailed.text();
        } else {
            match app.settings.image_prompt_presets.preview_prompts(bytes) {
                Ok(incoming) => state.mode = Mode::Preview(incoming, false),
                Err(Error::Preset(PresetError::DuplicateName)) => {
                    state.note = tr("preset.err_duplicate")
                }
                Err(error) => state.note = error_text(error),
            }
        }
        state
    }

    fn commit(&mut self, app: &mut App) -> Result<(), Error> {
        let saved = &mut app.settings.image_prompt_presets;
        let note = match &self.mode {
            Mode::Save if saved.contains(&self.name) => {
                self.mode = Mode::Replace(self.name.trim().to_owned());
                self.note.clear();
                return Ok(());
            }
            Mode::Save | Mode::Replace(_) => {
                let result = saved.save_prompt(&self.name, &app.ai_image.prompt)?;
                PresetNotice::Saved {
                    replaced: result == SaveResult::Replaced,
                }
                .text()
            }
            Mode::Rename(old) => {
                saved.rename(old, &self.name)?;
                PresetNotice::Renamed {
                    name: self.name.trim().to_owned(),
                }
                .text()
            }
            Mode::Duplicate(old) => {
                if saved.contains(&self.name) {
                    return Err(Error::Preset(PresetError::DuplicateName));
                }
                let source = saved
                    .presets()
                    .iter()
                    .find(|p| p.name == *old)
                    .ok_or(Error::NotFound)?
                    .instruction
                    .clone();
                saved.save_prompt(&self.name, &source)?;
                PresetNotice::Saved { replaced: false }.text()
            }
            Mode::Delete(name) => PresetNotice::Deleted {
                name: saved.delete(name)?,
            }
            .text(),
            Mode::Preview(incoming, overwrite) => {
                let result = saved.merge_prompts(incoming, *overwrite)?;
                trf(
                    "aigen.preset_merged",
                    &[
                        ("added", &result.added.to_string()),
                        ("replaced", &result.replaced.to_string()),
                        ("skipped", &result.skipped.to_string()),
                    ],
                )
            }
        };
        *self = Self {
            note,
            ..Default::default()
        };
        // This setting follows the application's normal settings autosave,
        // including its pause while the Options dialog is open.
        Ok(())
    }
}

// Presets store trimmed UTF-8 text. The generation editor counts characters.
fn prompt_budget(prompt: &str) -> (String, bool) {
    let bytes = prompt.trim().len();
    let label = trf(
        "aigen.preset_bytes",
        &[("used", &bytes.to_string()), ("max", &MAX_INSTRUCTION_BYTES.to_string())],
    );
    (label, bytes <= MAX_INSTRUCTION_BYTES)
}

fn dialog() -> Dialog {
    Dialog::new().add_filter(tr("aigen.prompt_files"), &["json"])
}

fn import(app: &mut App, ctx: Context) {
    dialog().pick_file(app, move |app, path| {
        let bytes = crate::files::head(path, MAX_IMPORT_BYTES + 1);
        let preview = Editor::preview(app, &bytes);
        ctx.data_mut(|data| data.insert_temp(id(), preview));
    });
}

fn tool(ui: &mut Ui, key: &str, name: &str) -> bool {
    let response = ui.add_sized([24., 24.], Button::new(""));
    let label = format!("{} · {name}", tr(key));
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, &label));
    crate::ui::btn_icons::draw(ui.painter(), response.rect.shrink(4.), key, Tokens::text());
    response.on_hover_text(label).clicked()
}

// The prompt editor keeps one overflow character to block generation after
// a clipped paste. Do not let a preset silently remove it or append only
// part of a paragraph (including just the separator).
pub(super) fn append(prompt: &mut String, template: &str) -> Result<(), String> {
    let kept = prompt.trim_end();
    let template = template.trim();
    let needs_room = !template.is_empty() && !kept.contains(template);
    let separator = if kept.is_empty() { 0 } else { 2 };
    if prompt.chars().nth(MAX_PROMPT).is_some()
        || (needs_room && kept.chars().count() + separator + template.chars().count() > MAX_PROMPT)
    {
        return Err(trf(
            "aigen.preset_no_room",
            &[("max", &MAX_PROMPT.to_string())],
        ));
    }
    apply_prompt_preset(prompt, template);
    Ok(())
}

fn list(app: &mut App, ui: &mut Ui, state: &mut Editor) {
    let saved = &app.settings.image_prompt_presets;
    if saved.is_empty() {
        return;
    }
    egui::ScrollArea::vertical()
        .id_salt("aigen_saved_prompts")
        .max_height(146.)
        .show_panel(ui, |ui| {
            for item in saved.presets() {
                ui.push_id(&item.name, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 3.;
                        let w = (ui.available_width() - 3. * (24. + 3.)).max(1.);
                        let use_preset =
                            ui.add_sized([w, 24.], Button::new(item.name.as_str()).truncate());
                        if use_preset
                            .on_hover_text(item.instruction.as_str())
                            .clicked()
                        {
                            match append(&mut app.ai_image.prompt, &item.instruction) {
                                Ok(()) => {
                                    ui.memory_mut(|m| m.request_focus(Id::new("aigen_prompt")));
                                    state.note.clear();
                                }
                                Err(message) => state.note = message,
                            }
                        }
                        let mode = if tool(ui, "preset.rename", &item.name) {
                            Mode::Rename(item.name.clone())
                        } else if tool(ui, "guides.duplicate", &item.name) {
                            Mode::Duplicate(item.name.clone())
                        } else if tool(ui, "preset.delete", &item.name) {
                            Mode::Delete(item.name.clone())
                        } else {
                            return;
                        };
                        *state = Editor {
                            mode,
                            name: item.name.clone(),
                            note: String::new(),
                        };
                    });
                });
            }
        });
}

fn preview(ui: &mut Ui, incoming: &Incoming, overwrite: &mut bool) {
    let view = &incoming.preview;
    ui.label(
        RichText::new(trf(
            "aigen.preset_preview",
            &[
                ("count", &view.count.to_string()),
                ("conflicts", &view.conflicts.len().to_string()),
            ],
        ))
        .strong(),
    );
    egui::ScrollArea::vertical()
        .id_salt("aigen_incoming_prompts")
        .max_height(126.)
        .show_panel(ui, |ui| {
            for name in &view.names {
                let item = if view.conflicts.contains(name) {
                    RichText::new(name)
                        .strong()
                        .color(Tokens::warning())
                } else {
                    RichText::new(name)
                };
                ui.label(item);
            }
        });
    if !view.conflicts.is_empty() {
        ui.checkbox(overwrite, tr("quick_export.overwrite"));
    }
}

fn button(ui: &mut Ui, key: &str) -> bool {
    let label = tr(key);
    ui.add_sized(
        vec2(ui.available_width(), 24.),
        Button::new(label.as_str()).truncate(),
    )
    .on_hover_text(label)
    .clicked()
}

pub(super) fn show(app: &mut App, ui: &mut Ui) {
    let Some(mut state) = ui.data_mut(|data| data.remove_temp::<Editor>(id())) else {
        return;
    };
    egui::Frame::new()
        .fill(Tokens::panel())
        .inner_margin(6)
        .corner_radius(8.)
        .stroke(egui::Stroke::new(1., Tokens::border()))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            let count = app.settings.image_prompt_presets.count();
            ui.label(
                RichText::new(format!(
                    "{} · {count}/{MAX_PRESETS}",
                    tr("aigen.my_presets")
                ))
                .strong(),
            );
            if matches!(state.mode, Mode::Save) {
                ui.label(
                    RichText::new(tr("aigen.preset_scope"))
                        .size(11.)
                        .color(Tokens::text_dim()),
                );
                list(app, ui, &mut state);
            }
            if matches!(state.mode, Mode::Save | Mode::Replace(_)) {
                let (budget, fits) = prompt_budget(&app.ai_image.prompt);
                let color = if fits { Tokens::text_dim() } else { Tokens::warning() };
                ui.add(egui::Label::new(RichText::new(budget).size(11.).color(color)).wrap());
            }
            let action = match &mut state.mode {
                Mode::Save => "dialog.save",
                Mode::Duplicate(_) => "guides.duplicate",
                Mode::Rename(_) => "preset.rename",
                Mode::Delete(name) => {
                    ui.label(trf("aigen.preset_delete", &[("name", name)]));
                    "preset.delete"
                }
                Mode::Replace(name) => {
                    ui.label(trf("aigen.preset_replace", &[("name", name)]));
                    "dialog.replace"
                }
                Mode::Preview(incoming, overwrite) => {
                    preview(ui, incoming, overwrite);
                    "shape.merge"
                }
            };
            if matches!(
                state.mode,
                Mode::Save | Mode::Rename(_) | Mode::Duplicate(_)
            ) {
                ui.add(
                    egui::TextEdit::singleline(&mut state.name)
                        .id(id().with("name"))
                        .desired_width(f32::INFINITY)
                        .hint_text(tr("preset.name_hint")),
                );
            }
            let mut commit = false;
            let mut cancel = false;
            if matches!(state.mode, Mode::Save) {
                commit = button(ui, action);
                ui.columns(2, |cols| {
                    if button(&mut cols[0], "preset.import") {
                        import(app, cols[0].ctx().clone());
                    }
                    if cols[1]
                        .add_enabled_ui(count > 0, |ui| button(ui, "preset.export"))
                        .inner
                    {
                        match app.settings.image_prompt_presets.export_prompts() {
                            Ok(bytes) => dialog()
                                .set_file_name("fangcun-image-prompts.json")
                                .save_bytes(app, bytes),
                            Err(error) => state.note = error_text(error),
                        }
                    }
                });
            } else {
                ui.columns(2, |cols| {
                    commit = button(&mut cols[0], action);
                    cancel = button(&mut cols[1], "dialog.cancel");
                });
            }
            if cancel {
                state = Editor::default();
            } else if commit {
                if let Err(error) = state.commit(app) {
                    state.note = error_text(error);
                }
            }
            if !state.note.is_empty() {
                ui.label(RichText::new(state.note.as_str()).size(12.));
            }
        });
    ui.data_mut(|data| data.insert_temp(id(), state));
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Event, Pos2, Rect};

    fn sample() -> App {
        let mut app = App::headless();
        app.ai_image.prompt = "Mist on the lake".into();
        app.settings
            .image_prompt_presets
            .save_prompt("Postcard", "Blue mountain lake")
            .unwrap();
        app.settings
            .image_prompt_presets
            .save_prompt("Poster", "Snow on the hills")
            .unwrap();
        app
    }

    fn frame(ctx: &Context, app: &mut App, width: f32, events: Vec<Event>) -> egui::FullOutput {
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(width, 960.))),
            events,
            ..Default::default()
        };
        let mut out = ctx.run_ui(input, |ui| {
            super::super::quick_presets(app, ui);
            assert!(ui.min_rect().right() <= width + 0.5, "{:?}", ui.min_rect());
        });
        out.textures_delta.clear();
        out
    }

    fn click(ctx: &Context, app: &mut App, label: &str) {
        frame(ctx, app, 290., vec![]);
        let out = frame(ctx, app, 290., vec![]);
        let tree = out.platform_output.accesskit_update.unwrap();
        let bounds = tree
            .nodes
            .iter()
            .find_map(|(_, n)| (n.label() == Some(label)).then(|| n.bounds()).flatten())
            .unwrap_or_else(|| panic!("missing button {label}"));
        let pos = Pos2::new(
            (bounds.x0 + bounds.x1) as f32 / 2.,
            (bounds.y0 + bounds.y1) as f32 / 2.,
        );
        frame(ctx, app, 290., vec![Event::PointerMoved(pos)]);
        for pressed in [true, false] {
            frame(
                ctx,
                app,
                290.,
                vec![Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                }],
            );
        }
    }

    #[test]
    fn clicking_a_prompt_only_fills_the_image_editor_and_deletion_needs_confirmation() {
        crate::i18n::with_thread_language("en", || {
            let mut app = sample();
            let ctx = crate::theme::ui_context();
            ctx.enable_accesskit();
            app.assistant_panel.input = "Keep this".into();
            app.ai_image.prompt.clear();
            let undo = app.engine.undo_len();
            click(&ctx, &mut app, &tr("aigen.my_presets"));
            click(&ctx, &mut app, "Postcard");
            assert_eq!(app.ai_image.prompt, "Blue mountain lake");
            let remove = format!("{} · Postcard", tr("preset.delete"));
            click(&ctx, &mut app, &remove);
            assert_eq!(app.settings.image_prompt_presets.count(), 2);
            click(&ctx, &mut app, &tr("dialog.cancel"));
            assert_eq!(app.settings.image_prompt_presets.count(), 2);
            click(&ctx, &mut app, &remove);
            click(&ctx, &mut app, &tr("preset.delete"));
            assert!(!app.settings.image_prompt_presets.contains("Postcard"));
            assert!(app.settings.image_prompt_presets.contains("Poster"));
            assert_eq!(app.assistant_panel.input, "Keep this");
            assert!(app.settings.assistant_presets.is_empty());
            assert_eq!(app.engine.undo_len(), undo);
            assert!(!app.ai_image.busy() && app.ai_image.sent.is_empty());
        });
    }

    #[test]
    fn appending_preserves_an_overflow_marker_and_never_adds_a_partial_paragraph() {
        let mut app = sample();
        let ctx = crate::theme::ui_context();
        ctx.enable_accesskit();
        toggle(&ctx);
        for count in [MAX_PROMPT + 1, MAX_PROMPT, MAX_PROMPT - 1] {
            let original = "山".repeat(count);
            app.ai_image.prompt.clone_from(&original);
            click(&ctx, &mut app, "Postcard");
            assert_eq!(app.ai_image.prompt, original);
            assert_eq!(
                super::super::can_generate(&app, crate::ai_image::Mode::Create, true),
                count <= MAX_PROMPT
            );
            let state = ctx.data(|data| data.get_temp::<Editor>(id())).unwrap();
            assert_eq!(
                state.note,
                trf("aigen.preset_no_room", &[("max", &MAX_PROMPT.to_string())])
            );
        }
        assert!(app.ai_image.sent.is_empty() && !app.ai_image.busy());
        let mut exact = "山".repeat(MAX_PROMPT - 3);
        append(&mut exact, "雾").unwrap();
        assert_eq!(exact.chars().count(), MAX_PROMPT);
        assert!(exact.ends_with("\n\n雾"));
        let before = exact.clone();
        append(&mut exact, "雾").unwrap();
        assert_eq!(exact, before);
    }

    #[test]
    fn save_requires_explicit_replacement_and_rename_preserves_the_words() {
        let mut app = sample();
        let mut state = Editor {
            name: " Postcard ".into(),
            ..Default::default()
        };
        state.commit(&mut app).unwrap();
        assert!(matches!(state.mode, Mode::Replace(_)));
        assert_eq!(
            app.settings.image_prompt_presets.presets()[0].instruction,
            "Blue mountain lake"
        );
        state.commit(&mut app).unwrap();
        state.mode = Mode::Rename("Postcard".into());
        state.name = "Poster".into();
        assert_eq!(
            state.commit(&mut app),
            Err(Error::Preset(PresetError::DuplicateName))
        );
        assert_eq!(app.settings.image_prompt_presets.count(), 2);
        app.ai_image.prompt.clear();
        state.name = "Lake".into();
        state.commit(&mut app).unwrap();
        assert_eq!(
            app.settings.image_prompt_presets.presets()[0].instruction,
            "Mist on the lake"
        );
        state.mode = Mode::Duplicate("Lake".into());
        state.name = "Lake two".into();
        state.commit(&mut app).unwrap();
        assert!(app.settings.image_prompt_presets.contains("Lake two"));
        assert_eq!(app.settings.image_prompt_presets.count(), 3);
        assert!(app.ai_image.prompt.is_empty() && app.ai_image.sent.is_empty());
    }

    #[test]
    fn preset_budget_uses_the_same_trimmed_utf8_limit_as_saving() {
        crate::i18n::with_thread_language("zh-CN", || {
            let mut app = sample();
            let exact = format!("  {}ab\n", "图".repeat(682));
            let (label, fits) = prompt_budget(&exact);
            assert!(fits && label.contains("2048/2048"));
            let saved = &mut app.settings.image_prompt_presets;
            saved.save_prompt("Exact", &exact).unwrap();
            let long = "画".repeat(700);
            let (label, fits) = prompt_budget(&long);
            assert!(!fits && label.contains("2100/2048"));
            assert_eq!(
                saved.save_prompt("Exact", &long),
                Err(Error::Preset(PresetError::InstructionTooLong))
            );
            assert_eq!(saved.presets().last().unwrap().instruction, exact.trim());
        });
    }

    #[test]
    fn oversized_prompt_import_explains_the_limit_without_claiming_the_list_is_full() {
        crate::i18n::with_thread_language("en", || {
            let app = sample();
            let rows = (0..=MAX_PRESETS)
                .map(|i| serde_json::json!({"name": i.to_string(), "prompt": "lake"}))
                .collect::<Vec<_>>();
            let bytes = serde_json::to_vec(&serde_json::json!({
                "version": 1, "image_prompts": rows
            })).unwrap();
            let state = Editor::preview(&app, &bytes);
            assert!(matches!(state.mode, Mode::Save));
            assert!(state.note.contains(&MAX_PRESETS.to_string()));
            assert!(state.note.contains("import"));
            assert_eq!(app.settings.image_prompt_presets.count(), 2);
        });
    }

    #[test]
    fn ui_pr411_shots() {
        let mut app = sample();
        let mut incoming = crate::preset_manager::PresetManager::new();
        incoming.save_prompt("Postcard", "Pine forest").unwrap();
        incoming
            .save_prompt("X".repeat(40).as_str(), "Riverside")
            .unwrap();
        let json = incoming.export_prompts().unwrap();
        let original = app.settings.image_prompt_presets.export_prompts().unwrap();
        for width in [180., 240., 280., 320.] {
            let ctx = crate::theme::ui_context();
            toggle(&ctx);
            frame(&ctx, &mut app, width, vec![]);
            ctx.data_mut(|data| data.insert_temp(id(), Editor::preview(&app, &json)));
            frame(&ctx, &mut app, width, vec![]);
            toggle(&ctx);
        }
        assert_eq!(
            app.settings.image_prompt_presets.export_prompts().unwrap(),
            original
        );
        if std::env::var_os("FANGCUN_SHOTS").is_some() {
            crate::batch_shot::render("411", 310., 454., |ui| {
                ui.data_mut(|data| data.insert_temp(id(), Editor::default()));
                super::super::prompt(&mut app, ui, crate::ai_image::Mode::Create);
                super::super::quick_presets(&mut app, ui);
            });
        }
    }
}
