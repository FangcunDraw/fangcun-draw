//! AI Generate panel chrome (E58): the top mode switch and the sticky action
//! bar, as a pure view model.
//!
//! The AI Generate panel shows a small set of top level modes (Generate, Edit,
//! Reference) and an action bar (Start, Cancel, Retry, Save). This module holds
//! the data model for both, plus the rule that decides when the action bar
//! sticks to the top while the panel body scrolls. It draws nothing and reads
//! no language pack: the interface looks the strings up from the i18n keys the
//! model returns. There is no file system, environment, process, clock, thread
//! or network use here, so the browser build gets it unchanged and it can be
//! tested without a running app.
//!
//! What it offers:
//! - [`PanelMode`]: the three top modes, each with a stable snake_case
//!   [`PanelMode::id`], a fixed position in [`PanelMode::ALL`] and an i18n
//!   [`PanelMode::title_key`]. [`PanelMode::parse`] reads an id back, and
//!   [`PanelMode::default_mode`] names the mode a fresh panel starts on.
//! - [`ModeSwitch`]: the selected mode with [`ModeSwitch::select`] and the
//!   keyboard helpers [`ModeSwitch::left`] and [`ModeSwitch::right`], both of
//!   which wrap around the ends. [`ModeSwitch::title`] returns the i18n key of
//!   the mode the switch currently shows.
//! - [`BarAction`]: the four actions of the bar, each with a stable snake_case
//!   [`BarAction::id`], a fixed [`BarAction::order`], the whole set in
//!   [`BarAction::ALL`] and an i18n [`BarAction::label_key`].
//! - [`ActionState`]: the availability of one action plus, when it is not
//!   available, a [`BlockReason`] with a stable [`BlockReason::code`].
//! - [`ActionBar`]: the whole bar, built by [`ActionBar::new`] with a sensible
//!   idle state and changed with [`ActionBar::with_state`]. [`ActionBar::actions`]
//!   always answers in the fixed [`BarAction::ALL`] order and the bar never
//!   holds more than [`MAX_ACTIONS`] entries.
//! - [`sticky_visible`]: the shared sticky rule, `scroll_offset >= threshold_px
//!   + header_height_px`, deterministic at every boundary. [`StickyState`] runs
//!   the same rule and remembers whether the bar is currently stuck.
//! - [`ChromeError`]: the typed refusals of a parse or a select, each with a
//!   unique stable snake_case [`ChromeError::code`], English
//!   [`Display`](std::fmt::Display) and [`std::error::Error`].
//!
//! Nothing here panics on bad input: a huge, negative or not finite offset,
//! threshold or header height is sanitised before the rule is applied, and a
//! mode or action id that names nothing is refused with a [`ChromeError`].

// The full view model is also reachable from the interface layer, which may
// read only part of it while the panel is being wired up.
#![allow(dead_code)]

/// How many actions the bar may hold. One entry per [`BarAction`], so this is
/// the length of [`BarAction::ALL`].
pub const MAX_ACTIONS: usize = 4;

/// How many top modes the panel offers. One entry per [`PanelMode`], so this
/// is the length of [`PanelMode::ALL`].
pub const MAX_MODES: usize = 3;

/// A top level mode of the AI Generate panel.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PanelMode {
    /// Turn a text prompt into new artwork.
    Generate,
    /// Change an existing image with a prompt.
    Edit,
    /// Keep an image next to the prompt as a visual guide.
    Reference,
}

impl PanelMode {
    /// Every mode, in the fixed drawing and keyboard order generate, edit,
    /// reference.
    pub const ALL: [PanelMode; MAX_MODES] = [
        PanelMode::Generate,
        PanelMode::Edit,
        PanelMode::Reference,
    ];

    /// The mode the panel starts on.
    pub fn default_mode() -> PanelMode {
        PanelMode::Generate
    }

