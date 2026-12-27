//! The top overview dashboard of the connection manager (E69).
//!
//! The connection manager keeps two connections, one for text planning and one
//! for image generation. This module turns the outcomes of the per-capability
//! checks ([`CapabilityChecks`] from [`crate::assistant::capability_check`])
//! into the small model the overview area of that panel shows: an online and
//! offline summary, one status card per channel, the time of the last check, a
//! one-click check button with its busy state, the three overall states
//! (nothing configured, partly available, all available, plus offline), and an
//! offline reason whose fix target names the part of the panel to open.
//!
//! It is pure logic only: no interface, no file system, no clock, no network
//! and no threads, so it compiles for wasm32 and can be tested without a
//! running app. The time of the last check is caller-supplied milliseconds and
//! is never read here.
//!
//! What it offers:
//! - [`OverviewState`]: `NotConfigured`, `PartiallyAvailable`, `AllAvailable`,
//!   `Offline`, each with a stable snake_case [`OverviewState::code`].
//! - [`ChannelId`] and [`ChannelCard`]: the two channels with their status, a
//!   bounded detail line and a stable id. The capabilities each channel covers
//!   are documented on [`ChannelId::capabilities`].
//! - [`Overview`]: built from a real [`CapabilityChecks`]
//!   ([`Overview::from_checks`]) or from caller-supplied outcomes
//!   ([`Overview::from_outcomes`]). It computes [`Overview::state`],
//!   [`Overview::available_count`], [`Overview::total_count`],
//!   [`Overview::online`], [`Overview::channel_cards`],
//!   [`Overview::last_checked_ms`], the [`Overview::busy`] flag with
//!   [`Overview::start_check`] and [`Overview::finish_check`] transitions,
//!   [`Overview::check_button`] and [`Overview::offline_reason`], and maps a
//!   requested [`PanelArea`] to the area to open with [`Overview::fix_target`].
//! - [`OfflineReason`] and [`OfflineKind`]: why the overview is not usable and
//!   the documented [`PanelArea`] that fixes it.
//! - [`CheckState`] and [`CheckButton`]: the one-click check's `Idle`, `Busy`,
//!   `Done` state with a bounded result hint.
//! - [`OverviewError`]: the typed refusals of [`Overview::from_outcomes`], each
//!   with a unique stable snake_case [`OverviewError::code`], English
//!   [`Display`](std::fmt::Display) and [`std::error::Error`].
//!
//! The module never echoes unbounded input: a caller's reason or detail text is
//! cut to its bound at a character boundary, and the errors carry fixed English
//! messages.

// The panel wires this in a later pull request; the pure model and its tests
// stand on their own now.
#![allow(dead_code)]

use crate::assistant::capability_check::{Capability, CapabilityChecks, Failure, Outcome};
use crate::assistant::provider::ConfigError;

/// The most milliseconds the overview keeps for the last check. A longer value,
/// for example a check that hung before it was given up on, or a caller that
/// passes an absurd number, is clamped so the summary never shows an absurd
/// number.
pub const MAX_ELAPSED_MS: u64 = 600_000;

/// The most characters a channel card detail line keeps.
pub const MAX_DETAIL_CHARS: usize = 120;

/// The most characters an offline reason detail keeps.
pub const MAX_REASON_CHARS: usize = 200;

/// The most characters the one-click check result hint keeps.
pub const MAX_HINT_CHARS: usize = 200;

/// The number of channels the overview shows. It equals [`ChannelId::ALL`]
/// length, so every channel always has a card.
pub const MAX_CHANNELS: usize = 2;

/// The detail of the not-configured offline reason.
const NOT_CONFIGURED_DETAIL: &str = "no channel is configured";

/// The three overall states of the connection manager plus the offline case.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum OverviewState {
    /// No channel is configured yet: nothing is declared or checked, so nothing
    /// can be used.
    NotConfigured,
    /// At least one channel is online, but not all of them are.
    PartiallyAvailable,
    /// Every channel is online.
    AllAvailable,
    /// Channels are configured but none of them is online: every declared
    /// capability that was checked failed.
    Offline,
}

impl OverviewState {
    /// The state as a stable snake_case code, for the interface table and for
    /// tests.
    pub fn code(self) -> &'static str {
        match self {
            OverviewState::NotConfigured => "not_configured",
            OverviewState::PartiallyAvailable => "partially_available",
            OverviewState::AllAvailable => "all_available",
            OverviewState::Offline => "offline",
        }
    }
}

/// One of the two connections the overview shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ChannelId {
    /// Text planning: the Fangcun Assistant.
    Text,
    /// Image generation: the AI Generate panel.
    Image,
}

impl ChannelId {
    /// Every channel, in the order the panel lists them.
    pub const ALL: [ChannelId; 2] = [ChannelId::Text, ChannelId::Image];

