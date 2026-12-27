//! The assistant message bubbles and step timeline (E65).
//!
//! This module is the pure data model behind the assistant's conversation
//! view: the message bubbles (who spoke, how far the answer got, the
//! bounded text) and the step timeline (one title per step, its status and
//! whether it may be retried). It draws nothing and wires nothing; the
//! panels keep their own drawing code and read this model only through the
//! methods below.
//!
//! - [`Role`] is who a message is from: user, assistant or system.
//! - [`MessageStatus`] is how far a message bubble has got: pending,
//!   streaming, complete or failed.
//! - [`StepStatus`] is how far one step has got: pending, running, done,
//!   failed or skipped.
//! - [`TimelineEntry`] is either a [`TimelineEntry::Message`] bubble or a
//!   [`TimelineEntry::Step`] row, both addressed by a caller supplied id.
//! - [`MessageTimeline`] keeps the entries in order, appends new ones,
//!   updates a status or the retry flag through the legal transitions
//!   below, and reads a bounded list of rows back for the view.
//! - [`TimelineError`] carries a stable snake_case `code()` and a fixed
//!   English message that never echoes an id, a status or the text.
//!
//! The module does no file, network, clock, environment, process or thread
//! access and is safe for the browser build. Every text is bounded to
//! [`MAX_TEXT_CHARS`] characters at append time and the stored rows are
//! bounded to [`MAX_ROWS`]; `truncated` says when either bound cut content.

use std::fmt;

/// The longest message text or step title kept, in characters. Longer input
/// is shortened on a character boundary at append time and the timeline is
/// marked `truncated`.
pub const MAX_TEXT_CHARS: usize = 280;

/// The most rows the timeline keeps (and the most [`MessageTimeline::rows`]
/// returns). Appending past it drops the oldest row and marks the timeline
/// `truncated`.
pub const MAX_ROWS: usize = 512;

/// Who a message bubble is from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    /// A message the person typed.
    User,
    /// A message the assistant produced.
    Assistant,
    /// A system notice shown in line with the messages.
    System,
}

impl Role {
    /// A stable snake_case code for the role.
    pub fn code(self) -> &'static str {
        match self {
            Role::User => "user",
            Role::Assistant => "assistant",
            Role::System => "system",
        }
    }
}

/// How far a message bubble has got.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MessageStatus {
    /// Accepted, nothing shown yet.
    Pending,
    /// Text is arriving.
    Streaming,
    /// The answer finished; a terminal state.
    Complete,
    /// The answer failed; a terminal state.
    Failed,
}

impl MessageStatus {
    /// A stable snake_case code for the status.
    pub fn code(self) -> &'static str {
        match self {
            MessageStatus::Pending => "pending",
            MessageStatus::Streaming => "streaming",
            MessageStatus::Complete => "complete",
            MessageStatus::Failed => "failed",
        }
    }

    /// Whether a message may move from this status to `next`.
    ///
    /// Re-asserting the same status is accepted as a no-op, so a streaming
    /// answer may set `Streaming` again on every chunk. Any change away
    /// from a terminal status (`Complete`, `Failed`) is refused.
    pub fn can_transition_to(self, next: MessageStatus) -> bool {
        if next == self {
            return true;
        }
        match self {
            MessageStatus::Pending => matches!(
                next,
                MessageStatus::Streaming | MessageStatus::Complete | MessageStatus::Failed
            ),
            MessageStatus::Streaming => {
                matches!(next, MessageStatus::Complete | MessageStatus::Failed)
            }
            MessageStatus::Complete | MessageStatus::Failed => false,
        }
    }
}

/// How far one step has got.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StepStatus {
    /// Not started yet.
    Pending,
    /// Running now.
    Running,
    /// Finished; a terminal state.
    Done,
    /// Failed; a terminal state.
    Failed,
    /// Deliberately not run; a terminal state.
    Skipped,
}

