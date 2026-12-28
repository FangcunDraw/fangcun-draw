use super::{tr, App, Ib, RichTip, Ui};

pub(super) enum Change {
    Vote(String, bool),
    Clear,
}

impl Change {
    pub(super) fn apply(self, votes: &mut Vec<(String, bool)>) {
        match self {
            Self::Clear => votes.clear(),
            Self::Vote(id, up) => {
                let undo = votes.iter().any(|(key, value)| key == &id && *value == up);
                votes.retain(|(key, _)| key != &id);
                if !undo {
                    votes.insert(0, (id, up));
                    votes.truncate(256);
                }
            }
        }
    }
}

pub(super) fn clear_button(app: &App, ui: &mut Ui, action: &mut Option<Change>) {
    if !app.settings.reply_votes.is_empty() {
        let label = tr("assistant.reply_clear");
        if ui
            .add(Ib::with_text("pixel.batch.clear", label.clone()).small())
            .rich_tip(label)
            .clicked()
        {
            *action = Some(Change::Clear);
        }
    }
}

fn copy_reply(ui: &Ui, text: &str) {
    ui.ctx().copy_text(text.to_owned());
}

pub(super) fn buttons(app: &App, ui: &mut Ui, id: &str, text: &str, action: &mut Option<Change>) {
    let vote = app
        .settings
        .reply_votes
        .iter()
        .find(|(key, _)| key == id)
        .map(|(_, up)| *up);
    ui.horizontal_wrapped(|ui| {
        if ui
            .add(Ib::new("menu.edit.copy").small())
            .rich_tip(tr("menu.edit.copy"))
            .clicked()
        {
            copy_reply(ui, text);
        }
        for (up, icon, key) in [
            (true, "assistant.clarify_font_grow", "assistant.reply_up"),
            (
                false,
                "assistant.clarify_font_shrink",
                "assistant.reply_down",
            ),
        ] {
            if ui
                .add(Ib::selectable_text(vote == Some(up), icon, tr(key)).small())
                .rich_tip(tr("assistant.reply_tip"))
                .clicked()
            {
                *action = Some(Change::Vote(id.to_owned(), up));
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clipboard_preserves_long_multiline_replies() {
        let text = " one
 two  "
            .repeat(80);
        let ctx = crate::theme::ui_context();
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| copy_reply(ui, &text));
        out.textures_delta.clear();
        assert!(out
            .platform_output
            .commands
            .iter()
            .any(|c| matches!(c, egui::OutputCommand::CopyText(t) if t == &text)));
    }

    #[test]
    fn votes_round_trip_change_undo_and_clear() {
        let mut app = App::headless();
        let votes = &mut app.settings.reply_votes;
        Change::Vote("a".into(), true).apply(votes);
        Change::Vote("b".into(), true).apply(votes);
        Change::Vote("a".into(), false).apply(votes);
        let json = serde_json::to_string(&app.settings).unwrap();
        let mut saved: crate::settings::Settings = serde_json::from_str(&json).unwrap();
        assert_eq!(
            saved.reply_votes,
            vec![("a".to_owned(), false), ("b".to_owned(), true)]
        );
        Change::Vote("a".into(), false).apply(&mut saved.reply_votes);
        assert_eq!(saved.reply_votes, vec![("b".to_owned(), true)]);
        Change::Clear.apply(&mut saved.reply_votes);
        assert!(saved.reply_votes.is_empty());
    }

    #[test]
    fn feedback_wraps_without_touching_the_drawing() {
        let app = App::headless();
        let rev = app.engine.revision();
        let ctx = crate::theme::ui_context();
        let mut action = None;
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            ui.set_width(180.);
            buttons(&app, ui, "one", &"message\n".repeat(80), &mut action);
            assert!(ui.min_rect().width() <= 181.);
        });
        out.textures_delta.clear();
        assert!(action.is_none());
        assert_eq!(rev, app.engine.revision());
    }
}