    /// The channel as a stable snake_case code, for the interface and tests.
    pub fn code(self) -> &'static str {
        match self {
            ChannelId::Text => "text",
            ChannelId::Image => "image",
        }
    }

    /// The language key of the channel's name, reusing the connection
    /// manager's existing keys.
    pub fn name_key(self) -> &'static str {
        match self {
            ChannelId::Text => "conn.text",
            ChannelId::Image => "conn.image",
        }
    }

    /// The capabilities this channel's card reflects.
    ///
    /// The text planning connection serves the text and vision capabilities, so
    /// its card is `Capability::Text` and `Capability::Vision`. The image
    /// generation connection serves image generation and upscaling, so its card
    /// is `Capability::Image` and `Capability::Upscale`. This is the same
    /// grouping the capability checks use when an edit to one service must not
    /// touch the other: text and vision on one side, image and upscale on the
    /// other.
    pub fn capabilities(self) -> [Capability; 2] {
        match self {
            ChannelId::Text => [Capability::Text, Capability::Vision],
            ChannelId::Image => [Capability::Image, Capability::Upscale],
        }
    }
}

/// The status of one channel card, derived from its capabilities' outcomes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ChannelStatus {
    /// At least one of the channel's capabilities passed.
    Online,
    /// None passed, but at least one was checked and failed.
    Offline,
    /// None passed and none failed, but at least one is declared and not checked
    /// yet.
    Pending,
    /// None of the channel's capabilities is declared, so nothing is set up.
    NotConfigured,
}

impl ChannelStatus {
    /// The status as a stable snake_case code.
    pub fn code(self) -> &'static str {
        match self {
            ChannelStatus::Online => "online",
            ChannelStatus::Offline => "offline",
            ChannelStatus::Pending => "pending",
            ChannelStatus::NotConfigured => "not_configured",
        }
    }

    /// Whether the status means the channel is usable.
    pub fn online(self) -> bool {
        self == ChannelStatus::Online
    }
}

/// One channel status card: the channel, its status and a bounded detail line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChannelCard {
    id: ChannelId,
    status: ChannelStatus,
    detail: String,
}

impl ChannelCard {
    /// The channel this card is about.
    pub fn id(&self) -> ChannelId {
        self.id
    }

    /// The status of the channel.
    pub fn status(&self) -> ChannelStatus {
        self.status
    }

    /// The bounded detail line, a short ASCII text or a capability failure key.
    pub fn detail(&self) -> &str {
        &self.detail
    }

    /// Whether the channel is online.
    pub fn online(&self) -> bool {
        self.status.online()
    }
}

/// The part of the connection panel an offline reason points at, so that one
/// click can open the area to fix.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum PanelArea {
    /// The provider settings: name, protocol and general options.
    #[default]
    Provider,
    /// The key reference and the session key.
    Key,
    /// The base URL.
    Url,
    /// The model id.
    Model,
    /// Which capabilities the connection declares and the checks themselves.
    Capabilities,
}

impl PanelArea {
    /// The area as a stable snake_case code.
    pub fn code(self) -> &'static str {
        match self {
            PanelArea::Provider => "provider",
            PanelArea::Key => "key",
            PanelArea::Url => "url",
            PanelArea::Model => "model",
            PanelArea::Capabilities => "capabilities",
        }
    }
}

/// Why the overview is not usable and which panel area fixes it. It is an enum
/// so the code and the fix target are fixed and never echo a key or a message.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum OfflineKind {
    /// Nothing is configured yet.
    NotConfigured,
    /// The provider name is empty.
    MissingName,
    /// A provider setting (timeout, concurrency, cost cap) is out of range.
    BadProvider,
    /// The model id is empty.
    MissingModel,
    /// The key reference or the resolved key is missing.
    MissingKey,
    /// The base URL is malformed, not HTTPS, or carries user information.
    BadUrl,
    /// The service refused the key (401 or 403).
    Unauthorized,
    /// The endpoint was not found (404): the base URL path or the model id.
    NotFound,
    /// Too many requests (429).
    RateLimited,
    /// Another non-success status.
    ServerError,
    /// The answer did not have the shape the protocol expects.
    BadResponse,
    /// The request timed out.
    Timeout,
    /// The request could not be sent or no answer came.
    Transport,
}

