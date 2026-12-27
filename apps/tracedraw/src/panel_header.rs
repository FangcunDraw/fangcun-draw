//! A reusable panel header spec (E52).
//!
//! Many dockers and side panels draw the same header: an optional leading icon
//! key, a bounded title, an optional count badge and a fixed set of right side
//! actions (collapse, pin, close). This module holds the data model for such a
//! header as pure logic only: no interface, no language packs, no file system,
//! no clock, no network and no threads, so it compiles for wasm32 and can be
//! tested without a running app. It does not touch the theme or any panel; the
//! caller builds a [`PanelHeaderSpec`] and reads it back.
//!
//! What it offers:
//! - [`HeaderAction`]: `Collapse`, `Pin`, `Close`, each with a stable snake_case
//!   [`HeaderAction::id`], a fixed [`HeaderAction::order`] and the whole set in
//!   [`HeaderAction::ALL`] (collapse, pin, close in that order).
//! - [`ActionState`]: availability and active state of one action, with a stable
//!   [`ActionState::state_code`], a fixed English [`ActionState::tooltip`] and
//!   [`ActionState::a11y_name`]. The pin wording changes with the active state.
//! - [`HeaderBadge`]: an optional count badge bounded by [`MAX_BADGE`], with a
//!   [`HeaderBadge::label`] that shows `999+` when the count is clamped.
//! - [`PanelHeaderSpec`]: the whole header, built with `new`, `with_icon`,
//!   `with_badge` and `with_action`. The title is non-empty, bounded by
//!   [`MAX_TITLE_CHARS`] and free of control characters; the icon key is ASCII
//!   and bounded by [`MAX_ICON_CHARS`]. Actions are always read back in the
//!   fixed collapse, pin, close order.
//! - [`PanelHeaderSpec::truncate`]: cut the title for a narrow width into a
//!   [`TitleFit`] (the visible text plus a truncated flag), with deterministic
//!   boundaries down to a zero width.
//! - [`HeaderError`]: the typed refusals of a build, each with a unique stable
//!   snake_case [`HeaderError::code`], English [`Display`](std::fmt::Display)
//!   and [`std::error::Error`].
//!
//! The module never echoes unbounded input: a title or icon key is validated
//! before it is stored, and the errors carry fixed English messages.

// The panel reads the accessors and tests cover the bulk builders.
#![allow(dead_code)]

/// The most characters a panel title keeps. A title longer than this is refused
/// with [`HeaderError::TitleTooLong`] instead of being cut, so the caller knows
/// the text does not fit.
pub const MAX_TITLE_CHARS: usize = 200;

/// The most characters an icon key keeps. A longer key is refused with
/// [`HeaderError::IconTooLong`].
pub const MAX_ICON_CHARS: usize = 32;

/// The most a count badge shows before it is clamped. A larger count is stored
/// as this value and its label ends with `+`.
pub const MAX_BADGE: u32 = 999;

/// The single character that marks a title cut for a narrow width.
pub const ELLIPSIS: &str = "\u{2026}";

/// One of the fixed right side actions of a panel header.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum HeaderAction {
    /// Fold the panel body away.
    Collapse,
    /// Keep the panel open while other panels change.
    Pin,
    /// Close the panel.
    Close,
}

impl HeaderAction {
    /// Every action, in the fixed drawing order collapse, pin, close.
    pub const ALL: [HeaderAction; 3] = [
        HeaderAction::Collapse,
        HeaderAction::Pin,
        HeaderAction::Close,
    ];

    /// The action as a stable snake_case id, for the interface and for tests.
    pub fn id(self) -> &'static str {
        match self {
            HeaderAction::Collapse => "collapse",
            HeaderAction::Pin => "pin",
            HeaderAction::Close => "close",
        }
    }

    /// The position of the action in [`HeaderAction::ALL`], used to keep the
    /// actions in their fixed order no matter how they were configured.
    pub fn order(self) -> usize {
        for (index, candidate) in HeaderAction::ALL.iter().enumerate() {
            if *candidate == self {
                return index;
            }
        }
        usize::MAX
    }
}

/// The availability and active state of one header action.
///
/// `available` says whether the user may trigger the action at all; `active`
/// says whether the action is currently toggled on (for example a pinned
/// panel). The pin wording of [`ActionState::tooltip`] and
/// [`ActionState::a11y_name`] follows the active state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ActionState {
    action: HeaderAction,
    available: bool,
    active: bool,
}

