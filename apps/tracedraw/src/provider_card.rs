//! The connection manager's provider card view model (E70).
//!
//! The connection manager keeps a list of provider connections. Each row in
//! that list is a card: a short provider summary, a status badge, a capability
//! count line and the edit, test, remove and set-default actions with their
//! availability. This module is that view model and nothing else.
//!
//! - [`ProviderCard`] is one provider card. It holds a bounded id, a
//!   [`ProviderSummary`] (name, model, base URL host and key reference only),
//!   a [`CardStatus`] and a [`CapabilityCounts`] summary.
//! - [`ProviderSummary`] never holds the key itself: only the key reference
//!   (`key_ref`) is kept, so neither [`ProviderCard::summary_line`], its
//!   `Debug` output nor [`ProviderCard::key_ref`] can show the secret.
//! - [`CardStatus`] (`Ready`, `Warning`, `Offline`, `NotConfigured`) is
//!   derived from the per-capability [`CapabilityChecks`] outcomes and the
//!   configuration's own validity by the documented rule on
//!   [`CardStatus::derive`].
//! - [`CardAction`] (`Edit`, `Test`, `Remove`, `SetDefault`) with, for each,
//!   an [`ActionAvailability`] that carries whether it is enabled and, when
//!   it is not, an [`ActionReason`] (`MissingKey`, `Busy`, `ReadOnly`,
//!   `LastProvider`). [`ProviderCard::actions`] returns them in a fixed
//!   order.
//! - [`ProviderCardSet`] is the whole list the manager shows: it refuses a
//!   duplicate id, remembers the default provider and marks the last provider
//!   so that it cannot be removed.
//! - [`CardError`] is the typed refusal with a unique stable code, an English
//!   `Display` and `std::error::Error`.
//!
//! The module is pure logic: no file system, environment, process, clock,
//! thread or network, so it compiles for wasm32 and is tested without a
//! running app. Every string it keeps is cut to a fixed character bound at a
//! character boundary, and the errors carry fixed English messages.

#![allow(dead_code)]

use crate::assistant::capability_check::{Capability, CapabilityChecks, Outcome};
use crate::assistant::provider::{BaseUrl, ProviderConfig, Secret};

/// The most characters a provider card id keeps.
pub const MAX_ID_CHARS: usize = 64;

/// The most characters one summary field (name, model, host, key reference)
/// keeps.
pub const MAX_TEXT_CHARS: usize = 120;

/// The most characters the one-line summary keeps.
pub const MAX_SUMMARY_CHARS: usize = 320;

/// The status badge of one provider card.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CardStatus {
    /// Every declared capability passed its check and the settings are valid.
    Ready,
    /// The card is usable in part: at least one capability failed while another
    /// passed, or some declared capabilities were never checked.
    Warning,
    /// The settings are valid and capabilities are declared, but nothing works:
    /// at least one check failed and none passed.
    Offline,
    /// Nothing is set up: the settings are not valid, or no capability is
    /// declared at all.
    NotConfigured,
}

impl CardStatus {
    /// The status derived from the capability counts and the configuration's
    /// own validity, by this documented rule (first match wins):
    ///
    /// 1. The settings are not valid: `NotConfigured`.
    /// 2. No capability is declared (every outcome is `Unsupported`):
    ///    `NotConfigured`.
    /// 3. At least one check failed and none passed: `Offline`.
    /// 4. At least one check failed while at least one passed: `Warning`.
    /// 5. Nothing failed but a declared capability was never checked:
    ///    `Warning`.
    /// 6. Otherwise (every declared capability passed): `Ready`.
    pub fn derive(counts: &CapabilityCounts, config_valid: bool) -> CardStatus {
        if !config_valid {
            return CardStatus::NotConfigured;
        }
        if counts.declared() == 0 {
            return CardStatus::NotConfigured;
        }
        if counts.failed() > 0 {
            if counts.passed() > 0 {
                CardStatus::Warning
            } else {
                CardStatus::Offline
            }
        } else if counts.unchecked() > 0 {
            CardStatus::Warning
        } else {
            CardStatus::Ready
        }
    }

