//! AI result card hover action bar (E62).
//!
//! Each result card of an AI generation can offer a small action bar on
//! hover: insert the picture into the drawing, compare it with the previous
//! result, reroll it, save it as, or discard it. This module is the pure
//! logic behind that bar: which actions a result offers for its status and
//! flags, why an action is disabled, in what order the bar lists them, which
//! one is primary, and how the keyboard focus moves while the bar is shown.
//! It holds no interface, no language strings, no network, no clock, no files
//! and no threads, so it compiles for wasm32 and is tested on its own.
//!
//! What it offers:
//! - [`ResultStatus`]: `Pending`, `Ready`, `Failed`, `Discarded`, each with
//!   a stable snake_case [`ResultStatus::code`] and [`ResultStatus::from_code`].
//! - [`ResultAction`]: `Insert`, `Compare`, `Reroll`, `Discard`, `SaveAs`,
//!   each with a stable snake_case [`ResultAction::code`] and
//!   [`ResultAction::from_code`].
//! - [`DisabledReason`]: why an action is disabled, each with a stable
//!   snake_case [`DisabledReason::code`] and English
//!   [`Display`](std::fmt::Display).
//! - [`ResultActions`]: the model built from a status and the four flags
//!   `selected`, `has_previous`, `can_reroll` and `busy`. It answers
//!   [`ResultActions::available`], [`ResultActions::disabled_reason`],
//!   [`ResultActions::ordered_actions`], [`ResultActions::primary_action`]
//!   and [`ResultActions::require`].
//! - [`HoverState`]: the hover bar state machine. `show` and `hide` open and
//!   close the bar, `move_left` and `move_right` wrap the keyboard focus over
//!   the available actions, `confirm` returns the focused action and `escape`
//!   hides the bar.
//! - [`ResultActionError`]: the typed refusal of an unknown status or action
//!   code or of an unavailable action, each with a unique stable snake_case
//!   [`ResultActionError::code`], English
//!   [`Display`](std::fmt::Display) and [`std::error::Error`].
//!
//! Rules the model keeps:
//! - A status other than `Ready` offers no insert, compare or save as: a
//!   `Pending` result is not ready yet, a `Failed` one has no picture and a
//!   `Discarded` one is gone.
//! - `Compare` needs the result to be selected and a previous result to
//!   compare with.
//! - `Reroll` needs the result to be `Ready` or `Failed`, `can_reroll` to be
//!   true and `busy` to be false; the capability is reported before the
//!   transient busy state.
//! - `Discard` is offered for every status except `Discarded`.
//! - `busy` disables `Reroll` only; the local actions stay available.
//! - The bar order is `Insert`, `Compare`, `Reroll`, `SaveAs`, `Discard`;
//!   [`ResultActions::ordered_actions`] lists the available ones in that
//!   order and [`ResultActions::primary_action`] is its first entry.

#![allow(dead_code)]

/// The most actions a result card action bar can hold. It is the number of
/// [`ResultAction`] variants.
pub const MAX_ACTIONS: usize = 5;

/// The lifecycle status of one AI result card.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ResultStatus {
    /// The result is still being generated and has no picture yet.
    Pending,
    /// The result has a picture ready to use.
    Ready,
    /// The generation of the result failed.
    Failed,
    /// The result was discarded and is gone.
    Discarded,
}

impl ResultStatus {
    /// The status as a stable snake_case code, for the interface and tests.
    pub fn code(self) -> &'static str {
        match self {
            ResultStatus::Pending => "pending",
            ResultStatus::Ready => "ready",
            ResultStatus::Failed => "failed",
            ResultStatus::Discarded => "discarded",
        }
    }

    /// Parses a stable snake_case code back to a status. Codes that match no
    /// known status are refused with [`ResultActionError::UnknownStatus`].
    pub fn from_code(code: &str) -> Result<ResultStatus, ResultActionError> {
        match code {
            "pending" => Ok(ResultStatus::Pending),
            "ready" => Ok(ResultStatus::Ready),
            "failed" => Ok(ResultStatus::Failed),
            "discarded" => Ok(ResultStatus::Discarded),
            _ => Err(ResultActionError::UnknownStatus),
        }
    }
}

/// One action the hover bar of a result card can offer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ResultAction {
    /// Insert the picture into the document.
    Insert,
    /// Compare the result with the previous one.
    Compare,
    /// Generate the result again.
    Reroll,
    /// Remove the result from the panel.
    Discard,
    /// Save the picture to a file of its own.
    SaveAs,
}

impl ResultAction {
    /// The action as a stable snake_case code, for the interface and tests.
    pub fn code(self) -> &'static str {
        match self {
            ResultAction::Insert => "insert",
            ResultAction::Compare => "compare",
            ResultAction::Reroll => "reroll",
            ResultAction::Discard => "discard",
            ResultAction::SaveAs => "save_as",
        }
    }

    /// Parses a stable snake_case code back to an action. Codes that match no
    /// known action are refused with [`ResultActionError::UnknownAction`].
    pub fn from_code(code: &str) -> Result<ResultAction, ResultActionError> {
        match code {
            "insert" => Ok(ResultAction::Insert),
            "compare" => Ok(ResultAction::Compare),
            "reroll" => Ok(ResultAction::Reroll),
            "discard" => Ok(ResultAction::Discard),
            "save_as" => Ok(ResultAction::SaveAs),
            _ => Err(ResultActionError::UnknownAction),
        }
    }
}

