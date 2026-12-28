//! The unsaved changes guard (E172): what happens when a document or the
//! whole window is closed while there are unsaved changes.
//!
//! The editor already has a generic modal dialog template (`dialog_model.rs`)
//! and the closing code (`documents.rs`, `system_quit.rs`, `recovery.rs`).
//! This module is only the decision layer on top of them. It answers, in pure
//! logic, whether a close has to be guarded at all, offers the three choices
//! Save, Discard and Cancel, maps a choice to the resulting close action,
//! refuses a save that failed so the prompt stays open, and keeps a small
//! explicit state machine for the prompt so that a repeated request never
//! opens a second dialog and an illegal transition changes nothing.
//!
//! It draws nothing, saves nothing and reads nothing. The host builds the
//! interface from the data here (the ordered choices, the initial focus, the
//! key mapping and the bounded title and detail) and performs the actual save;
//! this module only decides and reports.
//!
//! Everything is pure logic: no interface, no file system, no environment, no
//! process, no clock, no threads and no network, so the module compiles for
//! wasm32 and its rules are tested without a running app. It never echoes the
//! caller's text: a title or a detail is cut at a character boundary to its
//! bound, and the errors carry fixed English messages that never repeat the
//! value the caller passed.

#![allow(dead_code)]

use std::fmt;

/// The most characters a prompt keeps for its title. A longer title is cut at
/// a character boundary, never in the middle of a multibyte character.
pub const MAX_TITLE_CHARS: usize = 80;

/// The most characters a prompt keeps for its detail text.
pub const MAX_DETAIL_CHARS: usize = 2000;

/// The choice that takes the initial focus: the safe option, Cancel. Moving
/// the focus forward from it lands on Save, never on the destructive Discard.
pub const INITIAL_FOCUS: Choice = Choice::Cancel;

/// The order focus moves through: the safe Cancel first, then Save, then the
/// destructive Discard last. A forward step from the initial focus therefore
/// never lands on the destructive option by default.
const FOCUS_ORDER: [Choice; 3] = [Choice::Cancel, Choice::Save, Choice::Discard];

/// A close that can be interrupted by unsaved changes. Each has a stable
/// snake_case [`Trigger::id`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Trigger {
    /// Closing one document (File > Close, its tab).
    CloseDocument,
    /// Closing one window of a drawing (Window > Close).
    CloseWindow,
    /// Quitting the whole application (File > Exit, the system quit).
    QuitApplication,
    /// Opening another document while one has unsaved changes.
    OpenDocument,
    /// Creating another document while one has unsaved changes.
    NewDocument,
}

impl Trigger {
    /// Every trigger, in a fixed order, for a table or a test.
    pub const ALL: [Trigger; 5] = [
        Trigger::CloseDocument,
        Trigger::CloseWindow,
        Trigger::QuitApplication,
        Trigger::OpenDocument,
        Trigger::NewDocument,
    ];

    /// The trigger as a stable snake_case id.
    pub fn id(self) -> &'static str {
        match self {
            Trigger::CloseDocument => "close_document",
            Trigger::CloseWindow => "close_window",
            Trigger::QuitApplication => "quit_application",
            Trigger::OpenDocument => "open_document",
            Trigger::NewDocument => "new_document",
        }
    }

    /// The trigger for a stable id, or `None` for an unknown id.
    pub fn from_id(id: &str) -> Option<Trigger> {
        Trigger::ALL.iter().copied().find(|trigger| trigger.id() == id)
    }
}

/// The decision for one close request: whether the guard has to raise a
/// prompt at all. A clean document is never guarded; a crash recovery must not
/// raise a second prompt.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum GuardDecision {
    /// There are no unsaved changes: the close goes ahead at once.
    Proceed,
    /// There are unsaved changes: raise the prompt for this trigger.
    Prompt { trigger: Trigger },
    /// A crash recovery is in progress: no second prompt is raised, the
    /// recovery path is left to itself.
    RecoveryNoPrompt,
}

impl GuardDecision {
    /// The decision as a stable snake_case code.
    pub fn code(self) -> &'static str {
        match self {
            GuardDecision::Proceed => "proceed",
            GuardDecision::Prompt { .. } => "prompt",
            GuardDecision::RecoveryNoPrompt => "recovery_no_prompt",
        }
    }

    /// Whether the decision raises a prompt.
    pub fn raises_prompt(self) -> bool {
        matches!(self, GuardDecision::Prompt { .. })
    }

    /// The trigger of a prompt decision, or `None` for the other decisions.
    pub fn trigger(self) -> Option<Trigger> {
        match self {
            GuardDecision::Prompt { trigger } => Some(trigger),
            GuardDecision::Proceed | GuardDecision::RecoveryNoPrompt => None,
        }
    }
}