    /// The status as a stable snake_case code, for the interface badge and for
    /// tests.
    pub fn code(self) -> &'static str {
        match self {
            CardStatus::Ready => "ready",
            CardStatus::Warning => "warning",
            CardStatus::Offline => "offline",
            CardStatus::NotConfigured => "not_configured",
        }
    }
}

/// The action a provider card offers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CardAction {
    /// Open the provider settings.
    Edit,
    /// Send a tiny connection test.
    Test,
    /// Remove the provider from the list.
    Remove,
    /// Make this provider the default one.
    SetDefault,
}

impl CardAction {
    /// Every action, in the order the card lists them.
    pub const ALL: [CardAction; 4] = [
        CardAction::Edit,
        CardAction::Test,
        CardAction::Remove,
        CardAction::SetDefault,
    ];

    /// The action as a stable snake_case code.
    pub fn code(self) -> &'static str {
        match self {
            CardAction::Edit => "edit",
            CardAction::Test => "test",
            CardAction::Remove => "remove",
            CardAction::SetDefault => "set_default",
        }
    }
}

/// Why an action is not available.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ActionReason {
    /// The provider has no key reference to test or use.
    MissingKey,
    /// A check or test is already running.
    Busy,
    /// The connection manager is currently read only.
    ReadOnly,
    /// The provider is the only one left and cannot be removed.
    LastProvider,
}

impl ActionReason {
    /// The reason as a stable snake_case code.
    pub fn code(self) -> &'static str {
        match self {
            ActionReason::MissingKey => "missing_key",
            ActionReason::Busy => "busy",
            ActionReason::ReadOnly => "read_only",
            ActionReason::LastProvider => "last_provider",
        }
    }
}

/// Whether one action is available, and why not when it is not.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ActionAvailability {
    action: CardAction,
    enabled: bool,
    reason: Option<ActionReason>,
}

impl ActionAvailability {
    /// The action this availability is about.
    pub fn action(&self) -> CardAction {
        self.action
    }

    /// Whether the action can be used now.
    pub fn enabled(&self) -> bool {
        self.enabled
    }

    /// Why the action is not available, or `None` when it is available.
    pub fn reason(&self) -> Option<ActionReason> {
        self.reason
    }

    /// The reason as a stable snake_case code, or `None` when it is available.
    pub fn reason_code(&self) -> Option<&'static str> {
        self.reason.map(ActionReason::code)
    }
}

/// The caller-supplied state that decides an action's availability.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ActionContext {
    /// A check or test is running.
    pub busy: bool,
    /// The connection manager is read only.
    pub read_only: bool,
    /// This provider is the only one left.
    pub is_last: bool,
}

/// The bounded summary one card shows: name, model, base URL host and the key
/// reference only. The secret itself is never part of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProviderSummary {
    name: String,
    model: String,
    host: String,
    key_ref: String,
}

impl ProviderSummary {
    /// The summary of `config`: the name, model, base URL host and key
    /// reference, each trimmed and bounded to [`MAX_TEXT_CHARS`]. The base URL
    /// is reduced to its host (and port) only; a malformed URL gives an empty
    /// host.
    fn from_config(config: &ProviderConfig) -> ProviderSummary {
        ProviderSummary {
            name: bound_chars(config.name.trim(), MAX_TEXT_CHARS),
            model: bound_chars(config.model.trim(), MAX_TEXT_CHARS),
            host: bound_chars(&host_of(&config.base_url), MAX_TEXT_CHARS),
            key_ref: bound_chars(config.key_ref.trim(), MAX_TEXT_CHARS),
        }
    }

    /// The provider name.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The model id.
    pub fn model(&self) -> &str {
        &self.model
    }

    /// The base URL host only (with its port when one is set).
    pub fn host(&self) -> &str {
        &self.host
    }

    /// The key reference only, never the key itself.
    pub fn key_ref(&self) -> &str {
        &self.key_ref
    }

    /// Whether any kept text contains `key`. Used to prove the card never holds
    /// the secret.
    fn contains_secret(&self, key: &str) -> bool {
        !key.is_empty()
            && (self.name.contains(key)
                || self.model.contains(key)
                || self.host.contains(key)
                || self.key_ref.contains(key))
    }
}

