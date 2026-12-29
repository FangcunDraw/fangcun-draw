//! Opt-in local recall of accepted templates. Never save expanded document values.
use super::{tr, App, RichTip, Ui};
use crate::assistant::variables::MAX_TEMPLATE_LEN;
use crate::ui::{btn_icons::Ib, keynav::ComboBox};
use egui::Id;

const LIMIT: usize = 20;

fn record(entries: &mut Vec<String>, text: &str) {
    let text = text.trim();
    if text.is_empty() || text.chars().count() > MAX_TEMPLATE_LEN {
        return;
    }
    entries.retain(|entry| entry != text);
    entries.insert(0, text.to_owned());
    entries.truncate(LIMIT);
}

pub(super) fn remember(app: &mut App, text: &str) {
    if app.settings.assistant_sessions.paused {
        return;
    }
    if let Some(entries) = app.settings.recent_instructions.as_mut() {
        record(entries, text);
        app.settings.save();
    }
}

fn picker(ui: &mut Ui, entries: &[String]) -> (Id, Option<String>) {
    let mut selected = None;
    let response = ComboBox::from_id_salt("assistant_recent_instructions")
        .named("assistant.recent_title")
        .width(ui.available_width())
        .truncate()
        .selected_text(tr("assistant.recent_title"))
        .show_ui(ui, |ui| {
            for text in entries.iter().take(LIMIT) {
                if text.chars().count() > MAX_TEMPLATE_LEN {
                    continue;
                }
                let label: String = text.chars().take(64).collect();
                if ui.selectable_label(false, label).rich_tip(text).clicked() {
                    selected = Some(text.clone());
                    ui.close();
                }
            }
        })
        .response
        .rich_tip(tr("assistant.recent_tip"));
    (response.id, selected)
}

pub(super) fn show(app: &mut App, ui: &mut Ui, field: Id, blocked: bool) {
    let mut enabled = app.settings.recent_instructions.is_some();
    let paused = app.settings.assistant_sessions.paused;
    if ui
        .checkbox(&mut enabled, tr("assistant.recent_enable"))
        .rich_tip(tr("assistant.recent_tip"))
        .changed()
    {
        app.settings.recent_instructions = enabled.then(Vec::new);
        app.settings.save();
    }
    let Some(entries) = &app.settings.recent_instructions else {
        return;
    };
    if paused {
        ui.small(tr("sessions.paused"));
    }
    if entries.is_empty() {
        return;
    }
    let picked = ui
        .add_enabled_ui(!blocked, |ui| picker(ui, entries))
        .inner
        .1;
    if let Some(text) = picked {
        app.assistant_panel.input = text;
        ui.memory_mut(|m| m.request_focus(field));
    }
    if ui
        .add(Ib::with_text("dialog.remove_all_tabs", tr("assistant.recent_clear")).small())
        .rich_tip(tr("assistant.recent_clear"))
        .clicked()
    {
        app.settings.recent_instructions = Some(Vec::new());
        app.settings.save();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Event, Key, Modifiers};
    #[test]
    fn newest_distinct_templates_survive_settings_round_trip() {
        let mut app = App::headless();
        app.settings.recent_instructions = None;
        remember(&mut app, "private");
        assert!(app.settings.recent_instructions.is_none());
        let entries = app.settings.recent_instructions.insert(Vec::new());
        for i in 0..25 {
            record(entries, &i.to_string());
        }
        record(entries, " 12 ");
        assert_eq!(entries.len(), LIMIT);
        assert_eq!(entries[0], "12");
        assert_eq!(entries[1], "24");
        assert!(!entries.iter().any(|s| s == "0"));
        app.settings.assistant_sessions.paused = true;
        remember(&mut app, "paused");
        let saved = serde_json::to_string(&app.settings).unwrap();
        let restored: crate::settings::Settings = serde_json::from_str(&saved).unwrap();
        assert_eq!(
            restored.recent_instructions,
            app.settings.recent_instructions
        );
        assert_eq!(restored.recent_instructions.unwrap()[0], "12");
    }

    #[test]
    fn keyboard_recall_only_returns_the_selected_text() {
        let ctx = crate::theme::ui_context();
        let entries = vec!["first".to_string(), "second".to_string()];
        let mut time = 0.;
        let mut run = |key: Option<Key>| {
            let mut id = Id::NULL;
            let mut picked = None;
            let mut events: Vec<_> = key
                .into_iter()
                .map(|key| Event::Key {
                    key,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: Modifiers::NONE,
                })
                .collect();
            for _ in 0..5 {
                time += 0.1;
                let mut out = ctx.run_ui(
                    egui::RawInput {
                        time: Some(time),
                        events: std::mem::take(&mut events),
                        ..Default::default()
                    },
                    |ui| {
                        crate::ui::keynav::frame(ui.ctx(), false);
                        ui.set_width(180.);
                        let (button, value) = picker(ui, &entries);
                        id = button;
                        if value.is_some() {
                            picked = value;
                        }
                        crate::ui::keynav::end_frame(ui.ctx());
                    },
                );
                out.textures_delta.clear();
            }
            (id, picked)
        };
        let button = run(None).0;
        ctx.memory_mut(|m| m.request_focus(button));
        run(None);
        run(Some(Key::ArrowDown));
        run(Some(Key::Home));
        assert!(run(Some(Key::ArrowDown)).1.is_none());
        assert_eq!(run(Some(Key::Enter)).1.as_deref(), Some("second"));
    }
}