impl OfflineKind {
    /// The kind as a stable snake_case code.
    pub fn code(self) -> &'static str {
        match self {
            OfflineKind::NotConfigured => "not_configured",
            OfflineKind::MissingName => "missing_name",
            OfflineKind::BadProvider => "bad_provider",
            OfflineKind::MissingModel => "missing_model",
            OfflineKind::MissingKey => "missing_key",
            OfflineKind::BadUrl => "bad_url",
            OfflineKind::Unauthorized => "unauthorized",
            OfflineKind::NotFound => "not_found",
            OfflineKind::RateLimited => "rate_limited",
            OfflineKind::ServerError => "server_error",
            OfflineKind::BadResponse => "bad_response",
            OfflineKind::Timeout => "timeout",
            OfflineKind::Transport => "transport",
        }
    }

    /// The panel area that fixes this kind.
    pub fn fix_target(self) -> PanelArea {
        match self {
            OfflineKind::NotConfigured => PanelArea::Capabilities,
            OfflineKind::MissingName => PanelArea::Provider,
            OfflineKind::BadProvider => PanelArea::Provider,
            OfflineKind::MissingModel => PanelArea::Model,
            OfflineKind::MissingKey => PanelArea::Key,
            OfflineKind::BadUrl => PanelArea::Url,
            OfflineKind::Unauthorized => PanelArea::Key,
            OfflineKind::NotFound => PanelArea::Url,
            OfflineKind::RateLimited => PanelArea::Provider,
            OfflineKind::ServerError => PanelArea::Provider,
            OfflineKind::BadResponse => PanelArea::Provider,
            OfflineKind::Timeout => PanelArea::Provider,
            OfflineKind::Transport => PanelArea::Url,
        }
    }
}

/// Why the overview is offline, with a bounded detail and the area to fix.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OfflineReason {
    kind: OfflineKind,
    detail: String,
}

impl OfflineReason {
    /// A reason of `kind` with `detail` bounded to [`MAX_REASON_CHARS`] at a
    /// character boundary.
    pub fn new(kind: OfflineKind, detail: &str) -> OfflineReason {
        OfflineReason {
            kind,
            detail: bound_chars(detail, MAX_REASON_CHARS),
        }
    }

    /// The reason built from a real check failure. The detail is the failure's
    /// own stable interface key, so no message or key is duplicated or echoed.
    fn from_failure(failure: &Failure) -> OfflineReason {
        OfflineReason::new(kind_from_failure(failure), failure.key())
    }

    /// The kind of the reason.
    pub fn kind(&self) -> OfflineKind {
        self.kind
    }

    /// The kind as a stable snake_case code.
    pub fn code(&self) -> &'static str {
        self.kind.code()
    }

    /// The bounded detail text.
    pub fn detail(&self) -> &str {
        &self.detail
    }

    /// The panel area that fixes this reason.
    pub fn fix_target(&self) -> PanelArea {
        self.kind.fix_target()
    }
}

/// The one-click check's state.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CheckState {
    /// No check is running and none finished since the last edit.
    Idle,
    /// A check is running.
    Busy,
    /// A check finished and its result is shown.
    Done,
}

impl CheckState {
    /// The state as a stable snake_case code.
    pub fn code(self) -> &'static str {
        match self {
            CheckState::Idle => "idle",
            CheckState::Busy => "busy",
            CheckState::Done => "done",
        }
    }
}

/// The one-click check button: its state and a bounded result hint built from
/// the latest outcomes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CheckButton {
    state: CheckState,
    hint: String,
}

impl Default for CheckButton {
    fn default() -> CheckButton {
        CheckButton {
            state: CheckState::Idle,
            hint: String::new(),
        }
    }
}

impl CheckButton {
    /// The button state.
    pub fn state(&self) -> CheckState {
        self.state
    }

    /// The state as a stable snake_case code.
    pub fn code(&self) -> &'static str {
        self.state.code()
    }

    /// The bounded result hint, empty until a check finishes.
    pub fn hint(&self) -> &str {
        &self.hint
    }

    /// Whether the button is idle.
    pub fn is_idle(&self) -> bool {
        self.state == CheckState::Idle
    }

    /// Whether a check is running.
    pub fn is_busy(&self) -> bool {
        self.state == CheckState::Busy
    }

    /// Whether a check finished and its result is shown.
    pub fn is_done(&self) -> bool {
        self.state == CheckState::Done
    }
}

/// The overview of the connection manager: the two channel cards, the summary
/// counts, the last-check time, the busy flag and the one-click check button.
#[derive(Debug, Clone)]
pub struct Overview {
    checks: CapabilityChecks,
    busy: bool,
    last_checked_ms: Option<u64>,
    check: CheckButton,
}

impl Default for Overview {
    fn default() -> Overview {
        Overview::from_checks(&CapabilityChecks::new())
    }
}

impl Overview {
    /// An overview over the real capability checks, with nothing running, no
    /// last check and an idle check button.
    pub fn from_checks(checks: &CapabilityChecks) -> Overview {
        Overview {
            checks: checks.clone(),
            busy: false,
            last_checked_ms: None,
            check: CheckButton::default(),
        }
    }