    /// The mode as a stable snake_case id, for the interface and for tests.
    pub fn id(self) -> &'static str {
        match self {
            PanelMode::Generate => "generate",
            PanelMode::Edit => "edit",
            PanelMode::Reference => "reference",
        }
    }

    /// The i18n key of the mode title. The interface resolves this key to the
    /// wording of the current language; this module never carries the text.
    pub fn title_key(self) -> &'static str {
        match self {
            PanelMode::Generate => "ai.panel.mode.generate",
            PanelMode::Edit => "ai.panel.mode.edit",
            PanelMode::Reference => "ai.panel.mode.reference",
        }
    }

    /// The position of the mode in [`PanelMode::ALL`], used by the keyboard
    /// helpers to step to the next or previous mode.
    pub fn index(self) -> usize {
        match self {
            PanelMode::Generate => 0,
            PanelMode::Edit => 1,
            PanelMode::Reference => 2,
        }
    }

    /// The mode named `id`, if it is one of [`PanelMode::ALL`]. The comparison
    /// is exact: case and surrounding spaces matter. An empty id is refused
    /// with [`ChromeError::EmptyId`], an unknown one with
    /// [`ChromeError::UnknownMode`].
    pub fn parse(id: &str) -> Result<PanelMode, ChromeError> {
        if id.is_empty() {
            return Err(ChromeError::EmptyId);
        }
        PanelMode::ALL
            .into_iter()
            .find(|mode| mode.id() == id)
            .ok_or(ChromeError::UnknownMode)
    }
}

/// One of the actions of the sticky action bar.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BarAction {
    /// Begin a job with the current prompt and settings.
    Start,
    /// Stop a job that is running.
    Cancel,
    /// Run the last prompt again after it failed.
    Retry,
    /// Save the result to the document.
    Save,
}

impl BarAction {
    /// Every action, in the fixed drawing order start, cancel, retry, save.
    pub const ALL: [BarAction; MAX_ACTIONS] = [
        BarAction::Start,
        BarAction::Cancel,
        BarAction::Retry,
        BarAction::Save,
    ];

    /// The action as a stable snake_case id, for the interface and for tests.
    pub fn id(self) -> &'static str {
        match self {
            BarAction::Start => "start",
            BarAction::Cancel => "cancel",
            BarAction::Retry => "retry",
            BarAction::Save => "save",
        }
    }

    /// The i18n key of the action label. The interface resolves this key to the
    /// wording of the current language; this module never carries the text.
    pub fn label_key(self) -> &'static str {
        match self {
            BarAction::Start => "ai.panel.action.start",
            BarAction::Cancel => "ai.panel.action.cancel",
            BarAction::Retry => "ai.panel.action.retry",
            BarAction::Save => "ai.panel.action.save",
        }
    }

    /// The position of the action in [`BarAction::ALL`], used to keep the bar
    /// in its fixed order no matter how the states were configured.
    pub fn order(self) -> usize {
        match self {
            BarAction::Start => 0,
            BarAction::Cancel => 1,
            BarAction::Retry => 2,
            BarAction::Save => 3,
        }
    }

    /// The action named `id`, if it is one of [`BarAction::ALL`]. The
    /// comparison is exact: case and surrounding spaces matter. An empty id is
    /// refused with [`ChromeError::EmptyId`], an unknown one with
    /// [`ChromeError::UnknownAction`].
    pub fn parse(id: &str) -> Result<BarAction, ChromeError> {
        if id.is_empty() {
            return Err(ChromeError::EmptyId);
        }
        BarAction::ALL
            .into_iter()
            .find(|action| action.id() == id)
            .ok_or(ChromeError::UnknownAction)
    }
}

/// Why an action of the bar is not available right now. A stable snake_case
/// [`BlockReason::code`] lets the interface show a hint next to the greyed
/// action without carrying any wording in this module.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BlockReason {
    /// No job is running, so there is nothing to cancel.
    NotRunning,
    /// A job is running, so another start has to wait.
    Busy,
    /// There is no prompt to run.
    NoInput,
    /// There is no result yet to retry or save.
    NoResult,
    /// The result has already been saved and did not change since.
    NothingToSave,
}

impl BlockReason {
    /// A stable snake_case code for logs, tests and hints.
    pub fn code(self) -> &'static str {
        match self {
            BlockReason::NotRunning => "not_running",
            BlockReason::Busy => "busy",
            BlockReason::NoInput => "no_input",
            BlockReason::NoResult => "no_result",
            BlockReason::NothingToSave => "nothing_to_save",
        }
    }
}

