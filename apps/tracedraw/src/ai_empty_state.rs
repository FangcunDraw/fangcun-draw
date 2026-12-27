//! AI Generate empty state and guide card model (E60, issue #277).
//!
//! The AI Generate panel shows a guide card, not an empty page, whenever it
//! cannot draw for the user: no provider is configured yet, the prompt is
//! empty, a run produced no results, or the panel is opened for the very
//! first time. This module is the pure model behind that card. It answers
//! only these questions:
//!
//! - Why is the panel empty ([`EmptyReason`])? The reason is computed from a
//!   caller-supplied [`Facts`] snapshot, never guessed.
//! - Which card title does it use ([`EmptyState::title_key`])?
//! - Which short guide points explain how to move on
//!   ([`GuidePoint`], one ordered list per reason, capped at
//!   [`MAX_GUIDE_POINTS`])?
//! - Which quick actions lead on ([`QuickAction`]), in a fixed order, each
//!   with its availability for the current reason ([`QuickActionOffer`])?
//!
//! Nothing here touches a file, the environment, a process, the clock, a
//! thread or the network, so the same code runs on the desktop and in the
//! browser build. The module carries no interface and no language pack: it
//! carries only the bounded English text of each guide point plus the i18n
//! key the host will look the localized text up by. The host draws the card
//! and reads these rules; this module owns only the model behind it.
//!
//! Every string is bounded at a character boundary before it is stored, so a
//! caller never keeps unbounded text and the model never echoes the value
//! that a refusal was about.

#![allow(dead_code)]

/// The most guide points a single empty state carries. A longer list is cut
/// to this many so the card stays short.
pub const MAX_GUIDE_POINTS: usize = 3;

/// The most characters a guide point keeps for its title.
pub const MAX_TITLE_CHARS: usize = 80;

/// The most characters a guide point keeps for its body.
pub const MAX_BODY_CHARS: usize = 240;

/// The most characters an i18n key keeps.
pub const MAX_KEY_CHARS: usize = 96;

/// Why the AI Generate panel has no results to show. Each reason is a stable
/// unit of the guide card: it selects the title and the guide points, and it
/// decides which quick actions are available.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum EmptyReason {
    /// No AI provider is configured yet.
    NoProvider,
    /// A provider is ready but the prompt is still empty.
    NoPrompt,
    /// A run finished with a prompt in place but produced no results.
    NoResults,
    /// The panel is opened for the very first time.
    FirstUse,
}

impl EmptyReason {
    /// Every reason, in the fixed order the documentation lists them.
    pub const ALL: [EmptyReason; 4] = [
        EmptyReason::NoProvider,
        EmptyReason::NoPrompt,
        EmptyReason::NoResults,
        EmptyReason::FirstUse,
    ];