    /// An overview from caller-supplied outcomes. Missing capabilities stay
    /// unchecked. A duplicate capability or more than [`Capability::ALL`] length
    /// entries is refused with an [`OverviewError`], before anything is built.
    pub fn from_outcomes(outcomes: &[(Capability, Outcome)]) -> Result<Overview, OverviewError> {
        if outcomes.len() > Capability::ALL.len() {
            return Err(OverviewError::TooManyOutcomes);
        }
        let mut seen: Vec<Capability> = Vec::with_capacity(outcomes.len());
        for (capability, _) in outcomes.iter() {
            if seen.contains(capability) {
                return Err(OverviewError::DuplicateCapability);
            }
            seen.push(*capability);
        }
        let mut checks = CapabilityChecks::new();
        for (capability, outcome) in outcomes.iter() {
            checks.record(*capability, outcome.clone());
        }
        Ok(Overview {
            checks,
            busy: false,
            last_checked_ms: None,
            check: CheckButton::default(),
        })
    }

    /// The outcome of `capability`.
    pub fn outcome(&self, capability: Capability) -> &Outcome {
        self.checks.outcome(capability)
    }

    /// The overall state of the overview.
    pub fn state(&self) -> OverviewState {
        let cards = self.channel_cards();
        let online = cards.iter().filter(|card| card.online()).count();
        if online == cards.len() && !cards.is_empty() {
            return OverviewState::AllAvailable;
        }
        if online > 0 {
            return OverviewState::PartiallyAvailable;
        }
        let any_failed = cards
            .iter()
            .any(|card| card.status() == ChannelStatus::Offline);
        if any_failed {
            OverviewState::Offline
        } else {
            OverviewState::NotConfigured
        }
    }

    /// How many channels are online.
    pub fn available_count(&self) -> usize {
        self.channel_cards()
            .iter()
            .filter(|card| card.online())
            .count()
    }

    /// The number of channels the overview shows, always [`MAX_CHANNELS`].
    pub fn total_count(&self) -> usize {
        self.channel_cards().len()
    }

    /// Whether at least one channel is online, so the assistant can do
    /// something.
    pub fn online(&self) -> bool {
        self.available_count() > 0
    }

    /// The status card of every channel, in [`ChannelId::ALL`] order.
    pub fn channel_cards(&self) -> Vec<ChannelCard> {
        let mut cards = Vec::with_capacity(MAX_CHANNELS);
        for id in ChannelId::ALL {
            cards.push(channel_card(&self.checks, id));
        }
        cards
    }

    /// The time of the last check in caller-supplied milliseconds, clamped to
    /// [`MAX_ELAPSED_MS`], if a check has finished.
    pub fn last_checked_ms(&self) -> Option<u64> {
        self.last_checked_ms
    }

    /// Set the last-check time directly, clamped to [`MAX_ELAPSED_MS`]. Use it
    /// when a check was abandoned or restored outside a full transition.
    pub fn set_last_checked_ms(&mut self, ms: u64) {
        self.last_checked_ms = Some(clamp_ms(ms));
    }

    /// Whether a check is on its way.
    pub fn busy(&self) -> bool {
        self.busy
    }

    /// Start the one-click check. A second start while busy is a no-op that
    /// returns `false`, so one click cannot queue two checks. Returns `true`
    /// when a check was started.
    pub fn start_check(&mut self) -> bool {
        if self.busy {
            return false;
        }
        self.busy = true;
        self.check.state = CheckState::Busy;
        true
    }

    /// Finish the one-click check: record the caller-measured `elapsed_ms`
    /// (clamped to [`MAX_ELAPSED_MS`]) as the last-check time, clear the busy
    /// flag and build the bounded result hint from the current outcomes.
    pub fn finish_check(&mut self, elapsed_ms: u64) {
        self.busy = false;
        self.last_checked_ms = Some(clamp_ms(elapsed_ms));
        let hint = self.hint_text();
        self.check = CheckButton {
            state: CheckState::Done,
            hint,
        };
    }

    /// The one-click check button.
    pub fn check_button(&self) -> &CheckButton {
        &self.check
    }

    /// The one-click check state.
    pub fn check_state(&self) -> CheckState {
        self.check.state
    }

    /// The bounded one-click check result hint.
    pub fn check_hint(&self) -> &str {
        self.check.hint()
    }

    /// Why the overview is not usable, if it is not: the not-configured case or
    /// the first failing capability in [`Capability::ALL`] order. It is `None`
    /// when at least one channel is online.
    pub fn offline_reason(&self) -> Option<OfflineReason> {
        match self.state() {
            OverviewState::AllAvailable | OverviewState::PartiallyAvailable => None,
            OverviewState::NotConfigured => {
                Some(OfflineReason::new(OfflineKind::NotConfigured, NOT_CONFIGURED_DETAIL))
            }
            OverviewState::Offline => match first_failure(&self.checks) {
                Some(failure) => Some(OfflineReason::from_failure(failure)),
                None => {
                    Some(OfflineReason::new(OfflineKind::NotConfigured, NOT_CONFIGURED_DETAIL))
                }
            },
        }
    }

