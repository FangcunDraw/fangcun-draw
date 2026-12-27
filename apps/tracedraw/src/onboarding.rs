//! First-run onboarding overlay rules (E90, issue #307).
//!
//! This module carries only the rules of the onboarding overlay: the order
//! of its steps, which step shows right now, when a conditional step is
//! shown or passed over, how far the run has come, and how the run is
//! finished, skipped or replayed. It holds no interface, no language pack
//! and no welcome page; the host draws the overlay and reads these rules.
//!
//! Nothing here touches a drawing, a file, the clock, the environment, the
//! network or a thread, so the same code runs on the desktop and in the
//! browser build. The host owns the overlay window; this module owns only
//! the state machine behind it and the bounded text of each step.
//!
//! Rules:
//! - A step sequence holds between one and [`MAX_STEPS`] steps. Every
//!   [`StepId`] is unique inside a run, and every title and body is
//!   bounded by [`MAX_TITLE_CHARS`] and [`MAX_BODY_CHARS`].
//! - A step may carry a [`Requirement`]. It is shown only while the
//!   caller's [`Facts`] meet that requirement; a step without a
//!   requirement is always shown. When [`Onboarding::next`] moves on, a
//!   step whose requirement is not met is passed over in one deterministic
//!   pass, so the walk never loops.
//! - [`Onboarding::skip_step`] passes a skippable step only; a step that
//!   is not skippable refuses it with [`OnboardingError::StepNotSkippable`].
//! - [`Onboarding::finish`] and [`Onboarding::skip_all`] end the run;
//!   [`Onboarding::replay`] puts it back to the first step so that the
//!   overlay can be shown again from the start.
//!
//! The host builds the steps once, hands them to [`Onboarding::from_steps`]
//! and then calls the state methods as the user acts. Every method returns
//! a plain value or a typed [`OnboardingError`]; none of them panics.
#![allow(dead_code)]

use std::collections::BTreeSet;
use std::fmt;

/// The most steps one onboarding run may hold.
pub const MAX_STEPS: usize = 12;

/// The most characters a step title keeps, after trimming.
pub const MAX_TITLE_CHARS: usize = 80;

/// The most characters a step body keeps, after trimming.
pub const MAX_BODY_CHARS: usize = 320;

/// The most characters a [`StepId`] keeps.
pub const MAX_ID_CHARS: usize = 64;

/// The stable id of one onboarding step, such as `welcome` or `first_shape`.
///
/// An id is a short ASCII token of letters, digits and the separators `.`,
/// `-` and `_`. It is trimmed at both ends, never empty, and never longer
/// than [`MAX_ID_CHARS`]. Ids are compared exactly and are unique inside a
/// run.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct StepId(String);

impl StepId {
    /// A step id from `text`, trimmed. Refused with
    /// [`OnboardingError::InvalidStepId`] when it is empty, too long or
    /// holds a character that is not a letter, a digit or one of the
    /// separators `.`, `-` and `_`.
    pub fn new(text: impl Into<String>) -> Result<Self, OnboardingError> {
        let raw = text.into();
        let trimmed = raw.trim();
        if trimmed.is_empty() || trimmed.chars().count() > MAX_ID_CHARS {
            return Err(OnboardingError::InvalidStepId);
        }
        let allowed = trimmed
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-' || c == '_');
        if !allowed {
            return Err(OnboardingError::InvalidStepId);
        }
        Ok(StepId(trimmed.to_string()))
    }

    /// The id as a string slice.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for StepId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// What a step waits for before it is shown.
///
/// A requirement is checked against a caller-provided [`Facts`] snapshot at
/// the moment the host asks which step is current; the onboarding keeps no
/// facts of its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Requirement {
    /// A drawing is open.
    DocumentOpen,
    /// Something is selected in the drawing.
    SelectionPresent,
    /// The capability the step introduces is available.
    CapabilityAvailable,
}

impl Requirement {
    /// Every requirement, in the order the documentation lists them.
    pub const ALL: [Requirement; 3] = [
        Requirement::DocumentOpen,
        Requirement::SelectionPresent,
        Requirement::CapabilityAvailable,
    ];