/// Decide whether a close has to be guarded.
///
/// A crash recovery never raises a prompt (its own flow already dealt with the
/// recovered drawing), reported as [`GuardDecision::RecoveryNoPrompt`]. A
/// clean document is never guarded, reported as [`GuardDecision::Proceed`].
/// Only unsaved changes outside a recovery raise [`GuardDecision::Prompt`],
/// the same way for every trigger.
pub fn decide(
    has_unsaved: bool,
    trigger: Trigger,
    crash_recovery: bool,
) -> GuardDecision {
    if crash_recovery {
        return GuardDecision::RecoveryNoPrompt;
    }
    if !has_unsaved {
        return GuardDecision::Proceed;
    }
    GuardDecision::Prompt { trigger }
}

/// One of the three answers to the prompt. Each has a stable snake_case
/// [`Choice::id`], an i18n [`Choice::label_key`] and a resulting
/// [`Choice::action`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Choice {
    /// Save the document, then go on with the close.
    Save,
    /// Close without saving, dropping the changes.
    Discard,
    /// Abort the close and keep the document open.
    Cancel,
}

impl Choice {
    /// Every choice, in button order, for a table or a test.
    pub const ALL: [Choice; 3] = [Choice::Save, Choice::Discard, Choice::Cancel];

    /// The choice as a stable snake_case id.
    pub fn id(self) -> &'static str {
        match self {
            Choice::Save => "save",
            Choice::Discard => "discard",
            Choice::Cancel => "cancel",
        }
    }

    /// The i18n key of the choice's label. The string table entry is added by
    /// the later language pack work; this module only names the key.
    pub fn label_key(self) -> &'static str {
        match self {
            Choice::Save => "dialog.save_changes_save",
            Choice::Discard => "dialog.save_changes_discard",
            Choice::Cancel => "dialog.save_changes_cancel",
        }
    }

    /// The choice for a stable id, or `None` for an unknown id.
    pub fn from_id(id: &str) -> Option<Choice> {
        Choice::ALL.iter().copied().find(|choice| choice.id() == id)
    }

    /// Whether the choice destroys the changes: only Discard does.
    pub fn is_destructive(self) -> bool {
        matches!(self, Choice::Discard)
    }

    /// The close action the choice asks for. Save asks to proceed after a
    /// successful save, Discard to proceed without saving, Cancel to abort.
    pub fn action(self) -> CloseAction {
        match self {
            Choice::Save => CloseAction::ProceedAfterSave,
            Choice::Discard => CloseAction::ProceedWithoutSaving,
            Choice::Cancel => CloseAction::Abort,
        }
    }
}

/// What the guard tells the host to do with the close once the prompt is
/// answered.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CloseAction {
    /// The document was saved: proceed with the close.
    ProceedAfterSave,
    /// The changes were dropped on purpose: proceed with the close.
    ProceedWithoutSaving,
    /// Abort the close and keep the document open.
    Abort,
}

impl CloseAction {
    /// The action as a stable snake_case code.
    pub fn code(self) -> &'static str {
        match self {
            CloseAction::ProceedAfterSave => "proceed_after_save",
            CloseAction::ProceedWithoutSaving => "proceed_without_saving",
            CloseAction::Abort => "abort",
        }
    }

    /// Whether the action lets the close go ahead.
    pub fn proceeds(self) -> bool {
        matches!(
            self,
            CloseAction::ProceedAfterSave | CloseAction::ProceedWithoutSaving
        )
    }
}

/// A key the prompt understands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PromptKey {
    /// Escape: always the Cancel choice.
    Escape,
    /// Enter: activate the focused choice.
    Enter,
}

/// The fixed key mapping, exposed as data so the host does not re-derive it.
/// Escape always resolves to Cancel; Enter activates whatever holds the focus.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeyMap {
    /// The choice Escape resolves to: always Cancel.
    pub escape: Choice,
}

impl KeyMap {
    /// The default mapping: Escape is Cancel.
    pub const DEFAULT: KeyMap = KeyMap {
        escape: Choice::Cancel,
    };

    /// The choice a key resolves to, given the focused choice. Escape is
    /// always the mapping's escape choice; Enter activates the focus.
    pub fn resolve(self, key: PromptKey, focused: Choice) -> Option<Choice> {
        match key {
            PromptKey::Escape => Some(self.escape),
            PromptKey::Enter => Some(focused),
        }
    }
}