    /// The panel area to open for `area`: the offline reason's target when there
    /// is one, else the requested `area` unchanged.
    pub fn fix_target(&self, area: PanelArea) -> PanelArea {
        match self.offline_reason() {
            Some(reason) => reason.fix_target(),
            None => area,
        }
    }

    /// The bounded result hint built from the current outcomes.
    fn hint_text(&self) -> String {
        let available = self.available_count();
        let total = self.total_count();
        let text = format!(
            "{available} of {total} channels online ({})",
            self.state().code()
        );
        bound_chars(&text, MAX_HINT_CHARS)
    }
}

/// The card of `id`, derived from the channel's capabilities' outcomes.
fn channel_card(checks: &CapabilityChecks, id: ChannelId) -> ChannelCard {
    let capabilities = id.capabilities();
    let status = channel_status(checks, id);
    let detail = match status {
        ChannelStatus::Online => {
            let ready = capabilities
                .iter()
                .copied()
                .filter(|capability| checks.outcome(*capability).available())
                .count();
            format!("{ready} of {} capabilities ready", capabilities.len())
        }
        ChannelStatus::Offline => {
            let mut key = "conn.cap_state_failed";
            for capability in capabilities {
                if let Outcome::Failed(failure) = checks.outcome(capability) {
                    key = failure.key();
                    break;
                }
            }
            key.to_string()
        }
        ChannelStatus::Pending => "not checked yet".to_string(),
        ChannelStatus::NotConfigured => "not configured".to_string(),
    };
    ChannelCard {
        id,
        status,
        detail: bound_chars(&detail, MAX_DETAIL_CHARS),
    }
}

/// The status of `id`, from its capabilities' outcomes.
fn channel_status(checks: &CapabilityChecks, id: ChannelId) -> ChannelStatus {
    let mut any_online = false;
    let mut any_failed = false;
    let mut any_pending = false;
    for capability in id.capabilities() {
        match checks.outcome(capability) {
            Outcome::Passed { .. } => any_online = true,
            Outcome::Failed(_) => any_failed = true,
            Outcome::Unchecked => any_pending = true,
            Outcome::Unsupported(_) => {}
        }
    }
    if any_online {
        ChannelStatus::Online
    } else if any_failed {
        ChannelStatus::Offline
    } else if any_pending {
        ChannelStatus::Pending
    } else {
        ChannelStatus::NotConfigured
    }
}

/// The first failing capability's failure in [`Capability::ALL`] order, if any.
fn first_failure(checks: &CapabilityChecks) -> Option<&Failure> {
    for capability in Capability::ALL {
        if let Outcome::Failed(failure) = checks.outcome(capability) {
            return Some(failure);
        }
    }
    None
}

/// The offline kind of a real check failure.
fn kind_from_failure(failure: &Failure) -> OfflineKind {
    match failure {
        Failure::Config(error) => match *error {
            ConfigError::EmptyName => OfflineKind::MissingName,
            ConfigError::EmptyModel => OfflineKind::MissingModel,
            ConfigError::EmptyKeyRef | ConfigError::EmptySecret => OfflineKind::MissingKey,
            ConfigError::BadBaseUrl
            | ConfigError::NotHttps
            | ConfigError::UserInfoNotAllowed => OfflineKind::BadUrl,
            ConfigError::ZeroTimeout
            | ConfigError::TimeoutTooLong
            | ConfigError::ZeroConcurrency
            | ConfigError::TooMuchConcurrency
            | ConfigError::BadCostLimit => OfflineKind::BadProvider,
        },
        Failure::Unauthorized => OfflineKind::Unauthorized,
        Failure::NotFound => OfflineKind::NotFound,
        Failure::RateLimited { .. } => OfflineKind::RateLimited,
        Failure::Http { .. } => OfflineKind::ServerError,
        Failure::BadResponse => OfflineKind::BadResponse,
        Failure::Timeout => OfflineKind::Timeout,
        Failure::Transport(_) => OfflineKind::Transport,
    }
}

/// `ms` clamped to [`MAX_ELAPSED_MS`].
fn clamp_ms(ms: u64) -> u64 {
    ms.min(MAX_ELAPSED_MS)
}

/// The first `max_chars` characters of `text`, never splitting a character.
fn bound_chars(text: &str, max_chars: usize) -> String {
    text.chars().take(max_chars).collect()
}

/// The refusal of [`Overview::from_outcomes`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OverviewError {
    /// More outcomes were offered than there are capabilities.
    TooManyOutcomes,
    /// The same capability appeared in more than one outcome.
    DuplicateCapability,
}

impl OverviewError {
    /// The refusal as a stable snake_case code.
    pub fn code(self) -> &'static str {
        match self {
            OverviewError::TooManyOutcomes => "too_many_outcomes",
            OverviewError::DuplicateCapability => "duplicate_capability",
        }
    }
}