/// How many capabilities fell into each outcome, the card's capability summary.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct CapabilityCounts {
    passed: usize,
    failed: usize,
    unchecked: usize,
    unsupported: usize,
}

impl CapabilityCounts {
    /// Count the outcomes of every capability in `checks`.
    pub fn from_checks(checks: &CapabilityChecks) -> CapabilityCounts {
        let mut counts = CapabilityCounts::default();
        for capability in Capability::ALL {
            match checks.outcome(capability) {
                Outcome::Passed { .. } => counts.passed += 1,
                Outcome::Failed(_) => counts.failed += 1,
                Outcome::Unchecked => counts.unchecked += 1,
                Outcome::Unsupported(_) => counts.unsupported += 1,
            }
        }
        counts
    }

    /// How many capabilities passed.
    pub fn passed(&self) -> usize {
        self.passed
    }

    /// How many capabilities failed.
    pub fn failed(&self) -> usize {
        self.failed
    }

    /// How many capabilities were never checked.
    pub fn unchecked(&self) -> usize {
        self.unchecked
    }

    /// How many capabilities nothing declares.
    pub fn unsupported(&self) -> usize {
        self.unsupported
    }

    /// How many capabilities are declared (checked or not).
    pub fn declared(&self) -> usize {
        self.total() - self.unsupported
    }

    /// The number of capabilities summarised, always [`Capability::ALL`] length.
    pub fn total(&self) -> usize {
        Capability::ALL.len()
    }
}

/// One provider card: the bounded id, the summary, the status badge and the
/// capability counts. It never stores the key, only the key reference.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProviderCard {
    id: String,
    summary: ProviderSummary,
    status: CardStatus,
    capabilities: CapabilityCounts,
}

impl ProviderCard {
    /// Build the card of `config` checked by `checks`, named `id`. A blank id
    /// is refused with [`CardError::EmptyId`]. The id, the summary fields and
    /// every other string are bounded.
    pub fn build(
        id: &str,
        config: &ProviderConfig,
        checks: &CapabilityChecks,
    ) -> Result<ProviderCard, CardError> {
        let trimmed = id.trim();
        if trimmed.is_empty() {
            return Err(CardError::EmptyId);
        }
        let summary = ProviderSummary::from_config(config);
        let capabilities = CapabilityCounts::from_checks(checks);
        let status = CardStatus::derive(&capabilities, config.validate().is_ok());
        Ok(ProviderCard {
            id: bound_chars(trimmed, MAX_ID_CHARS),
            summary,
            status,
            capabilities,
        })
    }

    /// The bounded id.
    pub fn id(&self) -> &str {
        &self.id
    }

    /// The provider summary.
    pub fn summary(&self) -> &ProviderSummary {
        &self.summary
    }

    /// The status badge.
    pub fn status(&self) -> CardStatus {
        self.status
    }