/// Why an action is disabled for a result.
///
/// Every variant carries a stable snake_case [`DisabledReason::code`], so a
/// caller can render the reason from the code or from the English
/// [`Display`](std::fmt::Display) message without owning an interface.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DisabledReason {
    /// The result is still pending and has no picture yet.
    NotReady,
    /// The result failed and has no picture.
    ResultFailed,
    /// The result was discarded and is gone.
    ResultDiscarded,
    /// Only the selected result can be compared.
    NotSelected,
    /// There is no previous result to compare with.
    NoPrevious,
    /// This result cannot be rerolled.
    RerollUnavailable,
    /// A generation is running, so a reroll cannot start now.
    Busy,
}

/// Every [`DisabledReason`], in declaration order.
pub const ALL_REASONS: [DisabledReason; 7] = [
    DisabledReason::NotReady,
    DisabledReason::ResultFailed,
    DisabledReason::ResultDiscarded,
    DisabledReason::NotSelected,
    DisabledReason::NoPrevious,
    DisabledReason::RerollUnavailable,
    DisabledReason::Busy,
];

impl DisabledReason {
    /// The reason as a stable snake_case code, for the interface and tests.
    pub fn code(self) -> &'static str {
        match self {
            DisabledReason::NotReady => "not_ready",
            DisabledReason::ResultFailed => "result_failed",
            DisabledReason::ResultDiscarded => "result_discarded",
            DisabledReason::NotSelected => "not_selected",
            DisabledReason::NoPrevious => "no_previous",
            DisabledReason::RerollUnavailable => "reroll_unavailable",
            DisabledReason::Busy => "busy",
        }
    }
}

impl std::fmt::Display for DisabledReason {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let message = match self {
            DisabledReason::NotReady => "the result is still pending",
            DisabledReason::ResultFailed => "the result has failed",
            DisabledReason::ResultDiscarded => "the result has been discarded",
            DisabledReason::NotSelected => "the result is not selected",
            DisabledReason::NoPrevious => "there is no previous result to compare with",
            DisabledReason::RerollUnavailable => "this result cannot be rerolled",
            DisabledReason::Busy => "a generation is already running",
        };
        f.write_str(message)
    }
}

/// Every [`ResultStatus`], in declaration order.
pub const ALL_STATUSES: [ResultStatus; 4] = [
    ResultStatus::Pending,
    ResultStatus::Ready,
    ResultStatus::Failed,
    ResultStatus::Discarded,
];

/// Every [`ResultAction`], in bar display order.
pub const ALL_ACTIONS: [ResultAction; MAX_ACTIONS] = [
    ResultAction::Insert,
    ResultAction::Compare,
    ResultAction::Reroll,
    ResultAction::SaveAs,
    ResultAction::Discard,
];

/// The actions a result card offers on hover, from its status and flags.
///
/// The model is a pure read of its inputs: [`ResultActions::available`] and
/// [`ResultActions::disabled_reason`] answer for one action,
/// [`ResultActions::ordered_actions`] lists the available ones in bar order,
/// [`ResultActions::primary_action`] names the first of them and
/// [`ResultActions::require`] turns a disabled reason into a typed refusal.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ResultActions {
    status: ResultStatus,
    selected: bool,
    has_previous: bool,
    can_reroll: bool,
    busy: bool,
}

impl ResultActions {
    /// Builds the model from a status and the four flags: `selected` (this
    /// card is the selected result), `has_previous` (a previous result
    /// exists for comparison), `can_reroll` (rerolling is allowed for this
    /// result) and `busy` (a generation is running).
    pub fn new(
        status: ResultStatus,
        selected: bool,
        has_previous: bool,
        can_reroll: bool,
        busy: bool,
    ) -> ResultActions {
        ResultActions {
            status,
            selected,
            has_previous,
            can_reroll,
            busy,
        }
    }

    /// The status of the result.
    pub fn status(&self) -> ResultStatus {
        self.status
    }

    /// Whether the result is the selected one.
    pub fn selected(&self) -> bool {
        self.selected
    }

    /// Whether a previous result exists to compare with.
    pub fn has_previous(&self) -> bool {
        self.has_previous
    }

    /// Whether rerolling is allowed for this result.
    pub fn can_reroll(&self) -> bool {
        self.can_reroll
    }

    /// Whether a generation is running.
    pub fn busy(&self) -> bool {
        self.busy
    }

    /// Whether the action is available for this result.
    pub fn available(&self, action: ResultAction) -> bool {
        self.disabled_reason(action).is_none()
    }

    /// Why the action is disabled, or `None` when it is available.
    pub fn disabled_reason(&self, action: ResultAction) -> Option<DisabledReason> {
        match action {
            ResultAction::Insert => self.ready_requirement(),
            ResultAction::Compare => {
                if let Some(reason) = self.ready_requirement() {
                    return Some(reason);
                }
                if !self.selected {
                    return Some(DisabledReason::NotSelected);
                }
                if !self.has_previous {
                    return Some(DisabledReason::NoPrevious);
                }
                None
            }
            ResultAction::Reroll => self.reroll_requirement(),
            ResultAction::Discard => self.discard_requirement(),
            ResultAction::SaveAs => self.ready_requirement(),
        }
    }