impl ActionState {
    /// A state with the given availability and active flags.
    pub fn new(action: HeaderAction, available: bool, active: bool) -> ActionState {
        ActionState {
            action,
            available,
            active,
        }
    }

    /// An available, inactive state for `action`.
    pub fn available(action: HeaderAction) -> ActionState {
        ActionState::new(action, true, false)
    }

    /// An unavailable, inactive state for `action`.
    pub fn unavailable(action: HeaderAction) -> ActionState {
        ActionState::new(action, false, false)
    }

    /// An available, active state for `action`.
    pub fn active(action: HeaderAction) -> ActionState {
        ActionState::new(action, true, true)
    }

    /// The same state with the availability replaced by `available`.
    pub fn with_available(mut self, available: bool) -> ActionState {
        self.available = available;
        self
    }

    /// The same state with the active flag replaced by `active`.
    pub fn with_active(mut self, active: bool) -> ActionState {
        self.active = active;
        self
    }

    /// The action this state belongs to.
    pub fn action(self) -> HeaderAction {
        self.action
    }

    /// Whether the user may trigger the action.
    pub fn is_available(self) -> bool {
        self.available
    }

    /// Whether the action is currently toggled on.
    pub fn is_active(self) -> bool {
        self.active
    }

    /// The state as a stable snake_case code: `unavailable`, `active` or
    /// `available`.
    pub fn state_code(self) -> &'static str {
        match (self.available, self.active) {
            (false, _) => "unavailable",
            (true, true) => "active",
            (true, false) => "available",
        }
    }

    /// The fixed English tooltip of the action. The pin wording changes with the
    /// active state, and an unavailable action says so.
    pub fn tooltip(self) -> &'static str {
        self.describe()
    }

    /// The fixed English accessibility name of the action. The pin wording
    /// changes with the active state, and an unavailable action says so.
    pub fn a11y_name(self) -> &'static str {
        self.describe()
    }

    /// The shared fixed English wording of both the tooltip and the accessible
    /// name.
    fn describe(self) -> &'static str {
        match (self.action, self.available, self.active) {
            (HeaderAction::Collapse, true, _) => "Collapse panel",
            (HeaderAction::Collapse, false, _) => "Collapse panel (unavailable)",
            (HeaderAction::Pin, true, true) => "Unpin panel",
            (HeaderAction::Pin, true, false) => "Pin panel",
            (HeaderAction::Pin, false, true) => "Unpin panel (unavailable)",
            (HeaderAction::Pin, false, false) => "Pin panel (unavailable)",
            (HeaderAction::Close, true, _) => "Close panel",
            (HeaderAction::Close, false, _) => "Close panel (unavailable)",
        }
    }
}

/// An optional count badge for a panel header, bounded by [`MAX_BADGE`].
///
/// A count above the bound is stored as [`MAX_BADGE`] and remembered as capped,
/// so [`HeaderBadge::label`] can show a trailing `+`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HeaderBadge {
    count: u32,
    capped: bool,
}

impl HeaderBadge {
    /// A badge for `count`, clamped to [`MAX_BADGE`].
    pub fn new(count: u32) -> HeaderBadge {
        HeaderBadge {
            count: count.min(MAX_BADGE),
            capped: count > MAX_BADGE,
        }
    }

    /// The bounded count the badge shows.
    pub fn count(self) -> u32 {
        self.count
    }

    /// Whether the original count was above [`MAX_BADGE`] and got clamped.
    pub fn is_capped(self) -> bool {
        self.capped
    }

    /// Whether the badge counts nothing.
    pub fn is_empty(self) -> bool {
        self.count == 0
    }

    /// The badge text: the count, or `999+` when the count was clamped.
    pub fn label(self) -> String {
        if self.capped {
            format!("{MAX_BADGE}+")
        } else {
            self.count.to_string()
        }
    }
}

/// The visible title after a truncation, with a flag that says whether the text
/// was cut.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TitleFit {
    text: String,
    truncated: bool,
}

impl TitleFit {
    /// The visible title text (possibly ending with [`ELLIPSIS`]).
    pub fn text(&self) -> &str {
        &self.text
    }

    /// Whether the title was cut to fit.
    pub fn truncated(&self) -> bool {
        self.truncated
    }

    /// Take the visible title text.
    pub fn into_text(self) -> String {
        self.text
    }
}

