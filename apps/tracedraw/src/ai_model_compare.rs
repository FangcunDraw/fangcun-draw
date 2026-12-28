//! The A/B model compare session of AI Generate (E113, issue #429).
//!
//! Compare mode asks the same prompt of two models and shows the two
//! groups of results side by side, each labelled with its model name and
//! its parameters, and lets the user pick one side to continue with. This
//! module is the pure logic of that session and nothing else: it holds no
//! interface, no language strings, no network, no clock, no threads and no
//! file or environment access, so it compiles for wasm32 and is tested on
//! its own.
//!
//! What it offers:
//! - [`Side`]: the two sides of a comparison, `A` and `B`, each with a
//!   stable snake_case [`Side::id`], an i18n [`Side::label_key`],
//!   [`Side::other`] and [`Side::from_id`].
//! - [`Param`]: one `key = value` parameter of a side, checked and
//!   trimmed.
//! - [`SideState`]: one side: its model name, its bounded parameter list,
//!   whether its service is ready and its bounded list of result ids.
//! - [`CompareSession`]: the shared prompt, both sides, whether compare
//!   mode is on and the side chosen to continue with. It answers
//!   [`CompareSession::side_label`] and [`CompareSession::labels`],
//!   [`CompareSession::param_diffs`], [`CompareSession::availability`],
//!   [`CompareSession::choose`], [`CompareSession::start`],
//!   [`CompareSession::start_chosen`], [`CompareSession::add_result`],
//!   [`CompareSession::configure`], [`CompareSession::set_ready`],
//!   [`CompareSession::turn_off`] and [`CompareSession::turn_on`].
//! - [`ParamDiff`]: one parameter that differs, with both values.
//! - [`SideAvailability`] and [`UnavailableReason`]: which sides can be
//!   used and why not.
//! - [`RunRequest`]: what a run of one side would send.
//! - [`CompareError`]: the typed refusal, each with a unique stable
//!   snake_case [`CompareError::code`], a fixed English
//!   [`Display`](std::fmt::Display) and [`std::error::Error`].
//!
//! Rules the session keeps:
//! - Every text is trimmed first and then checked in one order: blank
//!   text is refused, then a control character, then a text above its
//!   character bound. A refusal never echoes the text it refused.
//! - A side holds at most [`MAX_PARAMS`] parameters with no repeated key
//!   and at most [`MAX_RESULTS_PER_SIDE`] result ids with no repeated id.
//! - [`CompareSession::param_diffs`] reports a parameter whose value is
//!   not the same on both sides, sorted by key, at most [`MAX_DIFFS`]
//!   entries. A parameter only one side holds is reported with `None` on
//!   the other side.
//! - Only a ready service may be used: [`CompareSession::start`] and
//!   [`CompareSession::choose`] refuse a side whose service is not ready,
//!   and [`CompareSession::availability`] says which sides are usable and
//!   why not.
//! - Choosing one side, adding a result to it or reconfiguring it never
//!   touches the other side.
//! - Compare mode keeps its state: [`CompareSession::turn_off`] leaves the
//!   chosen side and both side configurations as they are, and
//!   [`CompareSession::turn_on`] brings the remembered choice back when
//!   its service is still ready, falls back to the other side when it is
//!   not and that one is ready, and leaves no side chosen when neither is
//!   ready or nothing was chosen before.
//!
//! The Create panel adapts its multiline prompt here. The request and
//! preview adapters live in ai_image/comparison.rs and ui/ai_compare.rs.

#![allow(dead_code)]

use std::collections::BTreeMap;

/// The most characters the shared prompt keeps.
pub const MAX_PROMPT_CHARS: usize = 2000;

/// The most characters a model name keeps.
pub const MAX_NAME_CHARS: usize = 80;

/// The most characters a parameter key keeps.
pub const MAX_PARAM_KEY_CHARS: usize = 40;

/// The most characters a parameter value keeps.
pub const MAX_PARAM_VALUE_CHARS: usize = 120;

/// The most parameters one side keeps.
pub const MAX_PARAMS: usize = 16;

/// The most result ids one side keeps.
pub const MAX_RESULTS_PER_SIDE: usize = 16;

/// The most characters a result id keeps.
pub const MAX_RESULT_ID_CHARS: usize = 64;

/// The most characters a side label keeps.
pub const MAX_LABEL_CHARS: usize = 240;

/// The most parameter differences [`CompareSession::param_diffs`] reports.
/// Two bounded parameter lists hold at most `2 * MAX_PARAMS` distinct
/// keys, so the bound is never above what the two sides can hold.
pub const MAX_DIFFS: usize = MAX_PARAMS * 2;

/// The number of sides a compare session holds.
pub const MAX_SIDES: usize = 2;

/// One side of a comparison.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Side {
    /// The left side.
    A,
    /// The right side.
    B,
}

impl Side {
    /// Every side, in display order: A on the left, B on the right.
    pub const ALL: [Side; MAX_SIDES] = [Side::A, Side::B];

    /// The side as a stable snake_case id, for settings, the interface and
    /// tests.
    pub fn id(self) -> &'static str {
        match self {
            Side::A => "a",
            Side::B => "b",
        }
    }

    /// The i18n key of the side's own name.
    pub fn label_key(self) -> &'static str {
        match self {
            Side::A => "ai.compare.side_a",
            Side::B => "ai.compare.side_b",
        }
    }

    /// The other side of the comparison.
    pub fn other(self) -> Side {
        match self {
            Side::A => Side::B,
            Side::B => Side::A,
        }
    }

    /// Parses a stable snake_case id back to a side. An id that names no
    /// side is refused with [`CompareError::UnknownSide`].
    pub fn from_id(id: &str) -> Result<Side, CompareError> {
        match id {
            "a" => Ok(Side::A),
            "b" => Ok(Side::B),
            _ => Err(CompareError::UnknownSide),
        }
    }
}

/// One `key = value` parameter of a side.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Param {
    key: String,
    value: String,
}

impl Param {
    /// The parameter of `key` and `value`, both trimmed and checked. A
    /// blank key or value, a control character and a text above its
    /// character bound are refused.
    pub fn new(key: &str, value: &str) -> Result<Param, CompareError> {
        let key = check_param_key(key)?;
        let value = check_param_value(value)?;
        Ok(Param {
            key: key.to_string(),
            value: value.to_string(),
        })
    }

    /// The trimmed key.
    pub fn key(&self) -> &str {
        &self.key
    }

    /// The trimmed value.
    pub fn value(&self) -> &str {
        &self.value
    }
}

/// One side of a comparison: the model name, the parameters, whether the
/// service of the side is ready and the result ids the side holds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SideState {
    model: String,
    params: Vec<Param>,
    ready: bool,
    results: Vec<String>,
}

impl SideState {
    /// One side of `model` with `params`, whose service is ready when
    /// `ready` is true. The side starts with no result.
    ///
    /// The model name is checked, the list may hold at most
    /// [`MAX_PARAMS`] entries and a repeated key is refused with
    /// [`CompareError::DuplicateParamKey`].
    pub fn new(model: &str, params: Vec<Param>, ready: bool) -> Result<SideState, CompareError> {
        let model = check_model(model)?;
        if params.len() > MAX_PARAMS {
            return Err(CompareError::TooManyParams);
        }
        for (index, param) in params.iter().enumerate() {
            let repeated = params
                .iter()
                .skip(index + 1)
                .any(|other| other.key() == param.key());
            if repeated {
                return Err(CompareError::DuplicateParamKey);
            }
        }
        Ok(SideState {
            model: model.to_string(),
            params,
            ready,
            results: Vec::new(),
        })
    }