    /// The available actions in bar display order.
    pub fn ordered_actions(&self) -> Vec<ResultAction> {
        ALL_ACTIONS
            .iter()
            .copied()
            .filter(|action| self.available(*action))
            .collect()
    }

    /// The first available action in bar display order, or `None` when no
    /// action is available.
    pub fn primary_action(&self) -> Option<ResultAction> {
        self.ordered_actions().first().copied()
    }

    /// Checks that the action is available. An unavailable action is refused
    /// with [`ResultActionError::Unavailable`] carrying its disabled reason.
    pub fn require(&self, action: ResultAction) -> Result<(), ResultActionError> {
        match self.disabled_reason(action) {
            Some(reason) => Err(ResultActionError::Unavailable(reason)),
            None => Ok(()),
        }
    }

    /// Why an action that needs a ready picture is disabled. `Ready` is the
    /// only status that allows it.
    fn ready_requirement(&self) -> Option<DisabledReason> {
        match self.status {
            ResultStatus::Pending => Some(DisabledReason::NotReady),
            ResultStatus::Ready => None,
            ResultStatus::Failed => Some(DisabledReason::ResultFailed),
            ResultStatus::Discarded => Some(DisabledReason::ResultDiscarded),
        }
    }

    /// Why `Reroll` is disabled. `Pending` and `Discarded` never allow it;
    /// `Ready` and `Failed` allow it only with the capability and an idle
    /// generation.
    fn reroll_requirement(&self) -> Option<DisabledReason> {
        match self.status {
            ResultStatus::Pending => Some(DisabledReason::NotReady),
            ResultStatus::Ready | ResultStatus::Failed => {
                if !self.can_reroll {
                    Some(DisabledReason::RerollUnavailable)
                } else if self.busy {
                    Some(DisabledReason::Busy)
                } else {
                    None
                }
            }
            ResultStatus::Discarded => Some(DisabledReason::ResultDiscarded),
        }
    }

    /// Why `Discard` is disabled. Every status except `Discarded` can be
    /// discarded.
    fn discard_requirement(&self) -> Option<DisabledReason> {
        match self.status {
            ResultStatus::Discarded => Some(DisabledReason::ResultDiscarded),
            ResultStatus::Pending | ResultStatus::Ready | ResultStatus::Failed => None,
        }
    }
}

/// The state of the hover action bar: whether it is shown and which
/// available action holds the keyboard focus.
///
/// The bar is hidden when it is created. [`HoverState::show`] shows it and
/// focuses the first available action. While shown, [`HoverState::move_left`]
/// and [`HoverState::move_right`] move the focus one position over the
/// available actions and wrap at both ends, [`HoverState::confirm`] returns
/// the focused action and [`HoverState::escape`] or [`HoverState::hide`]
/// hides the bar.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct HoverState {
    visible: bool,
    focus: Option<usize>,
}

impl HoverState {
    /// A hidden bar with no focused action.
    pub fn new() -> HoverState {
        HoverState {
            visible: false,
            focus: None,
        }
    }

    /// Whether the bar is shown.
    pub fn is_visible(&self) -> bool {
        self.visible
    }

    /// The index of the focused action in
    /// [`ResultActions::ordered_actions`], or `None` while the bar is hidden
    /// or no action is available.
    pub fn focus_index(&self) -> Option<usize> {
        self.focus
    }

    /// Shows the bar and focuses the first available action.
    ///
    /// Returns `true` when the bar is shown. When no action is available the
    /// bar stays hidden, the focus is cleared and the return value is
    /// `false`.
    pub fn show(&mut self, actions: &ResultActions) -> bool {
        let ordered = actions.ordered_actions();
        if ordered.is_empty() {
            self.visible = false;
            self.focus = None;
            return false;
        }
        self.visible = true;
        self.focus = Some(0);
        true
    }

    /// Hides the bar and clears the focus.
    pub fn hide(&mut self) {
        self.visible = false;
        self.focus = None;
    }

    /// The focused action for the current availability, or `None` when the
    /// bar is hidden or nothing is focused.
    pub fn focused(&self, actions: &ResultActions) -> Option<ResultAction> {
        if !self.visible {
            return None;
        }
        let index = self.focus?;
        let ordered = actions.ordered_actions();
        ordered.get(index).copied()
    }

    /// Handles the Left key: moves the focus to the previous available
    /// action, wrapping from the first to the last. Returns the newly focused
    /// action, or `None` when the bar is hidden or nothing is available.
    pub fn move_left(&mut self, actions: &ResultActions) -> Option<ResultAction> {
        self.step(actions, false)
    }

    /// Handles the Right key: moves the focus to the next available action,
    /// wrapping from the last to the first. Returns the newly focused action,
    /// or `None` when the bar is hidden or nothing is available.
    pub fn move_right(&mut self, actions: &ResultActions) -> Option<ResultAction> {
        self.step(actions, true)
    }

    /// Moves the focus one step over the available actions and wraps. The
    /// focus index always stays within the current action list.
    fn step(&mut self, actions: &ResultActions, forward: bool) -> Option<ResultAction> {
        if !self.visible {
            return None;
        }
        let ordered = actions.ordered_actions();
        let count = ordered.len();
        if count == 0 {
            self.focus = None;
            return None;
        }
        let current = match self.focus {
            Some(index) if index < count => index,
            Some(_) => count - 1,
            None => {
                self.focus = Some(0);
                return ordered.first().copied();
            }
        };
        let next = if forward {
            if current + 1 >= count {
                0
            } else {
                current + 1
            }
        } else if current == 0 {
            count - 1
        } else {
            current - 1
        };
        self.focus = Some(next);
        ordered.get(next).copied()
    }