/// The whole panel header: a bounded title, an optional icon key, an optional
/// count badge and the fixed set of actions.
///
/// Build it with [`PanelHeaderSpec::new`] and the chainable `with_icon`,
/// `with_badge` and `with_action` builders. The fields are private so the
/// bounds always hold.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PanelHeaderSpec {
    title: String,
    icon: Option<String>,
    badge: Option<HeaderBadge>,
    actions: Vec<ActionState>,
}

impl PanelHeaderSpec {
    /// A header for `title`, with all three actions available and inactive and
    /// no icon or badge.
    ///
    /// The title is trimmed, then refused with [`HeaderError::EmptyTitle`] if it
    /// is empty, [`HeaderError::TitleHasControl`] if it carries a control
    /// character and [`HeaderError::TitleTooLong`] if it is longer than
    /// [`MAX_TITLE_CHARS`].
    pub fn new(title: &str) -> Result<PanelHeaderSpec, HeaderError> {
        let bounded_title = validate_title(title)?;
        Ok(PanelHeaderSpec {
            title: bounded_title,
            icon: None,
            badge: None,
            actions: vec![
                ActionState::available(HeaderAction::Collapse),
                ActionState::available(HeaderAction::Pin),
                ActionState::available(HeaderAction::Close),
            ],
        })
    }

    /// Set the leading icon key.
    ///
    /// The key is refused with [`HeaderError::EmptyIcon`] if it is empty,
    /// [`HeaderError::IconTooLong`] if it is longer than [`MAX_ICON_CHARS`] and
    /// [`HeaderError::IconNotAscii`] if it is not ASCII.
    pub fn with_icon(mut self, icon: &str) -> Result<PanelHeaderSpec, HeaderError> {
        validate_icon(icon)?;
        self.icon = Some(icon.to_string());
        Ok(self)
    }

    /// Set the count badge, clamped to [`MAX_BADGE`].
    pub fn with_badge(mut self, count: u32) -> PanelHeaderSpec {
        self.badge = Some(HeaderBadge::new(count));
        self
    }

    /// Replace the state of the action carried by `state`, keeping every action
    /// in the fixed collapse, pin, close order when read back.
    pub fn with_action(mut self, state: ActionState) -> PanelHeaderSpec {
        let action = state.action();
        self.actions.retain(|existing| existing.action() != action);
        self.actions.push(state);
        self
    }

    /// The bounded title.
    pub fn title(&self) -> &str {
        &self.title
    }

    /// The leading icon key, if any.
    pub fn icon(&self) -> Option<&str> {
        self.icon.as_deref()
    }

    /// The count badge, if any.
    pub fn badge(&self) -> Option<HeaderBadge> {
        self.badge
    }

    /// The badge label, if the header has a badge.
    pub fn badge_label(&self) -> Option<String> {
        self.badge.map(HeaderBadge::label)
    }

    /// The state of `action`, if the header still carries it.
    pub fn action(&self, action: HeaderAction) -> Option<&ActionState> {
        self.actions
            .iter()
            .find(|state| state.action() == action)
    }

    /// Every action state in the fixed collapse, pin, close order.
    pub fn actions(&self) -> Vec<&ActionState> {
        HeaderAction::ALL
            .iter()
            .filter_map(|action| self.action(*action))
            .collect()
    }

    /// The fixed English accessibility name of the whole header, built from the
    /// title.
    pub fn header_a11y_name(&self) -> String {
        let title = &self.title;
        format!("{title} panel")
    }

    /// Cut the title to fit `width_px` pixels where one character is
    /// `char_width_px` pixels wide.
    ///
    /// The number of characters that fit is `width_px / char_width_px` (whole
    /// pixels only, so the result is deterministic). A title that fits is
    /// returned whole with the truncated flag clear. A title that does not fit
    /// keeps `available - 1` characters and ends with [`ELLIPSIS`]. A width or
    /// character width of 0 fits no character, so the visible text is empty and
    /// the flag is set; a single character slot (available 1) shows only
    /// [`ELLIPSIS`].
    pub fn truncate(&self, width_px: u32, char_width_px: u32) -> TitleFit {
        if char_width_px == 0 || width_px == 0 {
            return TitleFit {
                text: String::new(),
                truncated: !self.title.is_empty(),
            };
        }
        let available = (width_px / char_width_px) as usize;
        let title_chars = self.title.chars().count();
        if title_chars <= available {
            return TitleFit {
                text: self.title.clone(),
                truncated: false,
            };
        }
        if available == 0 {
            return TitleFit {
                text: String::new(),
                truncated: true,
            };
        }
        if available == 1 {
            return TitleFit {
                text: ELLIPSIS.to_string(),
                truncated: true,
            };
        }
        let mut text: String = self.title.chars().take(available - 1).collect();
        text.push_str(ELLIPSIS);
        TitleFit {
            text,
            truncated: true,
        }
    }
}

