//! Export only the chosen summary, never the surrounding settings or input.
use super::{tr, App, Ib, RichTip, Ui};
use crate::assistant::sessions::{Session, Summary};
use serde::Serialize;

#[derive(Clone, Copy)]
pub(super) enum Format {
    Json,
    Text,
}

#[derive(Serialize)]
struct Export<'a> {
    format: &'static str,
    version: u8,
    id: u64,
    updated_ms: u64,
    turns: &'a [Summary],
}

fn turn_key(turn: crate::assistant::sessions::Summary) -> &'static str {
    match turn {
        crate::assistant::sessions::Summary::Up => "up",
        crate::assistant::sessions::Summary::Down => "down",
        crate::assistant::sessions::Summary::Left => "left",
        crate::assistant::sessions::Summary::Right => "right",
        crate::assistant::sessions::Summary::Font => "font",
        crate::assistant::sessions::Summary::Sequence => "sequence",
        crate::assistant::sessions::Summary::Clarification => "clarification",
        crate::assistant::sessions::Summary::Cancelled => "cancelled",
        crate::assistant::sessions::Summary::Failed => "failed",
    }
}

fn payload(session: &Session, format: Format) -> Result<String, serde_json::Error> {
    match format {
        Format::Json => serde_json::to_string_pretty(&Export {
            format: "fangcun-assistant-session-export",
            version: 1,
            id: session.id,
            updated_ms: session.updated_ms,
            turns: &session.turns,
        }),
        Format::Text => {
            let turns = session
                .turns
                .iter()
                .copied()
                .map(turn_key)
                .collect::<Vec<_>>()
                .join(",");
            Ok(format!(
                "Fangcun Assistant session v1
id={} updated_ms={} turns={}
",
                session.id, session.updated_ms, turns
            ))
        }
    }
}

pub(super) fn buttons(ui: &mut Ui) -> Option<Format> {
    let mut selected = None;
    ui.horizontal_wrapped(|ui| {
        for (format, label) in [(Format::Json, "JSON"), (Format::Text, "TXT")] {
            if ui
                .add(Ib::with_text("options.download", label).small())
                .rich_tip(tr("sessions.export_hint"))
                .clicked()
            {
                selected = Some(format);
            }
        }
    });
    selected
}

pub(super) fn save(app: &mut App, id: u64, format: Format) {
    let Some(item) = app
        .settings
        .assistant_sessions
        .entries
        .iter()
        .find(|s| s.id == id)
    else {
        return;
    };
    let Ok(text) = payload(item, format) else {
        app.status = tr("sessions.export_failed");
        return;
    };
    let ext = match format {
        Format::Json => "json",
        Format::Text => "txt",
    };
    crate::files::Dialog::new()
        .set_title(tr("sessions.export_title"))
        .add_filter(ext.to_ascii_uppercase(), &[ext])
        .set_file_name(format!("fangcun-session-{id}.{ext}"))
        .save_bytes(app, text.into_bytes());
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn export_has_only_summary_fields_and_stable_turn_codes() {
        let item = Session {
            id: 7,
            updated_ms: 1700000000000,
            pinned: true,
            turns: vec![Summary::Up, Summary::Failed, Summary::Cancelled],
        };
        let json = payload(&item, Format::Json).unwrap();
        let parsed: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert_eq!(
            parsed,
            serde_json::json!({"format":"fangcun-assistant-session-export","version":1,"id":7,"updated_ms":1700000000000u64,"turns":["up","failed","cancelled"]})
        );
        assert_eq!(
            serde_json::from_value::<Vec<Summary>>(parsed["turns"].clone()).unwrap(),
            item.turns
        );
        assert_eq!(
            payload(&item, Format::Text).unwrap(),
            "Fangcun Assistant session v1
id=7 updated_ms=1700000000000 turns=up,failed,cancelled
"
        );
    }
    #[test]
    fn export_choices_fit_a_narrow_drawer() {
        let ctx = crate::theme::ui_context();
        let mut out = ctx.run_ui(Default::default(), |ui| {
            ui.set_width(150.);
            assert!(buttons(ui).is_none());
            assert!(ui.min_rect().width() <= 151.);
        });
        out.textures_delta.clear();
    }
}
