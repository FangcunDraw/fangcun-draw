//! Consent for the built-in selection measurement capability only.
//! The fixed manifest is never loaded as code. No external caller can
//! inherit this choice or supply a tool name, arguments or display text.
use super::{format_size, secondary_button, tr, App, Ui};
use crate::assistant::{
    plugin_gate::PluginGate,
    plugin_manifest::{Permission, PluginManifest, Version},
    tool_registry::{CallBudget, Tool},
};

#[derive(Debug, PartialEq, Eq, Copy, Clone)]
enum Decision {
    Pending,
    Allowed,
    Once,
    Denied,
}

impl Decision {
    fn saved(self) -> Option<bool> {
        match self {
            Self::Allowed => Some(true),
            Self::Denied => Some(false),
            Self::Pending | Self::Once => None,
        }
    }

    fn restore(saved: Option<bool>) -> Self {
        match saved {
            Some(true) => Self::Allowed,
            Some(false) => Self::Denied,
            None => Self::Pending,
        }
    }

    fn consume(&mut self, budget: &mut CallBudget) -> Option<()> {
        match self {
            Self::Pending | Self::Denied => return None,
            Self::Once => *self = Self::Pending,
            Self::Allowed => {}
        }
        const ID: &str = "builtin-measure-v1";
        let mut gate = PluginGate::new();
        let manifest = PluginManifest::new(
            ID,
            Version::new(1, 0, 0),
            "builtin/measure.js",
            &[Permission::LocalRead],
            None,
        )
        .ok()?;
        gate.register(manifest).ok()?;
        gate.grant(ID, Permission::LocalRead, 0).ok()?;
        gate.authorize(ID, Tool::Inspect.name(), "{}", budget)
            .ok()?;
        Some(())
    }
}

#[derive(Clone, Default)]
struct PermissionCard {
    requesting: bool,
    result: Option<String>,
}

fn button(ui: &mut Ui, icon: &str, key: &str) -> bool {
    let label = tr(key);
    secondary_button(ui, true, icon, label.clone(), 28.0)
        .on_hover_text(label)
        .clicked()
}

pub(super) fn show(app: &mut App, ui: &mut Ui) {
    if app.selection.is_empty() || !app.drawing_shown() {
        return;
    }
    let id = ui.make_persistent_id(("measure-v1", app.engine.instance(), &app.selection));
    let mut card = ui
        .data_mut(|data| data.get_temp::<PermissionCard>(id))
        .unwrap_or_default();
    let mut decision = Decision::restore(app.settings.assistant_measure_v1);
    let mut run = false;
    if decision == Decision::Denied {
        ui.small(tr("assistant.permission_denied"));
    } else if button(
        ui,
        "assistant.clarify_object_size",
        "assistant.permission_measure",
    ) {
        card.result = None;
        card.requesting = decision == Decision::Pending;
        run = decision == Decision::Allowed;
    }
    if decision != Decision::Pending {
        card.requesting = false;
        if button(ui, "assistant.preview_cancel", "assistant.permission_reset") {
            decision = Decision::Pending;
            card = PermissionCard::default();
            run = false;
        }
    } else if card.requesting {
        if let Some(choice) = request(ui) {
            decision = choice;
            card.requesting = false;
            run = choice != Decision::Denied;
        }
    }
    if run {
        card.result = Some(
            decision
                .consume(&mut CallBudget::new())
                .and_then(|()| app.selection_bounds())
                .map(format_size)
                .unwrap_or_else(|| tr("assistant.permission_failed")),
        );
    }
    app.settings.assistant_measure_v1 = decision.saved();
    if decision == Decision::Denied {
        card.result = None;
    }
    if let Some(result) = &card.result {
        ui.small(format!("{} {result}", tr("assistant.permission_last")));
    }
    ui.data_mut(|data| data.insert_temp(id, card));
}

fn request(ui: &mut Ui) -> Option<Decision> {
    ui.group(|ui| {
        ui.strong(tr("assistant.permission_title"));
        ui.small(tr("assistant.permission_purpose"));
        ui.label(tr("assistant.permission_local_read"));
        for (choice, icon, key) in [
            (
                Decision::Allowed,
                "assistant.preview_apply",
                "assistant.permission_allow",
            ),
            (
                Decision::Once,
                "assistant.input_submit",
                "assistant.permission_once",
            ),
            (
                Decision::Denied,
                "assistant.preview_cancel",
                "assistant.permission_deny",
            ),
        ] {
            if button(ui, icon, key) {
                return Some(choice);
            }
        }
        None
    })
    .inner
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_explicit_consent_works_and_once_cannot_be_replayed() {
        let mut budget = CallBudget::new();
        let mut choice = Decision::restore(None);
        assert!(choice.consume(&mut budget).is_none());
        choice = Decision::Once;
        assert_eq!(choice.saved(), None);
        assert!(choice.consume(&mut budget).is_some());
        assert!(choice.consume(&mut budget).is_none());
    }

    #[test]
    fn remembered_choices_survive_settings_round_trip() {
        for choice in [Decision::Allowed, Decision::Denied] {
            let mut settings = crate::settings::Settings::default();
            settings.assistant_measure_v1 = choice.saved();
            let json = serde_json::to_string(&settings).expect("serialize");
            let restored: crate::settings::Settings = serde_json::from_str(&json).expect("restore");
            let mut current = Decision::restore(restored.assistant_measure_v1);
            assert_eq!(choice, current);
            for _ in 0..2 {
                assert_eq!(
                    current.consume(&mut CallBudget::new()).is_some(),
                    choice == Decision::Allowed
                );
            }
        }
    }

    #[test]
    fn narrow_request_renders_without_deciding() {
        for width in [180.0, 340.0] {
            let ctx = crate::theme::ui_context();
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(width, 600.0),
                )),
                ..Default::default()
            };
            let mut output = ctx.run_ui(input, |ui| {
                assert_eq!(request(ui), None);
                assert!(ui.min_rect().width() <= width + 1.0);
            });
            output.textures_delta.clear();
            assert!(!output.shapes.is_empty());
        }
    }
}