    /// Handles the Enter key: returns the focused available action without
    /// changing the bar state, or `None` when the bar is hidden or nothing is
    /// focused.
    pub fn confirm(&self, actions: &ResultActions) -> Option<ResultAction> {
        self.focused(actions)
    }

    /// Handles the Escape key: hides the bar and clears the focus.
    pub fn escape(&mut self) {
        self.hide();
    }
}

/// The typed refusal of the result action model.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ResultActionError {
    /// A status code did not match any [`ResultStatus`].
    UnknownStatus,
    /// An action code did not match any [`ResultAction`].
    UnknownAction,
    /// The action was requested while it is disabled for the given reason.
    Unavailable(DisabledReason),
}

impl ResultActionError {
    /// The refusal as a stable snake_case code, for the interface and tests.
    pub fn code(self) -> &'static str {
        match self {
            ResultActionError::UnknownStatus => "unknown_status",
            ResultActionError::UnknownAction => "unknown_action",
            ResultActionError::Unavailable(_) => "action_unavailable",
        }
    }
}

impl std::fmt::Display for ResultActionError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ResultActionError::UnknownStatus => f.write_str("unknown result status code"),
            ResultActionError::UnknownAction => f.write_str("unknown result action code"),
            ResultActionError::Unavailable(reason) => write!(f, "action unavailable: {reason}"),
        }
    }
}

impl std::error::Error for ResultActionError {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_codes_are_unique_and_stable() {
        assert_eq!(ResultStatus::Pending.code(), "pending");
        assert_eq!(ResultStatus::Ready.code(), "ready");
        assert_eq!(ResultStatus::Failed.code(), "failed");
        assert_eq!(ResultStatus::Discarded.code(), "discarded");
        assert_eq!(ALL_STATUSES.len(), 4);
        for (index, status) in ALL_STATUSES.iter().enumerate() {
            let code = status.code();
            assert!(!code.is_empty());
            assert!(code.is_ascii());
            for other in ALL_STATUSES.iter().skip(index + 1) {
                assert_ne!(code, other.code());
            }
            assert_eq!(ResultStatus::from_code(code), Ok(*status));
        }
    }

    #[test]
    fn action_codes_are_unique_and_stable() {
        assert_eq!(ResultAction::Insert.code(), "insert");
        assert_eq!(ResultAction::Compare.code(), "compare");
        assert_eq!(ResultAction::Reroll.code(), "reroll");
        assert_eq!(ResultAction::Discard.code(), "discard");
        assert_eq!(ResultAction::SaveAs.code(), "save_as");
        assert_eq!(ALL_ACTIONS.len(), MAX_ACTIONS);
        for (index, action) in ALL_ACTIONS.iter().enumerate() {
            let code = action.code();
            assert!(!code.is_empty());
            for other in ALL_ACTIONS.iter().skip(index + 1) {
                assert_ne!(code, other.code());
            }
            assert_eq!(ResultAction::from_code(code), Ok(*action));
        }
    }

    #[test]
    fn ready_selected_result_offers_every_action() {
        // Ready, selected, has previous, can reroll, not busy.
        let actions = ResultActions::new(ResultStatus::Ready, true, true, true, false);
        for action in ALL_ACTIONS {
            assert!(actions.available(action));
            assert_eq!(actions.disabled_reason(action), None);
            assert_eq!(actions.require(action), Ok(()));
        }
        assert_eq!(actions.ordered_actions(), ALL_ACTIONS);
    }

    #[test]
    fn availability_by_status() {
        // Pending, selected, has previous, can reroll, not busy.
        let pending = ResultActions::new(ResultStatus::Pending, true, true, true, false);
        assert!(!pending.available(ResultAction::Insert));
        assert!(!pending.available(ResultAction::Compare));
        assert!(!pending.available(ResultAction::Reroll));
        assert!(!pending.available(ResultAction::SaveAs));
        assert!(pending.available(ResultAction::Discard));

        // Failed, selected, no previous, can reroll, not busy.
        let failed = ResultActions::new(ResultStatus::Failed, true, false, true, false);
        assert!(!failed.available(ResultAction::Insert));
        assert!(!failed.available(ResultAction::Compare));
        assert!(failed.available(ResultAction::Reroll));
        assert!(!failed.available(ResultAction::SaveAs));
        assert!(failed.available(ResultAction::Discard));

        // Discarded, selected, has previous, can reroll, not busy.
        let discarded = ResultActions::new(ResultStatus::Discarded, true, true, true, false);
        for action in ALL_ACTIONS {
            assert!(!discarded.available(action));
        }
        assert!(discarded.ordered_actions().is_empty());
        assert_eq!(discarded.primary_action(), None);
    }

