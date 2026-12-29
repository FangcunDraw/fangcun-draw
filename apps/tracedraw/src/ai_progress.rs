//! AI image generation progress (E61).
//!
//! A generation runs in rounds, and each round produces a fixed number of
//! results. This module is the pure state machine that follows such a run:
//! how many results are done, how many remain, which round and which result
//! in it is current, whether the run is still busy, and whether it ended as
//! done, failed or cancelled. It holds no interface, no network, no clock and
//! no threads, so it compiles for wasm32 and is tested on its own.
//!
//! What it offers:
//! - [`ProgressConfig`]: the plan, `rounds` rounds of `per_round` results.
//!   Built through [`ProgressConfig::new`], which refuses a value below 1 or
//!   above [`MAX_ROUNDS`] and [`MAX_PER_ROUND`]. [`ProgressConfig::total`]
//!   gives `rounds * per_round` through a saturating multiply.
//! - [`ProgressState`]: `Queued`, `Running`, `Done`, `Failed`, `Cancelled`,
//!   each with a stable snake_case [`ProgressState::code`].
//! - [`Progress`]: the machine. A new run is `Queued`; [`Progress::start`]
//!   makes it `Running`; [`Progress::record_success`] moves one result
//!   forward and finishes the run at the last result;
//!   [`Progress::record_failure`] stops the run as `Failed` and keeps the
//!   results it already had; [`Progress::cancel`] stops a queued or running
//!   run as `Cancelled`.
//! - [`ProgressError`]: the typed refusal of a bad plan, each with a unique
//!   stable snake_case [`ProgressError::code`], English
//!   [`Display`](std::fmt::Display) and [`std::error::Error`].
//!
//! Rules the machine keeps:
//! - A run starts `Queued`. `start` on a run that is not `Queued` is a no op
//!   that returns `false`, so a second `start` changes nothing.
//! - A success advances the completed count by one and finishes the run as
//!   `Done` once every result is done. A failure keeps the completed count
//!   and stops the run as `Failed`.
//! - No result is recorded after the run is terminal (`Done`, `Failed` or
//!   `Cancelled`); such a call returns `false` and changes nothing.
//! - `cancel` works from `Queued` and `Running` only.
//!
//! A failure reason is bounded to [`MAX_REASON_CHARS`] characters, cut at a
//! character boundary, so a caller never stores an unbounded text.

#![allow(dead_code)]

/// The most rounds a generation plan may have.
pub const MAX_ROUNDS: u32 = 64;

/// The most results a single round may hold.
pub const MAX_PER_ROUND: u32 = 16;

/// The most characters a failure reason keeps. Longer input is cut at a
/// character boundary, never in the middle of a multibyte character.
pub const MAX_REASON_CHARS: usize = 240;

/// Why a [`ProgressConfig`] was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProgressError {
    /// `rounds` is below 1.
    ZeroRounds,
    /// `rounds` is above [`MAX_ROUNDS`].
    RoundsTooLarge,
    /// `per_round` is below 1.
    ZeroPerRound,
    /// `per_round` is above [`MAX_PER_ROUND`].
    PerRoundTooLarge,
}

impl ProgressError {
    /// The refusal as a stable snake_case code, for the interface and tests.
    pub fn code(self) -> &'static str {
        match self {
            ProgressError::ZeroRounds => "zero_rounds",
            ProgressError::RoundsTooLarge => "rounds_too_large",
            ProgressError::ZeroPerRound => "zero_per_round",
            ProgressError::PerRoundTooLarge => "per_round_too_large",
        }
    }
}

impl std::fmt::Display for ProgressError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let message = match self {
            ProgressError::ZeroRounds => "the round count must be at least one",
            ProgressError::RoundsTooLarge => "the round count is above the limit",
            ProgressError::ZeroPerRound => "the results per round must be at least one",
            ProgressError::PerRoundTooLarge => "the results per round is above the limit",
        };
        f.write_str(message)
    }
}