/// The refusal of a [`PanelHeaderSpec`] build.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HeaderError {
    /// The title is empty (or only whitespace).
    EmptyTitle,
    /// The title is longer than [`MAX_TITLE_CHARS`].
    TitleTooLong,
    /// The title carries a control character.
    TitleHasControl,
    /// The icon key is empty.
    EmptyIcon,
    /// The icon key is longer than [`MAX_ICON_CHARS`].
    IconTooLong,
    /// The icon key is not ASCII.
    IconNotAscii,
}

impl HeaderError {
    /// The refusal as a stable snake_case code.
    pub fn code(self) -> &'static str {
        match self {
            HeaderError::EmptyTitle => "empty_title",
            HeaderError::TitleTooLong => "title_too_long",
            HeaderError::TitleHasControl => "title_has_control",
            HeaderError::EmptyIcon => "empty_icon",
            HeaderError::IconTooLong => "icon_too_long",
            HeaderError::IconNotAscii => "icon_not_ascii",
        }
    }
}

impl std::fmt::Display for HeaderError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let message = match self {
            HeaderError::EmptyTitle => "the panel title is empty",
            HeaderError::TitleTooLong => "the panel title is too long",
            HeaderError::TitleHasControl => "the panel title has a control character",
            HeaderError::EmptyIcon => "the panel icon key is empty",
            HeaderError::IconTooLong => "the panel icon key is too long",
            HeaderError::IconNotAscii => "the panel icon key is not ASCII",
        };
        f.write_str(message)
    }
}

impl std::error::Error for HeaderError {}

/// Validate `title` and return the trimmed text to store.
fn validate_title(title: &str) -> Result<String, HeaderError> {
    if title.chars().any(char::is_control) {
        return Err(HeaderError::TitleHasControl);
    }
    let trimmed = title.trim();
    if trimmed.is_empty() {
        return Err(HeaderError::EmptyTitle);
    }
    if trimmed.chars().count() > MAX_TITLE_CHARS {
        return Err(HeaderError::TitleTooLong);
    }
    Ok(trimmed.to_string())
}