    /// The side built from `(key, value)` pairs, each checked by
    /// [`Param::new`] and then handed to [`SideState::new`]. A list longer
    /// than [`MAX_PARAMS`] is refused with
    /// [`CompareError::TooManyParams`] before any pair is read.
    pub fn from_pairs(
        model: &str,
        params: &[(&str, &str)],
        ready: bool,
    ) -> Result<SideState, CompareError> {
        if params.len() > MAX_PARAMS {
            return Err(CompareError::TooManyParams);
        }
        let mut built: Vec<Param> = Vec::with_capacity(params.len());
        for &(key, value) in params {
            built.push(Param::new(key, value)?);
        }
        SideState::new(model, built, ready)
    }

    /// The model name.
    pub fn model(&self) -> &str {
        &self.model
    }

    /// The parameters, in the order they were given.
    pub fn params(&self) -> &[Param] {
        &self.params
    }

    /// The value of the parameter named `key`, or `None` when the side has
    /// no such parameter.
    pub fn param(&self, key: &str) -> Option<&str> {
        self.params
            .iter()
            .find(|param| param.key() == key)
            .map(|param| param.value())
    }

    /// Whether the service of the side is ready.
    pub fn is_ready(&self) -> bool {
        self.ready
    }

    /// The result ids, oldest first.
    pub fn results(&self) -> &[String] {
        &self.results
    }

    /// How many result ids the side holds.
    pub fn result_count(&self) -> usize {
        self.results.len()
    }

    /// The deterministic one-line description of the side: the model name
    /// and, when the side has parameters, its `key=value` pairs in the
    /// order they were given, joined by `, ` behind a ` | `. The whole line
    /// is cut to [`MAX_LABEL_CHARS`] characters at a character boundary.
    pub fn summary(&self) -> String {
        let mut text = self.model.clone();
        if !self.params.is_empty() {
            let mut parts: Vec<String> = Vec::with_capacity(self.params.len());
            for param in &self.params {
                parts.push(format!("{}={}", param.key(), param.value()));
            }
            text.push_str(" | ");
            text.push_str(&parts.join(", "));
        }
        bound_chars(&text, MAX_LABEL_CHARS)
    }
}

/// One parameter whose value is not the same on both sides.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParamDiff {
    key: String,
    a: Option<String>,
    b: Option<String>,
}

impl ParamDiff {
    /// The parameter key.
    pub fn key(&self) -> &str {
        &self.key
    }

    /// The value side A holds, or `None` when A has no such parameter.
    pub fn value_a(&self) -> Option<&str> {
        self.a.as_deref()
    }

    /// The value side B holds, or `None` when B has no such parameter.
    pub fn value_b(&self) -> Option<&str> {
        self.b.as_deref()
    }

    /// Whether only one of the two sides holds the parameter.
    pub fn is_missing_on_one_side(&self) -> bool {
        self.a.is_none() != self.b.is_none()
    }
}

/// Why a side cannot be used.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum UnavailableReason {
    /// The service of the side is not ready, so the side can neither be
    /// started nor chosen.
    ServiceNotReady,
}

impl UnavailableReason {
    /// The reason as a stable snake_case code, for the interface and tests.
    pub fn code(self) -> &'static str {
        match self {
            UnavailableReason::ServiceNotReady => "service_not_ready",
        }
    }
}

impl std::fmt::Display for UnavailableReason {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let message = match self {
            UnavailableReason::ServiceNotReady => "the service of this side is not ready",
        };
        f.write_str(message)
    }
}

/// Whether one side can be used, and why not when it cannot.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SideAvailability {
    side: Side,
    available: bool,
    reason: Option<UnavailableReason>,
}

impl SideAvailability {
    /// The side this availability is about.
    pub fn side(&self) -> Side {
        self.side
    }

    /// Whether the side can be started and chosen.
    pub fn available(&self) -> bool {
        self.available
    }

    /// Why the side cannot be used, or `None` when it can.
    pub fn reason(&self) -> Option<UnavailableReason> {
        self.reason
    }

    /// The reason as a stable snake_case code, or `None` when the side can
    /// be used.
    pub fn reason_code(&self) -> Option<&'static str> {
        self.reason.map(|reason| reason.code())
    }
}

/// What a run of one side would send: the shared prompt, the model and
/// the parameters of that side.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunRequest {
    side: Side,
    prompt: String,
    model: String,
    params: Vec<Param>,
}

impl RunRequest {
    /// The side the run belongs to.
    pub fn side(&self) -> Side {
        self.side
    }

    /// The shared prompt.
    pub fn prompt(&self) -> &str {
        &self.prompt
    }

    /// The model of the side.
    pub fn model(&self) -> &str {
        &self.model
    }

    /// The parameters of the side, in the order they were given.
    pub fn params(&self) -> &[Param] {
        &self.params
    }
}

/// An A/B compare session: one shared prompt, both sides, whether compare
/// mode is on and the side chosen to continue with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompareSession {
    prompt: String,
    side_a: SideState,
    side_b: SideState,
    enabled: bool,
    chosen: Option<Side>,
}

impl CompareSession {
    /// The session of `prompt` and the two sides. The prompt is checked,
    /// compare mode starts on and no side is chosen yet.
    pub fn new(
        prompt: &str,
        side_a: SideState,
        side_b: SideState,
    ) -> Result<CompareSession, CompareError> {
        Ok(Self::from_checked(check_prompt(prompt)?, side_a, side_b))
    }

    /// The panel supports paragraphs, including the ones quick presets add.
    /// Keep the one-line constructor strict for callers with single-line input.
    pub(crate) fn from_panel(
        prompt: &str,
        side_a: SideState,
        side_b: SideState,
    ) -> Result<Self, CompareError> {
        let prompt = prompt.trim();
        if prompt.is_empty() {
            return Err(CompareError::EmptyPrompt);
        }
        if prompt.chars().any(|ch| ch.is_control() && !matches!(ch, '\n' | '\r' | '\t')) {
            return Err(CompareError::PromptControlChar);
        }
        if too_long(prompt, crate::ai_image::MAX_PROMPT) {
            return Err(CompareError::PromptTooLong);
        }
        Ok(Self::from_checked(prompt, side_a, side_b))
    }

    fn from_checked(prompt: &str, side_a: SideState, side_b: SideState) -> Self {
        CompareSession {
            prompt: prompt.to_string(),
            side_a,
            side_b,
            enabled: true,
            chosen: None,
        }
    }

    /// The shared prompt.
    pub fn prompt(&self) -> &str {
        &self.prompt
    }

    /// Whether compare mode is on.
    pub fn is_enabled(&self) -> bool {
        self.enabled
    }

    /// The side chosen to continue with, or `None` while none is chosen.
    pub fn chosen(&self) -> Option<Side> {
        self.chosen
    }

    /// The state of one side.
    pub fn side(&self, side: Side) -> &SideState {
        self.side_ref(side)
    }

    /// The deterministic label of one side: the side id, a colon and the
    /// side summary, cut to [`MAX_LABEL_CHARS`] characters.
    pub fn side_label(&self, side: Side) -> String {
        let text = format!("{}: {}", side.id(), self.side_ref(side).summary());
        bound_chars(&text, MAX_LABEL_CHARS)
    }

    /// The labels of both sides, in A, B order.
    pub fn labels(&self) -> Vec<String> {
        Side::ALL
            .iter()
            .map(|side| self.side_label(*side))
            .collect()
    }

    /// Whether the service of the side is ready.
    pub fn is_usable(&self, side: Side) -> bool {
        self.side_ref(side).ready
    }

    /// The availability of one side.
    pub fn side_availability(&self, side: Side) -> SideAvailability {
        let ready = self.side_ref(side).ready;
        SideAvailability {
            side,
            available: ready,
            reason: if ready {
                None
            } else {
                Some(UnavailableReason::ServiceNotReady)
            },
        }
    }

    /// The availability of both sides, in A, B order.
    pub fn availability(&self) -> Vec<SideAvailability> {
        Side::ALL
            .iter()
            .map(|side| self.side_availability(*side))
            .collect()
    }