    /// The stable snake_case id of the requirement.
    pub fn id(self) -> &'static str {
        match self {
            Requirement::DocumentOpen => "document_open",
            Requirement::SelectionPresent => "selection_present",
            Requirement::CapabilityAvailable => "capability_available",
        }
    }

    /// Whether `facts` meet this requirement.
    pub fn is_met(self, facts: &Facts) -> bool {
        facts.meets(self)
    }
}

/// The facts a requirement is checked against, filled in by the host from
/// the live editor state before each question.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Facts {
    /// A drawing is open.
    pub document_open: bool,
    /// Something is selected.
    pub selection_present: bool,
    /// The capability a step introduces is available.
    pub capability_available: bool,
}

impl Facts {
    /// Facts with everything met.
    pub fn all() -> Self {
        Facts {
            document_open: true,
            selection_present: true,
            capability_available: true,
        }
    }

    /// Facts with nothing met.
    pub fn none() -> Self {
        Facts::default()
    }

    /// Whether `facts` meet `requirement`.
    pub fn meets(&self, requirement: Requirement) -> bool {
        match requirement {
            Requirement::DocumentOpen => self.document_open,
            Requirement::SelectionPresent => self.selection_present,
            Requirement::CapabilityAvailable => self.capability_available,
        }
    }
}

/// One bounded step of the onboarding overlay.
///
/// The title and body are trimmed and kept within [`MAX_TITLE_CHARS`] and
/// [`MAX_BODY_CHARS`] characters; a longer text is refused when the step is
/// built. The optional [`Requirement`] makes the step conditional.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OnboardingStep {
    /// The stable id of the step.
    pub id: StepId,
    /// The bounded title shown above the body.
    pub title: String,
    /// The bounded body text.
    pub body: String,
    /// Whether the user may pass this step with [`Onboarding::skip_step`].
    pub skippable: bool,
    /// What the step waits for, or `None` when it is always shown.
    pub requires: Option<Requirement>,
}

impl OnboardingStep {
    /// A step from its parts. The id is checked by [`StepId::new`], the
    /// title must not be empty, and both title and body are trimmed and
    /// bounded. Each failure is a fixed [`OnboardingError`].
    pub fn new(
        id: impl Into<String>,
        title: impl Into<String>,
        body: impl Into<String>,
        skippable: bool,
        requires: Option<Requirement>,
    ) -> Result<Self, OnboardingError> {
        let step_id = StepId::new(id)?;
        let title_text = title.into();
        let title_trimmed = title_text.trim();
        if title_trimmed.is_empty() {
            return Err(OnboardingError::EmptyTitle);
        }
        if title_trimmed.chars().count() > MAX_TITLE_CHARS {
            return Err(OnboardingError::TitleTooLong);
        }
        let body_text = body.into();
        let body_trimmed = body_text.trim();
        if body_trimmed.chars().count() > MAX_BODY_CHARS {
            return Err(OnboardingError::BodyTooLong);
        }
        Ok(OnboardingStep {
            id: step_id,
            title: title_trimmed.to_string(),
            body: body_trimmed.to_string(),
            skippable,
            requires,
        })
    }

    /// Whether the step is shown under `facts`: a step without a
    /// requirement always is, a conditional one only when its requirement
    /// is met.
    pub fn is_displayable(&self, facts: &Facts) -> bool {
        match self.requires {
            None => true,
            Some(requirement) => requirement.is_met(facts),
        }
    }
}

/// Why a step or a run was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OnboardingError {
    /// A [`StepId`] is empty, too long or holds a character that is not a
    /// letter, a digit or one of the separators `.`, `-` and `_`.
    InvalidStepId,
    /// A step title is empty after trimming.
    EmptyTitle,
    /// A step title is longer than [`MAX_TITLE_CHARS`] characters.
    TitleTooLong,
    /// A step body is longer than [`MAX_BODY_CHARS`] characters.
    BodyTooLong,
    /// A run was built with no steps.
    NoSteps,
    /// A run was built with more than [`MAX_STEPS`] steps.
    TooManySteps,
    /// Two steps of one run share an id.
    DuplicateStepId,
    /// [`Onboarding::skip_step`] was asked of a step that is not skippable.
    StepNotSkippable,
    /// A step action was asked while no step is current.
    NoCurrentStep,
}