/// The immutable prompt a close raises: a bounded title and detail, the
/// ordered choices, the initial focus and the key mapping. Built through
/// [`Prompt::new`] so the bounds and the safe focus always hold.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Prompt {
    trigger: Trigger,
    title: String,
    detail: String,
    choices: Vec<Choice>,
    initial_focus: Choice,
    key_map: KeyMap,
}

impl Prompt {
    /// Build a prompt for `trigger`. The title and detail are cut to
    /// [`MAX_TITLE_CHARS`] and [`MAX_DETAIL_CHARS`] at a character boundary;
    /// a title or detail that contains a control character is refused with
    /// [`GuardError::TextHasControlChars`], without echoing the value.
    pub fn new(trigger: Trigger, title: &str, detail: &str) -> Result<Prompt, GuardError> {
        if has_control(title) || has_control(detail) {
            return Err(GuardError::TextHasControlChars);
        }
        Ok(Prompt {
            trigger,
            title: clip_chars(title, MAX_TITLE_CHARS),
            detail: clip_chars(detail, MAX_DETAIL_CHARS),
            choices: Choice::ALL.to_vec(),
            initial_focus: INITIAL_FOCUS,
            key_map: KeyMap::DEFAULT,
        })
    }

    /// The trigger this prompt is for.
    pub fn trigger(&self) -> Trigger {
        self.trigger
    }

    /// The bounded title.
    pub fn title(&self) -> &str {
        &self.title
    }

    /// The bounded detail.
    pub fn detail(&self) -> &str {
        &self.detail
    }

    /// The ordered choices: Save, Discard, Cancel.
    pub fn choices(&self) -> &[Choice] {
        &self.choices
    }

    /// The choice that takes the initial focus: the safe Cancel.
    pub fn initial_focus(&self) -> Choice {
        self.initial_focus
    }

    /// The fixed key mapping.
    pub fn key_map(&self) -> KeyMap {
        self.key_map
    }

    /// The choice Escape resolves to: always Cancel.
    pub fn escape_choice(&self) -> Choice {
        self.key_map.escape
    }

    /// The choice a key resolves to, given the focused choice.
    pub fn key_choice(&self, key: PromptKey, focused: Choice) -> Option<Choice> {
        self.key_map.resolve(key, focused)
    }

    /// Whether `choice` destroys the changes.
    pub fn is_destructive(&self, choice: Choice) -> bool {
        choice.is_destructive()
    }

    /// The choice that takes focus after moving forward from `current`, in
    /// the fixed focus order, wrapping around. A `current` outside the order
    /// starts at the first one.
    pub fn focus_next(&self, current: Choice) -> Choice {
        focus_step(current, true)
    }

    /// The choice that takes focus after moving backward from `current`.
    pub fn focus_prev(&self, current: Choice) -> Choice {
        focus_step(current, false)
    }
}

/// The explicit state of the guard: idle, prompting, resolving, or done.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum GuardState {
    /// No prompt is open.
    #[default]
    Idle,
    /// A prompt is open for this trigger.
    Prompting { trigger: Trigger },
    /// A choice was made and the guard is resolving it (saving, for Save).
    Resolving { trigger: Trigger, choice: Choice },
    /// A terminal outcome was reached; the host may reset to idle.
    Done { action: CloseAction },
}

impl GuardState {
    /// The state as a stable snake_case code.
    pub fn code(self) -> &'static str {
        match self {
            GuardState::Idle => "idle",
            GuardState::Prompting { .. } => "prompting",
            GuardState::Resolving { .. } => "resolving",
            GuardState::Done { .. } => "done",
        }
    }

    /// Whether this is a terminal state.
    pub fn is_terminal(self) -> bool {
        matches!(self, GuardState::Done { .. })
    }
}

/// The result of resolving a choice.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ResolveStep {
    /// A terminal close action was reached.
    Done(CloseAction),
    /// The save step failed: the prompt stays open so the user can retry or
    /// cancel.
    SaveFailed,
}

/// The prompt lifecycle state machine. It holds at most one prompt at a time
/// and refuses every illegal transition with a typed [`GuardError`], leaving
/// the state unchanged.
#[derive(Debug, Default)]
pub struct UnsavedChangesGuard {
    state: GuardState,
    prompt: Option<Prompt>,
}

impl UnsavedChangesGuard {
    /// A guard with no prompt open.
    pub fn new() -> Self {
        UnsavedChangesGuard::default()
    }

    /// The current state.
    pub fn state(&self) -> GuardState {
        self.state
    }

    /// The open prompt, if any.
    pub fn prompt(&self) -> Option<&Prompt> {
        self.prompt.as_ref()
    }

