//! A short, in-memory record of local instructions. No object IDs, document
//! text, network payloads or provider settings are copied from a preview.
use super::{
    App, BatchError, ClarifyChoice, ClarifyOutcome, Intent, Notice, SequencePreview, SubmitOutcome,
};
use crate::assistant::message_timeline::{MessageStatus, MessageTimeline, Role, StepStatus};
use crate::i18n::{tr, trf};
use std::{collections::VecDeque, time::Duration};

const MAX_TURNS: usize = 6;

#[derive(Clone, Default)]
pub(crate) struct Conversation {
    pub(crate) turns: VecDeque<Turn>,
    next: u64,
}

impl std::fmt::Debug for Conversation {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Conversation")
            .field("turns", &self.turns.len())
            .finish()
    }
}

#[derive(Clone)]
pub(crate) struct Turn {
    pub(crate) feedback_id: String,
    pub(crate) id: u64,
    pub(crate) input: String,
    pub(crate) elapsed: Duration,
    pub(crate) applied: Option<Duration>,
    result: Reply,
    steps: Vec<Action>,
}

#[derive(Clone, Copy)]
enum Reply {
    Clarify,
    Preview,
    Applied(usize),
    Skipped,
    Failed(Notice),
}

type Action = (Intent, usize);

pub(super) fn actions(preview: &SequencePreview) -> Vec<Action> {
    preview
        .steps
        .iter()
        .map(|s| (s.intent, s.ids.len()))
        .collect()
}

pub(super) fn submitted(app: &mut App, input: String, result: SubmitOutcome, elapsed: Duration) {
    let reply = match result {
        SubmitOutcome::Empty => return,
        SubmitOutcome::NeedsClarification => Reply::Clarify,
        SubmitOutcome::Previewed { steps: 0, .. } => Reply::Skipped,
        SubmitOutcome::Previewed { .. } => Reply::Preview,
        SubmitOutcome::Unparsed(e) => Reply::Failed(Notice::Unparsed(e)),
        SubmitOutcome::FollowUpInvalid => Reply::Failed(Notice::FollowUpInvalid),
        SubmitOutcome::Failed(e) => Reply::Failed(Notice::Sequence(e)),
    };
    record(app, input, reply, elapsed);
}

pub(super) fn clarified(
    app: &mut App,
    choice: ClarifyChoice,
    result: ClarifyOutcome,
    elapsed: Duration,
) {
    let input = tr(match choice {
        ClarifyChoice::FontSize => "assistant.font_choice",
        ClarifyChoice::ObjectSize => "assistant.clarify_object_size",
    });
    let reply = match result {
        ClarifyOutcome::Previewed { .. } => Reply::Preview,
        ClarifyOutcome::FollowUpInvalid => Reply::Failed(Notice::FollowUpInvalid),
        ClarifyOutcome::ObjectSizeUnsupported => Reply::Failed(Notice::ObjectSizeUnsupported),
        ClarifyOutcome::Failed(e) => Reply::Failed(Notice::Sequence(e)),
    };
    record(app, input, reply, elapsed);
}

fn record(app: &mut App, input: String, result: Reply, elapsed: Duration) {
    let log = &mut app.assistant_panel.conversation;
    let steps = if matches!(result, Reply::Preview) {
        log.skipped();
        app.assistant_sequence
            .as_ref()
            .map(actions)
            .unwrap_or_default()
    } else {
        Vec::new()
    };
    log.next = log.next.wrapping_add(1);
    if log.turns.len() >= MAX_TURNS {
        // A failed instruction may have left an earlier preview intact.
        let index = log
            .turns
            .iter()
            .position(|turn| !turn.pending())
            .unwrap_or(0);
        log.turns.remove(index);
    }
    let stamp = jiff::Timestamp::now().as_nanosecond();
    log.turns.push_back(Turn {
        feedback_id: format!("{stamp}-{}-{}", app.engine.instance(), log.next),
        id: log.next,
        input,
        elapsed,
        applied: None,
        result,
        steps,
    });
}