    /// The status badge as a stable snake_case code.
    pub fn status_code(&self) -> &'static str {
        self.status.code()
    }

    /// The capability counts.
    pub fn capabilities(&self) -> &CapabilityCounts {
        &self.capabilities
    }

    /// The key reference only, never the key itself.
    pub fn key_ref(&self) -> &str {
        self.summary.key_ref()
    }

    /// A bounded one-line English summary with no secret: name, model, host and
    /// the key reference.
    pub fn summary_line(&self) -> String {
        let mut parts: Vec<String> = Vec::with_capacity(4);
        if !self.summary.name.is_empty() {
            parts.push(self.summary.name.clone());
        }
        if !self.summary.model.is_empty() {
            parts.push(self.summary.model.clone());
        }
        if !self.summary.host.is_empty() {
            parts.push(self.summary.host.clone());
        }
        if self.summary.key_ref.is_empty() {
            parts.push("no key".to_string());
        } else {
            parts.push(format!("key {}", self.summary.key_ref));
        }
        bound_chars(&parts.join(" | "), MAX_SUMMARY_CHARS)
    }

    /// Whether any text the card keeps contains `secret`. It is always false by
    /// construction, because the card stores only the key reference; the method
    /// exists so a test can prove the redaction guarantee.
    pub fn contains_secret(&self, secret: &Secret) -> bool {
        let key = secret.expose();
        if key.is_empty() {
            return false;
        }
        self.id.contains(key) || self.summary.contains_secret(key)
    }

    /// The availability of every action, in [`CardAction::ALL`] order.
    pub fn actions(&self, context: ActionContext) -> Vec<ActionAvailability> {
        CardAction::ALL
            .iter()
            .map(|action| self.action_for(*action, context))
            .collect()
    }

    /// The availability of one action under `context`.
    fn action_for(&self, action: CardAction, context: ActionContext) -> ActionAvailability {
        let has_key = !self.summary.key_ref.trim().is_empty();
        match action {
            CardAction::Edit => {
                if context.read_only {
                    ActionAvailability::deny(action, ActionReason::ReadOnly)
                } else {
                    ActionAvailability::allow(action)
                }
            }
            CardAction::Test => {
                if context.read_only {
                    ActionAvailability::deny(action, ActionReason::ReadOnly)
                } else if context.busy {
                    ActionAvailability::deny(action, ActionReason::Busy)
                } else if !has_key {
                    ActionAvailability::deny(action, ActionReason::MissingKey)
                } else {
                    ActionAvailability::allow(action)
                }
            }
            CardAction::Remove => {
                if context.read_only {
                    ActionAvailability::deny(action, ActionReason::ReadOnly)
                } else if context.is_last {
                    ActionAvailability::deny(action, ActionReason::LastProvider)
                } else {
                    ActionAvailability::allow(action)
                }
            }
            CardAction::SetDefault => {
                if context.read_only {
                    ActionAvailability::deny(action, ActionReason::ReadOnly)
                } else if !has_key {
                    ActionAvailability::deny(action, ActionReason::MissingKey)
                } else {
                    ActionAvailability::allow(action)
                }
            }
        }
    }
}

impl ActionAvailability {
    /// An available action.
    fn allow(action: CardAction) -> ActionAvailability {
        ActionAvailability {
            action,
            enabled: true,
            reason: None,
        }
    }

    /// An unavailable action with `reason`.
    fn deny(action: CardAction, reason: ActionReason) -> ActionAvailability {
        ActionAvailability {
            action,
            enabled: false,
            reason: Some(reason),
        }
    }
}

/// The whole list of provider cards the connection manager shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProviderCardSet {
    cards: Vec<ProviderCard>,
    default_id: Option<String>,
}

impl ProviderCardSet {
    /// Build the list from `entries`, each an `(id, config, checks)` triple. A
    /// blank id is refused with [`CardError::EmptyId`] and a repeated id with
    /// [`CardError::DuplicateId`]. The first card becomes the default.
    pub fn build(
        entries: &[(&str, &ProviderConfig, &CapabilityChecks)],
    ) -> Result<ProviderCardSet, CardError> {
        let mut cards: Vec<ProviderCard> = Vec::with_capacity(entries.len());
        for &(id, config, checks) in entries.iter() {
            let card = ProviderCard::build(id, config, checks)?;
            if cards.iter().any(|existing| existing.id() == card.id()) {
                return Err(CardError::DuplicateId);
            }
            cards.push(card);
        }
        let default_id = cards.first().map(|card| card.id().to_string());
        Ok(ProviderCardSet { cards, default_id })
    }

    /// The cards, in the order they were given.
    pub fn cards(&self) -> &[ProviderCard] {
        &self.cards
    }

    /// How many cards there are.
    pub fn len(&self) -> usize {
        self.cards.len()
    }

    /// Whether there is no card.
    pub fn is_empty(&self) -> bool {
        self.cards.is_empty()
    }

    /// The default provider's id, if there is one.
    pub fn default_id(&self) -> Option<&str> {
        self.default_id.as_deref()
    }

    /// The action state of the card named `id`, with `busy` and `read_only`
    /// supplied by the caller. A card is the last one when it is the only card.
    /// An unknown id gives `None`.
    pub fn action_context(
        &self,
        id: &str,
        busy: bool,
        read_only: bool,
    ) -> Option<ActionContext> {
        if self.cards.iter().any(|card| card.id() == id) {
            Some(ActionContext {
                busy,
                read_only,
                is_last: self.cards.len() <= 1,
            })
        } else {
            None
        }
    }