/// The availability of one bar action.
///
/// `available` says whether the user may trigger the action at all. When it is
/// not available, `reason` says why; an available action carries no reason.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ActionState {
    action: BarAction,
    available: bool,
    reason: Option<BlockReason>,
}

impl ActionState {
    /// An available state for `action`.
    pub fn available(action: BarAction) -> ActionState {
        ActionState {
            action,
            available: true,
            reason: None,
        }
    }

    /// An unavailable state for `action` that says `reason`.
    pub fn unavailable(action: BarAction, reason: BlockReason) -> ActionState {
        ActionState {
            action,
            available: false,
            reason: Some(reason),
        }
    }

    /// The idle state a freshly built bar uses for `action`: start is ready,
    /// cancel waits for a job, retry and save wait for a result.
    pub fn default_for(action: BarAction) -> ActionState {
        match action {
            BarAction::Start => ActionState::available(BarAction::Start),
            BarAction::Cancel => {
                ActionState::unavailable(BarAction::Cancel, BlockReason::NotRunning)
            }
            BarAction::Retry => {
                ActionState::unavailable(BarAction::Retry, BlockReason::NoResult)
            }
            BarAction::Save => {
                ActionState::unavailable(BarAction::Save, BlockReason::NoResult)
            }
        }
    }

    /// The action this state belongs to.
    pub fn action(self) -> BarAction {
        self.action
    }

    /// Whether the user may trigger the action.
    pub fn is_available(self) -> bool {
        self.available
    }

    /// The block reason, if the action is not available.
    pub fn reason(self) -> Option<BlockReason> {
        self.reason
    }

    /// A stable code for the state: `ready` when available, otherwise the code
    /// of the block reason.
    pub fn reason_code(self) -> &'static str {
        match self.reason {
            None => "ready",
            Some(reason) => reason.code(),
        }
    }
}

/// The whole sticky action bar: one [`ActionState`] per [`BarAction`].
///
/// Build it with [`ActionBar::new`] for the idle state and change single
/// actions with [`ActionBar::with_state`]. Reads always come back in the fixed
/// [`BarAction::ALL`] order, and the bar holds at most [`MAX_ACTIONS`] entries.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActionBar {
    states: Vec<ActionState>,
}

impl ActionBar {
    /// An idle bar: start is ready, cancel waits for a job, retry and save wait
    /// for a result.
    pub fn new() -> ActionBar {
        ActionBar {
            states: BarAction::ALL
                .iter()
                .map(|action| ActionState::default_for(*action))
                .collect(),
        }
    }

    /// Replace the state of the action carried by `state`, keeping every action
    /// in the fixed [`BarAction::ALL`] order when read back.
    pub fn with_state(mut self, state: ActionState) -> ActionBar {
        let target = state.action();
        self.states.retain(|existing| existing.action() != target);
        self.states.push(state);
        self
    }

    /// The state of `action`, if the bar still carries it.
    pub fn state(&self, action: BarAction) -> Option<ActionState> {
        self.states
            .iter()
            .find(|state| state.action() == action)
            .copied()
    }

    /// Every action state in the fixed [`BarAction::ALL`] order. The result has
    /// at most [`MAX_ACTIONS`] entries.
    pub fn actions(&self) -> Vec<ActionState> {
        BarAction::ALL
            .iter()
            .filter_map(|action| self.state(*action))
            .collect()
    }

    /// How many actions are currently available.
    pub fn available_count(&self) -> usize {
        self.actions()
            .into_iter()
            .filter(|state| state.is_available())
            .count()
    }

    /// Keep a measured footer outside the scroll area only if the editor
    /// still has enough room to work. Unlike a sticky header, the primary
    /// action must be available even before the first scroll.
    pub fn footer_fits(height: f32, minimum_body: f32, footer: f32) -> bool {
        height.is_finite()
            && footer.is_finite()
            && footer > 0.0
            && height - footer >= sane_length(minimum_body)
    }

    /// Whether the bar sticks for the given scroll state, using the shared
    /// [`sticky_visible`] rule.
    pub fn sticky_visible(
        &self,
        scroll_offset: f32,
        threshold_px: f32,
        header_height_px: f32,
    ) -> bool {
        compute_sticky(scroll_offset, threshold_px, header_height_px)
    }
}

impl Default for ActionBar {
    fn default() -> ActionBar {
        ActionBar::new()
    }
}