impl std::error::Error for ProgressError {}

/// The plan of a generation: `rounds` rounds of `per_round` results each.
///
/// The fields are private and set through [`ProgressConfig::new`], so both
/// bounds always hold and [`ProgressConfig::total`] never exceeds
/// `MAX_ROUNDS * MAX_PER_ROUND`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ProgressConfig {
    rounds: u32,
    per_round: u32,
}

impl ProgressConfig {
    /// A plan of `rounds` rounds with `per_round` results each. Both values
    /// must be at least 1 and at most [`MAX_ROUNDS`] and [`MAX_PER_ROUND`].
    pub fn new(rounds: u32, per_round: u32) -> Result<ProgressConfig, ProgressError> {
        if rounds < 1 {
            return Err(ProgressError::ZeroRounds);
        }
        if rounds > MAX_ROUNDS {
            return Err(ProgressError::RoundsTooLarge);
        }
        if per_round < 1 {
            return Err(ProgressError::ZeroPerRound);
        }
        if per_round > MAX_PER_ROUND {
            return Err(ProgressError::PerRoundTooLarge);
        }
        Ok(ProgressConfig { rounds, per_round })
    }

    /// How many rounds the plan has.
    pub fn rounds(&self) -> u32 {
        self.rounds
    }

    /// How many results each round has.
    pub fn per_round(&self) -> u32 {
        self.per_round
    }

    /// The number of results in the whole plan, `rounds * per_round`, with a
    /// saturating multiply so the result never wraps.
    pub fn total(&self) -> u32 {
        self.rounds.saturating_mul(self.per_round)
    }
}

/// Where a generation stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProgressState {
    /// Made, but not started yet.
    Queued,
    /// Started: results are being recorded.
    Running,
    /// Every result is done.
    Done,
    /// A result failed; the run stopped.
    Failed,
    /// The user cancelled a queued or running run.
    Cancelled,
}

impl ProgressState {
    /// The state as a stable snake_case code, for the interface and tests.
    pub fn code(self) -> &'static str {
        match self {
            ProgressState::Queued => "queued",
            ProgressState::Running => "running",
            ProgressState::Done => "done",
            ProgressState::Failed => "failed",
            ProgressState::Cancelled => "cancelled",
        }
    }
}

/// One generation run: its plan, its state, the completed count and a bounded
/// failure reason.
///
/// A new run starts `Queued`. Results are recorded through
/// [`Progress::record_success`] and [`Progress::record_failure`], which only
/// work while the run is `Running`. Once the run is terminal (`Done`,
/// `Failed` or `Cancelled`) no result is recorded any more.
#[derive(Debug, Clone)]
pub struct Progress {
    config: ProgressConfig,
    state: ProgressState,
    completed: u32,
    reason: Option<String>,
}

impl Progress {
    /// A new run for `config`, `Queued` with no result done and no reason.
    pub fn new(config: ProgressConfig) -> Progress {
        Progress {
            config,
            state: ProgressState::Queued,
            completed: 0,
            reason: None,
        }
    }

    /// Start the run: `Queued` becomes `Running` and `true` is returned. Any
    /// other state is left unchanged and `false` is returned, so a second
    /// `start` is a no op.
    pub fn start(&mut self) -> bool {
        if self.state == ProgressState::Queued {
            self.state = ProgressState::Running;
            true
        } else {
            false
        }
    }

    /// Record one successful result: advance the completed count by one and
    /// finish the run as `Done` once every result is done.
    ///
    /// Only a `Running` run records a result; any other state is left
    /// unchanged and `false` is returned, so nothing is recorded after the
    /// run is terminal.
    pub fn record_success(&mut self) -> bool {
        if self.state != ProgressState::Running {
            return false;
        }
        let total = self.config.total();
        if self.completed >= total {
            return false;
        }
        self.completed = self.completed.saturating_add(1);
        if self.completed >= total {
            self.state = ProgressState::Done;
        }
        true
    }