    /// The parameters whose value is not the same on both sides, sorted by
    /// key, at most [`MAX_DIFFS`] entries.
    ///
    /// A parameter both sides hold with the same value is not reported. A
    /// parameter only one side holds is reported with `None` on the other
    /// side.
    pub fn param_diffs(&self) -> Vec<ParamDiff> {
        let mut table: BTreeMap<String, (Option<String>, Option<String>)> = BTreeMap::new();
        for param in self.side_ref(Side::A).params() {
            let slot = table
                .entry(param.key().to_string())
                .or_insert((None, None));
            slot.0 = Some(param.value().to_string());
        }
        for param in self.side_ref(Side::B).params() {
            let slot = table
                .entry(param.key().to_string())
                .or_insert((None, None));
            slot.1 = Some(param.value().to_string());
        }
        let mut diffs: Vec<ParamDiff> = Vec::new();
        for (key, (a, b)) in table {
            if a == b {
                continue;
            }
            if diffs.len() >= MAX_DIFFS {
                break;
            }
            diffs.push(ParamDiff { key, a, b });
        }
        diffs
    }

    /// Chooses the side to continue with and returns it.
    ///
    /// Compare mode must be on, otherwise the choice is refused with
    /// [`CompareError::ModeOff`], and the service of the side must be
    /// ready, otherwise it is refused with
    /// [`CompareError::SideUnavailable`]. Nothing else of the session
    /// changes, so the other side is left exactly as it was.
    pub fn choose(&mut self, side: Side) -> Result<Side, CompareError> {
        if !self.enabled {
            return Err(CompareError::ModeOff);
        }
        if let Some(reason) = self.side_availability(side).reason() {
            return Err(CompareError::SideUnavailable(reason));
        }
        self.chosen = Some(side);
        Ok(side)
    }

    /// The request a run of `side` would send. Compare mode must be on and
    /// the service of the side must be ready; nothing of the session
    /// changes.
    pub fn start(&self, side: Side) -> Result<RunRequest, CompareError> {
        if !self.enabled {
            return Err(CompareError::ModeOff);
        }
        if let Some(reason) = self.side_availability(side).reason() {
            return Err(CompareError::SideUnavailable(reason));
        }
        let state = self.side_ref(side);
        Ok(RunRequest {
            side,
            prompt: self.prompt.clone(),
            model: state.model.clone(),
            params: state.params.clone(),
        })
    }

    /// The request of the chosen side. Without a chosen side it is refused
    /// with [`CompareError::NoSideChosen`], and with compare mode off with
    /// [`CompareError::ModeOff`].
    pub fn start_chosen(&self) -> Result<RunRequest, CompareError> {
        if !self.enabled {
            return Err(CompareError::ModeOff);
        }
        match self.chosen {
            Some(side) => self.start(side),
            None => Err(CompareError::NoSideChosen),
        }
    }

    /// Records one result id of one side.
    ///
    /// A blank id, a control character, a text above
    /// [`MAX_RESULT_ID_CHARS`], an id the side holds already and a list
    /// that already holds [`MAX_RESULTS_PER_SIDE`] ids are refused, the
    /// duplicate before the full list. The other side is left as it was.
    pub fn add_result(&mut self, side: Side, id: &str) -> Result<(), CompareError> {
        let trimmed = check_result_id(id)?;
        let state = self.side_mut(side);
        if state.results.iter().any(|existing| existing == trimmed) {
            return Err(CompareError::DuplicateResultId);
        }
        if state.results.len() >= MAX_RESULTS_PER_SIDE {
            return Err(CompareError::TooManyResults);
        }
        state.results.push(trimmed.to_string());
        Ok(())
    }

    /// Replaces the model and the parameters of one side and drops the
    /// results that were made with the old configuration. The readiness of
    /// the side and the whole other side are left as they were.
    pub fn configure(
        &mut self,
        side: Side,
        model: &str,
        params: Vec<Param>,
    ) -> Result<(), CompareError> {
        let ready = self.side_ref(side).ready;
        let fresh = SideState::new(model, params, ready)?;
        let state = self.side_mut(side);
        state.model = fresh.model;
        state.params = fresh.params;
        state.results.clear();
        Ok(())
    }

    /// Sets whether the service of one side is ready.
    ///
    /// While compare mode is on, a chosen side that becomes unusable falls
    /// back at once: the other side when that one is usable, no side when
    /// it is not. While compare mode is off the remembered choice is kept
    /// as it is and resolved by [`CompareSession::turn_on`].
    pub fn set_ready(&mut self, side: Side, ready: bool) {
        self.side_mut(side).ready = ready;
        if !self.enabled {
            return;
        }
        if let Some(chosen) = self.chosen {
            if !self.is_usable(chosen) {
                self.chosen = self.resolve_choice();
            }
        }
    }

    /// Turns compare mode off. The chosen side and both side
    /// configurations are remembered, so turning the mode on again brings
    /// them back.
    pub fn turn_off(&mut self) {
        self.enabled = false;
    }

    /// Turns compare mode on and returns the side the session continues
    /// with: the remembered choice when its service is still ready, the
    /// other side when it is not and that one is ready, and `None` when no
    /// side is usable or nothing was chosen before.
    pub fn turn_on(&mut self) -> Option<Side> {
        self.enabled = true;
        self.chosen = self.resolve_choice();
        self.chosen
    }

    /// The state of one side, without indexing a collection.
    fn side_ref(&self, side: Side) -> &SideState {
        match side {
            Side::A => &self.side_a,
            Side::B => &self.side_b,
        }
    }

    /// The state of one side to change, without indexing a collection.
    fn side_mut(&mut self, side: Side) -> &mut SideState {
        match side {
            Side::A => &mut self.side_a,
            Side::B => &mut self.side_b,
        }
    }

    /// The side the session continues with: the remembered choice when it
    /// is usable, otherwise the other side when that one is usable,
    /// otherwise no side. Without a remembered choice nothing is picked.
    fn resolve_choice(&self) -> Option<Side> {
        let remembered = self.chosen?;
        if self.is_usable(remembered) {
            return Some(remembered);
        }
        let other = remembered.other();
        if self.is_usable(other) {
            Some(other)
        } else {
            None
        }
    }
}

/// Why a compare session could not be built, changed or used.
///
/// Every variant has a unique stable snake_case
/// [`CompareError::code`] and a fixed English message; none of them ever
/// carries the text that was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CompareError {
    /// A side id named no side.
    UnknownSide,
    /// The prompt is blank.
    EmptyPrompt,
    /// The prompt is above [`MAX_PROMPT_CHARS`].
    PromptTooLong,
    /// The prompt holds a control character.
    PromptControlChar,
    /// The model name is blank.
    EmptyModelName,
    /// The model name is above [`MAX_NAME_CHARS`].
    ModelNameTooLong,
    /// The model name holds a control character.
    ModelNameControlChar,
    /// A parameter key is blank.
    EmptyParamKey,
    /// A parameter key is above [`MAX_PARAM_KEY_CHARS`].
    ParamKeyTooLong,
    /// A parameter key holds a control character.
    ParamKeyControlChar,
    /// A parameter value is blank.
    EmptyParamValue,
    /// A parameter value is above [`MAX_PARAM_VALUE_CHARS`].
    ParamValueTooLong,
    /// A parameter value holds a control character.
    ParamValueControlChar,
    /// The side was given more than [`MAX_PARAMS`] parameters.
    TooManyParams,
    /// The side was given two parameters of the same key.
    DuplicateParamKey,
    /// A result id is blank.
    EmptyResultId,
    /// A result id is above [`MAX_RESULT_ID_CHARS`].
    ResultIdTooLong,
    /// A result id holds a control character.
    ResultIdControlChar,
    /// The side holds this result id already.
    DuplicateResultId,
    /// The side already holds [`MAX_RESULTS_PER_SIDE`] result ids.
    TooManyResults,
    /// The side cannot be used for the reason it carries.
    SideUnavailable(UnavailableReason),
    /// Compare mode is off.
    ModeOff,
    /// No side is chosen to continue with.
    NoSideChosen,
}