/// The top mode switch of the panel: the currently shown mode and the keyboard
/// helpers that move between modes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ModeSwitch {
    selected: PanelMode,
}

impl ModeSwitch {
    /// A switch on [`PanelMode::default_mode`].
    pub fn new() -> ModeSwitch {
        ModeSwitch {
            selected: PanelMode::default_mode(),
        }
    }

    /// The mode the switch currently shows.
    pub fn selected(self) -> PanelMode {
        self.selected
    }

    /// Show `mode`.
    pub fn select(&mut self, mode: PanelMode) {
        self.selected = mode;
    }

    /// Show the mode named `id`. An empty or unknown id is refused and the
    /// selection is left unchanged.
    pub fn select_by_id(&mut self, id: &str) -> Result<PanelMode, ChromeError> {
        let mode = PanelMode::parse(id)?;
        self.selected = mode;
        Ok(mode)
    }

    /// The i18n key of the title of the mode the switch shows.
    pub fn title(self) -> &'static str {
        self.selected.title_key()
    }

    /// The mode title i18n keys, in [`PanelMode::ALL`] order, for the
    /// interface to draw the tab strip without carrying text.
    pub fn title_keys(self) -> [&'static str; MAX_MODES] {
        [
            PanelMode::Generate.title_key(),
            PanelMode::Edit.title_key(),
            PanelMode::Reference.title_key(),
        ]
    }

    /// Cycle the modes supplied by the host. The image editor has four
    /// tools, distinct from the three workflow stages in PanelMode.
    pub fn adjacent<T: Copy + PartialEq>(order: &[T], current: T, forward: bool) -> T {
        let Some(index) = order.iter().position(|item| *item == current) else {
            return current;
        };
        let target = if forward {
            if index + 1 == order.len() { 0 } else { index + 1 }
        } else if index == 0 {
            order.len() - 1
        } else {
            index - 1
        };
        order.get(target).copied().unwrap_or(current)
    }

    /// Move to the previous mode and return it. The first mode wraps to the
    /// last, so a press never gets stuck.
    pub fn left(&mut self) -> PanelMode {
        self.selected = Self::adjacent(&PanelMode::ALL, self.selected, false);
        self.selected
    }

    /// Move to the next mode and return it. The last mode wraps to the first,
    /// so a press never gets stuck.
    pub fn right(&mut self) -> PanelMode {
        self.selected = Self::adjacent(&PanelMode::ALL, self.selected, true);
        self.selected
    }
}

impl Default for ModeSwitch {
    fn default() -> ModeSwitch {
        ModeSwitch::new()
    }
}

/// A not finite or negative length counts as zero, so the sticky rule never
/// sees a NaN, an infinity or a negative distance.
fn sane_length(value: f32) -> f32 {
    if value.is_finite() && value > 0.0 {
        value
    } else {
        0.0
    }
}

/// The shared sticky rule: the bar sticks once the scrolled content has moved
/// past both the threshold and the header, that is when
/// `scroll_offset >= threshold_px + header_height_px`.
///
/// Every length is sanitised first (a not finite or negative value counts as
/// zero), so the answer is deterministic at every boundary: with a threshold of
/// `t` and no header, an offset of `t - 1` does not stick, an offset of `t`
/// sticks, and any larger offset sticks.
fn compute_sticky(scroll_offset: f32, threshold_px: f32, header_height_px: f32) -> bool {
    let pin_point = sane_length(threshold_px) + sane_length(header_height_px);
    sane_length(scroll_offset) >= pin_point
}

/// Whether the action bar sticks for the given scroll state. See
/// [`compute_sticky`] for the exact rule.
pub fn sticky_visible(scroll_offset: f32, threshold_px: f32, header_height_px: f32) -> bool {
    compute_sticky(scroll_offset, threshold_px, header_height_px)
}

/// Remembers whether the action bar is currently stuck, running the shared
/// [`sticky_visible`] rule on each [`StickyState::update`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct StickyState {
    visible: bool,
}

impl StickyState {
    /// A state that starts unstuck.
    pub fn new() -> StickyState {
        StickyState { visible: false }
    }

    /// Whether the bar is currently stuck.
    pub fn is_visible(self) -> bool {
        self.visible
    }