    #[test]
    fn disabled_reasons_follow_status() {
        let pending = ResultActions::new(ResultStatus::Pending, true, true, true, false);
        assert_eq!(
            pending.disabled_reason(ResultAction::Insert),
            Some(DisabledReason::NotReady)
        );
        assert_eq!(
            pending.disabled_reason(ResultAction::Compare),
            Some(DisabledReason::NotReady)
        );
        assert_eq!(
            pending.disabled_reason(ResultAction::Reroll),
            Some(DisabledReason::NotReady)
        );
        assert_eq!(
            pending.disabled_reason(ResultAction::SaveAs),
            Some(DisabledReason::NotReady)
        );
        assert_eq!(pending.disabled_reason(ResultAction::Discard), None);

        let failed = ResultActions::new(ResultStatus::Failed, true, true, true, false);
        assert_eq!(
            failed.disabled_reason(ResultAction::Insert),
            Some(DisabledReason::ResultFailed)
        );
        assert_eq!(
            failed.disabled_reason(ResultAction::Compare),
            Some(DisabledReason::ResultFailed)
        );
        assert_eq!(
            failed.disabled_reason(ResultAction::SaveAs),
            Some(DisabledReason::ResultFailed)
        );
        assert_eq!(failed.disabled_reason(ResultAction::Reroll), None);
        assert_eq!(failed.disabled_reason(ResultAction::Discard), None);

        let discarded = ResultActions::new(ResultStatus::Discarded, true, true, true, false);
        for action in ALL_ACTIONS {
            assert_eq!(
                discarded.disabled_reason(action),
                Some(DisabledReason::ResultDiscarded)
            );
        }
    }

    #[test]
    fn compare_requires_selection_and_previous() {
        // Ready, not selected, has previous, can reroll, not busy.
        let not_selected = ResultActions::new(ResultStatus::Ready, false, true, true, false);
        assert_eq!(
            not_selected.disabled_reason(ResultAction::Compare),
            Some(DisabledReason::NotSelected)
        );
        assert!(!not_selected.available(ResultAction::Compare));
        // The other actions do not depend on the selection.
        assert!(not_selected.available(ResultAction::Insert));
        assert!(not_selected.available(ResultAction::Reroll));
        assert!(not_selected.available(ResultAction::SaveAs));
        assert!(not_selected.available(ResultAction::Discard));

        // Ready, selected, no previous, can reroll, not busy.
        let no_previous = ResultActions::new(ResultStatus::Ready, true, false, true, false);
        assert_eq!(
            no_previous.disabled_reason(ResultAction::Compare),
            Some(DisabledReason::NoPrevious)
        );
        assert!(!no_previous.available(ResultAction::Compare));

        // Ready, not selected and no previous: selection is reported first.
        let neither = ResultActions::new(ResultStatus::Ready, false, false, true, false);
        assert_eq!(
            neither.disabled_reason(ResultAction::Compare),
            Some(DisabledReason::NotSelected)
        );

        // Ready, selected, has previous: compare is available.
        let both = ResultActions::new(ResultStatus::Ready, true, true, true, false);
        assert_eq!(both.disabled_reason(ResultAction::Compare), None);
        assert!(both.available(ResultAction::Compare));
    }

    #[test]
    fn ordering_and_primary_action() {
        // Every action available.
        let ready = ResultActions::new(ResultStatus::Ready, true, true, true, false);
        assert_eq!(
            ready.ordered_actions(),
            [
                ResultAction::Insert,
                ResultAction::Compare,
                ResultAction::Reroll,
                ResultAction::SaveAs,
                ResultAction::Discard,
            ]
        );
        assert_eq!(ready.primary_action(), Some(ResultAction::Insert));

        // Failed with reroll: reroll leads.
        let failed = ResultActions::new(ResultStatus::Failed, false, false, true, false);
        assert_eq!(
            failed.ordered_actions(),
            [ResultAction::Reroll, ResultAction::Discard]
        );
        assert_eq!(failed.primary_action(), Some(ResultAction::Reroll));

        // Pending: only discard.
        let pending = ResultActions::new(ResultStatus::Pending, false, false, false, false);
        assert_eq!(pending.ordered_actions(), [ResultAction::Discard]);
        assert_eq!(pending.primary_action(), Some(ResultAction::Discard));

        // Discarded: nothing.
        let discarded = ResultActions::new(ResultStatus::Discarded, true, true, true, false);
        assert!(discarded.ordered_actions().is_empty());
        assert_eq!(discarded.primary_action(), None);

        // Ready, not selected, no previous, no reroll: insert leads and
        // reroll is gone from the bar.
        let partial = ResultActions::new(ResultStatus::Ready, false, false, false, false);
        assert_eq!(
            partial.ordered_actions(),
            [ResultAction::Insert, ResultAction::SaveAs, ResultAction::Discard]
        );
        assert_eq!(partial.primary_action(), Some(ResultAction::Insert));
    }