impl CompareError {
    /// The refusal as a stable snake_case code, for the interface and
    /// tests.
    pub fn code(&self) -> &'static str {
        match self {
            CompareError::UnknownSide => "unknown_side",
            CompareError::EmptyPrompt => "empty_prompt",
            CompareError::PromptTooLong => "prompt_too_long",
            CompareError::PromptControlChar => "prompt_control_char",
            CompareError::EmptyModelName => "empty_model_name",
            CompareError::ModelNameTooLong => "model_name_too_long",
            CompareError::ModelNameControlChar => "model_name_control_char",
            CompareError::EmptyParamKey => "empty_param_key",
            CompareError::ParamKeyTooLong => "param_key_too_long",
            CompareError::ParamKeyControlChar => "param_key_control_char",
            CompareError::EmptyParamValue => "empty_param_value",
            CompareError::ParamValueTooLong => "param_value_too_long",
            CompareError::ParamValueControlChar => "param_value_control_char",
            CompareError::TooManyParams => "too_many_params",
            CompareError::DuplicateParamKey => "duplicate_param_key",
            CompareError::EmptyResultId => "empty_result_id",
            CompareError::ResultIdTooLong => "result_id_too_long",
            CompareError::ResultIdControlChar => "result_id_control_char",
            CompareError::DuplicateResultId => "duplicate_result_id",
            CompareError::TooManyResults => "too_many_results",
            CompareError::SideUnavailable(_) => "side_unavailable",
            CompareError::ModeOff => "mode_off",
            CompareError::NoSideChosen => "no_side_chosen",
        }
    }
}

impl std::fmt::Display for CompareError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            CompareError::UnknownSide => f.write_str("unknown side id"),
            CompareError::EmptyPrompt => f.write_str("the prompt is empty"),
            CompareError::PromptTooLong => f.write_str("the prompt is above the character limit"),
            CompareError::PromptControlChar => {
                f.write_str("the prompt holds a control character")
            }
            CompareError::EmptyModelName => f.write_str("the model name is empty"),
            CompareError::ModelNameTooLong => {
                f.write_str("the model name is above the character limit")
            }
            CompareError::ModelNameControlChar => {
                f.write_str("the model name holds a control character")
            }
            CompareError::EmptyParamKey => f.write_str("a parameter key is empty"),
            CompareError::ParamKeyTooLong => {
                f.write_str("a parameter key is above the character limit")
            }
            CompareError::ParamKeyControlChar => {
                f.write_str("a parameter key holds a control character")
            }
            CompareError::EmptyParamValue => f.write_str("a parameter value is empty"),
            CompareError::ParamValueTooLong => {
                f.write_str("a parameter value is above the character limit")
            }
            CompareError::ParamValueControlChar => {
                f.write_str("a parameter value holds a control character")
            }
            CompareError::TooManyParams => f.write_str("the side holds too many parameters"),
            CompareError::DuplicateParamKey => f.write_str("a parameter key is used twice"),
            CompareError::EmptyResultId => f.write_str("a result id is empty"),
            CompareError::ResultIdTooLong => {
                f.write_str("a result id is above the character limit")
            }
            CompareError::ResultIdControlChar => {
                f.write_str("a result id holds a control character")
            }
            CompareError::DuplicateResultId => f.write_str("a result id is used twice"),
            CompareError::TooManyResults => f.write_str("the side holds too many result ids"),
            CompareError::SideUnavailable(reason) => write!(f, "side unavailable: {reason}"),
            CompareError::ModeOff => f.write_str("compare mode is off"),
            CompareError::NoSideChosen => f.write_str("no side is chosen to continue with"),
        }
    }
}

impl std::error::Error for CompareError {}

/// Whether `text` holds a control character.
fn has_control(text: &str) -> bool {
    text.chars().any(|ch| ch.is_control())
}

/// Whether `text` is longer than `max_chars` characters.
fn too_long(text: &str, max_chars: usize) -> bool {
    text.chars().count() > max_chars
}

/// The first `max_chars` characters of `text`, never splitting a character.
fn bound_chars(text: &str, max_chars: usize) -> String {
    text.chars().take(max_chars).collect()
}

/// The trimmed prompt, checked: blank, control character, length.
fn check_prompt(text: &str) -> Result<&str, CompareError> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Err(CompareError::EmptyPrompt);
    }
    if has_control(trimmed) {
        return Err(CompareError::PromptControlChar);
    }
    if too_long(trimmed, MAX_PROMPT_CHARS) {
        return Err(CompareError::PromptTooLong);
    }
    Ok(trimmed)
}

/// The trimmed model name, checked: blank, control character, length.
fn check_model(text: &str) -> Result<&str, CompareError> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Err(CompareError::EmptyModelName);
    }
    if has_control(trimmed) {
        return Err(CompareError::ModelNameControlChar);
    }
    if too_long(trimmed, MAX_NAME_CHARS) {
        return Err(CompareError::ModelNameTooLong);
    }
    Ok(trimmed)
}

/// The trimmed parameter key, checked: blank, control character, length.
fn check_param_key(text: &str) -> Result<&str, CompareError> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Err(CompareError::EmptyParamKey);
    }
    if has_control(trimmed) {
        return Err(CompareError::ParamKeyControlChar);
    }
    if too_long(trimmed, MAX_PARAM_KEY_CHARS) {
        return Err(CompareError::ParamKeyTooLong);
    }
    Ok(trimmed)
}

/// The trimmed parameter value, checked: blank, control character, length.
fn check_param_value(text: &str) -> Result<&str, CompareError> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Err(CompareError::EmptyParamValue);
    }
    if has_control(trimmed) {
        return Err(CompareError::ParamValueControlChar);
    }
    if too_long(trimmed, MAX_PARAM_VALUE_CHARS) {
        return Err(CompareError::ParamValueTooLong);
    }
    Ok(trimmed)
}