    /// The stable snake_case code of the reason.
    pub fn code(self) -> &'static str {
        match self {
            EmptyReason::NoProvider => "no_provider",
            EmptyReason::NoPrompt => "no_prompt",
            EmptyReason::NoResults => "no_results",
            EmptyReason::FirstUse => "first_use",
        }
    }

    /// The reason named by `code`, or [`EmptyStateError::UnknownReason`] when
    /// the code names none of them.
    pub fn from_code(code: &str) -> Result<EmptyReason, EmptyStateError> {
        match code {
            "no_provider" => Ok(EmptyReason::NoProvider),
            "no_prompt" => Ok(EmptyReason::NoPrompt),
            "no_results" => Ok(EmptyReason::NoResults),
            "first_use" => Ok(EmptyReason::FirstUse),
            _ => Err(EmptyStateError::UnknownReason),
        }
    }

    /// The i18n key of the card title for this reason.
    pub fn title_key(self) -> &'static str {
        match self {
            EmptyReason::NoProvider => "ai.empty.title.no_provider",
            EmptyReason::NoPrompt => "ai.empty.title.no_prompt",
            EmptyReason::NoResults => "ai.empty.title.no_results",
            EmptyReason::FirstUse => "ai.empty.title.first_use",
        }
    }

    /// The ordered guide points shown for this reason, capped at
    /// [`MAX_GUIDE_POINTS`]. Text is bounded and each point carries the i18n
    /// keys the host translates by.
    pub fn guide_points(self) -> Vec<GuidePoint> {
        let points = match self {
            EmptyReason::NoProvider => vec![
                trusted_guide(
                    "Configure a provider",
                    "Add an AI provider and its key so this panel can draw for you.",
                    "ai.empty.guide.no_provider.configure.title",
                    "ai.empty.guide.no_provider.configure.body",
                ),
                trusted_guide(
                    "Start from an example",
                    "Insert a sample prompt into the drawing to see how the flow works.",
                    "ai.empty.guide.no_provider.example.title",
                    "ai.empty.guide.no_provider.example.body",
                ),
            ],
            EmptyReason::NoPrompt => vec![
                trusted_guide(
                    "Write a prompt",
                    "Describe the image you want in a few of your own words.",
                    "ai.empty.guide.no_prompt.write.title",
                    "ai.empty.guide.no_prompt.write.body",
                ),
                trusted_guide(
                    "Open a preset",
                    "Pick a ready preset to fill the prompt in one step.",
                    "ai.empty.guide.no_prompt.preset.title",
                    "ai.empty.guide.no_prompt.preset.body",
                ),
            ],
            EmptyReason::NoResults => vec![
                trusted_guide(
                    "Try again",
                    "The last run produced no results. Adjust the prompt and draw once more.",
                    "ai.empty.guide.no_results.retry.title",
                    "ai.empty.guide.no_results.retry.body",
                ),
                trusted_guide(
                    "Change the wording",
                    "Short, simple words often return results where long ones do not.",
                    "ai.empty.guide.no_results.wording.title",
                    "ai.empty.guide.no_results.wording.body",
                ),
            ],
            EmptyReason::FirstUse => vec![
                trusted_guide(
                    "Welcome to AI drawing",
                    "Turn a short description into a drawing in three simple steps.",
                    "ai.empty.guide.first_use.welcome.title",
                    "ai.empty.guide.first_use.welcome.body",
                ),
                trusted_guide(
                    "Pick a provider",
                    "Choose a provider and key to begin drawing.",
                    "ai.empty.guide.first_use.provider.title",
                    "ai.empty.guide.first_use.provider.body",
                ),
                trusted_guide(
                    "Start from an example",
                    "Insert a sample prompt to see how it works before you write your own.",
                    "ai.empty.guide.first_use.example.title",
                    "ai.empty.guide.first_use.example.body",
                ),
            ],
        };
        cap_guides(points)
    }
}

/// One short guide point of the empty state card: a bounded title, a bounded
/// body and their i18n keys. Built through [`GuidePoint::new`], which refuses
/// text that is outside the limits.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GuidePoint {
    title: String,
    body: String,
    title_key: String,
    body_key: String,
}

impl GuidePoint {
    /// Build a guide point. The title must be non-empty after trimming and may
    /// not exceed [`MAX_TITLE_CHARS`]; the body may not exceed
    /// [`MAX_BODY_CHARS`]; both i18n keys must be non-empty and may not exceed
    /// [`MAX_KEY_CHARS`].
    pub fn new(
        title: &str,
        body: &str,
        title_key: &str,
        body_key: &str,
    ) -> Result<GuidePoint, EmptyStateError> {
        let title_trimmed = title.trim();
        if title_trimmed.is_empty() {
            return Err(EmptyStateError::EmptyTitle);
        }
        if title_trimmed.chars().count() > MAX_TITLE_CHARS {
            return Err(EmptyStateError::TitleTooLong);
        }
        if body.chars().count() > MAX_BODY_CHARS {
            return Err(EmptyStateError::BodyTooLong);
        }
        if title_key.trim().is_empty() || body_key.trim().is_empty() {
            return Err(EmptyStateError::EmptyKey);
        }
        if title_key.chars().count() > MAX_KEY_CHARS || body_key.chars().count() > MAX_KEY_CHARS {
            return Err(EmptyStateError::KeyTooLong);
        }
        Ok(GuidePoint {
            title: title_trimmed.to_string(),
            body: body.to_string(),
            title_key: title_key.to_string(),
            body_key: body_key.to_string(),
        })
    }