impl StepStatus {
    /// A stable snake_case code for the status.
    pub fn code(self) -> &'static str {
        match self {
            StepStatus::Pending => "pending",
            StepStatus::Running => "running",
            StepStatus::Done => "done",
            StepStatus::Failed => "failed",
            StepStatus::Skipped => "skipped",
        }
    }

    /// Whether a step may move from this status to `next`.
    ///
    /// Re-asserting the same status is accepted as a no-op. Any change away
    /// from a terminal status (`Done`, `Failed`, `Skipped`) is refused.
    pub fn can_transition_to(self, next: StepStatus) -> bool {
        if next == self {
            return true;
        }
        match self {
            StepStatus::Pending => matches!(
                next,
                StepStatus::Running
                    | StepStatus::Done
                    | StepStatus::Failed
                    | StepStatus::Skipped
            ),
            StepStatus::Running => matches!(
                next,
                StepStatus::Done | StepStatus::Failed | StepStatus::Skipped
            ),
            StepStatus::Done | StepStatus::Failed | StepStatus::Skipped => false,
        }
    }
}

/// One row of the timeline: a message bubble or a step.
#[derive(Debug, Clone)]
pub enum TimelineEntry {
    /// A message bubble with its author, status and bounded text.
    Message {
        /// The caller supplied id.
        id: u64,
        /// Who the message is from.
        role: Role,
        /// How far the message has got.
        status: MessageStatus,
        /// The bounded message text.
        text: String,
    },
    /// One step with its bounded title, status and retry flag.
    Step {
        /// The caller supplied id.
        id: u64,
        /// The bounded step title.
        title: String,
        /// How far the step has got.
        status: StepStatus,
        /// Whether the step may be retried.
        retryable: bool,
    },
}

impl TimelineEntry {
    /// The entry's id.
    fn id(&self) -> u64 {
        match self {
            TimelineEntry::Message { id, .. } => *id,
            TimelineEntry::Step { id, .. } => *id,
        }
    }

    /// The kind tag shown in a row: `message` or `step`.
    fn kind(&self) -> &'static str {
        match self {
            TimelineEntry::Message { .. } => "message",
            TimelineEntry::Step { .. } => "step",
        }
    }

    /// The status code shown in a row.
    fn status_code(&self) -> &'static str {
        match self {
            TimelineEntry::Message { status, .. } => status.code(),
            TimelineEntry::Step { status, .. } => status.code(),
        }
    }

    /// The bounded title shown in a row: the message text or the step title.
    fn title(&self) -> &str {
        match self {
            TimelineEntry::Message { text, .. } => text.as_str(),
            TimelineEntry::Step { title, .. } => title.as_str(),
        }
    }

    /// Whether the entry is in a failure state.
    fn is_error(&self) -> bool {
        match self {
            TimelineEntry::Message { status, .. } => matches!(status, MessageStatus::Failed),
            TimelineEntry::Step { status, .. } => matches!(status, StepStatus::Failed),
        }
    }
}

/// Why a timeline change was refused. Every variant is a fixed English
/// sentence in `Display`; none of them carries an id, a status or the text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TimelineError {
    /// An entry with this id is already in the timeline.
    DuplicateId,
    /// No entry has this id.
    UnknownId,
    /// The id names an entry of the other kind (a message where a step was
    /// expected, or the opposite).
    WrongKind,
    /// The requested status change is not allowed from the current status.
    IllegalTransition,
}

impl TimelineError {
    /// A stable snake_case code for the error.
    pub fn code(self) -> &'static str {
        match self {
            TimelineError::DuplicateId => "duplicate_id",
            TimelineError::UnknownId => "unknown_id",
            TimelineError::WrongKind => "wrong_kind",
            TimelineError::IllegalTransition => "illegal_transition",
        }
    }
}

impl fmt::Display for TimelineError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            TimelineError::DuplicateId => f.write_str("an entry with this id already exists"),
            TimelineError::UnknownId => f.write_str("no entry has this id"),
            TimelineError::WrongKind => f.write_str("the entry is not of the requested kind"),
            TimelineError::IllegalTransition => {
                f.write_str("the requested status change is not allowed from the current status")
            }
        }
    }
}

impl std::error::Error for TimelineError {}

/// Shorten `text` to at most [`MAX_TEXT_CHARS`] characters on a character
/// boundary. Returns the bounded text and whether it was shortened.
fn bound_text(text: &str) -> (String, bool) {
    if text.chars().count() <= MAX_TEXT_CHARS {
        (text.to_string(), false)
    } else {
        let bounded: String = text.chars().take(MAX_TEXT_CHARS).collect();
        (bounded, true)
    }
}

/// The ordered message bubbles and step timeline.
#[derive(Debug, Clone, Default)]
pub struct MessageTimeline {
    entries: Vec<TimelineEntry>,
    truncated: bool,
}