    /// Make the card named `id` the default. An unknown id is refused with
    /// [`CardError::UnknownId`].
    pub fn set_default(&mut self, id: &str) -> Result<(), CardError> {
        if self.cards.iter().any(|card| card.id() == id) {
            self.default_id = Some(id.to_string());
            Ok(())
        } else {
            Err(CardError::UnknownId)
        }
    }
}

/// Why a provider card or card set could not be built.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CardError {
    /// The card id is empty.
    EmptyId,
    /// A card with the same id is already in the set.
    DuplicateId,
    /// No card in the set has the requested id.
    UnknownId,
}

impl CardError {
    /// The refusal as a stable snake_case code.
    pub fn code(self) -> &'static str {
        match self {
            CardError::EmptyId => "empty_id",
            CardError::DuplicateId => "duplicate_id",
            CardError::UnknownId => "unknown_id",
        }
    }
}

impl std::fmt::Display for CardError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let message = match self {
            CardError::EmptyId => "the provider card id is empty",
            CardError::DuplicateId => "a provider card with this id already exists",
            CardError::UnknownId => "no provider card has this id",
        };
        f.write_str(message)
    }
}

impl std::error::Error for CardError {}

/// The host (with port when set) of `base_url`: its scheme and path removed. A
/// URL that does not parse gives an empty string.
fn host_of(base_url: &str) -> String {
    match BaseUrl::parse(base_url) {
        Ok(base) => {
            let origin = base.origin();
            match origin.split_once("://") {
                Some((_, authority)) => authority.to_string(),
                None => origin.clone(),
            }
        }
        Err(_) => String::new(),
    }
}