impl OnboardingError {
    /// Every error, in the order the documentation lists them.
    pub const ALL: [OnboardingError; 9] = [
        OnboardingError::InvalidStepId,
        OnboardingError::EmptyTitle,
        OnboardingError::TitleTooLong,
        OnboardingError::BodyTooLong,
        OnboardingError::NoSteps,
        OnboardingError::TooManySteps,
        OnboardingError::DuplicateStepId,
        OnboardingError::StepNotSkippable,
        OnboardingError::NoCurrentStep,
    ];

    /// The stable snake_case error code.
    pub fn code(self) -> &'static str {
        match self {
            OnboardingError::InvalidStepId => "invalid_step_id",
            OnboardingError::EmptyTitle => "empty_title",
            OnboardingError::TitleTooLong => "title_too_long",
            OnboardingError::BodyTooLong => "body_too_long",
            OnboardingError::NoSteps => "no_steps",
            OnboardingError::TooManySteps => "too_many_steps",
            OnboardingError::DuplicateStepId => "duplicate_step_id",
            OnboardingError::StepNotSkippable => "step_not_skippable",
            OnboardingError::NoCurrentStep => "no_current_step",
        }
    }
}

impl fmt::Display for OnboardingError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let text = match self {
            OnboardingError::InvalidStepId => {
                "the step id is empty, too long, or has a character that is not a letter, a digit, or one of the separators"
            }
            OnboardingError::EmptyTitle => "the step title is empty",
            OnboardingError::TitleTooLong => "the step title is longer than the allowed maximum",
            OnboardingError::BodyTooLong => "the step body is longer than the allowed maximum",
            OnboardingError::NoSteps => "an onboarding needs at least one step",
            OnboardingError::TooManySteps => "the onboarding has more steps than the allowed maximum",
            OnboardingError::DuplicateStepId => "two steps share the same id",
            OnboardingError::StepNotSkippable => "the current step cannot be skipped",
            OnboardingError::NoCurrentStep => "there is no current step",
        };
        f.write_str(text)
    }
}

impl std::error::Error for OnboardingError {}

/// The onboarding overlay state machine: a fixed, bounded sequence of steps
/// and a cursor through it.
///
/// The cursor sits on the current step, or past the last step once the run
/// is complete. [`Onboarding::next`] and [`Onboarding::back`] move it,
/// passing over conditional steps whose requirement is not met under the
/// facts they are given. The walk touches each step at most once per call,
/// so it is deterministic and never loops.
#[derive(Debug, Clone)]
pub struct Onboarding {
    steps: Vec<OnboardingStep>,
    index: usize,
    complete: bool,
}

impl Onboarding {
    /// A run from `steps`.
    ///
    /// Refused with [`OnboardingError::NoSteps`] when `steps` is empty, with
    /// [`OnboardingError::TooManySteps`] when it holds more than
    /// [`MAX_STEPS`], and with [`OnboardingError::DuplicateStepId`] when two
    /// steps share an id.
    pub fn from_steps(steps: Vec<OnboardingStep>) -> Result<Self, OnboardingError> {
        if steps.is_empty() {
            return Err(OnboardingError::NoSteps);
        }
        if steps.len() > MAX_STEPS {
            return Err(OnboardingError::TooManySteps);
        }
        let mut seen: BTreeSet<&str> = BTreeSet::new();
        for step in &steps {
            if !seen.insert(step.id.as_str()) {
                return Err(OnboardingError::DuplicateStepId);
            }
        }
        Ok(Onboarding {
            steps,
            index: 0,
            complete: false,
        })
    }