    /// Apply the shared rule for one scroll position and return whether the bar
    /// is stuck afterwards. The stored flag always equals the returned value.
    pub fn update(
        &mut self,
        scroll_offset: f32,
        threshold_px: f32,
        header_height_px: f32,
    ) -> bool {
        let next = compute_sticky(scroll_offset, threshold_px, header_height_px);
        self.visible = next;
        next
    }

    /// Forget the stuck flag and go back to unstuck.
    pub fn reset(&mut self) {
        self.visible = false;
    }
}

/// The refusal of a mode or action parse, or of a select by id.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ChromeError {
    /// The id is empty.
    EmptyId,
    /// The id does not name a known mode.
    UnknownMode,
    /// The id does not name a known action.
    UnknownAction,
}

impl ChromeError {
    /// Every error, for a table of the codes.
    pub const ALL: [ChromeError; 3] = [
        ChromeError::EmptyId,
        ChromeError::UnknownMode,
        ChromeError::UnknownAction,
    ];

    /// The refusal as a stable snake_case code.
    pub fn code(self) -> &'static str {
        match self {
            ChromeError::EmptyId => "empty_id",
            ChromeError::UnknownMode => "unknown_mode",
            ChromeError::UnknownAction => "unknown_action",
        }
    }
}

impl std::fmt::Display for ChromeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let message = match self {
            ChromeError::EmptyId => "the id is empty",
            ChromeError::UnknownMode => "the id does not name a known mode",
            ChromeError::UnknownAction => "the id does not name a known action",
        };
        f.write_str(message)
    }
}

impl std::error::Error for ChromeError {}

#[cfg(test)]
mod tests {
    use super::*;

    fn idle_bar() -> ActionBar {
        ActionBar::new()
    }

    #[test]
    fn mode_ids_and_round_trip() {
        assert_eq!(PanelMode::ALL.len(), MAX_MODES);
        assert_eq!(PanelMode::ALL, [
            PanelMode::Generate,
            PanelMode::Edit,
            PanelMode::Reference,
        ]);
        assert_eq!(PanelMode::Generate.id(), "generate");
        assert_eq!(PanelMode::Edit.id(), "edit");
        assert_eq!(PanelMode::Reference.id(), "reference");
        for (position, mode) in PanelMode::ALL.into_iter().enumerate() {
            assert_eq!(mode.index(), position);
            assert_eq!(PanelMode::parse(mode.id()), Ok(mode));
        }
    }

    #[test]
    fn default_mode_is_generate() {
        assert_eq!(PanelMode::default_mode(), PanelMode::Generate);
        let switch = ModeSwitch::new();
        assert_eq!(switch.selected(), PanelMode::Generate);
        assert_eq!(ModeSwitch::default().selected(), PanelMode::Generate);
    }

    #[test]
    fn select_changes_the_shown_mode() {
        let mut switch = ModeSwitch::new();
        switch.select(PanelMode::Reference);
        assert_eq!(switch.selected(), PanelMode::Reference);
        switch.select(PanelMode::Edit);
        assert_eq!(switch.selected(), PanelMode::Edit);
        // Selecting by id works too.
        assert_eq!(switch.select_by_id("generate"), Ok(PanelMode::Generate));
        assert_eq!(switch.selected(), PanelMode::Generate);
    }

    #[test]
    fn keyboard_left_right_wrap() {
        let mut switch = ModeSwitch::new();
        // Right walks forward and wraps from the last mode to the first.
        assert_eq!(switch.right(), PanelMode::Edit);
        assert_eq!(switch.right(), PanelMode::Reference);
        assert_eq!(switch.right(), PanelMode::Generate);
        // Left walks backward and wraps from the first mode to the last.
        assert_eq!(switch.left(), PanelMode::Reference);
        assert_eq!(switch.left(), PanelMode::Edit);
        assert_eq!(switch.left(), PanelMode::Generate);
    }