impl Conversation {
    pub(super) fn skipped(&mut self) {
        if let Some(turn) = self.turns.iter_mut().find(|t| t.pending()) {
            turn.result = Reply::Skipped;
        }
    }

    pub(super) fn finished(
        &mut self,
        selected: Vec<Action>,
        result: Result<usize, BatchError>,
        elapsed: Duration,
    ) {
        if let Some(turn) = self.turns.iter_mut().find(|t| t.pending()) {
            turn.steps = selected;
            turn.applied = Some(elapsed);
            turn.result = match result {
                Ok(count) => Reply::Applied(count),
                Err(error) => Reply::Failed(Notice::Batch(error)),
            };
        }
    }
}

impl Turn {
    fn pending(&self) -> bool {
        matches!(self.result, Reply::Preview)
    }

    /// Translate at paint time. A pending turn reflects the live preview,
    /// including any changes to which actions are selected for Apply.
    pub(crate) fn rows(&self, app: &App) -> MessageTimeline {
        self.rows_with_reply(app).0
    }

    // The timeline bounds messages to 280 characters. Keep the original for copying.
    pub(crate) fn rows_with_reply(&self, app: &App) -> (MessageTimeline, String) {
        let mut rows = MessageTimeline::new();
        let _ = rows.append_message(0, Role::User, MessageStatus::Complete, &self.input);
        let pending = app.assistant_sequence.as_ref().filter(|_| self.pending());
        let current = pending.map(actions);
        let steps = current.as_deref().unwrap_or(&self.steps);
        let (status, text) = match self.result {
            Reply::Clarify => (StepStatus::Done, tr("assistant.clarify")),
            Reply::Preview if pending.is_none() => {
                (StepStatus::Skipped, tr("assistant.notice_cancelled"))
            }
            Reply::Preview if pending.is_some_and(|p| !p.is_valid(app)) => {
                (StepStatus::Failed, tr("assistant.status_preview_stale"))
            }
            Reply::Preview if steps.is_empty() => {
                (StepStatus::Pending, tr("assistant.history_no_change"))
            }
            Reply::Preview => (StepStatus::Pending, tr("assistant.timeline_ready")),
            Reply::Applied(count) => (
                StepStatus::Done,
                trf("assistant.timeline_applied", &[("n", &count.to_string())]),
            ),
            Reply::Skipped => (StepStatus::Skipped, tr("assistant.history_no_change")),
            Reply::Failed(notice) => (
                StepStatus::Failed,
                tr(notice.key().unwrap_or("assistant.status_failed")),
            ),
        };
        let message = if status == StepStatus::Failed {
            MessageStatus::Failed
        } else {
            MessageStatus::Complete
        };
        let _ = rows.append_message(1, Role::Assistant, message, &text);
        for (i, (intent, count)) in steps.iter().enumerate() {
            // An atomic failure rolls the entire plan back. Other actions
            // must not read as successful when one step failed.
            let state = match self.result {
                Reply::Failed(Notice::Batch(BatchError::StepFailed(index))) if index != i => {
                    StepStatus::Skipped
                }
                _ => status,
            };
            let label = title(i + 1, *intent, *count);
            let _ = rows.append_step(i as u64 + 2, &label, state, false);
        }
        (rows, text)
    }
}

fn title(number: usize, intent: Intent, count: usize) -> String {
    let i = number.to_string();
    let n = count.to_string();
    match intent {
        Intent::Move {
            direction,
            distance_mm,
        } => trf(
            "assistant.sequence_step_move",
            &[
                ("i", &i),
                ("dir", &tr(direction.name_key())),
                ("mm", &format!("{distance_mm:.2}")),
                ("n", &n),
            ],
        ),
        Intent::ScaleFont { factor } => trf(
            "assistant.sequence_step_font",
            &[("i", &i), ("factor", &format!("{factor:.2}")), ("n", &n)],
        ),
    }
}