    /// The step the overlay shows right now, or `None` when the run is
    /// complete or nothing displayable is left under `facts`.
    ///
    /// The first displayable step at or after the cursor is returned, so a
    /// conditional step whose requirement is not met is never handed out.
    pub fn current(&self, facts: &Facts) -> Option<&OnboardingStep> {
        if self.complete {
            return None;
        }
        let at = self.displayable_from(self.index, facts)?;
        self.steps.get(at)
    }

    /// How far the run has come, as the cursor over the step count in
    /// `0.0..=1.0`. A fresh run is `0.0`; a complete one is `1.0`.
    pub fn progress(&self) -> f64 {
        let total = self.steps.len();
        if total == 0 {
            return 0.0;
        }
        let done = self.index.min(total);
        done as f64 / total as f64
    }

    /// Move to the next displayable step under `facts`, passing over steps
    /// whose requirement is not met. When none is left, the run completes.
    pub fn next(&mut self, facts: &Facts) {
        if self.complete {
            return;
        }
        let Some(cur) = self.displayable_from(self.index, facts) else {
            self.complete = true;
            self.index = self.steps.len();
            return;
        };
        match self.displayable_from(cur + 1, facts) {
            Some(at) => self.index = at,
            None => {
                self.complete = true;
                self.index = self.steps.len();
            }
        }
    }

    /// Move to the previous displayable step under `facts`. From a complete
    /// run this returns to the last displayable step; a run already at its
    /// first displayable step stays there.
    pub fn back(&mut self, facts: &Facts) {
        let from = if self.index >= self.steps.len() {
            self.steps.len()
        } else {
            self.index
        };
        let mut at = from;
        while at > 0 {
            at -= 1;
            if let Some(step) = self.steps.get(at) {
                if step.is_displayable(facts) {
                    self.index = at;
                    self.complete = false;
                    return;
                }
            }
        }
        self.index = 0;
        self.complete = false;
    }

    /// Pass the current step when it is skippable, moving on as
    /// [`Onboarding::next`] would. A step that is not skippable is refused
    /// with [`OnboardingError::StepNotSkippable`]; with no current step the
    /// call is refused with [`OnboardingError::NoCurrentStep`].
    pub fn skip_step(&mut self, facts: &Facts) -> Result<(), OnboardingError> {
        let skippable = match self.current(facts) {
            Some(step) => step.skippable,
            None => return Err(OnboardingError::NoCurrentStep),
        };
        if !skippable {
            return Err(OnboardingError::StepNotSkippable);
        }
        self.next(facts);
        Ok(())
    }

    /// End the run as completed.
    pub fn finish(&mut self) {
        self.complete = true;
        self.index = self.steps.len();
    }

    /// End the run by passing every remaining step.
    pub fn skip_all(&mut self) {
        self.complete = true;
        self.index = self.steps.len();
    }

    /// Whether the run has ended, by [`Onboarding::finish`],
    /// [`Onboarding::skip_all`] or by walking past the last step.
    pub fn is_complete(&self) -> bool {
        self.complete
    }

    /// Put the run back to the first step so that it can be shown again
    /// from the start.
    pub fn replay(&mut self) {
        self.index = 0;
        self.complete = false;
    }

    /// Every step of the run, in order.
    pub fn steps(&self) -> &[OnboardingStep] {
        &self.steps
    }