    /// The bounded title.
    pub fn title(&self) -> &str {
        &self.title
    }

    /// The bounded body.
    pub fn body(&self) -> &str {
        &self.body
    }

    /// The i18n key of the title.
    pub fn title_key(&self) -> &str {
        &self.title_key
    }

    /// The i18n key of the body.
    pub fn body_key(&self) -> &str {
        &self.body_key
    }
}

/// A quick action the empty state card offers. Each action has a stable
/// snake_case code, an i18n label key and a fixed availability rule.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum QuickAction {
    /// Open the provider settings.
    ConfigureProvider,
    /// Open the preset picker.
    OpenPresets,
    /// Insert an example prompt into the drawing.
    InsertExample,
    /// Start a generation with the current prompt.
    Start,
}

impl QuickAction {
    /// Every action, in the fixed order the card offers them.
    pub const ALL: [QuickAction; 4] = [
        QuickAction::ConfigureProvider,
        QuickAction::OpenPresets,
        QuickAction::InsertExample,
        QuickAction::Start,
    ];

    /// The stable snake_case code of the action.
    pub fn code(self) -> &'static str {
        match self {
            QuickAction::ConfigureProvider => "configure_provider",
            QuickAction::OpenPresets => "open_presets",
            QuickAction::InsertExample => "insert_example",
            QuickAction::Start => "start",
        }
    }

    /// The action named by `code`, or [`EmptyStateError::UnknownAction`] when
    /// the code names none of them.
    pub fn from_code(code: &str) -> Result<QuickAction, EmptyStateError> {
        match code {
            "configure_provider" => Ok(QuickAction::ConfigureProvider),
            "open_presets" => Ok(QuickAction::OpenPresets),
            "insert_example" => Ok(QuickAction::InsertExample),
            "start" => Ok(QuickAction::Start),
            _ => Err(EmptyStateError::UnknownAction),
        }
    }

    /// The i18n key of the action label.
    pub fn label_key(self) -> &'static str {
        match self {
            QuickAction::ConfigureProvider => "ai.empty.action.configure_provider",
            QuickAction::OpenPresets => "ai.empty.action.open_presets",
            QuickAction::InsertExample => "ai.empty.action.insert_example",
            QuickAction::Start => "ai.empty.action.start",
        }
    }

    /// Whether this action is available for `reason`. An unavailable action is
    /// still listed in order, so the host can show it disabled or hide it,
    /// but the user cannot take it.
    pub fn available_for(self, reason: EmptyReason) -> bool {
        match self {
            QuickAction::ConfigureProvider => {
                matches!(reason, EmptyReason::NoProvider | EmptyReason::FirstUse)
            }
            QuickAction::OpenPresets => matches!(
                reason,
                EmptyReason::NoPrompt | EmptyReason::NoResults | EmptyReason::FirstUse
            ),
            QuickAction::InsertExample => true,
            QuickAction::Start => matches!(reason, EmptyReason::NoResults),
        }
    }
}

/// One quick action as the card offers it: the action and whether it is
/// available for the current reason.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct QuickActionOffer {
    action: QuickAction,
    available: bool,
}

impl QuickActionOffer {
    /// The action.
    pub fn action(self) -> QuickAction {
        self.action
    }

    /// Whether the action is available.
    pub fn available(self) -> bool {
        self.available
    }
}

/// The facts the empty state is computed from, filled in by the host from the
/// live panel state before each question. The model keeps no facts of its own.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Facts {
    /// A provider is configured.
    pub provider_configured: bool,
    /// The prompt is empty.
    pub prompt_empty: bool,
    /// The last run produced no results.
    pub results_empty: bool,
    /// The panel is opened for the very first time.
    pub first_use: bool,
}

