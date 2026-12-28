//! Local preset editor. Drafts stay separate from the instruction box.

use crate::app::App;
use crate::assistant::presets::{self, Preset, PresetError, PresetNotice};
use crate::assistant::variables::{self, Variables};
use crate::i18n::tr;
use crate::ui::btn_icons::Ib;
use egui::Ui;

// A visible prefix survives the v1 preset JSON round trip.
const ICONS: [&str; 4] = ["[*]", "<>", "(o)", "->"];

#[derive(Clone, Default)]
struct Draft {
    original: Option<Preset>,
    name: String,
    template: String,
    category: String,
    icon: &'static str,
}

impl Draft {
    fn load(preset: &Preset) -> Self {
        let (icon, name) = ICONS
            .into_iter()
            .find_map(|icon| {
                preset
                    .name
                    .strip_prefix(icon)?
                    .strip_prefix(' ')
                    .map(|name| (icon, name))
            })
            .unwrap_or(("", preset.name.as_str()));
        Self {
            original: Some(preset.clone()),
            name: name.into(),
            template: preset.instruction.clone(),
            category: preset.category.clone(),
            icon,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Failure {
    Preset(PresetError),
    InvalidTemplate,
    Stale,
}

fn save(list: &mut Vec<Preset>, draft: &Draft) -> Result<PresetNotice, Failure> {
    let name = draft.name.trim();
    if name.is_empty() {
        return Err(Failure::Preset(PresetError::NameEmpty));
    }
    let candidate = Preset {
        name: format!("{} {name}", draft.icon).trim().to_owned(),
        category: draft.category.trim().into(),
        instruction: draft.template.trim().into(),
    };
    candidate.validate().map_err(Failure::Preset)?;
    variables::interpolate(&candidate.instruction, &Variables::default())
        .map_err(|_| Failure::InvalidTemplate)?;
    // Stage the rename and replacement together so errors leave the list intact.
    let mut staged = list.clone();
    if let Some(old) = &draft.original {
        if !staged.contains(old) {
            return Err(Failure::Stale);
        }
        presets::rename_custom(&mut staged, &old.name, &candidate.name).map_err(Failure::Preset)?;
    } else if staged.iter().any(|p| p.name.trim() == candidate.name) {
        return Err(Failure::Preset(PresetError::DuplicateName));
    }
    let notice = presets::save_custom(
        &mut staged,
        &candidate.name,
        &candidate.category,
        &candidate.instruction,
    )
    .map_err(Failure::Preset)?;
    *list = staged;
    Ok(notice)
}

#[derive(Clone, Default)]
struct Editor {
    draft: Draft,
    result: Option<Result<PresetNotice, Failure>>,
}

pub(super) fn show(app: &mut App, ui: &mut Ui) {
    let id = ui.make_persistent_id("assistant_command_editor");
    let mut editor = ui.data(|d| d.get_temp::<Editor>(id)).unwrap_or_default();
    super::card(ui, |ui| {
        ui.strong(tr("assistant.command_editor.title"));
        ui.small(tr("assistant.command_editor.help"));
        let selected = editor
            .draft
            .original
            .as_ref()
            .map(|p| p.name.clone())
            .unwrap_or_else(|| tr("assistant.command_editor.new"));
        crate::ui::keynav::ComboBox::from_id_salt(id)
            .named("assistant.command_editor.title")
            .width(ui.available_width())
            .truncate()
            .selected_text(selected)
            .show_ui(ui, |ui| {
                if ui
                    .selectable_label(
                        editor.draft.original.is_none(),
                        tr("assistant.command_editor.new"),
                    )
                    .clicked()
                {
                    editor = Editor::default();
                }
                for p in &app.settings.assistant_presets {
                    if ui
                        .selectable_label(editor.draft.original.as_ref() == Some(p), &p.name)
                        .clicked()
                    {
                        editor = Editor {
                            draft: Draft::load(p),
                            result: None,
                        };
                    }
                }
            });
        ui.spacing_mut().text_edit_width = ui.available_width();
        let draft = &mut editor.draft;
        ui.label(tr("assistant.command_editor.name"));
        let mut changed = ui.text_edit_singleline(&mut draft.name).changed();
        ui.label(tr("assistant.command_editor.template"));
        changed |= ui.text_edit_singleline(&mut draft.template).changed();
        ui.small(tr("assistant.command_editor.variables"));
        ui.horizontal_wrapped(|ui| {
            for name in variables::NAMES {
                let token = format!("{{{name}}}");
                if ui
                    .small_button(token.as_str())
                    .on_hover_text(tr("assistant.command_editor.variables"))
                    .clicked()
                {
                    draft.template.push_str(&token);
                    changed = true;
                }
            }
        });
        ui.label(tr("assistant.command_editor.category"));
        changed |= ui.text_edit_singleline(&mut draft.category).changed();
        ui.label(tr("assistant.command_editor.icon"));
        ui.horizontal_wrapped(|ui| {
            changed |= ui
                .selectable_value(&mut draft.icon, "", tr("assistant.command_editor.none"))
                .changed();
            for icon in ICONS {
                changed |= ui.selectable_value(&mut draft.icon, icon, icon).changed();
            }
        });
        if changed {
            editor.result = None;
        }
        if ui
            .add(Ib::with_text(
                "preset.save",
                tr("assistant.command_editor.save"),
            ))
            .on_hover_text(tr("assistant.command_editor.help"))
            .clicked()
        {
            let result = save(&mut app.settings.assistant_presets, draft);
            if result.is_ok() {
                app.assistant_panel.preset_filter = None;
                app.save_settings();
                *draft = Draft::default();
            }
            editor.result = Some(result);
        }
        if let Some(result) = &editor.result {
            ui.small(match result {
                Ok(notice) => notice.text(),
                Err(Failure::Preset(error)) => crate::i18n::tr(error.key()),
                Err(Failure::InvalidTemplate) => tr("assistant.command_editor.invalid"),
                Err(Failure::Stale) => tr("assistant.command_editor.stale"),
            });
        }
    });
    ui.data_mut(|d| d.insert_temp(id, editor));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn example() -> Draft {
        Draft {
            name: " Move ".into(),
            template: " Move {selection} by {mm} mm ".into(),
            category: " Layout ".into(),
            icon: ICONS[0],
            original: None,
        }
    }

    #[test]
    fn saves_unexpanded_variables_and_edits_in_place() {
        let mut list = vec![];
        assert_eq!(
            save(&mut list, &example()),
            Ok(PresetNotice::Saved { replaced: false })
        );
        assert_eq!(list[0].name, "[*] Move");
        assert_eq!(list[0].category, "Layout");
        assert_eq!(list[0].instruction, "Move {selection} by {mm} mm");
        let mut edit = Draft::load(&list[0]);
        assert_eq!(edit.icon, ICONS[0]);
        edit.name = "Repeat".into();
        edit.template = "Repeat {n}".into();
        assert_eq!(
            save(&mut list, &edit),
            Ok(PresetNotice::Saved { replaced: true })
        );
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].name, "[*] Repeat");
        assert_eq!(list[0].instruction, "Repeat {n}");
    }

    #[test]
    fn validates_braces_without_expanding_escaped_literals() {
        let mut list = vec![];
        let mut draft = example();
        for invalid in ["{", "}", "{}", "{mm", "{unknown}"] {
            draft.template = invalid.into();
            assert_eq!(save(&mut list, &draft), Err(Failure::InvalidTemplate));
            assert!(list.is_empty());
        }
        draft.template = "{{literal}} {page} / {pages}".into();
        save(&mut list, &draft).unwrap();
        assert_eq!(list[0].instruction, draft.template);
        assert_eq!(
            presets::parse_import(presets::export_json(&list).unwrap().as_bytes()).unwrap(),
            list
        );
    }

    #[test]
    fn rejected_changes_leave_saved_commands_intact() {
        let mut list = vec![];
        save(&mut list, &example()).unwrap();
        let before = list.clone();
        assert_eq!(
            save(&mut list, &example()),
            Err(Failure::Preset(PresetError::DuplicateName))
        );
        let mut edit = Draft::load(&list[0]);
        edit.name = " ".into();
        assert_eq!(
            save(&mut list, &edit),
            Err(Failure::Preset(PresetError::NameEmpty))
        );
        edit.name = "Changed".into();
        edit.template = "{unknown}".into();
        assert_eq!(save(&mut list, &edit), Err(Failure::InvalidTemplate));
        assert_eq!(list, before);
        list.clear();
        edit.template = "{n}".into();
        assert_eq!(save(&mut list, &edit), Err(Failure::Stale));
        assert!(list.is_empty());
    }
}