    #[test]
    fn busy_disables_reroll_only() {
        // Ready, selected, has previous, can reroll, busy.
        let busy = ResultActions::new(ResultStatus::Ready, true, true, true, true);
        assert!(!busy.available(ResultAction::Reroll));
        assert_eq!(
            busy.disabled_reason(ResultAction::Reroll),
            Some(DisabledReason::Busy)
        );
        assert_eq!(
            busy.require(ResultAction::Reroll),
            Err(ResultActionError::Unavailable(DisabledReason::Busy))
        );
        // The local actions stay available while a generation runs.
        assert!(busy.available(ResultAction::Insert));
        assert!(busy.available(ResultAction::Compare));
        assert!(busy.available(ResultAction::SaveAs));
        assert!(busy.available(ResultAction::Discard));
        assert_eq!(busy.primary_action(), Some(ResultAction::Insert));

        // Failed, selected, has previous, can reroll, busy.
        let failed_busy = ResultActions::new(ResultStatus::Failed, true, true, true, true);
        assert_eq!(
            failed_busy.disabled_reason(ResultAction::Reroll),
            Some(DisabledReason::Busy)
        );
        assert_eq!(
            failed_busy.ordered_actions(),
            [ResultAction::Discard]
        );
        assert_eq!(failed_busy.primary_action(), Some(ResultAction::Discard));
    }

    #[test]
    fn reroll_requires_capability() {
        // Ready, selected, has previous, cannot reroll, not busy.
        let ready = ResultActions::new(ResultStatus::Ready, true, true, false, false);
        assert_eq!(
            ready.disabled_reason(ResultAction::Reroll),
            Some(DisabledReason::RerollUnavailable)
        );
        // The capability is reported before the transient busy state.
        let ready_busy = ResultActions::new(ResultStatus::Ready, true, true, false, true);
        assert_eq!(
            ready_busy.disabled_reason(ResultAction::Reroll),
            Some(DisabledReason::RerollUnavailable)
        );

        // Failed, cannot reroll: only discard remains.
        let failed = ResultActions::new(ResultStatus::Failed, false, false, false, false);
        assert_eq!(
            failed.disabled_reason(ResultAction::Reroll),
            Some(DisabledReason::RerollUnavailable)
        );
        assert_eq!(failed.ordered_actions(), [ResultAction::Discard]);

        // A discarded result reports the status before the capability.
        let discarded = ResultActions::new(ResultStatus::Discarded, false, false, false, false);
        assert_eq!(
            discarded.disabled_reason(ResultAction::Reroll),
            Some(DisabledReason::ResultDiscarded)
        );
    }

    #[test]
    fn hover_show_and_hide() {
        let ready = ResultActions::new(ResultStatus::Ready, true, true, true, false);
        let mut hover = HoverState::new();
        assert!(!hover.is_visible());
        assert_eq!(hover.focus_index(), None);
        assert_eq!(hover.focused(&ready), None);
        assert_eq!(hover.confirm(&ready), None);
        assert_eq!(hover.move_left(&ready), None);
        assert_eq!(hover.move_right(&ready), None);

        assert!(hover.show(&ready));
        assert!(hover.is_visible());
        assert_eq!(hover.focus_index(), Some(0));
        assert_eq!(hover.focused(&ready), Some(ResultAction::Insert));

        hover.escape();
        assert!(!hover.is_visible());
        assert_eq!(hover.focus_index(), None);
        assert_eq!(hover.confirm(&ready), None);

        assert!(hover.show(&ready));
        hover.hide();
        assert!(!hover.is_visible());
        assert_eq!(hover.focus_index(), None);

        // The default state matches a newly built state.
        assert_eq!(HoverState::default(), HoverState::new());

        // A result with no available action never shows the bar.
        let discarded = ResultActions::new(ResultStatus::Discarded, true, true, true, false);
        assert!(!hover.show(&discarded));
        assert!(!hover.is_visible());
        assert_eq!(hover.focus_index(), None);
    }

    #[test]
    fn keyboard_left_right_wrap() {
        let ready = ResultActions::new(ResultStatus::Ready, true, true, true, false);
        let mut hover = HoverState::new();
        assert!(hover.show(&ready));

        // Right walks forward over all five actions and wraps to the first.
        assert_eq!(hover.move_right(&ready), Some(ResultAction::Compare));
        assert_eq!(hover.focus_index(), Some(1));
        assert_eq!(hover.move_right(&ready), Some(ResultAction::Reroll));
        assert_eq!(hover.move_right(&ready), Some(ResultAction::SaveAs));
        assert_eq!(hover.move_right(&ready), Some(ResultAction::Discard));
        assert_eq!(hover.focus_index(), Some(4));
        assert_eq!(hover.move_right(&ready), Some(ResultAction::Insert));
        assert_eq!(hover.focus_index(), Some(0));

        // Left walks backward and wraps to the last.
        assert_eq!(hover.move_left(&ready), Some(ResultAction::Discard));
        assert_eq!(hover.focus_index(), Some(4));
        assert_eq!(hover.move_left(&ready), Some(ResultAction::SaveAs));
        assert_eq!(hover.move_left(&ready), Some(ResultAction::Reroll));
        assert_eq!(hover.move_left(&ready), Some(ResultAction::Compare));
        assert_eq!(hover.move_left(&ready), Some(ResultAction::Insert));
        assert_eq!(hover.focus_index(), Some(0));
        assert_eq!(hover.move_left(&ready), Some(ResultAction::Discard));
    }