impl Facts {
    /// Decide which title and actions to display without allocating all the
    /// guide strings on every editor frame.
    pub fn reason(&self) -> Option<EmptyReason> {
        if self.provider_configured && !self.prompt_empty && !self.results_empty {
            None
        } else if self.first_use {
            Some(EmptyReason::FirstUse)
        } else if !self.provider_configured {
            Some(EmptyReason::NoProvider)
        } else if self.prompt_empty {
            Some(EmptyReason::NoPrompt)
        } else {
            Some(EmptyReason::NoResults)
        }
    }

    /// Facts of a ready panel: a provider is configured, a prompt is present
    /// and results exist. [`EmptyState::from_facts`] returns `None` for these.
    pub fn ready() -> Facts {
        Facts {
            provider_configured: true,
            prompt_empty: false,
            results_empty: false,
            first_use: false,
        }
    }
}

/// The empty state card for one reason: its title key, the ordered guide
/// points and the ordered quick actions with their availability.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EmptyState {
    reason: EmptyReason,
    guide_points: Vec<GuidePoint>,
    quick_actions: Vec<QuickActionOffer>,
}

impl EmptyState {
    /// Compute the empty state from `facts`, or `None` when the panel is not
    /// empty.
    ///
    /// The panel is ready (not empty) when a provider is configured, the
    /// prompt is not empty and results exist. Otherwise the reason is chosen in
    /// this order: `FirstUse` when `first_use` is set, else `NoProvider` when
    /// no provider is configured, else `NoPrompt` when the prompt is empty,
    /// else `NoResults`.
    pub fn from_facts(facts: &Facts) -> Option<EmptyState> {
        facts.reason().map(Self::for_reason)
    }

    /// Build the card for `reason`.
    fn for_reason(reason: EmptyReason) -> EmptyState {
        let quick_actions = QuickAction::ALL
            .iter()
            .map(|action| QuickActionOffer {
                action: *action,
                available: action.available_for(reason),
            })
            .collect();
        EmptyState {
            reason,
            guide_points: reason.guide_points(),
            quick_actions,
        }
    }

    /// The reason this card was shown for.
    pub fn reason(&self) -> EmptyReason {
        self.reason
    }

    /// The i18n key of the card title.
    pub fn title_key(&self) -> &'static str {
        self.reason.title_key()
    }

    /// The ordered guide points, at most [`MAX_GUIDE_POINTS`].
    pub fn guide_points(&self) -> &[GuidePoint] {
        &self.guide_points
    }

    /// The ordered quick actions, each with its availability for this reason.
    pub fn quick_actions(&self) -> &[QuickActionOffer] {
        &self.quick_actions
    }
}

/// The typed refusal of the empty state model: an unknown code, or a guide
/// point whose text is outside the limits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EmptyStateError {
    /// A reason code names none of the reasons.
    UnknownReason,
    /// An action code names none of the actions.
    UnknownAction,
    /// A guide point title is empty after trimming.
    EmptyTitle,
    /// A guide point title is longer than [`MAX_TITLE_CHARS`].
    TitleTooLong,
    /// A guide point body is longer than [`MAX_BODY_CHARS`].
    BodyTooLong,
    /// An i18n key is empty.
    EmptyKey,
    /// An i18n key is longer than [`MAX_KEY_CHARS`].
    KeyTooLong,
    /// More guide points were supplied than [`MAX_GUIDE_POINTS`].
    GuidePointsTooMany,
}

impl EmptyStateError {
    /// Every error, in the fixed order the documentation lists them.
    pub const ALL: [EmptyStateError; 8] = [
        EmptyStateError::UnknownReason,
        EmptyStateError::UnknownAction,
        EmptyStateError::EmptyTitle,
        EmptyStateError::TitleTooLong,
        EmptyStateError::BodyTooLong,
        EmptyStateError::EmptyKey,
        EmptyStateError::KeyTooLong,
        EmptyStateError::GuidePointsTooMany,
    ];