/// The trimmed result id, checked: blank, control character, length.
fn check_result_id(text: &str) -> Result<&str, CompareError> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Err(CompareError::EmptyResultId);
    }
    if has_control(trimmed) {
        return Err(CompareError::ResultIdControlChar);
    }
    if too_long(trimmed, MAX_RESULT_ID_CHARS) {
        return Err(CompareError::ResultIdTooLong);
    }
    Ok(trimmed)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Side A of the usual session: a ready service, two parameters.
    fn ready_a() -> SideState {
        SideState::from_pairs("model-alpha", &[("steps", "20"), ("seed", "7")], true)
            .expect("side A")
    }

    /// Side B of the usual session: a ready service, two parameters.
    fn ready_b() -> SideState {
        SideState::from_pairs("model-beta", &[("steps", "40"), ("guidance", "3")], true)
            .expect("side B")
    }

    /// A side whose service is not ready.
    fn unready_side() -> SideState {
        SideState::from_pairs("model-beta", &[("steps", "40")], false).expect("side B")
    }

    /// The usual session: both services ready.
    fn build_session() -> CompareSession {
        CompareSession::new("a red bicycle", ready_a(), ready_b()).expect("a session")
    }

    /// Every refusal, for the code and message checks.
    fn all_errors() -> Vec<CompareError> {
        vec![
            CompareError::UnknownSide,
            CompareError::EmptyPrompt,
            CompareError::PromptTooLong,
            CompareError::PromptControlChar,
            CompareError::EmptyModelName,
            CompareError::ModelNameTooLong,
            CompareError::ModelNameControlChar,
            CompareError::EmptyParamKey,
            CompareError::ParamKeyTooLong,
            CompareError::ParamKeyControlChar,
            CompareError::EmptyParamValue,
            CompareError::ParamValueTooLong,
            CompareError::ParamValueControlChar,
            CompareError::TooManyParams,
            CompareError::DuplicateParamKey,
            CompareError::EmptyResultId,
            CompareError::ResultIdTooLong,
            CompareError::ResultIdControlChar,
            CompareError::DuplicateResultId,
            CompareError::TooManyResults,
            CompareError::SideUnavailable(UnavailableReason::ServiceNotReady),
            CompareError::ModeOff,
            CompareError::NoSideChosen,
        ]
    }

    #[test]
    fn side_ids_and_label_keys_are_stable() {
        assert_eq!(Side::A.id(), "a");
        assert_eq!(Side::B.id(), "b");
        assert_eq!(Side::A.label_key(), "ai.compare.side_a");
        assert_eq!(Side::B.label_key(), "ai.compare.side_b");
        assert_eq!(Side::ALL.len(), MAX_SIDES);
        assert_ne!(Side::A.id(), Side::B.id());
        assert_ne!(Side::A.label_key(), Side::B.label_key());
        assert_eq!(Side::A.other(), Side::B);
        assert_eq!(Side::B.other(), Side::A);
        assert_eq!(Side::A.other().other(), Side::A);

        for side in Side::ALL {
            assert_eq!(Side::from_id(side.id()), Ok(side));
        }
        assert_eq!(Side::from_id("a"), Ok(Side::A));
        assert_eq!(Side::from_id("b"), Ok(Side::B));
        assert_eq!(Side::from_id("c"), Err(CompareError::UnknownSide));
        assert_eq!(Side::from_id(""), Err(CompareError::UnknownSide));
        assert_eq!(Side::from_id("A"), Err(CompareError::UnknownSide));
        assert_eq!(Side::from_id(" a"), Err(CompareError::UnknownSide));
    }

    #[test]
    fn a_session_builds_from_a_prompt_and_two_sides() {
        let session = build_session();
        assert_eq!(session.prompt(), "a red bicycle");
        assert!(session.is_enabled());
        assert_eq!(session.chosen(), None);
        assert_eq!(session.side(Side::A).model(), "model-alpha");
        assert_eq!(session.side(Side::B).model(), "model-beta");
        assert_eq!(session.side(Side::A).params().len(), 2);
        assert_eq!(session.side(Side::A).param("steps"), Some("20"));
        assert_eq!(session.side(Side::A).param("seed"), Some("7"));
        assert_eq!(session.side(Side::B).param("guidance"), Some("3"));
        assert_eq!(session.side(Side::A).param("guidance"), None);
        assert!(session.side(Side::A).is_ready());
        assert!(session.side(Side::B).is_ready());
        assert!(session.side(Side::A).results().is_empty());
        assert_eq!(session.side(Side::B).result_count(), 0);
        assert!(session.is_usable(Side::A));
        assert!(session.is_usable(Side::B));
    }

    #[test]
    fn an_invalid_prompt_is_refused() {
        let long = "p".repeat(MAX_PROMPT_CHARS + 1);
        assert!(matches!(
            CompareSession::new("   ", ready_a(), ready_b()),
            Err(CompareError::EmptyPrompt)
        ));
        assert!(matches!(
            CompareSession::new(&long, ready_a(), ready_b()),
            Err(CompareError::PromptTooLong)
        ));
        assert!(matches!(
            CompareSession::new("a red\nbicycle", ready_a(), ready_b()),
            Err(CompareError::PromptControlChar)
        ));

        // At the bound the prompt is kept.
        let at_bound = "p".repeat(MAX_PROMPT_CHARS);
        let session = CompareSession::new(&at_bound, ready_a(), ready_b()).expect("a session");
        assert_eq!(session.prompt().chars().count(), MAX_PROMPT_CHARS);

        // The prompt is stored trimmed.
        let trimmed = CompareSession::new("  a red bicycle  ", ready_a(), ready_b())
            .expect("a session");
        assert_eq!(trimmed.prompt(), "a red bicycle");
    }

    #[test]
    fn the_panel_accepts_paragraphs_but_rejects_oversized_or_binary_input() {
        let prompt = format!("A\n\n{}", "x".repeat(crate::ai_image::MAX_PROMPT - 3));
        let session = CompareSession::from_panel(&prompt, ready_a(), ready_b()).expect("at limit");
        assert_eq!(session.start(Side::A).expect("first").prompt(), prompt);
        assert_eq!(session.start(Side::B).expect("second").prompt(), prompt);
        assert_eq!(
            CompareSession::from_panel(&(prompt + "x"), ready_a(), ready_b()),
            Err(CompareError::PromptTooLong)
        );
        assert_eq!(
            CompareSession::from_panel("A\0B", ready_a(), ready_b()),
            Err(CompareError::PromptControlChar)
        );
    }

    #[test]
    fn an_invalid_model_name_is_refused() {
        let long = "m".repeat(MAX_NAME_CHARS + 1);
        assert!(matches!(
            SideState::new("  ", Vec::new(), true),
            Err(CompareError::EmptyModelName)
        ));
        assert!(matches!(
            SideState::new(&long, Vec::new(), true),
            Err(CompareError::ModelNameTooLong)
        ));
        assert!(matches!(
            SideState::new("model\talpha", Vec::new(), true),
            Err(CompareError::ModelNameControlChar)
        ));

        let at_bound = "m".repeat(MAX_NAME_CHARS);
        let side = SideState::new(&at_bound, Vec::new(), true).expect("a side");
        assert_eq!(side.model().chars().count(), MAX_NAME_CHARS);

        let trimmed = SideState::new("  model-alpha  ", Vec::new(), false).expect("a side");
        assert_eq!(trimmed.model(), "model-alpha");
        assert!(!trimmed.is_ready());
    }

    #[test]
    fn parameters_are_checked_bounded_and_unique() {
        let kept = Param::new("steps", "20").expect("a param");
        assert_eq!(kept.key(), "steps");
        assert_eq!(kept.value(), "20");

        assert!(matches!(
            Param::new("  ", "20"),
            Err(CompareError::EmptyParamKey)
        ));
        assert!(matches!(
            Param::new("steps", " "),
            Err(CompareError::EmptyParamValue)
        ));
        assert!(matches!(
            Param::new("ste\u{7}ps", "20"),
            Err(CompareError::ParamKeyControlChar)
        ));
        assert!(matches!(
            Param::new("steps", "2\u{0}0"),
            Err(CompareError::ParamValueControlChar)
        ));

        let long_key = "k".repeat(MAX_PARAM_KEY_CHARS + 1);
        let long_value = "v".repeat(MAX_PARAM_VALUE_CHARS + 1);
        assert!(matches!(
            Param::new(&long_key, "20"),
            Err(CompareError::ParamKeyTooLong)
        ));
        assert!(matches!(
            Param::new("steps", &long_value),
            Err(CompareError::ParamValueTooLong)
        ));

        // At the bound both are kept.
        let at_key = "k".repeat(MAX_PARAM_KEY_CHARS);
        let at_value = "v".repeat(MAX_PARAM_VALUE_CHARS);
        let at_bound = Param::new(&at_key, &at_value).expect("a param");
        assert_eq!(at_bound.key().chars().count(), MAX_PARAM_KEY_CHARS);
        assert_eq!(at_bound.value().chars().count(), MAX_PARAM_VALUE_CHARS);

        // Keys and values are stored trimmed.
        let trimmed = Param::new("  steps  ", "  20  ").expect("a param");
        assert_eq!((trimmed.key(), trimmed.value()), ("steps", "20"));

        // A key twice on one side is refused.
        assert!(matches!(
            SideState::from_pairs("model", &[("steps", "20"), ("steps", "30")], true),
            Err(CompareError::DuplicateParamKey)
        ));
        // The same key on the two sides is fine.
        let session = build_session();
        assert_eq!(session.side(Side::A).param("steps"), Some("20"));
        assert_eq!(session.side(Side::B).param("steps"), Some("40"));

        // A list above the bound is refused before any pair is read.
        let mut owned: Vec<(String, String)> = Vec::new();
        for n in 0..(MAX_PARAMS + 1) {
            owned.push((format!("key{n}"), format!("value{n}")));
        }
        let pairs: Vec<(&str, &str)> = owned
            .iter()
            .map(|(key, value)| (key.as_str(), value.as_str()))
            .collect();
        assert!(matches!(
            SideState::from_pairs("model", &pairs, true),
            Err(CompareError::TooManyParams)
        ));

        // A list of exactly the bound is kept.
        let mut kept_owned: Vec<(String, String)> = Vec::new();
        for n in 0..MAX_PARAMS {
            kept_owned.push((format!("key{n}"), format!("value{n}")));
        }
        let kept_pairs: Vec<(&str, &str)> = kept_owned
            .iter()
            .map(|(key, value)| (key.as_str(), value.as_str()))
            .collect();
        let side = SideState::from_pairs("model", &kept_pairs, true).expect("a side");
        assert_eq!(side.params().len(), MAX_PARAMS);
    }

    #[test]
    fn side_labels_are_deterministic_and_bounded() {
        let session = build_session();
        assert_eq!(
            session.side(Side::A).summary(),
            "model-alpha | steps=20, seed=7"
        );
        assert_eq!(
            session.side_label(Side::A),
            "a: model-alpha | steps=20, seed=7"
        );
        assert_eq!(
            session.side_label(Side::B),
            "b: model-beta | steps=40, guidance=3"
        );

        let labels = session.labels();
        assert_eq!(labels.len(), MAX_SIDES);
        assert_eq!(
            labels.get(0).map(|label| label.as_str()),
            Some("a: model-alpha | steps=20, seed=7")
        );
        assert_eq!(
            labels.get(1).map(|label| label.as_str()),
            Some("b: model-beta | steps=40, guidance=3")
        );
        // The same session always gives the same labels.
        assert_eq!(session.labels(), labels);

        // A side without parameters shows the model alone.
        let plain = SideState::new("model-alone", Vec::new(), true).expect("a side");
        assert_eq!(plain.summary(), "model-alone");

        // Long names and the largest parameter list stay inside the bound.
        let long_model = "m".repeat(MAX_NAME_CHARS);
        let long_value = "v".repeat(MAX_PARAM_VALUE_CHARS);
        let mut owned: Vec<(String, String)> = Vec::new();
        for n in 0..MAX_PARAMS {
            owned.push((format!("key{n}"), long_value.clone()));
        }
        let pairs: Vec<(&str, &str)> = owned
            .iter()
            .map(|(key, value)| (key.as_str(), value.as_str()))
            .collect();
        let heavy = SideState::from_pairs(&long_model, &pairs, true).expect("a side");
        assert_eq!(heavy.summary().chars().count(), MAX_LABEL_CHARS);
        let heavy_session = CompareSession::new("p", heavy, ready_b()).expect("a session");
        assert!(heavy_session.side_label(Side::A).chars().count() <= MAX_LABEL_CHARS);
    }

    #[test]
    fn param_diffs_report_both_values_in_key_order() {
        let a = SideState::from_pairs(
            "model-alpha",
            &[("steps", "20"), ("seed", "7"), ("only_a", "1")],
            true,
        )
        .expect("a side");
        let b = SideState::from_pairs(
            "model-beta",
            &[("seed", "7"), ("steps", "40"), ("only_b", "2")],
            true,
        )
        .expect("a side");
        let session = CompareSession::new("prompt", a, b).expect("a session");
        let diffs = session.param_diffs();

        // The keys come sorted, and the equal parameter is left out.
        let keys: Vec<&str> = diffs.iter().map(|diff| diff.key()).collect();
        assert_eq!(keys, vec!["only_a", "only_b", "steps"]);
        assert_eq!(diffs.len(), 3);

        let first = diffs.get(0).expect("a diff");
        assert_eq!(first.value_a(), Some("1"));
        assert_eq!(first.value_b(), None);
        assert!(first.is_missing_on_one_side());

        let second = diffs.get(1).expect("a diff");
        assert_eq!(second.value_a(), None);
        assert_eq!(second.value_b(), Some("2"));
        assert!(second.is_missing_on_one_side());

        let third = diffs.get(2).expect("a diff");
        assert_eq!(third.value_a(), Some("20"));
        assert_eq!(third.value_b(), Some("40"));
        assert!(!third.is_missing_on_one_side());

        assert!(!diffs.iter().any(|diff| diff.key() == "seed"));
        // The same session always reports the same differences.
        assert_eq!(session.param_diffs(), diffs);
    }

    #[test]
    fn equal_sides_report_no_difference() {
        let session = CompareSession::new("prompt", ready_a(), ready_a()).expect("a session");
        assert!(session.param_diffs().is_empty());

        // Two sides without any parameter.
        let bare_a = SideState::new("model", Vec::new(), true).expect("a side");
        let bare_b = SideState::new("model", Vec::new(), true).expect("a side");
        let bare = CompareSession::new("prompt", bare_a, bare_b).expect("a session");
        assert!(bare.param_diffs().is_empty());
    }

    #[test]
    fn param_diffs_are_bounded() {
        let mut left: Vec<(String, String)> = Vec::new();
        let mut right: Vec<(String, String)> = Vec::new();
        for n in 0..MAX_PARAMS {
            left.push((format!("left{n}"), "1".to_string()));
            right.push((format!("right{n}"), "1".to_string()));
        }
        let left_pairs: Vec<(&str, &str)> = left
            .iter()
            .map(|(key, value)| (key.as_str(), value.as_str()))
            .collect();
        let right_pairs: Vec<(&str, &str)> = right
            .iter()
            .map(|(key, value)| (key.as_str(), value.as_str()))
            .collect();
        let a = SideState::from_pairs("model-alpha", &left_pairs, true).expect("a side");
        let b = SideState::from_pairs("model-beta", &right_pairs, true).expect("a side");
        let session = CompareSession::new("prompt", a, b).expect("a session");

        let diffs = session.param_diffs();
        assert_eq!(diffs.len(), MAX_DIFFS);
        assert!(diffs.len() <= MAX_DIFFS);
        assert_eq!(MAX_DIFFS, MAX_PARAMS * 2);
    }

    #[test]
    fn choosing_a_side_leaves_the_other_side_untouched() {
        let mut session = build_session();
        session.add_result(Side::B, "b-1").expect("a result");
        session.add_result(Side::B, "b-2").expect("a result");

        let before = session.side(Side::B).clone();
        let before_bytes = format!("{:?}", session.side(Side::B));

        assert_eq!(session.choose(Side::A), Ok(Side::A));
        assert_eq!(session.chosen(), Some(Side::A));

        let after = session.side(Side::B).clone();
        let after_bytes = format!("{:?}", session.side(Side::B));
        assert_eq!(after, before);
        assert_eq!(after_bytes, before_bytes);
        assert_eq!(after_bytes.as_bytes(), before_bytes.as_bytes());
        assert_eq!(session.side(Side::B).results(), before.results());
        assert!(session.side(Side::B).is_ready());
        assert_eq!(session.prompt(), "a red bicycle");

        // Choosing the other side leaves the first one untouched too.
        let before_a = session.side(Side::A).clone();
        let before_a_bytes = format!("{:?}", session.side(Side::A));
        assert_eq!(session.choose(Side::B), Ok(Side::B));
        assert_eq!(session.chosen(), Some(Side::B));
        assert_eq!(session.side(Side::A).clone(), before_a);
        assert_eq!(format!("{:?}", session.side(Side::A)), before_a_bytes);
    }

    #[test]
    fn results_and_configuration_of_one_side_leave_the_other_alone() {
        let mut session = build_session();
        session.add_result(Side::B, "b-1").expect("a result");
        let before = session.side(Side::B).clone();
        let before_bytes = format!("{:?}", session.side(Side::B));

        session.add_result(Side::A, "a-1").expect("a result");
        session.set_ready(Side::A, false);
        let params = vec![Param::new("steps", "30").expect("a param")];
        session
            .configure(Side::A, "model-gamma", params)
            .expect("a configuration");

        // The untouched side is the same, byte for byte.
        assert_eq!(session.side(Side::B).clone(), before);
        assert_eq!(format!("{:?}", session.side(Side::B)), before_bytes);

        // The touched side really changed, and its old results are gone
        // with the old configuration.
        assert_eq!(session.side(Side::A).model(), "model-gamma");
        assert_eq!(session.side(Side::A).params().len(), 1);
        assert_eq!(session.side(Side::A).param("steps"), Some("30"));
        assert_eq!(session.side(Side::A).result_count(), 0);
        assert!(!session.side(Side::A).is_ready());
    }

    #[test]
    fn an_unready_service_cannot_be_started_or_chosen() {
        let mut session =
            CompareSession::new("prompt", ready_a(), unready_side()).expect("a session");
        let refused = CompareError::SideUnavailable(UnavailableReason::ServiceNotReady);

        assert_eq!(session.choose(Side::B), Err(refused));
        assert_eq!(session.start(Side::B).err(), Some(refused));
        assert_eq!(session.chosen(), None);

        // The ready side works and gives the request of its own side.
        let request = session.start(Side::A).expect("a request");
        assert_eq!(request.side(), Side::A);
        assert_eq!(request.prompt(), "prompt");
        assert_eq!(request.model(), "model-alpha");
        assert_eq!(request.params().len(), 2);

        assert_eq!(session.choose(Side::A), Ok(Side::A));
        assert_eq!(session.chosen(), Some(Side::A));
        assert_eq!(session.start_chosen().expect("a request").side(), Side::A);

        // A refusal leaves both sides as they were.
        assert!(!session.side(Side::B).is_ready());
        assert_eq!(session.side(Side::B).result_count(), 0);
    }

    #[test]
    fn availability_reports_every_side_and_why_not() {
        let mut session =
            CompareSession::new("prompt", ready_a(), unready_side()).expect("a session");
        let all = session.availability();
        assert_eq!(all.len(), MAX_SIDES);

        let first = all.get(0).expect("side A");
        assert_eq!(first.side(), Side::A);
        assert!(first.available());
        assert_eq!(first.reason(), None);
        assert_eq!(first.reason_code(), None);

        let second = all.get(1).expect("side B");
        assert_eq!(second.side(), Side::B);
        assert!(!second.available());
        assert_eq!(second.reason(), Some(UnavailableReason::ServiceNotReady));
        assert_eq!(second.reason_code(), Some("service_not_ready"));

        assert!(session.is_usable(Side::A));
        assert!(!session.is_usable(Side::B));

        // With both services ready every side is available.
        for entry in build_session().availability() {
            assert!(entry.available());
            assert_eq!(entry.reason(), None);
            assert_eq!(entry.reason_code(), None);
        }

        // The report follows the services.
        session.set_ready(Side::B, true);
        assert!(session.is_usable(Side::B));
        assert_eq!(session.side_availability(Side::B).reason(), None);
        session.set_ready(Side::A, false);
        assert!(!session.is_usable(Side::A));
        assert_eq!(
            session.side_availability(Side::A).reason_code(),
            Some("service_not_ready")
        );
    }

    #[test]
    fn turning_the_mode_off_and_on_remembers_the_choice_and_the_sides() {
        let mut session = build_session();
        session.add_result(Side::B, "b-1").expect("a result");
        assert_eq!(session.choose(Side::B), Ok(Side::B));

        session.turn_off();
        assert!(!session.is_enabled());
        // Nothing can be started or chosen while the mode is off.
        assert_eq!(session.choose(Side::A).err(), Some(CompareError::ModeOff));
        assert_eq!(session.start(Side::A).err(), Some(CompareError::ModeOff));
        assert_eq!(session.start_chosen().err(), Some(CompareError::ModeOff));

        // The remembered state is still there.
        assert_eq!(session.chosen(), Some(Side::B));
        let results: Vec<&str> = session
            .side(Side::B)
            .results()
            .iter()
            .map(|id| id.as_str())
            .collect();
        assert_eq!(results, vec!["b-1"]);
        assert_eq!(session.side(Side::A).model(), "model-alpha");
        assert_eq!(session.side(Side::B).model(), "model-beta");

        // Turning the mode on brings the choice and the sides back.
        assert_eq!(session.turn_on(), Some(Side::B));
        assert!(session.is_enabled());
        assert_eq!(session.chosen(), Some(Side::B));
        assert_eq!(session.side(Side::B).result_count(), 1);
        assert_eq!(session.start_chosen().expect("a request").side(), Side::B);

        // Nothing chosen before stays nothing chosen.
        let mut fresh = build_session();
        fresh.turn_off();
        assert_eq!(fresh.turn_on(), None);
        assert_eq!(fresh.chosen(), None);
        assert_eq!(fresh.start_chosen().err(), Some(CompareError::NoSideChosen));
    }

    #[test]
    fn turning_the_mode_on_falls_back_when_the_remembered_side_is_unusable() {
        let mut session = build_session();
        assert_eq!(session.choose(Side::A), Ok(Side::A));
        session.turn_off();

        // The remembered side loses its service while the mode is off; the
        // memory itself is kept.
        session.set_ready(Side::A, false);
        assert_eq!(session.chosen(), Some(Side::A));

        // The mode comes back on the other side.
        assert_eq!(session.turn_on(), Some(Side::B));
        assert_eq!(session.chosen(), Some(Side::B));

        // With no usable side the mode is on and nothing is chosen.
        session.turn_off();
        session.set_ready(Side::B, false);
        assert_eq!(session.turn_on(), None);
        assert!(session.is_enabled());
        assert_eq!(session.chosen(), None);
        assert_eq!(session.start_chosen().err(), Some(CompareError::NoSideChosen));

        let refused = CompareError::SideUnavailable(UnavailableReason::ServiceNotReady);
        assert_eq!(session.choose(Side::A).err(), Some(refused));
        assert_eq!(session.choose(Side::B).err(), Some(refused));
    }

    #[test]
    fn a_chosen_side_that_becomes_unusable_falls_back_at_once() {
        let mut session = build_session();
        assert_eq!(session.choose(Side::A), Ok(Side::A));

        // While the mode is on the choice falls back as soon as the
        // service of the chosen side is gone.
        session.set_ready(Side::A, false);
        assert_eq!(session.chosen(), Some(Side::B));
        assert_eq!(session.start_chosen().expect("a request").side(), Side::B);
        assert_eq!(
            session.choose(Side::A).err(),
            Some(CompareError::SideUnavailable(
                UnavailableReason::ServiceNotReady
            ))
        );

        // With both services down nothing is chosen any more.
        session.set_ready(Side::B, false);
        assert_eq!(session.chosen(), None);
        assert_eq!(session.start_chosen().err(), Some(CompareError::NoSideChosen));

        // A service that comes back can be chosen again.
        session.set_ready(Side::A, true);
        assert_eq!(session.choose(Side::A), Ok(Side::A));
        assert_eq!(session.chosen(), Some(Side::A));

        // A side that stays usable keeps the choice.
        session.set_ready(Side::B, true);
        assert_eq!(session.chosen(), Some(Side::A));
    }

    #[test]
    fn result_ids_are_checked_bounded_and_unique() {
        let mut session = build_session();
        session.add_result(Side::A, "a-1").expect("a result");
        assert_eq!(session.side(Side::A).result_count(), 1);

        // The same id twice on one side is refused.
        assert_eq!(
            session.add_result(Side::A, "a-1").err(),
            Some(CompareError::DuplicateResultId)
        );
        // The same id on the other side belongs to another list.
        session.add_result(Side::B, "a-1").expect("a result");

        assert_eq!(
            session.add_result(Side::A, "   ").err(),
            Some(CompareError::EmptyResultId)
        );
        assert_eq!(
            session.add_result(Side::A, "a\u{0}2").err(),
            Some(CompareError::ResultIdControlChar)
        );
        let long = "r".repeat(MAX_RESULT_ID_CHARS + 1);
        assert_eq!(
            session.add_result(Side::A, &long).err(),
            Some(CompareError::ResultIdTooLong)
        );

        // The id is stored trimmed.
        session.add_result(Side::A, "  a-2  ").expect("a result");
        assert_eq!(
            session
                .side(Side::A)
                .results()
                .get(1)
                .map(|id| id.as_str()),
            Some("a-2")
        );

        // The list stops at the bound; the refusals never touch the other
        // side.
        for n in 0..MAX_RESULTS_PER_SIDE {
            let id = format!("id-{n}");
            let _ = session.add_result(Side::A, &id);
        }
        assert_eq!(session.side(Side::A).result_count(), MAX_RESULTS_PER_SIDE);
        assert_eq!(
            session.add_result(Side::A, "one-too-many").err(),
            Some(CompareError::TooManyResults)
        );
        assert_eq!(session.side(Side::B).result_count(), 1);
    }

    #[test]
    fn error_codes_are_unique_and_stable() {
        assert_eq!(CompareError::UnknownSide.code(), "unknown_side");
        assert_eq!(CompareError::EmptyPrompt.code(), "empty_prompt");
        assert_eq!(CompareError::PromptTooLong.code(), "prompt_too_long");
        assert_eq!(CompareError::PromptControlChar.code(), "prompt_control_char");
        assert_eq!(CompareError::EmptyModelName.code(), "empty_model_name");
        assert_eq!(CompareError::ModelNameTooLong.code(), "model_name_too_long");
        assert_eq!(
            CompareError::ModelNameControlChar.code(),
            "model_name_control_char"
        );
        assert_eq!(CompareError::EmptyParamKey.code(), "empty_param_key");
        assert_eq!(CompareError::ParamKeyTooLong.code(), "param_key_too_long");
        assert_eq!(
            CompareError::ParamKeyControlChar.code(),
            "param_key_control_char"
        );
        assert_eq!(CompareError::EmptyParamValue.code(), "empty_param_value");
        assert_eq!(CompareError::ParamValueTooLong.code(), "param_value_too_long");
        assert_eq!(
            CompareError::ParamValueControlChar.code(),
            "param_value_control_char"
        );
        assert_eq!(CompareError::TooManyParams.code(), "too_many_params");
        assert_eq!(CompareError::DuplicateParamKey.code(), "duplicate_param_key");
        assert_eq!(CompareError::EmptyResultId.code(), "empty_result_id");
        assert_eq!(CompareError::ResultIdTooLong.code(), "result_id_too_long");
        assert_eq!(
            CompareError::ResultIdControlChar.code(),
            "result_id_control_char"
        );
        assert_eq!(CompareError::DuplicateResultId.code(), "duplicate_result_id");
        assert_eq!(CompareError::TooManyResults.code(), "too_many_results");
        assert_eq!(
            CompareError::SideUnavailable(UnavailableReason::ServiceNotReady).code(),
            "side_unavailable"
        );
        assert_eq!(CompareError::ModeOff.code(), "mode_off");
        assert_eq!(CompareError::NoSideChosen.code(), "no_side_chosen");

        let errors = all_errors();
        let mut codes: Vec<&str> = errors.iter().map(|error| error.code()).collect();
        for code in &codes {
            assert!(!code.is_empty());
            assert!(code
                .chars()
                .all(|ch| ch.is_ascii_lowercase() || ch == '_'));
        }
        codes.sort_unstable();
        codes.dedup();
        assert_eq!(codes.len(), errors.len(), "codes are unique: {codes:?}");

        // The one reason has its own stable code.
        assert_eq!(UnavailableReason::ServiceNotReady.code(), "service_not_ready");
    }

    #[test]
    fn error_messages_are_fixed_english_and_never_echo_input() {
        fn assert_error<E: std::error::Error>(_error: &E) {}

        assert_eq!(CompareError::UnknownSide.to_string(), "unknown side id");
        assert_eq!(CompareError::EmptyPrompt.to_string(), "the prompt is empty");
        assert_eq!(
            CompareError::PromptTooLong.to_string(),
            "the prompt is above the character limit"
        );
        assert_eq!(
            CompareError::PromptControlChar.to_string(),
            "the prompt holds a control character"
        );
        assert_eq!(CompareError::ModeOff.to_string(), "compare mode is off");
        assert_eq!(
            CompareError::NoSideChosen.to_string(),
            "no side is chosen to continue with"
        );
        assert_eq!(
            CompareError::SideUnavailable(UnavailableReason::ServiceNotReady).to_string(),
            "side unavailable: the service of this side is not ready"
        );
        assert_eq!(
            UnavailableReason::ServiceNotReady.to_string(),
            "the service of this side is not ready"
        );

        for error in all_errors() {
            assert!(!error.to_string().is_empty());
        }

        // A refusal never carries the text it refused.
        let mut text = String::from("not-a-real-key-value");
        text.push('\u{7}');
        let error = CompareSession::new(&text, ready_a(), ready_b()).expect_err("a refusal");
        assert!(!error.to_string().contains("not-a-real-key-value"));
        assert!(!format!("{error:?}").contains("not-a-real-key-value"));

        let as_error: &dyn std::error::Error = &error;
        assert_eq!(as_error.to_string(), error.to_string());
        assert_error(&error);
        let boxed: Box<dyn std::error::Error> = Box::new(error);
        assert!(boxed.to_string().contains("control character"));
    }

    #[test]
    fn extreme_inputs_never_panic() {
        // Blank text everywhere is refused, never read.
        assert!(SideState::new("", Vec::new(), true).is_err());
        assert!(Param::new("", "").is_err());
        assert!(CompareSession::new("", ready_a(), ready_b()).is_err());

        // A very long prompt is refused.
        let huge = "x".repeat(MAX_PROMPT_CHARS * 2 + 7);
        assert!(CompareSession::new(&huge, ready_a(), ready_b()).is_err());

        // Every control character is refused in every field.
        for code in 0u32..=0x1f {
            let Some(ch) = char::from_u32(code) else {
                continue;
            };
            let text = format!("a{ch}b");
            assert!(Param::new("key", &text).is_err(), "value {code}");
            assert!(Param::new(&text, "value").is_err(), "key {code}");
            assert!(
                SideState::new(&text, Vec::new(), true).is_err(),
                "model {code}"
            );
            assert!(
                CompareSession::new(&text, ready_a(), ready_b()).is_err(),
                "prompt {code}"
            );
        }

        // The largest valid inputs stay inside every bound.
        let at_bound_prompt = "p".repeat(MAX_PROMPT_CHARS);
        let at_bound_model = "m".repeat(MAX_NAME_CHARS);
        let at_bound_value = "v".repeat(MAX_PARAM_VALUE_CHARS);
        let mut owned: Vec<(String, String)> = Vec::new();
        for n in 0..MAX_PARAMS {
            owned.push((format!("key{n}"), at_bound_value.clone()));
        }
        let pairs: Vec<(&str, &str)> = owned
            .iter()
            .map(|(key, value)| (key.as_str(), value.as_str()))
            .collect();
        let heavy_a = SideState::from_pairs(&at_bound_model, &pairs, true).expect("a side");
        let heavy_b = SideState::from_pairs(&at_bound_model, &pairs, true).expect("a side");
        let mut session =
            CompareSession::new(&at_bound_prompt, heavy_a, heavy_b).expect("a session");
        assert!(session.param_diffs().is_empty());

        for side in Side::ALL {
            assert!(session.side_label(side).chars().count() <= MAX_LABEL_CHARS);
            assert_eq!(session.side(side).params().len(), MAX_PARAMS);
            for n in 0..MAX_RESULTS_PER_SIDE {
                let id = format!("id-{n}");
                session.add_result(side, &id).expect("a result");
            }
            assert_eq!(session.side(side).result_count(), MAX_RESULTS_PER_SIDE);
        }

        assert_eq!(session.choose(Side::A), Ok(Side::A));
        assert!(session.param_diffs().len() <= MAX_DIFFS);
        assert_eq!(session.start_chosen().expect("a request").side(), Side::A);
    }
}