impl MessageTimeline {
    /// An empty timeline.
    pub fn new() -> Self {
        MessageTimeline::default()
    }

    /// Append a message bubble with an explicit `id`, starting at `status`.
    ///
    /// The `text` is bounded to [`MAX_TEXT_CHARS`] characters. Returns
    /// [`TimelineError::DuplicateId`] when `id` is already present.
    pub fn append_message(
        &mut self,
        id: u64,
        role: Role,
        status: MessageStatus,
        text: &str,
    ) -> Result<(), TimelineError> {
        self.ensure_unique(id)?;
        let (text, shortened) = bound_text(text);
        if shortened {
            self.truncated = true;
        }
        self.entries.push(TimelineEntry::Message {
            id,
            role,
            status,
            text,
        });
        self.enforce_bound();
        Ok(())
    }

    /// Append a step with an explicit `id`, `status` and `retryable` flag.
    ///
    /// The `title` is bounded to [`MAX_TEXT_CHARS`] characters. Returns
    /// [`TimelineError::DuplicateId`] when `id` is already present.
    pub fn append_step(
        &mut self,
        id: u64,
        title: &str,
        status: StepStatus,
        retryable: bool,
    ) -> Result<(), TimelineError> {
        self.ensure_unique(id)?;
        let (title, shortened) = bound_text(title);
        if shortened {
            self.truncated = true;
        }
        self.entries.push(TimelineEntry::Step {
            id,
            title,
            status,
            retryable,
        });
        self.enforce_bound();
        Ok(())
    }

    /// Move the message `id` to `status` if the transition is legal.
    ///
    /// Returns [`TimelineError::UnknownId`] for a missing id,
    /// [`TimelineError::WrongKind`] for a step id, and
    /// [`TimelineError::IllegalTransition`] (leaving the entry unchanged)
    /// for a refused change.
    pub fn update_message_status(
        &mut self,
        id: u64,
        status: MessageStatus,
    ) -> Result<(), TimelineError> {
        let entry = self.find_mut(id)?;
        match entry {
            TimelineEntry::Message {
                status: current, ..
            } => {
                if !current.can_transition_to(status) {
                    return Err(TimelineError::IllegalTransition);
                }
                *current = status;
                Ok(())
            }
            TimelineEntry::Step { .. } => Err(TimelineError::WrongKind),
        }
    }

    /// Move the step `id` to `status` if the transition is legal.
    ///
    /// Returns [`TimelineError::UnknownId`] for a missing id,
    /// [`TimelineError::WrongKind`] for a message id, and
    /// [`TimelineError::IllegalTransition`] (leaving the entry unchanged)
    /// for a refused change.
    pub fn update_step_status(
        &mut self,
        id: u64,
        status: StepStatus,
    ) -> Result<(), TimelineError> {
        let entry = self.find_mut(id)?;
        match entry {
            TimelineEntry::Step {
                status: current, ..
            } => {
                if !current.can_transition_to(status) {
                    return Err(TimelineError::IllegalTransition);
                }
                *current = status;
                Ok(())
            }
            TimelineEntry::Message { .. } => Err(TimelineError::WrongKind),
        }
    }

    /// Set the retry flag of the step `id`.
    ///
    /// Returns [`TimelineError::UnknownId`] for a missing id and
    /// [`TimelineError::WrongKind`] for a message id.
    pub fn mark_retryable(&mut self, id: u64, retryable: bool) -> Result<(), TimelineError> {
        let entry = self.find_mut(id)?;
        match entry {
            TimelineEntry::Step {
                retryable: flag, ..
            } => {
                *flag = retryable;
                Ok(())
            }
            TimelineEntry::Message { .. } => Err(TimelineError::WrongKind),
        }
    }

    /// The same bounded rows with typed roles and states for the panel.
    pub(crate) fn entries(&self) -> &[TimelineEntry] {
        &self.entries
    }

    /// The rows for the view, at most [`MAX_ROWS`], oldest first.
    ///
    /// Each row is `(index, kind tag, status code, title)`: the position in
    /// the stored timeline, `message` or `step`, the status code, and the
    /// bounded message text or step title.
    pub fn rows(&self) -> Vec<(usize, &'static str, &'static str, &str)> {
        self.entries
            .iter()
            .take(MAX_ROWS)
            .enumerate()
            .map(|(index, entry)| (index, entry.kind(), entry.status_code(), entry.title()))
            .collect()
    }