    /// Open the prompt for `trigger`. While a prompt for the same trigger is
    /// already open this returns that same prompt without opening a second
    /// one; a prompt for another trigger is refused with
    /// [`GuardError::PromptAlreadyOpen`]. When a prompt is being resolved or
    /// has been answered the request is refused. A title or detail with a
    /// control character is refused before any state change.
    pub fn ask(
        &mut self,
        trigger: Trigger,
        title: &str,
        detail: &str,
    ) -> Result<Prompt, GuardError> {
        let state = self.state;
        match state {
            GuardState::Idle => {
                let prompt = Prompt::new(trigger, title, detail)?;
                self.prompt = Some(prompt.clone());
                self.state = GuardState::Prompting { trigger };
                Ok(prompt)
            }
            GuardState::Prompting { trigger: open } if open == trigger => {
                if let Some(prompt) = self.prompt.clone() {
                    Ok(prompt)
                } else {
                    let prompt = Prompt::new(trigger, title, detail)?;
                    self.prompt = Some(prompt.clone());
                    Ok(prompt)
                }
            }
            GuardState::Prompting { .. } => Err(GuardError::PromptAlreadyOpen),
            GuardState::Resolving { .. } => Err(GuardError::AlreadyResolving),
            GuardState::Done { .. } => Err(GuardError::AlreadyResolved),
        }
    }

    /// Answer the open prompt with `choice`, moving to the resolving state.
    /// Refused with [`GuardError::NotPrompting`] when no prompt is open,
    /// [`GuardError::AlreadyResolving`] while already resolving, or
    /// [`GuardError::AlreadyResolved`] once answered.
    pub fn choose(&mut self, choice: Choice) -> Result<(), GuardError> {
        let state = self.state;
        match state {
            GuardState::Prompting { trigger } => {
                self.state = GuardState::Resolving { trigger, choice };
                Ok(())
            }
            GuardState::Idle => Err(GuardError::NotPrompting),
            GuardState::Resolving { .. } => Err(GuardError::AlreadyResolving),
            GuardState::Done { .. } => Err(GuardError::AlreadyResolved),
        }
    }

    /// Resolve the choice made while resolving. For Save the save step's
    /// result matters: a failure keeps the prompt open ([`ResolveStep::SaveFailed`])
    /// so the user can retry or cancel, while a success proceeds. Discard and
    /// Cancel always reach a terminal action. Refused with
    /// [`GuardError::NotResolving`] when not resolving and
    /// [`GuardError::AlreadyResolved`] once answered.
    pub fn resolve(&mut self, save_succeeded: bool) -> Result<ResolveStep, GuardError> {
        let state = self.state;
        match state {
            GuardState::Resolving { trigger, choice } => match choice {
                Choice::Save => {
                    if save_succeeded {
                        let action = CloseAction::ProceedAfterSave;
                        self.state = GuardState::Done { action };
                        self.prompt = None;
                        Ok(ResolveStep::Done(action))
                    } else {
                        self.state = GuardState::Prompting { trigger };
                        Ok(ResolveStep::SaveFailed)
                    }
                }
                Choice::Discard => {
                    let action = CloseAction::ProceedWithoutSaving;
                    self.state = GuardState::Done { action };
                    self.prompt = None;
                    Ok(ResolveStep::Done(action))
                }
                Choice::Cancel => {
                    let action = CloseAction::Abort;
                    self.state = GuardState::Done { action };
                    self.prompt = None;
                    Ok(ResolveStep::Done(action))
                }
            },
            GuardState::Idle => Err(GuardError::NotResolving),
            GuardState::Prompting { .. } => Err(GuardError::NotResolving),
            GuardState::Done { .. } => Err(GuardError::AlreadyResolved),
        }
    }

    /// Return a finished guard to idle, ready for the next close. Refused with
    /// [`GuardError::NotResolved`] unless a terminal outcome was reached.
    pub fn reset(&mut self) -> Result<(), GuardError> {
        let state = self.state;
        match state {
            GuardState::Done { .. } => {
                self.state = GuardState::Idle;
                self.prompt = None;
                Ok(())
            }
            GuardState::Idle
            | GuardState::Prompting { .. }
            | GuardState::Resolving { .. } => Err(GuardError::NotResolved),
        }
    }
}