impl std::fmt::Display for OverviewError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let message = match self {
            OverviewError::TooManyOutcomes => "too many outcomes for the capability set",
            OverviewError::DuplicateCapability => "a capability appears more than once",
        };
        f.write_str(message)
    }
}

impl std::error::Error for OverviewError {}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::assistant::capability_check::Unsupported;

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

    fn not_configured() -> CapabilityChecks {
        checks([
            (Capability::Text, unsupported()),
            (Capability::Vision, unsupported()),
            (Capability::Image, unsupported()),
            (Capability::Upscale, unsupported()),
        ])
    }

    fn all_available() -> CapabilityChecks {
        checks([
            (Capability::Text, passed()),
            (Capability::Vision, passed()),
            (Capability::Image, passed()),
            (Capability::Upscale, passed()),
        ])
    }

    #[test]
    fn state_from_none_configured() {
        let overview = Overview::from_checks(&not_configured());
        assert_eq!(overview.state(), OverviewState::NotConfigured);
        assert_eq!(overview.available_count(), 0);
        assert_eq!(overview.total_count(), MAX_CHANNELS);
        assert!(!overview.online());
        let cards = overview.channel_cards();
        assert_eq!(cards.len(), MAX_CHANNELS);
        for card in &cards {
            assert_eq!(card.status(), ChannelStatus::NotConfigured);
            assert!(!card.online());
        }
        let reason = overview.offline_reason().expect("a reason");
        assert_eq!(reason.kind(), OfflineKind::NotConfigured);
        assert_eq!(reason.code(), "not_configured");
        assert_eq!(reason.fix_target(), PanelArea::Capabilities);
    }

    #[test]
    fn state_partial() {
        // Text online, image refused: partly available.
        let overview = Overview::from_checks(&checks([
            (Capability::Text, passed()),
            (Capability::Vision, unsupported()),
            (Capability::Image, failed(Failure::Unauthorized)),
            (Capability::Upscale, unsupported()),
        ]));
        assert_eq!(overview.state(), OverviewState::PartiallyAvailable);
        assert_eq!(overview.available_count(), 1);
        assert!(overview.online());
        let cards = overview.channel_cards();
        assert_eq!(cards[0].status(), ChannelStatus::Online);
        assert_eq!(cards[1].status(), ChannelStatus::Offline);
        // At least one channel is online, so there is no overall offline reason.
        assert!(overview.offline_reason().is_none());
    }

    #[test]
    fn state_all_available() {
        let overview = Overview::from_checks(&all_available());
        assert_eq!(overview.state(), OverviewState::AllAvailable);
        assert_eq!(overview.available_count(), MAX_CHANNELS);
        assert!(overview.online());
        for card in overview.channel_cards() {
            assert_eq!(card.status(), ChannelStatus::Online);
        }
        assert!(overview.offline_reason().is_none());
    }

    #[test]
    fn state_offline() {
        // Both channels were checked and refused.
        let overview = Overview::from_checks(&checks([
            (Capability::Text, failed(Failure::Unauthorized)),
            (Capability::Vision, unsupported()),
            (Capability::Image, failed(Failure::Timeout)),
            (Capability::Upscale, unsupported()),
        ]));
        assert_eq!(overview.state(), OverviewState::Offline);
        assert_eq!(overview.available_count(), 0);
        assert!(!overview.online());
        let reason = overview.offline_reason().expect("a reason");
        // The first failing capability in Capability::ALL order is Text.
        assert_eq!(reason.kind(), OfflineKind::Unauthorized);
        assert_eq!(reason.fix_target(), PanelArea::Key);
    }

    #[test]
    fn channel_mapping_covers_the_documented_pair() {
        assert_eq!(
            ChannelId::Text.capabilities(),
            [Capability::Text, Capability::Vision]
        );
        assert_eq!(
            ChannelId::Image.capabilities(),
            [Capability::Image, Capability::Upscale]
        );
        // Vision passing alone makes the text channel online.
        let vision_only = Overview::from_checks(&checks([
            (Capability::Text, unsupported()),
            (Capability::Vision, passed()),
            (Capability::Image, unsupported()),
            (Capability::Upscale, unsupported()),
        ]));
        let cards = vision_only.channel_cards();
        assert_eq!(cards[0].id(), ChannelId::Text);
        assert_eq!(cards[0].status(), ChannelStatus::Online);
        assert_eq!(cards[1].id(), ChannelId::Image);
        assert_eq!(cards[1].status(), ChannelStatus::NotConfigured);

        // Upscale passing alone makes the image channel online.
        let upscale_only = Overview::from_checks(&checks([
            (Capability::Text, unsupported()),
            (Capability::Vision, unsupported()),
            (Capability::Image, unsupported()),
            (Capability::Upscale, passed()),
        ]));
        let cards = upscale_only.channel_cards();
        assert_eq!(cards[0].status(), ChannelStatus::NotConfigured);
        assert_eq!(cards[1].status(), ChannelStatus::Online);
    }

    #[test]
    fn busy_start_finish_and_double_start_no_op() {
        let mut overview = Overview::from_checks(&all_available());
        assert!(!overview.busy());
        assert!(overview.start_check());
        assert!(overview.busy());
        assert_eq!(overview.check_state(), CheckState::Busy);
        // A second start while busy is refused and changes nothing.
        assert!(!overview.start_check());
        assert!(overview.busy());
        overview.finish_check(120);
        assert!(!overview.busy());
        assert_eq!(overview.check_state(), CheckState::Done);
        assert_eq!(overview.last_checked_ms(), Some(120));
        // After finishing, a new check can start.
        assert!(overview.start_check());
        assert!(overview.busy());
    }

    #[test]
    fn last_checked_timestamp() {
        let mut overview = Overview::from_checks(&all_available());
        assert_eq!(overview.last_checked_ms(), None);
        overview.set_last_checked_ms(4_242);
        assert_eq!(overview.last_checked_ms(), Some(4_242));
        overview.finish_check(77);
        assert_eq!(overview.last_checked_ms(), Some(77));
    }

    #[test]
    fn offline_reasons_map_to_fix_targets() {
        let cases = [
            (Failure::Config(ConfigError::EmptySecret), OfflineKind::MissingKey, PanelArea::Key),
            (Failure::Config(ConfigError::EmptyKeyRef), OfflineKind::MissingKey, PanelArea::Key),
            (Failure::Config(ConfigError::EmptyModel), OfflineKind::MissingModel, PanelArea::Model),
            (Failure::Config(ConfigError::EmptyName), OfflineKind::MissingName, PanelArea::Provider),
            (Failure::Config(ConfigError::BadBaseUrl), OfflineKind::BadUrl, PanelArea::Url),
            (Failure::Config(ConfigError::NotHttps), OfflineKind::BadUrl, PanelArea::Url),
            (
                Failure::Config(ConfigError::ZeroTimeout),
                OfflineKind::BadProvider,
                PanelArea::Provider,
            ),
            (Failure::Unauthorized, OfflineKind::Unauthorized, PanelArea::Key),
            (Failure::NotFound, OfflineKind::NotFound, PanelArea::Url),
            (
                Failure::RateLimited {
                    retry_after_secs: Some(7),
                },
                OfflineKind::RateLimited,
                PanelArea::Provider,
            ),
            (Failure::Http { status: 503 }, OfflineKind::ServerError, PanelArea::Provider),
            (Failure::BadResponse, OfflineKind::BadResponse, PanelArea::Provider),
            (Failure::Timeout, OfflineKind::Timeout, PanelArea::Provider),
            (
                Failure::Transport("no host".to_string()),
                OfflineKind::Transport,
                PanelArea::Url,
            ),
        ];
        for (failure, kind, target) in cases {
            let reason = OfflineReason::from_failure(&failure);
            assert_eq!(reason.kind(), kind, "{failure:?}");
            assert_eq!(reason.fix_target(), target, "{failure:?}");
            assert!(!reason.detail().is_empty());
            assert!(reason.detail().chars().count() <= MAX_REASON_CHARS);
        }

        // fix_target: the reason wins while offline, the caller's area wins when
        // the overview is usable.
        let offline = Overview::from_checks(&checks([
            (Capability::Text, failed(Failure::Unauthorized)),
            (Capability::Vision, unsupported()),
            (Capability::Image, failed(Failure::Timeout)),
            (Capability::Upscale, unsupported()),
        ]));
        assert_eq!(offline.fix_target(PanelArea::Provider), PanelArea::Key);
        let online = Overview::from_checks(&all_available());
        assert_eq!(online.fix_target(PanelArea::Model), PanelArea::Model);
    }

    #[test]
    fn check_button_state_and_hint() {
        let mut overview = Overview::from_checks(&checks([
            (Capability::Text, passed()),
            (Capability::Vision, unsupported()),
            (Capability::Image, failed(Failure::Unauthorized)),
            (Capability::Upscale, unsupported()),
        ]));
        assert_eq!(overview.check_button().code(), "idle");
        assert_eq!(overview.check_state(), CheckState::Idle);
        assert!(overview.check_hint().is_empty());

        assert!(overview.start_check());
        assert_eq!(overview.check_state(), CheckState::Busy);
        assert_eq!(overview.check_button().code(), "busy");

        overview.finish_check(50);
        assert_eq!(overview.check_state(), CheckState::Done);
        assert_eq!(overview.check_button().code(), "done");
        let hint = overview.check_hint();
        assert!(!hint.is_empty());
        assert!(hint.contains("of 2 channels online"), "{hint}");
        assert!(hint.contains("partially_available"), "{hint}");
        assert!(hint.chars().count() <= MAX_HINT_CHARS);
    }

    #[test]
    fn bounded_text_is_cut_at_a_character_boundary() {
        // A long reason detail is cut to the character bound.
        let long = "错".repeat(MAX_REASON_CHARS + 50);
        let reason = OfflineReason::new(OfflineKind::Transport, &long);
        assert_eq!(reason.detail().chars().count(), MAX_REASON_CHARS);

        // A long card detail and a long hint never exceed their bounds. The
        // generated strings are short, so check the bound helper directly and
        // through a card built from many capabilities.
        let card_bounded = bound_chars(&"x".repeat(MAX_DETAIL_CHARS + 40), MAX_DETAIL_CHARS);
        assert_eq!(card_bounded.chars().count(), MAX_DETAIL_CHARS);
        let hint = bound_chars(&"y".repeat(MAX_HINT_CHARS + 40), MAX_HINT_CHARS);
        assert_eq!(hint.chars().count(), MAX_HINT_CHARS);
    }

    #[test]
    fn extreme_elapsed_is_clamped() {
        let mut overview = Overview::from_checks(&all_available());
        overview.set_last_checked_ms(u64::MAX);
        assert_eq!(overview.last_checked_ms(), Some(MAX_ELAPSED_MS));
        overview.finish_check(u64::MAX);
        assert_eq!(overview.last_checked_ms(), Some(MAX_ELAPSED_MS));
        overview.set_last_checked_ms(0);
        assert_eq!(overview.last_checked_ms(), Some(0));
    }

    #[test]
    fn overview_state_codes_are_stable() {
        assert_eq!(OverviewState::NotConfigured.code(), "not_configured");
        assert_eq!(OverviewState::PartiallyAvailable.code(), "partially_available");
        assert_eq!(OverviewState::AllAvailable.code(), "all_available");
        assert_eq!(OverviewState::Offline.code(), "offline");
        assert_eq!(ChannelStatus::Online.code(), "online");
        assert_eq!(ChannelStatus::Offline.code(), "offline");
        assert_eq!(ChannelStatus::Pending.code(), "pending");
        assert_eq!(ChannelStatus::NotConfigured.code(), "not_configured");
        assert_eq!(CheckState::Idle.code(), "idle");
        assert_eq!(CheckState::Busy.code(), "busy");
        assert_eq!(CheckState::Done.code(), "done");
    }

    #[test]
    fn error_codes_are_unique_and_non_empty() {
        let errors = [
            OverviewError::TooManyOutcomes,
            OverviewError::DuplicateCapability,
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
            OverviewError::TooManyOutcomes,
            OverviewError::DuplicateCapability,
        ] {
            assert!(!error.to_string().is_empty());
            let as_error: &dyn std::error::Error = &error;
            assert_eq!(as_error.to_string(), error.to_string());
        }
        assert_eq!(
            OverviewError::TooManyOutcomes.to_string(),
            "too many outcomes for the capability set"
        );
        assert_eq!(
            OverviewError::DuplicateCapability.to_string(),
            "a capability appears more than once"
        );
    }

    #[test]
    fn no_panic_on_empty_checks() {
        // A fresh set of checks builds a not-configured overview.
        let overview = Overview::from_checks(&CapabilityChecks::new());
        assert_eq!(overview.state(), OverviewState::NotConfigured);
        assert_eq!(overview.channel_cards().len(), MAX_CHANNELS);
        assert!(!overview.online());

        // An empty outcome slice leaves every capability unchecked.
        let empty = Overview::from_outcomes(&[]).expect("built");
        assert_eq!(empty.state(), OverviewState::NotConfigured);

        // A duplicate capability is refused.
        let duplicate = Overview::from_outcomes(&[
            (Capability::Text, passed()),
            (Capability::Text, passed()),
        ]);
        assert!(matches!(
            duplicate,
            Err(OverviewError::DuplicateCapability)
        ));

        // More outcomes than capabilities are refused.
        let mut many = Vec::new();
        for capability in Capability::ALL {
            many.push((capability, passed()));
        }
        many.push((Capability::Text, passed()));
        assert!(matches!(
            Overview::from_outcomes(&many),
            Err(OverviewError::TooManyOutcomes)
        ));
    }

    #[test]
    fn from_outcomes_maps_real_outcomes() {
        let overview = Overview::from_outcomes(&[
            (Capability::Text, passed()),
            (Capability::Image, failed(Failure::NotFound)),
        ])
        .expect("built");
        // Text is online; Image failed; Vision and Upscale are unchecked.
        assert_eq!(overview.state(), OverviewState::PartiallyAvailable);
        assert_eq!(
            overview.channel_cards()[1].detail(),
            "conn.cap_err_not_found"
        );
        assert_eq!(overview.outcome(Capability::Vision), &Outcome::Unchecked);
    }
}