    #[test]
    fn mode_title_keys() {
        let switch = ModeSwitch::new();
        assert_eq!(switch.title(), "ai.panel.mode.generate");
        let mut moved = switch;
        moved.select(PanelMode::Reference);
        assert_eq!(moved.title(), "ai.panel.mode.reference");
        let keys = switch.title_keys();
        assert_eq!(keys, [
            "ai.panel.mode.generate",
            "ai.panel.mode.edit",
            "ai.panel.mode.reference",
        ]);
        // Every title key is distinct.
        assert_ne!(keys[0], keys[1]);
        assert_ne!(keys[1], keys[2]);
        assert_ne!(keys[0], keys[2]);
    }

    #[test]
    fn action_defaults_and_reasons() {
        let bar = idle_bar();
        let start = bar.state(BarAction::Start).expect("start present");
        assert!(start.is_available());
        assert_eq!(start.reason(), None);
        assert_eq!(start.reason_code(), "ready");

        let cancel = bar.state(BarAction::Cancel).expect("cancel present");
        assert!(!cancel.is_available());
        assert_eq!(cancel.reason(), Some(BlockReason::NotRunning));
        assert_eq!(cancel.reason_code(), "not_running");

        let retry = bar.state(BarAction::Retry).expect("retry present");
        assert!(!retry.is_available());
        assert_eq!(retry.reason_code(), "no_result");

        let save = bar.state(BarAction::Save).expect("save present");
        assert!(!save.is_available());
        assert_eq!(save.reason_code(), "no_result");

        assert_eq!(bar.available_count(), 1);
    }

    #[test]
    fn action_availability_and_reasons() {
        let busy = ActionState::unavailable(BarAction::Start, BlockReason::Busy);
        assert!(!busy.is_available());
        assert_eq!(busy.reason(), Some(BlockReason::Busy));
        assert_eq!(busy.reason_code(), "busy");

        let idle = ActionState::available(BarAction::Cancel);
        assert!(idle.is_available());
        assert_eq!(idle.reason(), None);

        let no_input = ActionState::unavailable(BarAction::Start, BlockReason::NoInput);
        assert_eq!(no_input.reason_code(), "no_input");

        let saved = ActionState::unavailable(BarAction::Save, BlockReason::NothingToSave);
        assert_eq!(saved.reason_code(), "nothing_to_save");

        // A bar with a running job makes cancel available and start busy.
        let running = idle_bar()
            .with_state(ActionState::available(BarAction::Cancel))
            .with_state(ActionState::unavailable(BarAction::Start, BlockReason::Busy));
        assert_eq!(running.available_count(), 1);
        assert_eq!(
            running.state(BarAction::Cancel).map(ActionState::reason_code),
            Some("ready")
        );
        assert_eq!(
            running.state(BarAction::Start).map(ActionState::reason_code),
            Some("busy")
        );
    }

    #[test]
    fn action_order_and_max() {
        let bar = idle_bar().with_state(ActionState::available(BarAction::Save));
        let order: Vec<BarAction> = bar.actions().into_iter().map(ActionState::action).collect();
        assert_eq!(order, BarAction::ALL.to_vec());
        assert_eq!(bar.actions().len(), MAX_ACTIONS);
        assert_eq!(BarAction::ALL.len(), MAX_ACTIONS);
        for (position, action) in BarAction::ALL.into_iter().enumerate() {
            assert_eq!(action.order(), position);
        }
    }

    #[test]
    fn sticky_visibility_boundaries() {
        // No header, threshold 40: the flip is exactly at the threshold.
        assert!(!sticky_visible(0.0, 40.0, 0.0));
        assert!(!sticky_visible(39.0, 40.0, 0.0));
        assert!(sticky_visible(40.0, 40.0, 0.0));
        assert!(sticky_visible(1_000_000.0, 40.0, 0.0));

        // The header adds to the pin point.
        assert!(!sticky_visible(49.0, 40.0, 10.0));
        assert!(sticky_visible(50.0, 40.0, 10.0));

        // The bar mirrors the same rule.
        let bar = idle_bar();
        assert!(!bar.sticky_visible(39.0, 40.0, 0.0));
        assert!(bar.sticky_visible(40.0, 40.0, 0.0));
    }

    #[test]
    fn sticky_state_transitions() {
        let mut state = StickyState::new();
        assert!(!state.is_visible());
        assert!(!state.update(10.0, 40.0, 0.0));
        assert!(!state.is_visible());
        assert!(state.update(40.0, 40.0, 0.0));
        assert!(state.is_visible());
        assert!(!state.update(5.0, 40.0, 0.0));
        assert!(!state.is_visible());
        assert!(state.update(60.0, 40.0, 0.0));
        state.reset();
        assert!(!state.is_visible());
        assert_eq!(StickyState::default(), StickyState::new());
    }