/// The typed refusal of the guard. Each variant has a unique stable snake_case
/// [`GuardError::code`], a fixed English [`Display`](std::fmt::Display) that
/// never echoes the caller's text, and [`std::error::Error`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GuardError {
    /// The title or detail contains a control character.
    TextHasControlChars,
    /// A prompt for another trigger is already open.
    PromptAlreadyOpen,
    /// No prompt is open to answer.
    NotPrompting,
    /// A choice was already made and is being resolved.
    AlreadyResolving,
    /// There is no choice being resolved.
    NotResolving,
    /// The prompt was already answered.
    AlreadyResolved,
    /// A finished guard has not reached a terminal outcome yet.
    NotResolved,
}

impl GuardError {
    /// The refusal as a stable snake_case code.
    pub fn code(&self) -> &'static str {
        match self {
            GuardError::TextHasControlChars => "text_has_control_chars",
            GuardError::PromptAlreadyOpen => "prompt_already_open",
            GuardError::NotPrompting => "not_prompting",
            GuardError::AlreadyResolving => "already_resolving",
            GuardError::NotResolving => "not_resolving",
            GuardError::AlreadyResolved => "already_resolved",
            GuardError::NotResolved => "not_resolved",
        }
    }
}

impl fmt::Display for GuardError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let message = match self {
            GuardError::TextHasControlChars => "the prompt text contains control characters",
            GuardError::PromptAlreadyOpen => "another prompt is already open",
            GuardError::NotPrompting => "no prompt is open",
            GuardError::AlreadyResolving => "the prompt is already being resolved",
            GuardError::NotResolving => "the prompt is not being resolved",
            GuardError::AlreadyResolved => "the prompt was already answered",
            GuardError::NotResolved => "the prompt has not reached a terminal outcome",
        };
        f.write_str(message)
    }
}

impl std::error::Error for GuardError {}

/// The first `max_chars` characters of `text`, never splitting a character.
fn clip_chars(text: &str, max_chars: usize) -> String {
    text.chars().take(max_chars).collect()
}

/// Whether `text` contains a control character.
fn has_control(text: &str) -> bool {
    text.chars().any(|c| c.is_control())
}