    /// Whether content was shortened at [`MAX_TEXT_CHARS`] or the oldest
    /// rows were dropped at [`MAX_ROWS`].
    pub fn truncated(&self) -> bool {
        self.truncated
    }

    /// The number of entries currently in a failure state (a failed message
    /// or a failed step).
    pub fn error_count(&self) -> usize {
        self.entries.iter().filter(|entry| entry.is_error()).count()
    }

    /// Whether the timeline holds no entry.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// The number of entries currently stored.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Refuse an id that is already present.
    fn ensure_unique(&self, id: u64) -> Result<(), TimelineError> {
        if self.entries.iter().any(|entry| entry.id() == id) {
            Err(TimelineError::DuplicateId)
        } else {
            Ok(())
        }
    }

    /// Find the entry with `id`, mutably, or `UnknownId`.
    fn find_mut(&mut self, id: u64) -> Result<&mut TimelineEntry, TimelineError> {
        self.entries
            .iter_mut()
            .find(|entry| entry.id() == id)
            .ok_or(TimelineError::UnknownId)
    }

    /// Drop the oldest rows until the stored count is within [`MAX_ROWS`],
    /// marking the timeline `truncated` when anything is dropped.
    fn enforce_bound(&mut self) {
        while self.entries.len() > MAX_ROWS {
            self.entries.remove(0);
            self.truncated = true;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry_of(timeline: &MessageTimeline, id: u64) -> Option<&TimelineEntry> {
        timeline.entries.iter().find(|entry| entry.id() == id)
    }

    fn message_status(timeline: &MessageTimeline, id: u64) -> MessageStatus {
        match entry_of(timeline, id) {
            Some(TimelineEntry::Message { status, .. }) => *status,
            _ => panic!("expected a message with id {id}"),
        }
    }

    fn step_status(timeline: &MessageTimeline, id: u64) -> StepStatus {
        match entry_of(timeline, id) {
            Some(TimelineEntry::Step { status, .. }) => *status,
            _ => panic!("expected a step with id {id}"),
        }
    }

    fn step_retryable(timeline: &MessageTimeline, id: u64) -> bool {
        match entry_of(timeline, id) {
            Some(TimelineEntry::Step { retryable, .. }) => *retryable,
            _ => panic!("expected a step with id {id}"),
        }
    }

    #[test]
    fn error_codes_are_unique_and_stable() {
        let errors = [
            TimelineError::DuplicateId,
            TimelineError::UnknownId,
            TimelineError::WrongKind,
            TimelineError::IllegalTransition,
        ];
        let mut codes: Vec<&'static str> = errors.iter().map(|error| error.code()).collect();
        for code in &codes {
            assert!(!code.is_empty());
            assert!(
                code.chars()
                    .all(|c| c.is_ascii_lowercase() || c == '_'),
                "{code}"
            );
        }
        codes.sort_unstable();
        codes.dedup();
        assert_eq!(codes.len(), errors.len(), "codes must be unique");
        assert_eq!(TimelineError::DuplicateId.code(), "duplicate_id");
        assert_eq!(TimelineError::UnknownId.code(), "unknown_id");
        assert_eq!(TimelineError::WrongKind.code(), "wrong_kind");
        assert_eq!(TimelineError::IllegalTransition.code(), "illegal_transition");
    }

    #[test]
    fn role_and_status_codes_are_stable() {
        assert_eq!(Role::User.code(), "user");
        assert_eq!(Role::Assistant.code(), "assistant");
        assert_eq!(Role::System.code(), "system");
        assert_eq!(MessageStatus::Pending.code(), "pending");
        assert_eq!(MessageStatus::Streaming.code(), "streaming");
        assert_eq!(MessageStatus::Complete.code(), "complete");
        assert_eq!(MessageStatus::Failed.code(), "failed");
        assert_eq!(StepStatus::Pending.code(), "pending");
        assert_eq!(StepStatus::Running.code(), "running");
        assert_eq!(StepStatus::Done.code(), "done");
        assert_eq!(StepStatus::Failed.code(), "failed");
        assert_eq!(StepStatus::Skipped.code(), "skipped");
    }

    #[test]
    fn appending_keeps_order_length_and_kind() {
        let mut timeline = MessageTimeline::new();
        assert!(timeline.is_empty(), "a new timeline is empty");
        assert!(!timeline.truncated());

        timeline
            .append_message(1, Role::User, MessageStatus::Pending, "hello")
            .expect("a first message");
        timeline
            .append_step(2, "fetch data", StepStatus::Pending, false)
            .expect("a first step");
        timeline
            .append_message(3, Role::Assistant, MessageStatus::Streaming, "hi")
            .expect("a second message");

        assert!(!timeline.is_empty());
        assert_eq!(timeline.len(), 3);
        let rows = timeline.rows();
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[0].0, 0);
        assert_eq!(rows[0].1, "message");
        assert_eq!(rows[0].2, "pending");
        assert_eq!(rows[0].3, "hello");
        assert_eq!(rows[1].1, "step");
        assert_eq!(rows[1].2, "pending");
        assert_eq!(rows[1].3, "fetch data");
        assert_eq!(rows[2].1, "message");
        assert_eq!(rows[2].2, "streaming");
        assert_eq!(rows[2].3, "hi");
    }

    #[test]
    fn messages_follow_the_legal_transitions() {
        let mut timeline = MessageTimeline::new();
        timeline
            .append_message(1, Role::Assistant, MessageStatus::Pending, "a")
            .expect("append");
        assert_eq!(message_status(&timeline, 1), MessageStatus::Pending);

        timeline
            .update_message_status(1, MessageStatus::Streaming)
            .expect("pending to streaming");
        assert_eq!(message_status(&timeline, 1), MessageStatus::Streaming);

        timeline
            .update_message_status(1, MessageStatus::Complete)
            .expect("streaming to complete");
        assert_eq!(message_status(&timeline, 1), MessageStatus::Complete);

        let mut other = MessageTimeline::new();
        other
            .append_message(9, Role::User, MessageStatus::Pending, "b")
            .expect("append");
        other
            .update_message_status(9, MessageStatus::Failed)
            .expect("pending to failed directly");
        assert_eq!(message_status(&other, 9), MessageStatus::Failed);
    }

    #[test]
    fn steps_follow_the_legal_transitions() {
        let mut timeline = MessageTimeline::new();
        timeline
            .append_step(1, "step", StepStatus::Pending, false)
            .expect("append");

        timeline
            .update_step_status(1, StepStatus::Running)
            .expect("pending to running");
        timeline
            .update_step_status(1, StepStatus::Done)
            .expect("running to done");
        assert_eq!(step_status(&timeline, 1), StepStatus::Done);

        let mut skipped = MessageTimeline::new();
        skipped
            .append_step(2, "skip me", StepStatus::Pending, false)
            .expect("append");
        skipped
            .update_step_status(2, StepStatus::Skipped)
            .expect("pending to skipped");
        assert_eq!(step_status(&skipped, 2), StepStatus::Skipped);

        let mut failed = MessageTimeline::new();
        failed
            .append_step(3, "runs then fails", StepStatus::Pending, false)
            .expect("append");
        failed
            .update_step_status(3, StepStatus::Running)
            .expect("to running");
        failed
            .update_step_status(3, StepStatus::Failed)
            .expect("running to failed");
        assert_eq!(step_status(&failed, 3), StepStatus::Failed);
    }

    #[test]
    fn terminal_states_refuse_further_changes() {
        let mut message = MessageTimeline::new();
        message
            .append_message(1, Role::Assistant, MessageStatus::Complete, "done")
            .expect("append");
        // Re-asserting the same status is an accepted no-op.
        message
            .update_message_status(1, MessageStatus::Complete)
            .expect("same status is a no-op");
        for next in [
            MessageStatus::Pending,
            MessageStatus::Streaming,
            MessageStatus::Failed,
        ] {
            assert_eq!(
                message.update_message_status(1, next),
                Err(TimelineError::IllegalTransition)
            );
        }
        assert_eq!(message_status(&message, 1), MessageStatus::Complete);

        for terminal in [StepStatus::Done, StepStatus::Failed, StepStatus::Skipped] {
            let mut steps = MessageTimeline::new();
            steps
                .append_step(1, "s", terminal, false)
                .expect("append terminal step");
            for next in [
                StepStatus::Pending,
                StepStatus::Running,
                StepStatus::Done,
                StepStatus::Failed,
                StepStatus::Skipped,
            ] {
                let result = steps.update_step_status(1, next);
                if next == terminal {
                    assert_eq!(result, Ok(()), "same status is a no-op");
                } else {
                    assert_eq!(result, Err(TimelineError::IllegalTransition));
                }
            }
            assert_eq!(step_status(&steps, 1), terminal);
        }
    }

    #[test]
    fn retry_flag_is_stored_and_toggled() {
        let mut timeline = MessageTimeline::new();
        timeline
            .append_step(1, "fetch", StepStatus::Failed, false)
            .expect("append");
        assert!(!step_retryable(&timeline, 1));

        timeline.mark_retryable(1, true).expect("mark retryable");
        assert!(step_retryable(&timeline, 1));
        timeline.mark_retryable(1, false).expect("clear retryable");
        assert!(!step_retryable(&timeline, 1));

        // A message has no retry flag and an unknown id has no entry.
        timeline
            .append_message(2, Role::User, MessageStatus::Pending, "x")
            .expect("append message");
        assert_eq!(
            timeline.mark_retryable(2, true),
            Err(TimelineError::WrongKind)
        );
        assert_eq!(
            timeline.mark_retryable(99, true),
            Err(TimelineError::UnknownId)
        );
    }

    #[test]
    fn rows_are_bounded_and_truncated() {
        let mut timeline = MessageTimeline::new();
        for index in 0..MAX_ROWS {
            timeline
                .append_message(index as u64, Role::User, MessageStatus::Complete, "m")
                .expect("append within the bound");
        }
        assert_eq!(timeline.len(), MAX_ROWS);
        assert!(!timeline.truncated(), "exactly at the bound is not truncated");

        for index in MAX_ROWS..(MAX_ROWS + 8) {
            timeline
                .append_message(index as u64, Role::User, MessageStatus::Complete, "m")
                .expect("append past the bound");
        }
        assert_eq!(timeline.len(), MAX_ROWS);
        assert!(timeline.truncated(), "dropping the oldest marks truncated");

        let rows = timeline.rows();
        assert_eq!(rows.len(), MAX_ROWS);
        assert_eq!(rows[0].0, 0);
        assert_eq!(rows[MAX_ROWS - 1].0, MAX_ROWS - 1);
        // The eight oldest ids (0..8) were dropped, so id 8 is first.
        match entry_of(&timeline, 8) {
            Some(entry) => assert_eq!(entry.id(), 8),
            None => panic!("id 8 should still be stored"),
        }
        assert!(entry_of(&timeline, 0).is_none(), "the oldest were dropped");
    }

    #[test]
    fn error_count_tracks_failed_entries() {
        let mut timeline = MessageTimeline::new();
        assert_eq!(timeline.error_count(), 0);
        timeline
            .append_message(1, Role::Assistant, MessageStatus::Failed, "boom")
            .expect("append");
        timeline
            .append_step(2, "bad", StepStatus::Failed, true)
            .expect("append");
        timeline
            .append_step(3, "good", StepStatus::Done, false)
            .expect("append");
        timeline
            .append_message(4, Role::Assistant, MessageStatus::Complete, "ok")
            .expect("append");
        timeline
            .append_step(5, "skip", StepStatus::Skipped, false)
            .expect("append");
        assert_eq!(timeline.error_count(), 2, "only failed entries count");

        // A refused terminal change adds no error.
        assert_eq!(
            timeline.update_step_status(3, StepStatus::Failed),
            Err(TimelineError::IllegalTransition)
        );
        assert_eq!(timeline.error_count(), 2, "a refused change adds no error");
    }

    #[test]
    fn duplicate_and_unknown_ids_are_rejected() {
        let mut timeline = MessageTimeline::new();
        timeline
            .append_message(1, Role::User, MessageStatus::Pending, "a")
            .expect("append");
        assert_eq!(
            timeline.append_message(1, Role::User, MessageStatus::Pending, "again"),
            Err(TimelineError::DuplicateId)
        );
        assert_eq!(
            timeline.append_step(1, "same id", StepStatus::Pending, false),
            Err(TimelineError::DuplicateId)
        );
        assert_eq!(
            timeline.update_message_status(2, MessageStatus::Streaming),
            Err(TimelineError::UnknownId)
        );
        assert_eq!(
            timeline.update_step_status(2, StepStatus::Running),
            Err(TimelineError::UnknownId)
        );
        // The rejected appends left the timeline unchanged.
        assert_eq!(timeline.len(), 1);
    }

    #[test]
    fn wrong_kind_operations_are_rejected() {
        let mut timeline = MessageTimeline::new();
        timeline
            .append_message(1, Role::User, MessageStatus::Pending, "a")
            .expect("append message");
        timeline
            .append_step(2, "s", StepStatus::Pending, false)
            .expect("append step");

        assert_eq!(
            timeline.update_message_status(2, MessageStatus::Streaming),
            Err(TimelineError::WrongKind)
        );
        assert_eq!(
            timeline.update_step_status(1, StepStatus::Running),
            Err(TimelineError::WrongKind)
        );
        // Neither mismatch changed anything.
        assert_eq!(step_status(&timeline, 2), StepStatus::Pending);
        assert_eq!(message_status(&timeline, 1), MessageStatus::Pending);
    }

    #[test]
    fn text_is_bounded_to_max_chars() {
        let mut ascii = MessageTimeline::new();
        let long_ascii = "a".repeat(MAX_TEXT_CHARS * 2);
        ascii
            .append_message(1, Role::User, MessageStatus::Complete, &long_ascii)
            .expect("append");
        assert!(ascii.truncated(), "a shortened text marks truncated");
        let rows = ascii.rows();
        assert_eq!(rows[0].3.chars().count(), MAX_TEXT_CHARS);

        let mut unicode = MessageTimeline::new();
        let long_unicode = "\u{4e2d}".repeat(MAX_TEXT_CHARS * 3);
        unicode
            .append_step(1, &long_unicode, StepStatus::Done, false)
            .expect("append a very long unicode title");
        let rows = unicode.rows();
        assert_eq!(rows[0].3.chars().count(), MAX_TEXT_CHARS);
        assert!(unicode.truncated());

        // A short text is kept whole and does not mark truncated.
        let mut short = MessageTimeline::new();
        short
            .append_message(1, Role::User, MessageStatus::Pending, "short")
            .expect("append");
        assert!(!short.truncated());
        assert_eq!(short.rows()[0].3, "short");
    }

    #[test]
    fn display_and_error_trait_are_fixed_and_value_free() {
        let cases = [
            (
                TimelineError::DuplicateId,
                "an entry with this id already exists",
            ),
            (TimelineError::UnknownId, "no entry has this id"),
            (
                TimelineError::WrongKind,
                "the entry is not of the requested kind",
            ),
            (
                TimelineError::IllegalTransition,
                "the requested status change is not allowed from the current status",
            ),
        ];
        for (error, expected) in cases {
            assert_eq!(format!("{error}"), expected);
            assert!(!format!("{error:?}").is_empty());
            let boxed: Box<dyn std::error::Error> = Box::new(error);
            assert_eq!(boxed.to_string(), expected);
            // No digits leak into a fixed message.
            assert!(!expected.chars().any(|c| c.is_ascii_digit()));
        }
    }

    #[test]
    fn extreme_inputs_do_not_panic() {
        let mut timeline = MessageTimeline::new();
        // Empty text and title are accepted and stored whole.
        timeline
            .append_message(1, Role::System, MessageStatus::Pending, "")
            .expect("empty text");
        timeline
            .append_step(2, "", StepStatus::Pending, false)
            .expect("empty title");
        assert_eq!(timeline.len(), 2);
        assert!(!timeline.truncated());

        // A huge text is bounded without panicking.
        let huge = "x".repeat(MAX_TEXT_CHARS * 1000);
        timeline
            .append_message(3, Role::User, MessageStatus::Pending, &huge)
            .expect("huge text is bounded");
        assert!(timeline.truncated());

        // Far more appends than the bound keep the store bounded.
        let mut many = MessageTimeline::new();
        for index in 0..(MAX_ROWS * 2 + 5) {
            many.append_message(index as u64, Role::User, MessageStatus::Pending, "m")
                .expect("append");
        }
        assert_eq!(many.len(), MAX_ROWS);
        assert!(many.truncated());
        // Updating the newest id still works after the oldest were dropped.
        let newest = (MAX_ROWS * 2 + 4) as u64;
        many.update_message_status(newest, MessageStatus::Streaming)
            .expect("the newest survives");
    }
}