    #[test]
    fn invalid_mode_refused() {
        assert_eq!(PanelMode::parse(""), Err(ChromeError::EmptyId));
        assert_eq!(PanelMode::parse("nope"), Err(ChromeError::UnknownMode));
        assert_eq!(PanelMode::parse("Generate"), Err(ChromeError::UnknownMode));
        assert_eq!(PanelMode::parse(" generate"), Err(ChromeError::UnknownMode));

        let mut switch = ModeSwitch::new();
        switch.select(PanelMode::Edit);
        assert_eq!(switch.select_by_id("nope"), Err(ChromeError::UnknownMode));
        // A refused select leaves the shown mode unchanged.
        assert_eq!(switch.selected(), PanelMode::Edit);
        assert_eq!(switch.select_by_id(""), Err(ChromeError::EmptyId));
        assert_eq!(switch.selected(), PanelMode::Edit);
    }

    #[test]
    fn action_ids_and_parse() {
        assert_eq!(BarAction::Start.id(), "start");
        assert_eq!(BarAction::Cancel.id(), "cancel");
        assert_eq!(BarAction::Retry.id(), "retry");
        assert_eq!(BarAction::Save.id(), "save");
        for action in BarAction::ALL {
            assert_eq!(BarAction::parse(action.id()), Ok(action));
        }
        assert_eq!(BarAction::parse(""), Err(ChromeError::EmptyId));
        assert_eq!(BarAction::parse("delete"), Err(ChromeError::UnknownAction));
    }

    #[test]
    fn error_codes_unique_and_english() {
        let mut codes: Vec<&str> = Vec::new();
        for error in ChromeError::ALL {
            let code = error.code();
            assert!(!code.is_empty());
            assert!(code
                .chars()
                .all(|ch| ch.is_ascii_lowercase() || ch == '_'));
            assert!(!codes.contains(&code));
            codes.push(code);
        }
        assert_eq!(codes.len(), ChromeError::ALL.len());
        assert_eq!(ChromeError::EmptyId.code(), "empty_id");
        assert_eq!(ChromeError::UnknownMode.code(), "unknown_mode");
        assert_eq!(ChromeError::UnknownAction.code(), "unknown_action");
    }

    #[test]
    fn error_display_and_trait_object() {
        for error in ChromeError::ALL {
            assert!(!error.to_string().is_empty());
            assert!(error.to_string().is_ascii());
            let as_error: &dyn std::error::Error = &error;
            assert_eq!(as_error.to_string(), error.to_string());
        }
        assert_eq!(ChromeError::EmptyId.to_string(), "the id is empty");
        assert_eq!(
            ChromeError::UnknownMode.to_string(),
            "the id does not name a known mode"
        );
        assert_eq!(
            ChromeError::UnknownAction.to_string(),
            "the id does not name a known action"
        );
    }

    #[test]
    fn extreme_inputs_never_panic() {
        let values = [
            0.0,
            -1.0,
            -1.0e9,
            1.0,
            f32::MAX,
            f32::INFINITY,
            f32::NEG_INFINITY,
            f32::NAN,
        ];
        for scroll in values {
            for threshold in values {
                for header in values {
                    let stuck = sticky_visible(scroll, threshold, header);
                    // The public rule and the shared helper always agree.
                    let expected = compute_sticky(scroll, threshold, header);
                    assert_eq!(stuck, expected);
                }
            }
        }
        // The keyboard helpers stay on a known mode no matter how far they run.
        let mut switch = ModeSwitch::new();
        for _ in 0..1_000 {
            switch.right();
        }
        assert!(PanelMode::ALL.contains(&switch.selected()));
        for _ in 0..1_000 {
            switch.left();
        }
        assert!(PanelMode::ALL.contains(&switch.selected()));
        // A huge offset sticks, a sanitised negative one does not.
        assert!(sticky_visible(f32::MAX, 1.0, 0.0));
        assert!(!sticky_visible(-5.0, 40.0, 0.0));
    }
}