/// The choice one focus step from `current` in `FOCUS_ORDER`, wrapping around.
/// A `current` outside the order starts at the first (forward) or last
/// (backward) choice.
fn focus_step(current: Choice, forward: bool) -> Choice {
    let count = FOCUS_ORDER.len();
    let index = match FOCUS_ORDER.iter().position(|choice| *choice == current) {
        Some(position) => {
            if forward {
                (position + 1) % count
            } else {
                (position + count - 1) % count
            }
        }
        None => {
            if forward {
                0
            } else {
                count - 1
            }
        }
    };
    FOCUS_ORDER.get(index).copied().unwrap_or(INITIAL_FOCUS)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A guard with a prompt already open for `trigger`.
    fn prompting_guard(trigger: Trigger) -> UnsavedChangesGuard {
        let mut guard = UnsavedChangesGuard::new();
        guard
            .ask(trigger, "Save changes?", "This document has unsaved changes.")
            .expect("a fresh prompt");
        guard
    }

    #[test]
    fn clean_document_is_never_guarded() {
        for trigger in Trigger::ALL {
            let decision = decide(false, trigger, false);
            assert_eq!(decision, GuardDecision::Proceed);
            assert!(!decision.raises_prompt());
            assert_eq!(decision.trigger(), None);
        }
    }

    #[test]
    fn unsaved_document_is_guarded_for_every_trigger() {
        for trigger in Trigger::ALL {
            let decision = decide(true, trigger, false);
            assert_eq!(decision, GuardDecision::Prompt { trigger });
            assert!(decision.raises_prompt());
            assert_eq!(decision.trigger(), Some(trigger));
        }
    }

    #[test]
    fn crash_recovery_raises_no_duplicate_prompt() {
        for trigger in Trigger::ALL {
            for has_unsaved in [false, true] {
                let decision = decide(has_unsaved, trigger, true);
                assert_eq!(decision, GuardDecision::RecoveryNoPrompt);
                assert!(!decision.raises_prompt());
                assert_eq!(decision.trigger(), None);
                assert_ne!(decision, GuardDecision::Prompt { trigger });
            }
        }
    }

    #[test]
    fn every_choice_has_an_id_a_label_and_an_action() {
        assert_eq!(Choice::ALL.len(), 3);
        assert_eq!(Choice::Save.action(), CloseAction::ProceedAfterSave);
        assert_eq!(Choice::Discard.action(), CloseAction::ProceedWithoutSaving);
        assert_eq!(Choice::Cancel.action(), CloseAction::Abort);
        assert!(CloseAction::ProceedAfterSave.proceeds());
        assert!(CloseAction::ProceedWithoutSaving.proceeds());
        assert!(!CloseAction::Abort.proceeds());
        for choice in Choice::ALL {
            assert_eq!(Choice::from_id(choice.id()), Some(choice));
            assert!(choice.label_key().starts_with("dialog."));
            assert!(!choice.label_key().is_empty());
        }
        assert_eq!(Choice::from_id("bogus"), None);
        assert_eq!(Choice::from_id(""), None);
        assert!(Choice::Discard.is_destructive());
        assert!(!Choice::Save.is_destructive());
        assert!(!Choice::Cancel.is_destructive());
    }

    #[test]
    fn a_successful_save_proceeds_after_saving() {
        let mut guard = prompting_guard(Trigger::QuitApplication);
        guard.choose(Choice::Save).expect("choose save");
        let step = guard.resolve(true).expect("resolve save");
        assert_eq!(step, ResolveStep::Done(CloseAction::ProceedAfterSave));
        assert_eq!(
            guard.state(),
            GuardState::Done {
                action: CloseAction::ProceedAfterSave
            }
        );
        assert!(guard.prompt().is_none());
    }

    #[test]
    fn discard_proceeds_without_saving() {
        let mut guard = prompting_guard(Trigger::OpenDocument);
        guard.choose(Choice::Discard).expect("choose discard");
        let step = guard.resolve(true).expect("resolve discard");
        assert_eq!(step, ResolveStep::Done(CloseAction::ProceedWithoutSaving));
        assert_eq!(
            guard.state(),
            GuardState::Done {
                action: CloseAction::ProceedWithoutSaving
            }
        );
    }

    #[test]
    fn cancel_aborts_the_close() {
        let mut guard = prompting_guard(Trigger::NewDocument);
        guard.choose(Choice::Cancel).expect("choose cancel");
        let step = guard.resolve(true).expect("resolve cancel");
        assert_eq!(step, ResolveStep::Done(CloseAction::Abort));
        assert_eq!(
            guard.state(),
            GuardState::Done {
                action: CloseAction::Abort
            }
        );
    }

    #[test]
    fn a_failed_save_aborts_and_keeps_the_prompt_open() {
        let mut guard = prompting_guard(Trigger::CloseDocument);
        guard.choose(Choice::Save).expect("choose save");
        // The save step fails: not terminal, the prompt stays open.
        assert_eq!(guard.resolve(false).expect("resolve failed save"), ResolveStep::SaveFailed);
        assert_eq!(
            guard.state(),
            GuardState::Prompting {
                trigger: Trigger::CloseDocument
            }
        );
        assert!(guard.prompt().is_some());
        // The user retries and fails again, then cancels to abort the close.
        guard.choose(Choice::Save).expect("retry save");
        assert_eq!(guard.resolve(false).expect("retry resolves"), ResolveStep::SaveFailed);
        guard.choose(Choice::Cancel).expect("cancel after failure");
        assert_eq!(
            guard.resolve(true).expect("resolve cancel"),
            ResolveStep::Done(CloseAction::Abort)
        );
        assert_eq!(
            guard.state(),
            GuardState::Done {
                action: CloseAction::Abort
            }
        );
    }

    #[test]
    fn escape_is_always_cancel() {
        let prompt = Prompt::new(Trigger::CloseWindow, "Title", "Detail").expect("prompt");
        assert_eq!(prompt.key_map().escape, Choice::Cancel);
        assert_eq!(prompt.escape_choice(), Choice::Cancel);
        assert_eq!(
            prompt.key_choice(PromptKey::Escape, Choice::Save),
            Some(Choice::Cancel)
        );
        // Even with the destructive option focused, Escape is still Cancel.
        assert_eq!(
            prompt.key_choice(PromptKey::Escape, Choice::Discard),
            Some(Choice::Cancel)
        );
        // Enter activates whatever holds the focus.
        assert_eq!(
            prompt.key_choice(PromptKey::Enter, Choice::Save),
            Some(Choice::Save)
        );
    }

    #[test]
    fn initial_focus_is_the_safe_option() {
        let prompt = Prompt::new(Trigger::CloseDocument, "Title", "Detail").expect("prompt");
        assert_eq!(prompt.initial_focus(), Choice::Cancel);
        assert_eq!(prompt.initial_focus(), INITIAL_FOCUS);
        assert!(!prompt.initial_focus().is_destructive());
    }

    #[test]
    fn focus_movement_never_defaults_to_the_destructive_option() {
        let prompt = Prompt::new(Trigger::CloseDocument, "Title", "Detail").expect("prompt");
        let start = prompt.initial_focus();
        assert!(!start.is_destructive());
        let next = prompt.focus_next(start);
        assert_eq!(next, Choice::Save);
        assert!(!next.is_destructive());
        assert_ne!(next, Choice::Discard);
        // The destructive option is reachable only by a deliberate further step.
        assert_eq!(prompt.focus_next(Choice::Save), Choice::Discard);
    }

    #[test]
    fn asking_twice_returns_the_same_prompt() {
        let mut guard = UnsavedChangesGuard::new();
        let first = guard
            .ask(Trigger::CloseDocument, "Save changes?", "Unsaved changes.")
            .expect("first prompt");
        // A second request for the same trigger, even with other text, returns
        // the very same prompt and does not open a second one.
        let second = guard
            .ask(Trigger::CloseDocument, "Other title?", "Other detail.")
            .expect("second prompt");
        assert_eq!(first, second);
        assert_eq!(
            guard.state(),
            GuardState::Prompting {
                trigger: Trigger::CloseDocument
            }
        );
        assert_eq!(guard.prompt(), Some(&first));
    }

    #[test]
    fn illegal_transitions_are_refused_and_change_nothing() {
        // Nothing is open: answering or resolving is refused, state stays idle.
        let mut fresh = UnsavedChangesGuard::new();
        assert_eq!(fresh.choose(Choice::Save), Err(GuardError::NotPrompting));
        assert_eq!(fresh.state(), GuardState::Idle);
        assert_eq!(fresh.resolve(true), Err(GuardError::NotResolving));
        assert_eq!(fresh.state(), GuardState::Idle);
        assert_eq!(fresh.reset(), Err(GuardError::NotResolved));
        assert_eq!(fresh.state(), GuardState::Idle);

        // A prompt for another trigger is refused while one is open.
        let mut guard = prompting_guard(Trigger::CloseDocument);
        let open_prompt = guard.prompt().cloned();
        assert_eq!(
            guard.ask(Trigger::QuitApplication, "T", "D"),
            Err(GuardError::PromptAlreadyOpen)
        );
        assert_eq!(
            guard.state(),
            GuardState::Prompting {
                trigger: Trigger::CloseDocument
            }
        );
        assert_eq!(guard.prompt().cloned(), open_prompt);

        // A second choice is refused while resolving.
        guard.choose(Choice::Save).expect("choose save");
        assert_eq!(guard.choose(Choice::Discard), Err(GuardError::AlreadyResolving));
        assert_eq!(
            guard.state(),
            GuardState::Resolving {
                trigger: Trigger::CloseDocument,
                choice: Choice::Save
            }
        );

        // Resolving without a choice is refused while prompting.
        let mut prompting = prompting_guard(Trigger::CloseWindow);
        assert_eq!(prompting.resolve(true), Err(GuardError::NotResolving));
        assert_eq!(
            prompting.state(),
            GuardState::Prompting {
                trigger: Trigger::CloseWindow
            }
        );

        // Once answered, asking, choosing and resolving are all refused.
        let mut done = prompting_guard(Trigger::CloseDocument);
        done.choose(Choice::Cancel).expect("choose cancel");
        done.resolve(true).expect("resolve cancel");
        assert_eq!(
            done.state(),
            GuardState::Done {
                action: CloseAction::Abort
            }
        );
        assert_eq!(
            done.ask(Trigger::CloseDocument, "T", "D"),
            Err(GuardError::AlreadyResolved)
        );
        assert_eq!(done.choose(Choice::Save), Err(GuardError::AlreadyResolved));
        assert_eq!(done.resolve(true), Err(GuardError::AlreadyResolved));
        // A finished guard may reset to idle.
        assert_eq!(done.reset(), Ok(()));
        assert_eq!(done.state(), GuardState::Idle);
    }

    #[test]
    fn every_error_code_is_unique_and_snake_case() {
        let errors = [
            GuardError::TextHasControlChars,
            GuardError::PromptAlreadyOpen,
            GuardError::NotPrompting,
            GuardError::AlreadyResolving,
            GuardError::NotResolving,
            GuardError::AlreadyResolved,
            GuardError::NotResolved,
        ];
        let mut codes: Vec<&'static str> = Vec::new();
        for error in errors {
            let code = error.code();
            assert!(!code.is_empty());
            assert!(code.chars().all(|c| c.is_ascii_lowercase() || c == '_'), "{code}");
            assert!(!codes.contains(&code), "duplicate code {code}");
            codes.push(code);
        }
        assert_eq!(codes.len(), errors.len());
    }

    #[test]
    fn error_display_is_fixed_and_does_not_echo_input() {
        assert_eq!(
            GuardError::TextHasControlChars.to_string(),
            "the prompt text contains control characters"
        );
        let boxed: Box<dyn std::error::Error> = Box::new(GuardError::NotPrompting);
        assert_eq!(boxed.to_string(), "no prompt is open");
        assert_eq!(GuardError::PromptAlreadyOpen.code(), "prompt_already_open");
        // The message never contains the rejected text.
        let rejected = "secret\ttitle";
        let message = GuardError::TextHasControlChars.to_string();
        assert!(!message.contains(rejected));
        assert!(!message.contains("secret"));
    }

    #[test]
    fn bounded_text_and_control_characters_are_handled() {
        // A control character is refused before the state changes.
        let mut guard = UnsavedChangesGuard::new();
        assert_eq!(
            guard.ask(Trigger::CloseDocument, "bad\ntitle", "D"),
            Err(GuardError::TextHasControlChars)
        );
        assert_eq!(guard.state(), GuardState::Idle);
        assert!(guard.prompt().is_none());
        assert_eq!(
            Prompt::new(Trigger::CloseDocument, "T", "bad\tdetail"),
            Err(GuardError::TextHasControlChars)
        );

        // Long text is cut at the bound, never mid-character.
        let long_title = "T".repeat(MAX_TITLE_CHARS + 10);
        let long_detail = "D".repeat(MAX_DETAIL_CHARS + 10);
        let prompt = Prompt::new(Trigger::CloseDocument, long_title.as_str(), long_detail.as_str())
            .expect("bounded prompt");
        assert_eq!(prompt.title().chars().count(), MAX_TITLE_CHARS);
        assert_eq!(prompt.detail().chars().count(), MAX_DETAIL_CHARS);

        // A multibyte character at the cut stays whole.
        let multibyte = "\u{00e9}".repeat(MAX_TITLE_CHARS + 5);
        let prompt_mb = Prompt::new(Trigger::CloseDocument, multibyte.as_str(), "D")
            .expect("multibyte prompt");
        assert_eq!(prompt_mb.title().chars().count(), MAX_TITLE_CHARS);
        assert_eq!(prompt_mb.title().chars().next(), Some('\u{00e9}'));
    }

    #[test]
    fn extreme_input_is_handled_without_panic() {
        // Empty title and detail are accepted and stay empty.
        let empty = Prompt::new(Trigger::CloseDocument, "", "").expect("empty prompt");
        assert_eq!(empty.title(), "");
        assert_eq!(empty.detail(), "");
        assert_eq!(empty.choices().len(), Choice::ALL.len());

        // Unknown ids resolve to None.
        assert_eq!(Trigger::from_id("nope"), None);
        assert_eq!(Choice::from_id("sideways"), None);

        // A guard with no prompt has nothing to read.
        let guard = UnsavedChangesGuard::new();
        assert!(guard.prompt().is_none());
        assert_eq!(guard.state(), GuardState::Idle);
    }

    #[test]
    fn trigger_and_state_ids_round_trip() {
        assert_eq!(Trigger::ALL.len(), 5);
        for trigger in Trigger::ALL {
            assert_eq!(Trigger::from_id(trigger.id()), Some(trigger));
        }
        assert_eq!(Trigger::CloseDocument.id(), "close_document");
        assert_eq!(Trigger::QuitApplication.id(), "quit_application");
        assert_eq!(GuardState::Idle.code(), "idle");
        assert_eq!(
            GuardState::Prompting {
                trigger: Trigger::CloseDocument
            }
            .code(),
            "prompting"
        );
        assert_eq!(
            GuardState::Resolving {
                trigger: Trigger::CloseDocument,
                choice: Choice::Save
            }
            .code(),
            "resolving"
        );
        assert_eq!(
            GuardState::Done {
                action: CloseAction::Abort
            }
            .code(),
            "done"
        );
        assert!(GuardState::Done {
            action: CloseAction::Abort
        }
        .is_terminal());
        assert!(!GuardState::Idle.is_terminal());
        assert_eq!(GuardDecision::Proceed.code(), "proceed");
        assert_eq!(
            GuardDecision::Prompt {
                trigger: Trigger::NewDocument
            }
            .code(),
            "prompt"
        );
        assert_eq!(GuardDecision::RecoveryNoPrompt.code(), "recovery_no_prompt");
        assert_eq!(CloseAction::ProceedAfterSave.code(), "proceed_after_save");
        assert_eq!(CloseAction::ProceedWithoutSaving.code(), "proceed_without_saving");
        assert_eq!(CloseAction::Abort.code(), "abort");
    }
}