    /// The first index at or after `start` whose step is displayable under
    /// `facts`, or `None` when none is. One bounded pass, so no loop.
    fn displayable_from(&self, start: usize, facts: &Facts) -> Option<usize> {
        let mut at = start;
        while at < self.steps.len() {
            match self.steps.get(at) {
                Some(step) if step.is_displayable(facts) => return Some(at),
                Some(_) => at += 1,
                None => return None,
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A step with sensible text, its requirement and skippable flag.
    fn step(id: &str, requires: Option<Requirement>, skippable: bool) -> OnboardingStep {
        OnboardingStep::new(
            id,
            format!("Title of {id}"),
            format!("Body of {id}"),
            skippable,
            requires,
        )
        .expect("the step should be valid")
    }

    /// An unconditional, skippable step.
    fn plain(id: &str) -> OnboardingStep {
        step(id, None, true)
    }

    #[test]
    fn a_step_needs_a_valid_id_and_a_title() {
        assert_eq!(
            OnboardingStep::new("", "Title", "Body", true, None),
            Err(OnboardingError::InvalidStepId)
        );
        assert_eq!(
            OnboardingStep::new("bad id", "Title", "Body", true, None),
            Err(OnboardingError::InvalidStepId)
        );
        assert_eq!(
            OnboardingStep::new("a".repeat(MAX_ID_CHARS + 1), "Title", "Body", true, None),
            Err(OnboardingError::InvalidStepId)
        );
        assert_eq!(
            OnboardingStep::new("ok_id", "   ", "Body", true, None),
            Err(OnboardingError::EmptyTitle)
        );
        // A well formed step trims its id and title.
        let good = OnboardingStep::new("  welcome  ", "  Hello  ", " World ", true, None)
            .expect("valid step");
        assert_eq!(good.id.as_str(), "welcome");
        assert_eq!(good.title, "Hello");
        assert_eq!(good.body, "World");
    }

    #[test]
    fn titles_and_bodies_are_bounded() {
        let long_title = "t".repeat(MAX_TITLE_CHARS + 1);
        assert_eq!(
            OnboardingStep::new("a", long_title, "Body", true, None),
            Err(OnboardingError::TitleTooLong)
        );
        let long_body = "b".repeat(MAX_BODY_CHARS + 1);
        assert_eq!(
            OnboardingStep::new("a", "Title", long_body, true, None),
            Err(OnboardingError::BodyTooLong)
        );
        // Exactly at the bound is accepted.
        let at_title = "t".repeat(MAX_TITLE_CHARS);
        let at_body = "b".repeat(MAX_BODY_CHARS);
        assert!(OnboardingStep::new("a", at_title, at_body, true, None).is_ok());
    }

    #[test]
    fn from_steps_needs_at_least_one_step() {
        assert_eq!(
            Onboarding::from_steps(Vec::new()).unwrap_err(),
            OnboardingError::NoSteps
        );
    }

    #[test]
    fn from_steps_refuses_too_many_steps() {
        let steps: Vec<OnboardingStep> = (0..=MAX_STEPS).map(|i| plain(&format!("s{i}"))).collect();
        assert_eq!(steps.len(), MAX_STEPS + 1);
        assert_eq!(
            Onboarding::from_steps(steps).unwrap_err(),
            OnboardingError::TooManySteps
        );
        // Exactly MAX_STEPS is accepted.
        let full: Vec<OnboardingStep> = (0..MAX_STEPS).map(|i| plain(&format!("s{i}"))).collect();
        assert!(Onboarding::from_steps(full).is_ok());
    }

    #[test]
    fn from_steps_refuses_duplicate_ids() {
        let steps = vec![plain("welcome"), plain("welcome")];
        assert_eq!(
            Onboarding::from_steps(steps).unwrap_err(),
            OnboardingError::DuplicateStepId
        );
    }

    #[test]
    fn the_first_step_is_the_initial_one() {
        let ob = Onboarding::from_steps(vec![plain("welcome"), plain("second")])
            .expect("valid onboarding");
        let facts = Facts::all();
        assert_eq!(ob.current(&facts).map(|s| s.id.as_str()), Some("welcome"));
        assert!(!ob.is_complete());
        assert!(ob.progress().abs() < 1e-9);
    }

    #[test]
    fn next_walks_the_sequence_to_the_end() {
        let mut ob = Onboarding::from_steps(vec![plain("a"), plain("b"), plain("c")])
            .expect("valid onboarding");
        let facts = Facts::all();
        assert_eq!(ob.current(&facts).map(|s| s.id.as_str()), Some("a"));
        ob.next(&facts);
        assert_eq!(ob.current(&facts).map(|s| s.id.as_str()), Some("b"));
        ob.next(&facts);
        assert_eq!(ob.current(&facts).map(|s| s.id.as_str()), Some("c"));
        ob.next(&facts);
        assert!(ob.is_complete());
        assert!(ob.current(&facts).is_none());
        // A second next from the end changes nothing.
        ob.next(&facts);
        assert!(ob.is_complete());
    }

    #[test]
    fn next_passes_over_steps_whose_requirement_is_not_met() {
        // The middle step needs a document; the facts have none.
        let steps = vec![
            plain("welcome"),
            step("draw", Some(Requirement::DocumentOpen), true),
            plain("closing"),
        ];
        let mut ob = Onboarding::from_steps(steps).expect("valid onboarding");
        let facts = Facts::none();
        assert_eq!(ob.current(&facts).map(|s| s.id.as_str()), Some("welcome"));
        ob.next(&facts);
        // The unmet conditional step is passed over in one step.
        assert_eq!(ob.current(&facts).map(|s| s.id.as_str()), Some("closing"));
        // With the requirement met, the step is shown.
        ob.replay();
        let open = Facts {
            document_open: true,
            ..Facts::none()
        };
        ob.next(&open);
        assert_eq!(ob.current(&open).map(|s| s.id.as_str()), Some("draw"));
    }

    #[test]
    fn back_moves_to_the_previous_displayable_step() {
        let mut ob = Onboarding::from_steps(vec![plain("a"), plain("b"), plain("c")])
            .expect("valid onboarding");
        let facts = Facts::all();
        ob.next(&facts);
        ob.next(&facts);
        assert_eq!(ob.current(&facts).map(|s| s.id.as_str()), Some("c"));
        ob.back(&facts);
        assert_eq!(ob.current(&facts).map(|s| s.id.as_str()), Some("b"));
        ob.back(&facts);
        assert_eq!(ob.current(&facts).map(|s| s.id.as_str()), Some("a"));
        // Back at the first step stays there.
        ob.back(&facts);
        assert_eq!(ob.current(&facts).map(|s| s.id.as_str()), Some("a"));
    }

    #[test]
    fn back_after_finish_returns_to_the_last_step() {
        let mut ob =
            Onboarding::from_steps(vec![plain("a"), plain("b")]).expect("valid onboarding");
        let facts = Facts::all();
        ob.finish();
        assert!(ob.is_complete());
        ob.back(&facts);
        assert!(!ob.is_complete());
        assert_eq!(ob.current(&facts).map(|s| s.id.as_str()), Some("b"));
    }

    #[test]
    fn skip_step_advances_only_a_skippable_step() {
        let steps = vec![plain("a"), step("locked", None, false), plain("c")];
        let mut ob = Onboarding::from_steps(steps).expect("valid onboarding");
        let facts = Facts::all();
        // The first step is skippable and moves the run on.
        assert_eq!(ob.skip_step(&facts), Ok(()));
        assert_eq!(ob.current(&facts).map(|s| s.id.as_str()), Some("locked"));
        // The locked step refuses a skip and does not move.
        assert_eq!(
            ob.skip_step(&facts),
            Err(OnboardingError::StepNotSkippable)
        );
        assert_eq!(ob.current(&facts).map(|s| s.id.as_str()), Some("locked"));
    }

    #[test]
    fn skipping_without_a_current_step_is_refused() {
        let mut ob = Onboarding::from_steps(vec![plain("a")]).expect("valid onboarding");
        let facts = Facts::all();
        ob.finish();
        assert_eq!(
            ob.skip_step(&facts),
            Err(OnboardingError::NoCurrentStep)
        );
    }

    #[test]
    fn finish_and_skip_all_complete_the_run() {
        let facts = Facts::all();
        let mut finished =
            Onboarding::from_steps(vec![plain("a"), plain("b")]).expect("valid onboarding");
        finished.finish();
        assert!(finished.is_complete());
        assert!(finished.current(&facts).is_none());
        assert!((finished.progress() - 1.0).abs() < 1e-9);

        let mut skipped =
            Onboarding::from_steps(vec![plain("a"), plain("b")]).expect("valid onboarding");
        skipped.skip_all();
        assert!(skipped.is_complete());
        assert!(skipped.current(&facts).is_none());
        assert!((skipped.progress() - 1.0).abs() < 1e-9);
    }

    #[test]
    fn progress_reports_the_index_fraction() {
        let mut ob = Onboarding::from_steps(vec![
            plain("a"),
            plain("b"),
            plain("c"),
            plain("d"),
        ])
        .expect("valid onboarding");
        let facts = Facts::all();
        assert!(ob.progress().abs() < 1e-9);
        ob.next(&facts);
        assert!((ob.progress() - 0.25).abs() < 1e-9);
        ob.next(&facts);
        assert!((ob.progress() - 0.5).abs() < 1e-9);
        ob.next(&facts);
        assert!((ob.progress() - 0.75).abs() < 1e-9);
        ob.next(&facts);
        assert!((ob.progress() - 1.0).abs() < 1e-9);
    }

    #[test]
    fn replay_returns_to_the_start() {
        let mut ob = Onboarding::from_steps(vec![plain("a"), plain("b")])
            .expect("valid onboarding");
        let facts = Facts::all();
        ob.next(&facts);
        ob.finish();
        assert!(ob.is_complete());
        ob.replay();
        assert!(!ob.is_complete());
        assert!(ob.progress().abs() < 1e-9);
        assert_eq!(ob.current(&facts).map(|s| s.id.as_str()), Some("a"));
    }

    #[test]
    fn requirements_are_evaluated_against_the_facts() {
        assert!(Requirement::DocumentOpen.is_met(&Facts::all()));
        assert!(!Requirement::DocumentOpen.is_met(&Facts::none()));
        assert!(Requirement::SelectionPresent.is_met(&Facts {
            selection_present: true,
            ..Facts::none()
        }));
        assert!(!Requirement::SelectionPresent.is_met(&Facts::none()));
        assert!(Requirement::CapabilityAvailable.is_met(&Facts {
            capability_available: true,
            ..Facts::none()
        }));
        assert!(!Requirement::CapabilityAvailable.is_met(&Facts::none()));
        // The stable ids of the requirements.
        assert_eq!(Requirement::DocumentOpen.id(), "document_open");
        assert_eq!(Requirement::SelectionPresent.id(), "selection_present");
        assert_eq!(
            Requirement::CapabilityAvailable.id(),
            "capability_available"
        );
        assert_eq!(Requirement::ALL.len(), 3);
    }

    #[test]
    fn the_error_codes_are_unique_and_snake_case() {
        let mut codes: Vec<&str> = Vec::new();
        for error in OnboardingError::ALL {
            let code = error.code();
            assert!(!code.is_empty());
            assert!(
                code.chars().all(|c| c.is_ascii_lowercase() || c == '_'),
                "{code}"
            );
            assert!(!codes.contains(&code), "{code}");
            codes.push(code);
        }
        assert_eq!(codes.len(), OnboardingError::ALL.len());
    }

    #[test]
    fn errors_display_fixed_english_and_are_std_errors() {
        for error in OnboardingError::ALL {
            let text = error.to_string();
            assert!(!text.is_empty());
            assert!(text.is_ascii(), "{text}");
            let as_error: &dyn std::error::Error = &error;
            assert!(std::error::Error::source(as_error).is_none());
        }
        assert_eq!(
            OnboardingError::NoSteps.to_string(),
            "an onboarding needs at least one step"
        );
    }

    #[test]
    fn all_steps_conditional_unmet_does_not_loop_or_panic() {
        // Every step waits for a document and none is open.
        let steps: Vec<OnboardingStep> = (0..5)
            .map(|i| step(&format!("s{i}"), Some(Requirement::DocumentOpen), true))
            .collect();
        let mut ob = Onboarding::from_steps(steps).expect("valid onboarding");
        let facts = Facts::none();
        // Nothing is displayable, so the run is complete at once.
        assert!(ob.current(&facts).is_none());
        ob.next(&facts);
        assert!(ob.is_complete());
        assert!(ob.current(&facts).is_none());
        assert!((ob.progress() - 1.0).abs() < 1e-9);
        // Skipping and going back stay bounded and never panic.
        assert_eq!(ob.skip_step(&facts), Err(OnboardingError::NoCurrentStep));
        ob.back(&facts);
        let _ = ob.current(&facts);
    }
}