/// Validate an icon key: non-empty, at most [`MAX_ICON_CHARS`], ASCII only.
fn validate_icon(icon: &str) -> Result<(), HeaderError> {
    if icon.is_empty() {
        return Err(HeaderError::EmptyIcon);
    }
    if icon.chars().count() > MAX_ICON_CHARS {
        return Err(HeaderError::IconTooLong);
    }
    if !icon.is_ascii() {
        return Err(HeaderError::IconNotAscii);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn header(title: &str) -> PanelHeaderSpec {
        PanelHeaderSpec::new(title).expect("valid title")
    }

    #[test]
    fn action_order_and_ids() {
        assert_eq!(HeaderAction::ALL, [
            HeaderAction::Collapse,
            HeaderAction::Pin,
            HeaderAction::Close,
        ]);
        assert_eq!(HeaderAction::Collapse.id(), "collapse");
        assert_eq!(HeaderAction::Pin.id(), "pin");
        assert_eq!(HeaderAction::Close.id(), "close");
        assert_eq!(HeaderAction::Collapse.order(), 0);
        assert_eq!(HeaderAction::Pin.order(), 1);
        assert_eq!(HeaderAction::Close.order(), 2);
    }

    #[test]
    fn defaults() {
        let spec = header("Layers");
        assert_eq!(spec.title(), "Layers");
        assert_eq!(spec.icon(), None);
        assert_eq!(spec.badge(), None);
        assert_eq!(spec.badge_label(), None);

        let actions = spec.actions();
        assert_eq!(actions.len(), 3);
        let order: Vec<HeaderAction> = actions.iter().map(|state| state.action()).collect();
        assert_eq!(order, HeaderAction::ALL.to_vec());
        for state in actions {
            assert!(state.is_available());
            assert!(!state.is_active());
        }
        // A wide header shows the whole title.
        let fit = spec.truncate(10_000, 8);
        assert_eq!(fit.text(), "Layers");
        assert!(!fit.truncated());
    }

    #[test]
    fn badge_bounds_and_zero() {
        let zero = HeaderBadge::new(0);
        assert_eq!(zero.count(), 0);
        assert!(zero.is_empty());
        assert!(!zero.is_capped());
        assert_eq!(zero.label(), "0");

        let small = HeaderBadge::new(5);
        assert_eq!(small.count(), 5);
        assert!(!small.is_empty());
        assert!(!small.is_capped());
        assert_eq!(small.label(), "5");

        let at_bound = HeaderBadge::new(MAX_BADGE);
        assert_eq!(at_bound.count(), MAX_BADGE);
        assert!(!at_bound.is_capped());
        assert_eq!(at_bound.label(), "999");

        let over = HeaderBadge::new(MAX_BADGE + 1);
        assert_eq!(over.count(), MAX_BADGE);
        assert!(over.is_capped());
        assert_eq!(over.label(), "999+");

        let huge = HeaderBadge::new(u32::MAX);
        assert_eq!(huge.count(), MAX_BADGE);
        assert!(huge.is_capped());
        assert_eq!(huge.label(), "999+");

        // The badge on a header is clamped the same way.
        assert_eq!(header("Notes").with_badge(u32::MAX).badge_label().as_deref(), Some("999+"));
    }

    #[test]
    fn title_validation() {
        assert_eq!(PanelHeaderSpec::new(""), Err(HeaderError::EmptyTitle));
        assert_eq!(PanelHeaderSpec::new("   "), Err(HeaderError::EmptyTitle));
        assert_eq!(
            PanelHeaderSpec::new("bad\nline"),
            Err(HeaderError::TitleHasControl)
        );
        let long = "a".repeat(MAX_TITLE_CHARS + 1);
        assert_eq!(PanelHeaderSpec::new(&long), Err(HeaderError::TitleTooLong));

        // The exact bound is accepted and the title is trimmed.
        let exact = "a".repeat(MAX_TITLE_CHARS);
        let spec = PanelHeaderSpec::new(&format!("  {exact}  ")).expect("valid");
        assert_eq!(spec.title().chars().count(), MAX_TITLE_CHARS);
    }

    #[test]
    fn icon_validation() {
        assert_eq!(
            header("Layers").with_icon(""),
            Err(HeaderError::EmptyIcon)
        );
        let long = "i".repeat(MAX_ICON_CHARS + 1);
        assert_eq!(
            header("Layers").with_icon(&long),
            Err(HeaderError::IconTooLong)
        );
        assert_eq!(
            header("Layers").with_icon("图标"),
            Err(HeaderError::IconNotAscii)
        );
        let spec = header("Layers").with_icon("layers").expect("valid icon");
        assert_eq!(spec.icon(), Some("layers"));
    }

    #[test]
    fn truncation_boundaries() {
        let spec = header("abcdef");
        // Exact fit: six characters fit in six slots.
        let exact = spec.truncate(60, 10);
        assert_eq!(exact.text(), "abcdef");
        assert!(!exact.truncated());
        // One character slot short: keep four characters and the ellipsis.
        let one_over = spec.truncate(50, 10);
        assert_eq!(one_over.text(), "abcd\u{2026}");
        assert!(one_over.truncated());
        // A partial pixel does not buy a whole slot: still five slots.
        let partial = spec.truncate(59, 10);
        assert_eq!(partial.text(), "abcd\u{2026}");
        assert!(partial.truncated());
    }

    #[test]
    fn truncation_very_narrow_and_zero() {
        let spec = header("abcdef");
        // Very narrow: less than one character slot, so nothing shows.
        let narrow = spec.truncate(5, 10);
        assert_eq!(narrow.text(), "");
        assert!(narrow.truncated());
        // Exactly one slot shows only the ellipsis.
        let single = spec.truncate(10, 10);
        assert_eq!(single.text(), "\u{2026}");
        assert!(single.truncated());
        // Zero width fits nothing.
        let zero = spec.truncate(0, 10);
        assert_eq!(zero.text(), "");
        assert!(zero.truncated());
        // Zero character width fits nothing either.
        let zero_char = spec.truncate(100, 0);
        assert_eq!(zero_char.text(), "");
        assert!(zero_char.truncated());
    }

    #[test]
    fn a11y_names_pin_states() {
        let spec = header("Layers");
        assert_eq!(spec.header_a11y_name(), "Layers panel");

        let pin_idle = ActionState::available(HeaderAction::Pin);
        assert_eq!(pin_idle.a11y_name(), "Pin panel");
        assert_eq!(pin_idle.tooltip(), "Pin panel");

        let pin_active = ActionState::active(HeaderAction::Pin);
        assert_eq!(pin_active.a11y_name(), "Unpin panel");
        assert_eq!(pin_active.tooltip(), "Unpin panel");

        // Collapse and close keep a fixed wording.
        assert_eq!(
            ActionState::available(HeaderAction::Collapse).a11y_name(),
            "Collapse panel"
        );
        assert_eq!(
            ActionState::available(HeaderAction::Close).a11y_name(),
            "Close panel"
        );
        // The active flag alone flips the pin wording.
        assert_eq!(
            pin_idle.with_active(true).a11y_name(),
            "Unpin panel"
        );
    }

    #[test]
    fn unavailable_action_described() {
        let state = ActionState::unavailable(HeaderAction::Collapse);
        assert!(!state.is_available());
        assert_eq!(state.state_code(), "unavailable");
        assert!(state.a11y_name().contains("unavailable"));
        assert!(state.tooltip().contains("unavailable"));
        assert_eq!(state.a11y_name(), "Collapse panel (unavailable)");

        let pin_off = ActionState::available(HeaderAction::Pin).with_available(false);
        assert_eq!(pin_off.a11y_name(), "Pin panel (unavailable)");
        let pin_on = ActionState::active(HeaderAction::Pin).with_available(false);
        assert_eq!(pin_on.a11y_name(), "Unpin panel (unavailable)");

        // The available and active codes are distinct.
        assert_eq!(ActionState::available(HeaderAction::Pin).state_code(), "available");
        assert_eq!(ActionState::active(HeaderAction::Pin).state_code(), "active");
    }

    #[test]
    fn with_action_replaces_and_keeps_order() {
        let spec = header("Layers")
            .with_action(ActionState::active(HeaderAction::Pin))
            .with_action(ActionState::unavailable(HeaderAction::Close));
        let actions = spec.actions();
        let order: Vec<HeaderAction> = actions.iter().map(|state| state.action()).collect();
        assert_eq!(order, HeaderAction::ALL.to_vec());

        let pin = spec.action(HeaderAction::Pin).expect("pin present");
        assert!(pin.is_active());
        let close = spec.action(HeaderAction::Close).expect("close present");
        assert!(!close.is_available());
    }

    #[test]
    fn error_codes_are_unique_and_non_empty() {
        let errors = [
            HeaderError::EmptyTitle,
            HeaderError::TitleTooLong,
            HeaderError::TitleHasControl,
            HeaderError::EmptyIcon,
            HeaderError::IconTooLong,
            HeaderError::IconNotAscii,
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
            HeaderError::EmptyTitle,
            HeaderError::TitleTooLong,
            HeaderError::TitleHasControl,
            HeaderError::EmptyIcon,
            HeaderError::IconTooLong,
            HeaderError::IconNotAscii,
        ] {
            assert!(!error.to_string().is_empty());
            let as_error: &dyn std::error::Error = &error;
            assert_eq!(as_error.to_string(), error.to_string());
        }
        assert_eq!(
            HeaderError::EmptyTitle.to_string(),
            "the panel title is empty"
        );
        assert_eq!(
            HeaderError::IconNotAscii.to_string(),
            "the panel icon key is not ASCII"
        );
    }

    #[test]
    fn extreme_input_never_panics() {
        // Extremely wide and extremely narrow widths both behave.
        let spec = header("Layers panel");
        let wide = spec.truncate(u32::MAX, 1);
        assert!(!wide.truncated());
        let tiny = spec.truncate(1, u32::MAX);
        assert_eq!(tiny.text(), "");
        assert!(tiny.truncated());

        // A title at the exact character bound truncates without panic.
        let max_title = "a".repeat(MAX_TITLE_CHARS);
        let spec = PanelHeaderSpec::new(&max_title).expect("valid");
        assert_eq!(
            spec.truncate(MAX_TITLE_CHARS as u32, 1).text(),
            max_title.as_str()
        );
        let cut = spec.truncate(10, 1);
        assert!(cut.truncated());
        assert!(cut.text().chars().count() <= 10);
    }
}