/// The first `max_chars` characters of `text`, never splitting a character.
fn bound_chars(text: &str, max_chars: usize) -> String {
    text.chars().take(max_chars).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::assistant::capability_check::{Failure, Unsupported};
    use crate::assistant::provider::{Capabilities, ProviderProtocol, DEFAULT_TIMEOUT_SECS};

    const SECRET: &str = "sk-super-secret-value";

    fn config() -> ProviderConfig {
        ProviderConfig {
            name: "Primary".to_string(),
            base_url: "https://api.example.com/v1".to_string(),
            protocol: ProviderProtocol::ChatCompletions,
            model: "gpt-x".to_string(),
            key_ref: "env:EXAMPLE_KEY".to_string(),
            timeout_secs: DEFAULT_TIMEOUT_SECS,
            max_concurrency: 2,
            cost_limit: Some(1.0),
            capabilities: Capabilities {
                text: true,
                tools: false,
                images: false,
            },
        }
    }

    fn passed() -> Outcome {
        Outcome::Passed {
            text: true,
            tools: false,
            model: None,
        }
    }

    fn failed(failure: Failure) -> Outcome {
        Outcome::Failed(failure)
    }

    fn unsupported() -> Outcome {
        Outcome::Unsupported(Unsupported::NotDeclared)
    }

    fn checks(values: [(Capability, Outcome); 4]) -> CapabilityChecks {
        let mut checks = CapabilityChecks::new();
        for (capability, outcome) in values {
            checks.record(capability, outcome);
        }
        checks
    }

    fn all_passed() -> CapabilityChecks {
        checks([
            (Capability::Text, passed()),
            (Capability::Vision, passed()),
            (Capability::Image, passed()),
            (Capability::Upscale, passed()),
        ])
    }

    fn all_unsupported() -> CapabilityChecks {
        checks([
            (Capability::Text, unsupported()),
            (Capability::Vision, unsupported()),
            (Capability::Image, unsupported()),
            (Capability::Upscale, unsupported()),
        ])
    }

    fn build(checks: &CapabilityChecks) -> ProviderCard {
        ProviderCard::build("primary", &config(), checks).expect("a card")
    }

    #[test]
    fn card_builds_from_valid_config() {
        let card = build(&all_passed());
        assert_eq!(card.id(), "primary");
        assert_eq!(card.summary().name(), "Primary");
        assert_eq!(card.summary().model(), "gpt-x");
        assert_eq!(card.summary().host(), "api.example.com");
        assert_eq!(card.key_ref(), "env:EXAMPLE_KEY");
        assert_eq!(card.status(), CardStatus::Ready);
        assert_eq!(card.status_code(), "ready");
    }

    #[test]
    fn empty_id_is_refused() {
        let result = ProviderCard::build("   ", &config(), &all_passed());
        assert!(matches!(result, Err(CardError::EmptyId)));
    }

    #[test]
    fn id_and_summary_are_bounded() {
        let long_id = "i".repeat(MAX_ID_CHARS + 30);
        let mut cfg = config();
        cfg.name = "n".repeat(MAX_TEXT_CHARS + 40);
        let card = ProviderCard::build(&long_id, &cfg, &all_passed()).expect("a card");
        assert_eq!(card.id().chars().count(), MAX_ID_CHARS);
        assert_eq!(card.summary().name().chars().count(), MAX_TEXT_CHARS);
    }

    #[test]
    fn status_not_configured_when_nothing_declared() {
        let card = build(&all_unsupported());
        assert_eq!(card.status(), CardStatus::NotConfigured);
        assert_eq!(card.status_code(), "not_configured");
    }

    #[test]
    fn status_not_configured_when_config_invalid() {
        let mut cfg = config();
        cfg.base_url = "http://api.example.com/v1".to_string();
        let card = ProviderCard::build("primary", &cfg, &all_passed()).expect("a card");
        assert_eq!(card.status(), CardStatus::NotConfigured);
    }

    #[test]
    fn status_offline_when_all_fail() {
        let card = build(&checks([
            (Capability::Text, failed(Failure::Unauthorized)),
            (Capability::Vision, failed(Failure::Timeout)),
            (Capability::Image, failed(Failure::NotFound)),
            (Capability::Upscale, failed(Failure::Http { status: 503 })),
        ]));
        assert_eq!(card.status(), CardStatus::Offline);
        assert_eq!(card.status_code(), "offline");
    }

    #[test]
    fn status_warning_when_partly_fail() {
        let card = build(&checks([
            (Capability::Text, passed()),
            (Capability::Vision, failed(Failure::Unauthorized)),
            (Capability::Image, unsupported()),
            (Capability::Upscale, unsupported()),
        ]));
        assert_eq!(card.status(), CardStatus::Warning);
        assert_eq!(card.status_code(), "warning");
    }

    #[test]
    fn status_warning_when_unchecked_remain() {
        // Text passed, the rest are fresh and therefore unchecked.
        let mut checks = CapabilityChecks::new();
        checks.record(Capability::Text, passed());
        let card = build(&checks);
        assert_eq!(card.status(), CardStatus::Warning);
    }

    #[test]
    fn capability_counts_reflect_outcomes() {
        let counts = CapabilityCounts::from_checks(&checks([
            (Capability::Text, passed()),
            (Capability::Vision, failed(Failure::Unauthorized)),
            (Capability::Image, unsupported()),
            (Capability::Upscale, unsupported()),
        ]));
        assert_eq!(counts.passed(), 1);
        assert_eq!(counts.failed(), 1);
        assert_eq!(counts.unchecked(), 0);
        assert_eq!(counts.unsupported(), 2);
        assert_eq!(counts.declared(), 2);
        assert_eq!(counts.total(), Capability::ALL.len());
    }

    #[test]
    fn actions_are_ordered_and_enabled_by_default() {
        let card = build(&all_passed());
        let actions = card.actions(ActionContext::default());
        assert_eq!(actions.len(), CardAction::ALL.len());
        for (availability, expected) in actions.iter().zip(CardAction::ALL) {
            assert_eq!(availability.action(), expected);
            assert!(availability.enabled(), "{expected:?}");
            assert_eq!(availability.reason(), None);
            assert_eq!(availability.reason_code(), None);
        }
    }

    #[test]
    fn busy_disables_test() {
        let card = build(&all_passed());
        let context = ActionContext {
            busy: true,
            ..ActionContext::default()
        };
        let actions = card.actions(context);
        let test = actions
            .iter()
            .find(|a| a.action() == CardAction::Test)
            .expect("a test action");
        assert!(!test.enabled());
        assert_eq!(test.reason(), Some(ActionReason::Busy));
        assert_eq!(test.reason_code(), Some("busy"));
        // Edit is unaffected by busy.
        let edit = actions
            .iter()
            .find(|a| a.action() == CardAction::Edit)
            .expect("an edit action");
        assert!(edit.enabled());
    }

    #[test]
    fn last_provider_cannot_be_removed() {
        let single = ProviderCardSet::build(&[("only", &config(), &all_passed())]).expect("a set");
        let context = single
            .action_context("only", false, false)
            .expect("a context");
        assert!(context.is_last);
        let card = single.cards().first().expect("a card");
        let remove = card
            .actions(context)
            .into_iter()
            .find(|a| a.action() == CardAction::Remove)
            .expect("a remove action");
        assert!(!remove.enabled());
        assert_eq!(remove.reason(), Some(ActionReason::LastProvider));

        // With two providers the first may be removed.
        let two = ProviderCardSet::build(&[
            ("first", &config(), &all_passed()),
            ("second", &config(), &all_passed()),
        ])
        .expect("a set");
        let context = two
            .action_context("first", false, false)
            .expect("a context");
        assert!(!context.is_last);
        let card = two.cards().first().expect("a card");
        let remove = card
            .actions(context)
            .into_iter()
            .find(|a| a.action() == CardAction::Remove)
            .expect("a remove action");
        assert!(remove.enabled());
    }

    #[test]
    fn read_only_disables_all_actions() {
        let card = build(&all_passed());
        let context = ActionContext {
            read_only: true,
            ..ActionContext::default()
        };
        for availability in card.actions(context) {
            assert!(!availability.enabled(), "{:?}", availability.action());
            assert_eq!(availability.reason(), Some(ActionReason::ReadOnly));
            assert_eq!(availability.reason_code(), Some("read_only"));
        }
    }

    #[test]
    fn missing_key_disables_test_and_set_default() {
        let mut cfg = config();
        cfg.key_ref = "   ".to_string();
        let card = ProviderCard::build("primary", &cfg, &all_passed()).expect("a card");
        let actions = card.actions(ActionContext::default());
        for action in [CardAction::Test, CardAction::SetDefault] {
            let availability = actions
                .iter()
                .find(|a| a.action() == action)
                .expect("an action");
            assert!(!availability.enabled(), "{action:?}");
            assert_eq!(availability.reason(), Some(ActionReason::MissingKey));
            assert_eq!(availability.reason_code(), Some("missing_key"));
        }
        // Edit and Remove do not need a key.
        for action in [CardAction::Edit, CardAction::Remove] {
            let availability = actions
                .iter()
                .find(|a| a.action() == action)
                .expect("an action");
            assert!(availability.enabled(), "{action:?}");
        }
    }

    #[test]
    fn summary_line_is_bounded_and_has_no_secret() {
        let card = build(&all_passed());
        let line = card.summary_line();
        assert!(line.contains("Primary"), "{line}");
        assert!(line.contains("gpt-x"), "{line}");
        assert!(line.contains("api.example.com"), "{line}");
        assert!(line.contains("env:EXAMPLE_KEY"), "{line}");
        assert!(line.chars().count() <= MAX_SUMMARY_CHARS);
        let secret = Secret::new(SECRET);
        assert!(!line.contains(secret.expose()));
    }

    #[test]
    fn key_ref_returns_reference_only() {
        let card = build(&all_passed());
        assert_eq!(card.key_ref(), "env:EXAMPLE_KEY");
        let secret = Secret::new(SECRET);
        assert_ne!(card.key_ref(), secret.expose());
        assert!(!card.key_ref().contains(secret.expose()));
    }

    #[test]
    fn card_never_contains_secret() {
        let card = build(&all_passed());
        let secret = Secret::new(SECRET);
        assert!(!card.contains_secret(&secret));
        assert!(!format!("{card:?}").contains(SECRET));
        assert!(!card.summary_line().contains(SECRET));
        // An empty secret is never found either.
        assert!(!card.contains_secret(&Secret::new("")));
    }

    #[test]
    fn set_refuses_duplicate_id() {
        let cfg = config();
        let chk = all_passed();
        let duplicate = ProviderCardSet::build(&[("dup", &cfg, &chk), ("dup", &cfg, &chk)]);
        assert!(matches!(duplicate, Err(CardError::DuplicateId)));
        let empty = ProviderCardSet::build(&[("  ", &cfg, &chk)]);
        assert!(matches!(empty, Err(CardError::EmptyId)));
    }

    #[test]
    fn set_default_flow() {
        let cfg = config();
        let chk = all_passed();
        let mut set = ProviderCardSet::build(&[("a", &cfg, &chk), ("b", &cfg, &chk)])
            .expect("a set");
        assert_eq!(set.len(), 2);
        assert_eq!(set.default_id(), Some("a"));
        set.set_default("b").expect("known id");
        assert_eq!(set.default_id(), Some("b"));
        assert!(matches!(set.set_default("missing"), Err(CardError::UnknownId)));
        assert!(set.action_context("missing", false, false).is_none());
    }

    #[test]
    fn error_codes_are_unique_and_non_empty() {
        let errors = [
            CardError::EmptyId,
            CardError::DuplicateId,
            CardError::UnknownId,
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
    fn error_display_and_trait_object() {
        for error in [
            CardError::EmptyId,
            CardError::DuplicateId,
            CardError::UnknownId,
        ] {
            assert!(!error.to_string().is_empty());
            let as_error: &dyn std::error::Error = &error;
            assert_eq!(as_error.to_string(), error.to_string());
        }
        assert_eq!(CardError::EmptyId.to_string(), "the provider card id is empty");
        assert_eq!(
            CardError::DuplicateId.to_string(),
            "a provider card with this id already exists"
        );
        assert_eq!(CardError::UnknownId.to_string(), "no provider card has this id");
    }

    #[test]
    fn status_action_and_reason_codes_are_stable() {
        assert_eq!(CardStatus::Ready.code(), "ready");
        assert_eq!(CardStatus::Warning.code(), "warning");
        assert_eq!(CardStatus::Offline.code(), "offline");
        assert_eq!(CardStatus::NotConfigured.code(), "not_configured");
        assert_eq!(CardAction::Edit.code(), "edit");
        assert_eq!(CardAction::Test.code(), "test");
        assert_eq!(CardAction::Remove.code(), "remove");
        assert_eq!(CardAction::SetDefault.code(), "set_default");
        assert_eq!(ActionReason::MissingKey.code(), "missing_key");
        assert_eq!(ActionReason::Busy.code(), "busy");
        assert_eq!(ActionReason::ReadOnly.code(), "read_only");
        assert_eq!(ActionReason::LastProvider.code(), "last_provider");
    }

    #[test]
    fn no_panic_on_extremes() {
        // An empty set builds with no default.
        let empty = ProviderCardSet::build(&[]).expect("an empty set");
        assert!(empty.is_empty());
        assert_eq!(empty.len(), 0);
        assert_eq!(empty.default_id(), None);

        // An empty configuration still builds a card, marked not configured.
        let bare = ProviderConfig {
            name: String::new(),
            base_url: String::new(),
            protocol: ProviderProtocol::Responses,
            model: String::new(),
            key_ref: String::new(),
            timeout_secs: DEFAULT_TIMEOUT_SECS,
            max_concurrency: 1,
            cost_limit: None,
            capabilities: Capabilities {
                text: false,
                tools: false,
                images: false,
            },
        };
        let card = ProviderCard::build("bare", &bare, &CapabilityChecks::new()).expect("a card");
        assert_eq!(card.status(), CardStatus::NotConfigured);
        // A malformed base URL gives an empty host, never a panic.
        assert_eq!(card.summary().host(), "");
        // The summary line is still bounded and has no secret.
        assert!(card.summary_line().chars().count() <= MAX_SUMMARY_CHARS);
        assert!(!card.contains_secret(&Secret::new(SECRET)));
    }
}