    #[test]
    fn keyboard_enter_and_escape() {
        let ready = ResultActions::new(ResultStatus::Ready, true, true, true, false);
        let mut hover = HoverState::new();
        assert!(hover.show(&ready));

        // Enter returns the focused action without moving or hiding.
        assert_eq!(hover.confirm(&ready), Some(ResultAction::Insert));
        assert_eq!(hover.move_right(&ready), Some(ResultAction::Compare));
        assert_eq!(hover.confirm(&ready), Some(ResultAction::Compare));
        assert!(hover.is_visible());

        // Escape hides and clears the focus; navigation then does nothing.
        hover.escape();
        assert!(!hover.is_visible());
        assert_eq!(hover.focus_index(), None);
        assert_eq!(hover.confirm(&ready), None);
        assert_eq!(hover.move_left(&ready), None);
        assert_eq!(hover.move_right(&ready), None);

        // Showing again focuses the primary action again.
        assert!(hover.show(&ready));
        assert_eq!(hover.confirm(&ready), Some(ResultAction::Insert));
    }

    #[test]
    fn hover_wraps_over_available_actions_only() {
        // Ready, not selected, no previous, no reroll, not busy: the bar
        // holds Insert, SaveAs and Discard.
        let actions = ResultActions::new(ResultStatus::Ready, false, false, false, false);
        let mut hover = HoverState::new();
        assert!(hover.show(&actions));
        assert_eq!(hover.focused(&actions), Some(ResultAction::Insert));
        assert_eq!(hover.move_right(&actions), Some(ResultAction::SaveAs));
        assert_eq!(hover.focus_index(), Some(1));
        assert_eq!(hover.move_right(&actions), Some(ResultAction::Discard));
        assert_eq!(hover.focus_index(), Some(2));
        assert_eq!(hover.move_right(&actions), Some(ResultAction::Insert));
        assert_eq!(hover.move_left(&actions), Some(ResultAction::Discard));
        assert_eq!(hover.confirm(&actions), Some(ResultAction::Discard));

        // Failed with reroll: the bar holds Reroll and Discard.
        let failed = ResultActions::new(ResultStatus::Failed, true, true, true, false);
        assert!(hover.show(&failed));
        assert_eq!(hover.focus_index(), Some(0));
        assert_eq!(hover.focused(&failed), Some(ResultAction::Reroll));
        assert_eq!(hover.move_right(&failed), Some(ResultAction::Discard));
        assert_eq!(hover.move_right(&failed), Some(ResultAction::Reroll));
        assert_eq!(hover.move_left(&failed), Some(ResultAction::Discard));
        assert_eq!(hover.confirm(&failed), Some(ResultAction::Discard));

        // A single action bar wraps onto itself.
        let pending = ResultActions::new(ResultStatus::Pending, false, false, false, false);
        assert!(hover.show(&pending));
        assert_eq!(hover.move_left(&pending), Some(ResultAction::Discard));
        assert_eq!(hover.move_right(&pending), Some(ResultAction::Discard));
        assert_eq!(hover.focus_index(), Some(0));
    }

    #[test]
    fn hover_recovers_when_available_actions_change() {
        let ready = ResultActions::new(ResultStatus::Ready, true, true, true, false);
        let pending = ResultActions::new(ResultStatus::Pending, false, false, false, false);
        let mut hover = HoverState::new();
        assert!(hover.show(&ready));
        assert_eq!(hover.focus_index(), Some(0));

        // Move the focus to the last action (Discard).
        assert_eq!(hover.move_left(&ready), Some(ResultAction::Discard));
        assert_eq!(hover.focus_index(), Some(4));

        // The card becomes pending, where only Discard remains.
        assert_eq!(hover.move_right(&pending), Some(ResultAction::Discard));
        assert_eq!(hover.focus_index(), Some(0));
        assert_eq!(hover.confirm(&pending), Some(ResultAction::Discard));

        // The card becomes discarded: the focus is cleared and navigation
        // reports nothing instead of leaving a stale index behind.
        let discarded = ResultActions::new(ResultStatus::Discarded, true, true, true, false);
        assert_eq!(hover.move_right(&discarded), None);
        assert_eq!(hover.focus_index(), None);
        assert_eq!(hover.confirm(&discarded), None);
    }

    #[test]
    fn unknown_codes_are_refused() {
        assert_eq!(
            ResultStatus::from_code(""),
            Err(ResultActionError::UnknownStatus)
        );
        assert_eq!(
            ResultStatus::from_code("READY"),
            Err(ResultActionError::UnknownStatus)
        );
        assert_eq!(
            ResultStatus::from_code("done"),
            Err(ResultActionError::UnknownStatus)
        );
        assert_eq!(
            ResultStatus::from_code(" ready"),
            Err(ResultActionError::UnknownStatus)
        );
        assert_eq!(
            ResultAction::from_code(""),
            Err(ResultActionError::UnknownAction)
        );
        assert_eq!(
            ResultAction::from_code("save-as"),
            Err(ResultActionError::UnknownAction)
        );
        assert_eq!(
            ResultAction::from_code("insert "),
            Err(ResultActionError::UnknownAction)
        );
        // Known codes round-trip.
        assert_eq!(ResultStatus::from_code("ready"), Ok(ResultStatus::Ready));
        assert_eq!(ResultAction::from_code("save_as"), Ok(ResultAction::SaveAs));
    }

    #[test]
    fn require_refuses_unavailable_action() {
        let pending = ResultActions::new(ResultStatus::Pending, true, true, true, false);
        assert_eq!(
            pending.require(ResultAction::Insert),
            Err(ResultActionError::Unavailable(DisabledReason::NotReady))
        );
        assert_eq!(
            pending.require(ResultAction::Reroll),
            Err(ResultActionError::Unavailable(DisabledReason::NotReady))
        );
        assert_eq!(pending.require(ResultAction::Discard), Ok(()));

        let ready = ResultActions::new(ResultStatus::Ready, false, false, true, false);
        assert_eq!(
            ready.require(ResultAction::Compare),
            Err(ResultActionError::Unavailable(DisabledReason::NotSelected))
        );
        assert_eq!(ready.require(ResultAction::Insert), Ok(()));
    }