    /// The stable snake_case error code.
    pub fn code(self) -> &'static str {
        match self {
            EmptyStateError::UnknownReason => "unknown_reason",
            EmptyStateError::UnknownAction => "unknown_action",
            EmptyStateError::EmptyTitle => "empty_title",
            EmptyStateError::TitleTooLong => "title_too_long",
            EmptyStateError::BodyTooLong => "body_too_long",
            EmptyStateError::EmptyKey => "empty_key",
            EmptyStateError::KeyTooLong => "key_too_long",
            EmptyStateError::GuidePointsTooMany => "guide_points_too_many",
        }
    }
}

impl std::fmt::Display for EmptyStateError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let text = match self {
            EmptyStateError::UnknownReason => "the code names no empty reason",
            EmptyStateError::UnknownAction => "the code names no quick action",
            EmptyStateError::EmptyTitle => "the guide title is empty",
            EmptyStateError::TitleTooLong => "the guide title is longer than the allowed maximum",
            EmptyStateError::BodyTooLong => "the guide body is longer than the allowed maximum",
            EmptyStateError::EmptyKey => "the i18n key is empty",
            EmptyStateError::KeyTooLong => "the i18n key is longer than the allowed maximum",
            EmptyStateError::GuidePointsTooMany => "there are more guide points than the allowed maximum",
        };
        f.write_str(text)
    }
}

impl std::error::Error for EmptyStateError {}

/// The first `max_chars` characters of `text`, never splitting a character.
fn clip_chars(text: &str, max_chars: usize) -> String {
    text.chars().take(max_chars).collect()
}

/// Cut `points` to [`MAX_GUIDE_POINTS`].
fn cap_guides(mut points: Vec<GuidePoint>) -> Vec<GuidePoint> {
    points.truncate(MAX_GUIDE_POINTS);
    points
}