    /// Record a failure: keep the completed count, remember `reason` (bounded
    /// to [`MAX_REASON_CHARS`]) and stop the run as `Failed`.
    ///
    /// Only a `Running` run records a failure; any other state is left
    /// unchanged and `false` is returned.
    pub fn record_failure(&mut self, reason: &str) -> bool {
        if self.state != ProgressState::Running {
            return false;
        }
        self.reason = Some(bound_reason(reason));
        self.state = ProgressState::Failed;
        true
    }

    /// Cancel the run: a `Queued` or `Running` run becomes `Cancelled` and
    /// `true` is returned. A terminal run is left unchanged and `false` is
    /// returned.
    pub fn cancel(&mut self) -> bool {
        match self.state {
            ProgressState::Queued | ProgressState::Running => {
                self.state = ProgressState::Cancelled;
                true
            }
            _ => false,
        }
    }

    /// Discard unsent rounds without losing results already received. A plan
    /// with a short last round may have started as a single row of slots.
    pub(crate) fn keep_rounds(&mut self, rounds: u32, per_round: u32) {
        let Ok(next) = ProgressConfig::new(rounds, per_round) else {
            return;
        };
        if !self.is_busy() || next.total() >= self.total() || next.total() < self.completed {
            return;
        }
        self.config = next;
        if self.completed == self.total() {
            self.state = ProgressState::Done;
        }
    }

    /// How many results are done so far.
    pub fn completed(&self) -> u32 {
        self.completed
    }

    /// How many results are still to do, `total - completed` (never below 0).
    pub fn remaining(&self) -> u32 {
        self.config.total().saturating_sub(self.completed)
    }

    /// The number of results in the whole plan.
    pub fn total(&self) -> u32 {
        self.config.total()
    }

    /// The 1 based round of the result in progress, or the last round once the
    /// run is done.
    pub fn current_round(&self) -> u32 {
        self.position_index() / self.config.per_round() + 1
    }

    /// The 1 based index within [`Progress::current_round`] of the result in
    /// progress, or the last result of the last round once the run is done.
    pub fn current_index_in_round(&self) -> u32 {
        self.position_index() % self.config.per_round() + 1
    }

    /// Whether the run is still active: `Queued` or `Running`, that is, not
    /// terminal.
    pub fn is_busy(&self) -> bool {
        matches!(
            self.state,
            ProgressState::Queued | ProgressState::Running
        )
    }

    /// Whether the run ended: `Done`, `Failed` or `Cancelled`.
    pub fn is_terminal(&self) -> bool {
        matches!(
            self.state,
            ProgressState::Done | ProgressState::Failed | ProgressState::Cancelled
        )
    }

    /// Whether the user may retry: a `Failed` or `Cancelled` run can be tried
    /// again, a `Done` one has nothing to retry, and a busy one is not over.
    pub fn can_retry(&self) -> bool {
        matches!(
            self.state,
            ProgressState::Failed | ProgressState::Cancelled
        )
    }

    /// The completed share of the plan as a number from 0.0 to 1.0.
    pub fn fraction(&self) -> f32 {
        let total = self.config.total();
        if total == 0 {
            return 0.0;
        }
        let ratio = self.completed as f32 / total as f32;
        ratio.clamp(0.0, 1.0)
    }

    /// The state as a stable snake_case code, for the interface and tests.
    pub fn status_code(&self) -> &'static str {
        self.state.code()
    }

    /// The current state.
    pub fn state(&self) -> ProgressState {
        self.state
    }

    /// The plan this run follows.
    pub fn config(&self) -> ProgressConfig {
        self.config
    }

    /// The bounded failure reason, if the run failed.
    pub fn reason(&self) -> Option<&str> {
        self.reason.as_deref()
    }

    /// The 0 based index of the result in progress, pinned to the last result
    /// once the run is done, so the round and index divisions stay in range.
    fn position_index(&self) -> u32 {
        let last = self.config.total().saturating_sub(1);
        self.completed.min(last)
    }
}