    #[test]
    fn reason_and_error_codes_are_unique() {
        assert_eq!(ALL_REASONS.len(), 7);
        for (index, reason) in ALL_REASONS.iter().enumerate() {
            let code = reason.code();
            assert!(!code.is_empty());
            for other in ALL_REASONS.iter().skip(index + 1) {
                assert_ne!(code, other.code());
            }
        }

        let errors = [
            ResultActionError::UnknownStatus,
            ResultActionError::UnknownAction,
            ResultActionError::Unavailable(DisabledReason::Busy),
        ];
        for (index, error) in errors.iter().enumerate() {
            let code = error.code();
            assert!(!code.is_empty());
            for other in errors.iter().skip(index + 1) {
                assert_ne!(code, other.code());
            }
        }
        assert_eq!(ResultActionError::UnknownStatus.code(), "unknown_status");
        assert_eq!(ResultActionError::UnknownAction.code(), "unknown_action");
        // Every unavailable reason shares the single unavailable code.
        assert_eq!(
            ResultActionError::Unavailable(DisabledReason::Busy).code(),
            "action_unavailable"
        );
        assert_eq!(
            ResultActionError::Unavailable(DisabledReason::NotReady).code(),
            "action_unavailable"
        );
    }

    #[test]
    fn error_display_and_error_trait() {
        fn assert_error<E: std::error::Error>(_error: &E) {}

        assert_eq!(
            ResultActionError::UnknownStatus.to_string(),
            "unknown result status code"
        );
        assert_eq!(
            ResultActionError::UnknownAction.to_string(),
            "unknown result action code"
        );
        assert_eq!(
            ResultActionError::Unavailable(DisabledReason::Busy).to_string(),
            "action unavailable: a generation is already running"
        );
        assert_eq!(
            ResultActionError::Unavailable(DisabledReason::NotSelected).to_string(),
            "action unavailable: the result is not selected"
        );
        assert_eq!(DisabledReason::NotReady.to_string(), "the result is still pending");
        assert_eq!(
            DisabledReason::NoPrevious.to_string(),
            "there is no previous result to compare with"
        );

        let error = ResultActionError::Unavailable(DisabledReason::RerollUnavailable);
        assert_error(&error);
        let boxed: Box<dyn std::error::Error> = Box::new(error);
        assert!(boxed.to_string().contains("cannot be rerolled"));
    }

    #[test]
    fn no_panic_on_every_flag_combination() {
        for status in ALL_STATUSES {
            for mask in 0u8..16 {
                let actions = ResultActions::new(
                    status,
                    (mask & 1) != 0,
                    (mask & 2) != 0,
                    (mask & 4) != 0,
                    (mask & 8) != 0,
                );
                let ordered = actions.ordered_actions();
                assert!(ordered.len() <= MAX_ACTIONS);

                // The list is in bar order and holds available actions only.
                let mut previous: Option<usize> = None;
                for action in &ordered {
                    assert!(actions.available(*action));
                    assert_eq!(actions.disabled_reason(*action), None);
                    assert_eq!(actions.require(*action), Ok(()));
                    let position = ALL_ACTIONS
                        .iter()
                        .position(|candidate| candidate == action)
                        .unwrap_or(MAX_ACTIONS);
                    assert!(position < MAX_ACTIONS);
                    if let Some(before) = previous {
                        assert!(position > before);
                    }
                    previous = Some(position);
                }

                // The primary action is the first available action.
                match actions.primary_action() {
                    Some(primary) => {
                        assert_eq!(ordered.first().copied(), Some(primary));
                        assert!(actions.available(primary));
                    }
                    None => assert!(ordered.is_empty()),
                }

                // Every action has a stable reason or none.
                for action in ALL_ACTIONS {
                    if let Some(reason) = actions.disabled_reason(action) {
                        assert!(!actions.available(action));
                        assert!(!reason.code().is_empty());
                    }
                }

                // The hover state never leaves the current action list.
                let mut hover = HoverState::new();
                let shown = hover.show(&actions);
                assert_eq!(shown, !ordered.is_empty());
                if shown {
                    for _ in 0..(2 * MAX_ACTIONS + 3) {
                        let forward = hover.move_right(&actions);
                        assert!(forward.is_some());
                        if let Some(index) = hover.focus_index() {
                            assert!(index < ordered.len());
                        }
                        let backward = hover.move_left(&actions);
                        assert!(backward.is_some());
                        if let Some(index) = hover.focus_index() {
                            assert!(index < ordered.len());
                        }
                        assert_eq!(hover.confirm(&actions), hover.focused(&actions));
                    }
                } else {
                    assert_eq!(hover.focus_index(), None);
                    assert_eq!(hover.confirm(&actions), None);
                    assert_eq!(hover.move_left(&actions), None);
                    assert_eq!(hover.move_right(&actions), None);
                }
                hover.escape();
                assert!(!hover.is_visible());
            }
        }
    }
}