/// Build a guide point from trusted literals, clipping every string to its
/// bound. Used for the built-in guide points, whose text is already inside the
/// limits, so it needs no `Result` and never panics.
fn trusted_guide(title: &str, body: &str, title_key: &str, body_key: &str) -> GuidePoint {
    GuidePoint {
        title: clip_chars(title.trim(), MAX_TITLE_CHARS),
        body: clip_chars(body, MAX_BODY_CHARS),
        title_key: clip_chars(title_key, MAX_KEY_CHARS),
        body_key: clip_chars(body_key, MAX_KEY_CHARS),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn facts(
        provider_configured: bool,
        prompt_empty: bool,
        results_empty: bool,
        first_use: bool,
    ) -> Facts {
        Facts {
            provider_configured,
            prompt_empty,
            results_empty,
            first_use,
        }
    }

    #[test]
    fn reason_selection_no_provider() {
        let state = EmptyState::from_facts(&facts(false, false, false, false));
        assert_eq!(state.as_ref().map(EmptyState::reason), Some(EmptyReason::NoProvider));
    }

    #[test]
    fn reason_selection_first_use() {
        let state = EmptyState::from_facts(&facts(false, true, true, true));
        assert_eq!(state.as_ref().map(EmptyState::reason), Some(EmptyReason::FirstUse));
        // First use outranks the other reasons while the panel is empty.
        let with_provider = EmptyState::from_facts(&facts(true, true, true, true));
        assert_eq!(
            with_provider.as_ref().map(EmptyState::reason),
            Some(EmptyReason::FirstUse)
        );
    }

    #[test]
    fn reason_selection_no_prompt() {
        let state = EmptyState::from_facts(&facts(true, true, true, false));
        assert_eq!(state.as_ref().map(EmptyState::reason), Some(EmptyReason::NoPrompt));
    }

    #[test]
    fn reason_selection_no_results() {
        let state = EmptyState::from_facts(&facts(true, false, true, false));
        assert_eq!(state.as_ref().map(EmptyState::reason), Some(EmptyReason::NoResults));
    }

    #[test]
    fn no_empty_state_when_ready() {
        assert!(EmptyState::from_facts(&Facts::ready()).is_none());
        assert!(EmptyState::from_facts(&facts(true, false, false, false)).is_none());
        // First use cannot hide a ready panel.
        assert!(EmptyState::from_facts(&facts(true, false, false, true)).is_none());
    }

    #[test]
    fn guide_points_per_reason() {
        for reason in EmptyReason::ALL {
            let points = reason.guide_points();
            assert!(!points.is_empty(), "reason {reason:?} has no guide points");
            assert!(points.len() <= MAX_GUIDE_POINTS);
            for point in &points {
                assert!(!point.title().is_empty());
                assert!(!point.title_key().is_empty());
                assert!(!point.body_key().is_empty());
                assert!(point.title().chars().count() <= MAX_TITLE_CHARS);
                assert!(point.body().chars().count() <= MAX_BODY_CHARS);
            }
        }
    }

    #[test]
    fn guide_points_match_state_and_are_ordered() {
        let card = match EmptyState::from_facts(&facts(true, true, true, false)) {
            Some(value) => value,
            None => panic!("expected an empty state"),
        };
        let expected = EmptyReason::NoPrompt.guide_points();
        assert_eq!(card.guide_points(), expected.as_slice());
    }

    #[test]
    fn guide_point_new_bounds() {
        let ok = GuidePoint::new("Title", "Body", "k.title", "k.body");
        assert!(ok.is_ok());
        let at_cap = "t".repeat(MAX_TITLE_CHARS);
        assert!(GuidePoint::new(&at_cap, "B", "k", "k").is_ok());
        let over_cap = "t".repeat(MAX_TITLE_CHARS + 1);
        assert_eq!(
            GuidePoint::new(&over_cap, "B", "k", "k"),
            Err(EmptyStateError::TitleTooLong)
        );
        let long_body = "b".repeat(MAX_BODY_CHARS + 1);
        assert_eq!(
            GuidePoint::new("T", &long_body, "k", "k"),
            Err(EmptyStateError::BodyTooLong)
        );
        assert_eq!(
            GuidePoint::new("   ", "B", "k", "k"),
            Err(EmptyStateError::EmptyTitle)
        );
        assert_eq!(
            GuidePoint::new("T", "B", "", "k"),
            Err(EmptyStateError::EmptyKey)
        );
        let long_key = "k".repeat(MAX_KEY_CHARS + 1);
        assert_eq!(
            GuidePoint::new("T", "B", &long_key, "k"),
            Err(EmptyStateError::KeyTooLong)
        );
    }

    #[test]
    fn quick_actions_order_and_availability() {
        let card = match EmptyState::from_facts(&facts(false, false, false, false)) {
            Some(value) => value,
            None => panic!("expected an empty state"),
        };
        let offers = card.quick_actions();
        assert_eq!(offers.len(), QuickAction::ALL.len());
        for (offer, expected) in offers.iter().zip(QuickAction::ALL) {
            assert_eq!(offer.action(), expected);
            assert_eq!(offer.available(), expected.available_for(EmptyReason::NoProvider));
        }
        // For NoProvider only ConfigureProvider and InsertExample are available.
        let available: Vec<QuickAction> = offers
            .iter()
            .filter(|offer| offer.available())
            .map(|offer| offer.action())
            .collect();
        assert_eq!(
            available,
            vec![QuickAction::ConfigureProvider, QuickAction::InsertExample]
        );
    }

    #[test]
    fn quick_action_availability_matrix() {
        // Start is only available once results are missing with a prompt set.
        assert!(QuickAction::Start.available_for(EmptyReason::NoResults));
        assert!(!QuickAction::Start.available_for(EmptyReason::NoProvider));
        assert!(!QuickAction::Start.available_for(EmptyReason::NoPrompt));
        assert!(!QuickAction::Start.available_for(EmptyReason::FirstUse));
        // ConfigureProvider only when no provider is configured.
        assert!(QuickAction::ConfigureProvider.available_for(EmptyReason::NoProvider));
        assert!(QuickAction::ConfigureProvider.available_for(EmptyReason::FirstUse));
        assert!(!QuickAction::ConfigureProvider.available_for(EmptyReason::NoPrompt));
        // InsertExample is always available.
        for reason in EmptyReason::ALL {
            assert!(QuickAction::InsertExample.available_for(reason));
        }
    }

    #[test]
    fn reason_and_action_codes_unique() {
        let mut reasons: Vec<&'static str> = Vec::new();
        for reason in EmptyReason::ALL {
            let code = reason.code();
            assert!(!code.is_empty());
            assert!(!reasons.contains(&code));
            reasons.push(code);
            assert_eq!(EmptyReason::from_code(code), Ok(reason));
        }
        assert_eq!(reasons.len(), EmptyReason::ALL.len());

        let mut actions: Vec<&'static str> = Vec::new();
        for action in QuickAction::ALL {
            let code = action.code();
            assert!(!code.is_empty());
            assert!(!actions.contains(&code));
            actions.push(code);
            assert_eq!(QuickAction::from_code(code), Ok(action));
            assert!(!action.label_key().is_empty());
        }
        assert_eq!(actions.len(), QuickAction::ALL.len());
    }

    #[test]
    fn title_keys_non_empty_and_unique() {
        let mut keys: Vec<&'static str> = Vec::new();
        for reason in EmptyReason::ALL {
            let key = reason.title_key();
            assert!(!key.is_empty());
            assert!(!keys.contains(&key));
            keys.push(key);
        }
        assert_eq!(keys.len(), EmptyReason::ALL.len());
    }

    #[test]
    fn unknown_codes_refused() {
        assert_eq!(
            EmptyReason::from_code("bogus"),
            Err(EmptyStateError::UnknownReason)
        );
        assert_eq!(
            QuickAction::from_code("bogus"),
            Err(EmptyStateError::UnknownAction)
        );
    }

    #[test]
    fn error_codes_unique_and_non_empty() {
        let mut codes: Vec<&'static str> = Vec::new();
        for error in EmptyStateError::ALL {
            let code = error.code();
            assert!(!code.is_empty());
            assert!(!codes.contains(&code));
            codes.push(code);
        }
        assert_eq!(codes.len(), EmptyStateError::ALL.len());
    }

    #[test]
    fn error_display_and_error_trait() {
        assert_eq!(
            EmptyStateError::UnknownAction.to_string(),
            "the code names no quick action"
        );
        assert_eq!(
            EmptyStateError::EmptyKey.to_string(),
            "the i18n key is empty"
        );
        let boxed: Box<dyn std::error::Error> = Box::new(EmptyStateError::TitleTooLong);
        assert_eq!(
            boxed.to_string(),
            "the guide title is longer than the allowed maximum"
        );
    }

    #[test]
    fn extreme_facts_never_panic() {
        for provider in [false, true] {
            for prompt_empty in [false, true] {
                for results_empty in [false, true] {
                    for first_use in [false, true] {
                        let state =
                            EmptyState::from_facts(&facts(provider, prompt_empty, results_empty, first_use));
                        if let Some(card) = state {
                            assert!(card.guide_points().len() <= MAX_GUIDE_POINTS);
                            assert_eq!(card.quick_actions().len(), QuickAction::ALL.len());
                            assert!(!card.title_key().is_empty());
                        }
                    }
                }
            }
        }
        // Empty and huge strings are refused, never panic.
        assert_eq!(
            GuidePoint::new("", "", "", ""),
            Err(EmptyStateError::EmptyTitle)
        );
        let huge = "x".repeat(MAX_BODY_CHARS * 4);
        assert!(GuidePoint::new("T", &huge, "k", "k").is_err());
    }
}