/// The first [`MAX_REASON_CHARS`] characters of `text`, never splitting a
/// character.
fn bound_reason(text: &str) -> String {
    text.chars().take(MAX_REASON_CHARS).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn valid_config(rounds: u32, per_round: u32) -> ProgressConfig {
        ProgressConfig::new(rounds, per_round).expect("a valid plan")
    }

    fn close(actual: f32, expected: f32) -> bool {
        (actual - expected).abs() < f32::EPSILON
    }

    #[test]
    fn config_validation() {
        let config = ProgressConfig::new(3, 4).expect("valid");
        assert_eq!(config.rounds(), 3);
        assert_eq!(config.per_round(), 4);
        assert_eq!(config.total(), 12);

        assert_eq!(ProgressConfig::new(0, 1), Err(ProgressError::ZeroRounds));
        assert_eq!(
            ProgressConfig::new(MAX_ROUNDS + 1, 1),
            Err(ProgressError::RoundsTooLarge)
        );
        assert_eq!(ProgressConfig::new(1, 0), Err(ProgressError::ZeroPerRound));
        assert_eq!(
            ProgressConfig::new(1, MAX_PER_ROUND + 1),
            Err(ProgressError::PerRoundTooLarge)
        );

        // The bounds are inclusive.
        assert!(ProgressConfig::new(MAX_ROUNDS, MAX_PER_ROUND).is_ok());
        assert!(ProgressConfig::new(1, 1).is_ok());
    }

    #[test]
    fn new_is_queued() {
        let progress = Progress::new(valid_config(2, 3));
        assert_eq!(progress.state(), ProgressState::Queued);
        assert_eq!(progress.status_code(), "queued");
        assert_eq!(progress.completed(), 0);
        assert_eq!(progress.remaining(), 6);
        assert_eq!(progress.total(), 6);
        assert!(progress.is_busy());
        assert!(!progress.is_terminal());
        assert!(!progress.can_retry());
        assert!(close(progress.fraction(), 0.0));
        assert_eq!(progress.reason(), None);
        // The starting position is the first result of the first round.
        assert_eq!(progress.current_round(), 1);
        assert_eq!(progress.current_index_in_round(), 1);
    }

    #[test]
    fn start_runs_only_once() {
        let mut progress = Progress::new(valid_config(2, 2));
        // Recording before start does nothing.
        assert!(!progress.record_success());
        assert!(!progress.record_failure("too early"));
        assert_eq!(progress.completed(), 0);

        assert!(progress.start());
        assert_eq!(progress.state(), ProgressState::Running);
        assert!(progress.is_busy());
        assert!(!progress.is_terminal());

        // A second start is a no op that returns false.
        assert!(!progress.start());
        assert_eq!(progress.state(), ProgressState::Running);
    }

    #[test]
    fn record_success_crosses_rounds() {
        let mut progress = Progress::new(valid_config(2, 3)); // total 6
        assert!(progress.start());

        assert!(progress.record_success()); // completed 1, round 1, result 2
        assert_eq!(progress.completed(), 1);
        assert_eq!(progress.current_round(), 1);
        assert_eq!(progress.current_index_in_round(), 2);

        assert!(progress.record_success()); // completed 2, round 1, result 3
        assert_eq!(progress.current_round(), 1);
        assert_eq!(progress.current_index_in_round(), 3);

        assert!(progress.record_success()); // completed 3, now round 2, result 1
        assert_eq!(progress.completed(), 3);
        assert_eq!(progress.current_round(), 2);
        assert_eq!(progress.current_index_in_round(), 1);
        assert_eq!(progress.remaining(), 3);

        assert!(progress.record_success()); // completed 4, round 2, result 2
        assert_eq!(progress.current_round(), 2);
        assert_eq!(progress.current_index_in_round(), 2);
        assert!(!progress.is_terminal());
    }

    #[test]
    fn success_reaches_done() {
        let mut progress = Progress::new(valid_config(2, 3));
        assert!(progress.start());
        for _ in 0..6 {
            assert!(progress.record_success());
        }
        assert_eq!(progress.state(), ProgressState::Done);
        assert_eq!(progress.status_code(), "done");
        assert_eq!(progress.completed(), 6);
        assert_eq!(progress.remaining(), 0);
        assert!(close(progress.fraction(), 1.0));
        assert!(progress.is_terminal());
        assert!(!progress.is_busy());
        assert!(!progress.can_retry());
        // The position stays on the last result of the last round.
        assert_eq!(progress.current_round(), 2);
        assert_eq!(progress.current_index_in_round(), 3);
        // No further record after the run is terminal.
        assert!(!progress.record_success());
        assert_eq!(progress.completed(), 6);
    }

    #[test]
    fn shortening_a_plan_preserves_completed_slots_and_terminal_states() {
        let mut run = Progress::new(valid_config(1, 5));
        assert!(run.start());
        assert!(run.record_success());
        assert!(run.record_success());
        run.keep_rounds(2, 2);
        assert_eq!((run.current_round(), run.completed(), run.remaining()), (2, 2, 2));
        run.keep_rounds(1, 1);
        run.keep_rounds(3, 2);
        assert_eq!(run.total(), 4);
        assert!(run.cancel());
        run.keep_rounds(1, 2);
        assert_eq!(run.state(), ProgressState::Cancelled);
        assert_eq!(run.total(), 4);
    }

    #[test]
    fn failure_is_terminal_and_retryable() {
        let mut progress = Progress::new(valid_config(2, 3)); // total 6
        assert!(!progress.record_failure("before start"));
        assert!(progress.start());
        assert!(progress.record_success()); // completed 1

        assert!(progress.record_failure("service said no"));
        assert_eq!(progress.state(), ProgressState::Failed);
        assert_eq!(progress.status_code(), "failed");
        // The completed count is kept.
        assert_eq!(progress.completed(), 1);
        assert_eq!(progress.remaining(), 5);
        assert_eq!(progress.reason(), Some("service said no"));
        assert!(progress.is_terminal());
        assert!(!progress.is_busy());
        assert!(progress.can_retry());

        // No record after a failure.
        assert!(!progress.record_success());
        assert!(!progress.record_failure("again"));
        assert_eq!(progress.completed(), 1);
        assert_eq!(progress.state(), ProgressState::Failed);
    }

    #[test]
    fn failure_reason_is_bounded() {
        let mut progress = Progress::new(valid_config(1, 1));
        assert!(progress.start());
        let long = "x".repeat(MAX_REASON_CHARS + 25);
        assert!(progress.record_failure(&long));
        let reason = progress.reason().unwrap_or_default();
        assert_eq!(reason.chars().count(), MAX_REASON_CHARS);
    }

    #[test]
    fn cancel_from_queued_and_running() {
        let mut queued = Progress::new(valid_config(1, 2));
        assert!(queued.cancel());
        assert_eq!(queued.state(), ProgressState::Cancelled);
        assert_eq!(queued.status_code(), "cancelled");
        assert!(queued.is_terminal());
        assert!(queued.can_retry());
        // A second cancel does nothing.
        assert!(!queued.cancel());

        let mut running = Progress::new(valid_config(1, 2));
        assert!(running.start());
        assert!(running.record_success());
        assert!(running.cancel());
        assert_eq!(running.state(), ProgressState::Cancelled);
        assert_eq!(running.completed(), 1);

        // A done run cannot be cancelled.
        let mut done = Progress::new(valid_config(1, 1));
        assert!(done.start());
        assert!(done.record_success());
        assert_eq!(done.state(), ProgressState::Done);
        assert!(!done.cancel());
        assert_eq!(done.state(), ProgressState::Done);
    }

    #[test]
    fn fraction_zero_partial_and_full() {
        let mut progress = Progress::new(valid_config(2, 2)); // total 4
        assert!(close(progress.fraction(), 0.0));
        assert!(progress.start());
        assert!(progress.record_success());
        assert!(close(progress.fraction(), 0.25));
        assert!(progress.record_success());
        assert!(close(progress.fraction(), 0.5));
        assert!(progress.record_success());
        assert!(close(progress.fraction(), 0.75));
        assert!(progress.record_success());
        assert!(close(progress.fraction(), 1.0));
    }

    #[test]
    fn state_codes_are_unique_and_stable() {
        assert_eq!(ProgressState::Queued.code(), "queued");
        assert_eq!(ProgressState::Running.code(), "running");
        assert_eq!(ProgressState::Done.code(), "done");
        assert_eq!(ProgressState::Failed.code(), "failed");
        assert_eq!(ProgressState::Cancelled.code(), "cancelled");

        let states = [
            ProgressState::Queued,
            ProgressState::Running,
            ProgressState::Done,
            ProgressState::Failed,
            ProgressState::Cancelled,
        ];
        let mut codes: Vec<&str> = states.iter().map(|state| state.code()).collect();
        for code in &codes {
            assert!(!code.is_empty());
        }
        codes.sort_unstable();
        codes.dedup();
        assert_eq!(codes.len(), states.len(), "codes are unique: {codes:?}");
    }

    #[test]
    fn error_codes_are_unique_and_non_empty() {
        let errors = [
            ProgressError::ZeroRounds,
            ProgressError::RoundsTooLarge,
            ProgressError::ZeroPerRound,
            ProgressError::PerRoundTooLarge,
        ];
        let mut codes: Vec<&str> = errors.iter().map(|error| error.code()).collect();
        for code in &codes {
            assert!(!code.is_empty());
        }
        codes.sort_unstable();
        codes.dedup();
        assert_eq!(codes.len(), errors.len(), "codes are unique: {codes:?}");
    }

    #[test]
    fn error_display_and_error_trait() {
        for error in [
            ProgressError::ZeroRounds,
            ProgressError::RoundsTooLarge,
            ProgressError::ZeroPerRound,
            ProgressError::PerRoundTooLarge,
        ] {
            assert!(!error.to_string().is_empty());
            let as_error: &dyn std::error::Error = &error;
            assert_eq!(as_error.to_string(), error.to_string());
        }
        assert_eq!(
            ProgressError::ZeroRounds.to_string(),
            "the round count must be at least one"
        );
        assert_eq!(
            ProgressError::RoundsTooLarge.to_string(),
            "the round count is above the limit"
        );
        assert_eq!(
            ProgressError::ZeroPerRound.to_string(),
            "the results per round must be at least one"
        );
        assert_eq!(
            ProgressError::PerRoundTooLarge.to_string(),
            "the results per round is above the limit"
        );
    }

    #[test]
    fn max_config_never_panics() {
        let config = ProgressConfig::new(MAX_ROUNDS, MAX_PER_ROUND).expect("valid");
        let mut progress = Progress::new(config);
        assert!(progress.start());
        let total = progress.total();
        for _ in 0..total {
            assert!(progress.record_success());
        }
        assert_eq!(progress.state(), ProgressState::Done);
        assert_eq!(progress.completed(), total);
        assert_eq!(progress.remaining(), 0);
        // Extra records past the end are refused without a panic.
        assert!(!progress.record_success());
        assert_eq!(progress.completed(), total);
        // The position is the last result of the last round.
        assert_eq!(progress.current_round(), MAX_ROUNDS);
        assert_eq!(progress.current_index_in_round(), MAX_PER_ROUND);
    }
}
