//! The unified component specs shared by the side panels (E53, issue #270).
//!
//! Panels repeat the same small pieces over and over: a rounded card with an
//! optional title bar, a collapsible section, an information banner, a status
//! pill and a removable tag chip. This module carries only the rules behind
//! them, so the same numbers and limits are used everywhere and can be tested
//! without a running app. It is pure logic: no interface, no language pack, no
//! file system, no environment, no process, no clock, no threads and no
//! network, so it compiles for wasm32 as well.
//!
//! What it offers:
//! - [`SectionCardSpec`]: the drawable numbers of a card (padding, corner
//!   radius, border width and whether a title bar is drawn), each numeric field
//!   validated against its public bounds with [`SectionCardSpec::validate`].
//! - [`CollapsibleSection`]: the open/closed state of one section, with
//!   [`CollapsibleSection::toggle`] and [`CollapsibleSection::set_collapsed`].
//! - [`CollapseMemory`]: a bounded, in-memory (session only) map that remembers
//!   which named sections the user collapsed, so the state survives a repaint
//!   but never touches a file.
//! - [`BannerVariant`] with [`HintBanner`], [`PillStatus`] with [`StatusPill`]
//!   and [`TagChip`]: the banner, pill and chip models. Every label and text is
//!   bounded by [`MAX_TEXT_CHARS`] and any control character is refused with
//!   [`ComponentError`].
//! - Shared rules: [`radius_for`] and [`padding_for`] give the spacing and
//!   rounding from a panel width or a [`Density`], and [`text_lines`] estimates
//!   how many lines a text needs at a given width.
//!
//! Blank text rules: a [`HintBanner`] may hold an empty text (a banner can show
//! only its severity colour or icon), while a [`StatusPill`] and a [`TagChip`]
//! need a non-empty label after trimming. Text is bounded at a character
//! boundary and never echoed back unbounded; the errors carry fixed English
//! messages.

#![allow(dead_code)]

use std::collections::BTreeMap;

/// The most characters any label or text keeps. Longer input is cut at a
/// character boundary, never in the middle of a multibyte character.
pub const MAX_TEXT_CHARS: usize = 256;

/// The most lines [`text_lines`] reports. A longer estimate is clamped to this
/// value so the number stays bounded for absurdly long input.
pub const MAX_TEXT_LINES: usize = 512;

/// The most sections [`CollapseMemory`] remembers at once. Beyond this, a new
/// key is not stored until an existing one is forgotten.
pub const MAX_REMEMBERED_SECTIONS: usize = 64;

/// The smallest allowed card padding, in points.
pub const PADDING_MIN: u16 = 0;
/// The largest allowed card padding, in points.
pub const PADDING_MAX: u16 = 48;

/// The smallest allowed corner radius, in pixels.
pub const RADIUS_MIN: u16 = 0;
/// The largest allowed corner radius, in pixels.
pub const RADIUS_MAX: u16 = 32;

/// The smallest allowed border width, in pixels.
pub const BORDER_MIN: u16 = 0;
/// The largest allowed border width, in pixels.
pub const BORDER_MAX: u16 = 8;

/// The drawable numbers of a section card.
///
/// The fields are plain values for a caller to set, and [`Self::validate`]
/// checks each numeric field against its public bounds before the card is
/// drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SectionCardSpec {
    /// Space between the border and the content, in points.
    pub padding: u16,
    /// Corner rounding, in pixels.
    pub radius: u16,
    /// Border width, in pixels; `0` draws no border.
    pub border: u16,
    /// Whether a title bar is drawn above the content.
    pub title_bar: bool,
}

impl SectionCardSpec {
    /// Whether every numeric field is inside its bound. A cheap check the host
    /// can use before calling [`Self::validate`].
    pub fn is_valid(&self) -> bool {
        (PADDING_MIN..=PADDING_MAX).contains(&self.padding)
            && (RADIUS_MIN..=RADIUS_MAX).contains(&self.radius)
            && (BORDER_MIN..=BORDER_MAX).contains(&self.border)
    }

    /// Check every numeric field against its public bounds.
    ///
    /// Returns the first offending field as a [`ComponentError`], or `Ok(())`
    /// when the spec may be drawn.
    pub fn validate(&self) -> Result<(), ComponentError> {
        if !(PADDING_MIN..=PADDING_MAX).contains(&self.padding) {
            return Err(ComponentError::PaddingOutOfRange);
        }
        if !(RADIUS_MIN..=RADIUS_MAX).contains(&self.radius) {
            return Err(ComponentError::RadiusOutOfRange);
        }
        if !(BORDER_MIN..=BORDER_MAX).contains(&self.border) {
            return Err(ComponentError::BorderOutOfRange);
        }
        Ok(())
    }
}

impl Default for SectionCardSpec {
    fn default() -> Self {
        Self {
            padding: 8,
            radius: 6,
            border: 1,
            title_bar: true,
        }
    }
}

/// How dense a panel is, for [`padding_for`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Density {
    /// Tight spacing, for information-heavy panels.
    Compact,
    /// The usual spacing.
    Normal,
    /// Roomier spacing, for touch or low-density panels.
    Comfortable,
}

impl Density {
    /// The density as a stable snake_case code.
    pub fn code(self) -> &'static str {
        match self {
            Density::Compact => "compact",
            Density::Normal => "normal",
            Density::Comfortable => "comfortable",
        }
    }
}

/// The card padding, in points, for a panel density. Always inside
/// [`PADDING_MIN`]`..=`[`PADDING_MAX`].
pub fn padding_for(density: Density) -> u16 {
    match density {
        Density::Compact => 4,
        Density::Normal => 8,
        Density::Comfortable => 16,
    }
}

/// A corner radius, in pixels, for a card `width_px`. Wider cards get a
/// slightly larger radius, clamped to [`RADIUS_MIN`]`..=`[`RADIUS_MAX`].
/// Deterministic: a width of `0` yields `RADIUS_MIN`.
pub fn radius_for(width_px: u16) -> u16 {
    let scaled = width_px / 8;
    scaled.clamp(RADIUS_MIN, RADIUS_MAX)
}

/// An estimate of how many lines `text` needs when laid out in `width_chars`
/// character cells.
///
/// The count is taken over characters (Unicode scalar values), so a Chinese
/// character counts as one even though it is several bytes. The result is
/// bounded by [`MAX_TEXT_LINES`]. Rules:
/// - An empty text is `0` lines.
/// - A width of `0` cannot wrap, so a non-empty text is reported as `1` line
///   (deterministic and independent of the text length).
/// - Otherwise the count is `ceil(characters / width_chars)`, at least `1` for
///   a non-empty text.
pub fn text_lines(text: &str, width_chars: usize) -> usize {
    let characters = text.chars().count();
    if characters == 0 {
        return 0;
    }
    if width_chars == 0 {
        return 1;
    }
    let lines = characters.div_ceil(width_chars);
    lines.min(MAX_TEXT_LINES)
}

/// An open or closed section.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct CollapsibleSection {
    collapsed: bool,
}

impl CollapsibleSection {
    /// A section that starts open (expanded).
    pub fn new() -> Self {
        Self::default()
    }

    /// Whether the section is collapsed.
    pub fn is_collapsed(&self) -> bool {
        self.collapsed
    }

    /// Whether the section is expanded (its content shown).
    pub fn is_expanded(&self) -> bool {
        !self.collapsed
    }

    /// Set the collapsed state directly.
    pub fn set_collapsed(&mut self, collapsed: bool) {
        self.collapsed = collapsed;
    }

    /// Flip the collapsed state.
    pub fn toggle(&mut self) {
        self.collapsed = !self.collapsed;
    }
}

/// A bounded, in-memory map of which named sections are collapsed.
///
/// This is session memory only: it lives as long as the panel state and is
/// never written to a file or to disk. A key is trimmed and bounded by
/// [`MAX_TEXT_CHARS`]; a blank or control-character key is refused. At most
/// [`MAX_REMEMBERED_SECTIONS`] keys are kept: a new key beyond the cap is not
/// stored until an existing one is [`forget`](Self::forget)ten.
#[derive(Debug, Clone, Default)]
pub struct CollapseMemory {
    states: BTreeMap<String, bool>,
}

impl CollapseMemory {
    /// An empty memory.
    pub fn new() -> Self {
        Self::default()
    }

    /// The most sections this memory keeps.
    pub fn capacity(&self) -> usize {
        MAX_REMEMBERED_SECTIONS
    }

    /// The number of remembered sections.
    pub fn len(&self) -> usize {
        self.states.len()
    }

    /// Whether nothing is remembered yet.
    pub fn is_empty(&self) -> bool {
        self.states.is_empty()
    }

    /// Forget every remembered section.
    pub fn clear(&mut self) {
        self.states.clear();
    }

    /// Remember the collapsed state of `key`.
    ///
    /// Returns `true` when the state was stored (or updated). Returns `false`
    /// when `key` is blank or holds a control character, or when the memory is
    /// full and `key` is new.
    pub fn remember(&mut self, key: &str, collapsed: bool) -> bool {
        let Some(normalized) = memory_key(key) else {
            return false;
        };
        if self.states.contains_key(&normalized) {
            self.states.insert(normalized, collapsed);
            return true;
        }
        if self.states.len() >= MAX_REMEMBERED_SECTIONS {
            return false;
        }
        self.states.insert(normalized, collapsed);
        true
    }

    /// The remembered collapsed state of `key`, defaulting to `false`
    /// (expanded) for an unknown or refused key.
    pub fn is_collapsed(&self, key: &str) -> bool {
        match memory_key(key) {
            Some(normalized) => self.states.get(&normalized).copied().unwrap_or(false),
            None => false,
        }
    }

    /// Flip the remembered collapsed state of `key` and return the new state.
    ///
    /// A brand new key starts expanded, so the first toggle collapses it. A
    /// refused key (blank, control character) or a new key at the cap leaves
    /// the state unchanged and returns its current value.
    pub fn toggle(&mut self, key: &str) -> bool {
        let Some(normalized) = memory_key(key) else {
            return false;
        };
        let current = self.states.get(&normalized).copied().unwrap_or(false);
        let next = !current;
        if self.remember(&normalized, next) {
            next
        } else {
            current
        }
    }

    /// Forget `key`. Returns `true` when a state was removed.
    pub fn forget(&mut self, key: &str) -> bool {
        match memory_key(key) {
            Some(normalized) => self.states.remove(&normalized).is_some(),
            None => false,
        }
    }
}

/// The severity of a [`HintBanner`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BannerVariant {
    /// Neutral information.
    Info,
    /// A side note, less prominent than information.
    Note,
    /// A warning the user should read.
    Warning,
    /// A failure the user must act on.
    Error,
}

impl BannerVariant {
    /// The variant as a stable snake_case code.
    pub fn code(self) -> &'static str {
        match self {
            BannerVariant::Info => "info",
            BannerVariant::Note => "note",
            BannerVariant::Warning => "warning",
            BannerVariant::Error => "error",
        }
    }
}

/// An inline banner with a variant and a bounded text.
///
/// The text may be empty (a banner can show only its severity colour or icon),
/// but any control character is refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HintBanner {
    variant: BannerVariant,
    text: String,
}

impl HintBanner {
    /// Build a banner. The text is bounded by [`MAX_TEXT_CHARS`]; a control
    /// character is refused with [`ComponentError::ControlChar`].
    pub fn new(variant: BannerVariant, text: &str) -> Result<Self, ComponentError> {
        let bounded = free_text(text)?;
        Ok(Self {
            variant,
            text: bounded,
        })
    }

    /// The banner severity.
    pub fn variant(&self) -> BannerVariant {
        self.variant
    }

    /// The bounded banner text; may be empty.
    pub fn text(&self) -> &str {
        &self.text
    }

    /// Whether the text is blank (empty or only whitespace).
    pub fn is_blank(&self) -> bool {
        self.text.trim().is_empty()
    }
}

/// The status shown by a [`StatusPill`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PillStatus {
    /// Healthy, everything fine.
    Ok,
    /// Work in progress.
    Busy,
    /// Attention needed, not a failure yet.
    Warn,
    /// A failure.
    Error,
    /// Disabled or unavailable.
    Off,
}

impl PillStatus {
    /// The status as a stable snake_case code.
    pub fn code(self) -> &'static str {
        match self {
            PillStatus::Ok => "ok",
            PillStatus::Busy => "busy",
            PillStatus::Warn => "warn",
            PillStatus::Error => "error",
            PillStatus::Off => "off",
        }
    }
}

/// A small status pill: a status plus a bounded, non-empty label.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StatusPill {
    status: PillStatus,
    label: String,
}

impl StatusPill {
    /// Build a pill. The label is trimmed and must be non-empty; a blank label
    /// is refused with [`ComponentError::BlankText`], a control character with
    /// [`ComponentError::ControlChar`], and the label is bounded by
    /// [`MAX_TEXT_CHARS`].
    pub fn new(status: PillStatus, label: &str) -> Result<Self, ComponentError> {
        let bounded_label = label_text(label)?;
        Ok(Self {
            status,
            label: bounded_label,
        })
    }

    /// The pill status.
    pub fn status(&self) -> PillStatus {
        self.status
    }

    /// The bounded, non-empty label.
    pub fn label(&self) -> &str {
        &self.label
    }
}

/// A tag chip: a bounded, non-empty label that can be selected and may be
/// removable.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TagChip {
    label: String,
    selected: bool,
    removable: bool,
}

impl TagChip {
    /// Build a chip. The label is trimmed and must be non-empty; a blank label
    /// is refused with [`ComponentError::BlankText`], a control character with
    /// [`ComponentError::ControlChar`], and the label is bounded by
    /// [`MAX_TEXT_CHARS`].
    pub fn new(label: &str, selected: bool, removable: bool) -> Result<Self, ComponentError> {
        let bounded_label = label_text(label)?;
        Ok(Self {
            label: bounded_label,
            selected,
            removable,
        })
    }

    /// The bounded, non-empty label.
    pub fn label(&self) -> &str {
        &self.label
    }

    /// Whether the chip is selected.
    pub fn is_selected(&self) -> bool {
        self.selected
    }

    /// Whether the chip can be removed by the user.
    pub fn is_removable(&self) -> bool {
        self.removable
    }

    /// Set the selected state.
    pub fn set_selected(&mut self, selected: bool) {
        self.selected = selected;
    }

    /// Flip the selected state.
    pub fn toggle_selected(&mut self) {
        self.selected = !self.selected;
    }
}

/// The refusal of a component model, as a stable snake_case code with a fixed
/// English message.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ComponentError {
    /// The card padding is outside [`PADDING_MIN`]`..=`[`PADDING_MAX`].
    PaddingOutOfRange,
    /// The card radius is outside [`RADIUS_MIN`]`..=`[`RADIUS_MAX`].
    RadiusOutOfRange,
    /// The card border is outside [`BORDER_MIN`]`..=`[`BORDER_MAX`].
    BorderOutOfRange,
    /// A required label is blank after trimming.
    BlankText,
    /// The text holds a control character.
    ControlChar,
}

impl ComponentError {
    /// The stable snake_case code.
    pub fn code(self) -> &'static str {
        match self {
            ComponentError::PaddingOutOfRange => "padding_out_of_range",
            ComponentError::RadiusOutOfRange => "radius_out_of_range",
            ComponentError::BorderOutOfRange => "border_out_of_range",
            ComponentError::BlankText => "blank_text",
            ComponentError::ControlChar => "control_char",
        }
    }
}

impl std::fmt::Display for ComponentError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let message = match self {
            ComponentError::PaddingOutOfRange => "the padding is outside the allowed range",
            ComponentError::RadiusOutOfRange => "the radius is outside the allowed range",
            ComponentError::BorderOutOfRange => "the border is outside the allowed range",
            ComponentError::BlankText => "the text is blank",
            ComponentError::ControlChar => "the text contains a control character",
        };
        f.write_str(message)
    }
}

impl std::error::Error for ComponentError {}

/// The first `max` characters of `text`, never splitting a character.
fn bound_text(text: &str, max: usize) -> String {
    text.chars().take(max).collect()
}

/// Whether `text` holds any control character.
fn has_control(text: &str) -> bool {
    text.chars().any(char::is_control)
}

/// A bounded, control-free copy of a free text. Empty is allowed.
fn free_text(text: &str) -> Result<String, ComponentError> {
    if has_control(text) {
        return Err(ComponentError::ControlChar);
    }
    Ok(bound_text(text, MAX_TEXT_CHARS))
}

/// A bounded, control-free, non-empty label: trimmed first, and blank is
/// refused.
fn label_text(text: &str) -> Result<String, ComponentError> {
    if has_control(text) {
        return Err(ComponentError::ControlChar);
    }
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Err(ComponentError::BlankText);
    }
    Ok(bound_text(trimmed, MAX_TEXT_CHARS))
}

/// A normalized collapse-memory key: trimmed and bounded, or `None` when blank
/// or holding a control character.
fn memory_key(key: &str) -> Option<String> {
    if has_control(key) {
        return None;
    }
    let trimmed = key.trim();
    if trimmed.is_empty() {
        return None;
    }
    Some(bound_text(trimmed, MAX_TEXT_CHARS))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all_error_variants() -> [ComponentError; 5] {
        [
            ComponentError::PaddingOutOfRange,
            ComponentError::RadiusOutOfRange,
            ComponentError::BorderOutOfRange,
            ComponentError::BlankText,
            ComponentError::ControlChar,
        ]
    }

    #[test]
    fn section_spec_default_is_valid() {
        let spec = SectionCardSpec::default();
        assert!(spec.is_valid());
        assert_eq!(spec.validate(), Ok(()));
        assert!((PADDING_MIN..=PADDING_MAX).contains(&spec.padding));
        assert!((RADIUS_MIN..=RADIUS_MAX).contains(&spec.radius));
        assert!((BORDER_MIN..=BORDER_MAX).contains(&spec.border));
        assert!(spec.title_bar);
    }

    #[test]
    fn section_spec_validate_boundaries() {
        // The exact minimum and maximum are accepted.
        let at_max = SectionCardSpec {
            padding: PADDING_MAX,
            radius: RADIUS_MAX,
            border: BORDER_MAX,
            title_bar: false,
        };
        assert_eq!(at_max.validate(), Ok(()));

        let at_min = SectionCardSpec {
            padding: PADDING_MIN,
            radius: RADIUS_MIN,
            border: BORDER_MIN,
            title_bar: true,
        };
        assert_eq!(at_min.validate(), Ok(()));

        // One above the maximum is refused for each numeric field.
        let too_much_padding = SectionCardSpec {
            padding: PADDING_MAX + 1,
            ..SectionCardSpec::default()
        };
        assert_eq!(
            too_much_padding.validate(),
            Err(ComponentError::PaddingOutOfRange)
        );

        let too_much_radius = SectionCardSpec {
            radius: RADIUS_MAX + 1,
            ..SectionCardSpec::default()
        };
        assert_eq!(
            too_much_radius.validate(),
            Err(ComponentError::RadiusOutOfRange)
        );

        let too_much_border = SectionCardSpec {
            border: BORDER_MAX + 1,
            ..SectionCardSpec::default()
        };
        assert_eq!(
            too_much_border.validate(),
            Err(ComponentError::BorderOutOfRange)
        );
        assert!(!too_much_border.is_valid());
    }

    #[test]
    fn density_and_radius_rules_are_bounded() {
        assert_eq!(Density::Compact.code(), "compact");
        assert_eq!(Density::Normal.code(), "normal");
        assert_eq!(Density::Comfortable.code(), "comfortable");

        for density in [Density::Compact, Density::Normal, Density::Comfortable] {
            let pad = padding_for(density);
            assert!((PADDING_MIN..=PADDING_MAX).contains(&pad));
        }
        assert_eq!(padding_for(Density::Compact), 4);
        assert_eq!(padding_for(Density::Normal), 8);
        assert_eq!(padding_for(Density::Comfortable), 16);

        // radius_for is deterministic and clamped.
        assert_eq!(radius_for(0), RADIUS_MIN);
        assert_eq!(radius_for(80), 10);
        assert_eq!(radius_for(u16::MAX), RADIUS_MAX);
    }

    #[test]
    fn collapsible_section_toggle() {
        let mut section = CollapsibleSection::new();
        assert!(section.is_expanded());
        assert!(!section.is_collapsed());

        section.toggle();
        assert!(section.is_collapsed());
        assert!(!section.is_expanded());

        section.toggle();
        assert!(section.is_expanded());

        section.set_collapsed(true);
        assert!(section.is_collapsed());
        section.set_collapsed(false);
        assert!(section.is_expanded());
    }

    #[test]
    fn collapse_memory_remembers_and_toggles() {
        let mut memory = CollapseMemory::new();
        assert!(memory.is_empty());
        assert!(!memory.is_collapsed("layers"));

        assert!(memory.remember("layers", true));
        assert!(memory.is_collapsed("layers"));
        assert_eq!(memory.len(), 1);

        // A brand new key starts expanded, so the first toggle collapses it.
        assert!(memory.toggle("styles"));
        assert!(memory.is_collapsed("styles"));
        assert!(!memory.toggle("styles"));
        assert!(!memory.is_collapsed("styles"));

        assert!(memory.forget("layers"));
        assert!(!memory.is_collapsed("layers"));
        assert_eq!(memory.len(), 1);

        memory.clear();
        assert!(memory.is_empty());
    }

    #[test]
    fn collapse_memory_is_bounded() {
        let mut memory = CollapseMemory::new();
        assert_eq!(memory.capacity(), MAX_REMEMBERED_SECTIONS);
        for index in 0..MAX_REMEMBERED_SECTIONS {
            assert!(memory.remember(&format!("section{index}"), true));
        }
        assert_eq!(memory.len(), MAX_REMEMBERED_SECTIONS);

        // A new key past the cap is refused, but an existing key still updates.
        assert!(!memory.remember("overflow", true));
        assert_eq!(memory.len(), MAX_REMEMBERED_SECTIONS);
        assert!(!memory.is_collapsed("overflow"));
        assert!(memory.remember("section0", false));
        assert!(!memory.is_collapsed("section0"));

        // Freeing a slot lets a new key in.
        assert!(memory.forget("section0"));
        assert!(memory.remember("overflow", true));
        assert!(memory.is_collapsed("overflow"));
    }

    #[test]
    fn collapse_memory_rejects_control_and_blank_keys() {
        let mut memory = CollapseMemory::new();
        assert!(!memory.remember("line\nbreak", true));
        assert!(!memory.remember("   ", true));
        assert!(!memory.remember("", true));
        assert!(memory.is_empty());
        assert!(!memory.is_collapsed("line\nbreak"));

        // A long key is bounded, never echoed back unbounded.
        let long_key = "k".repeat(MAX_TEXT_CHARS + 40);
        assert!(memory.remember(&long_key, true));
        assert_eq!(memory.len(), 1);
        let bounded_key = bound_text(&long_key, MAX_TEXT_CHARS);
        assert!(memory.is_collapsed(&bounded_key));
    }

    #[test]
    fn banner_variants_and_codes() {
        assert_eq!(BannerVariant::Info.code(), "info");
        assert_eq!(BannerVariant::Note.code(), "note");
        assert_eq!(BannerVariant::Warning.code(), "warning");
        assert_eq!(BannerVariant::Error.code(), "error");

        let banner = HintBanner::new(BannerVariant::Warning, "check the file").expect("built");
        assert_eq!(banner.variant(), BannerVariant::Warning);
        assert_eq!(banner.text(), "check the file");
        assert!(!banner.is_blank());

        // The banner text may be empty.
        let empty = HintBanner::new(BannerVariant::Info, "").expect("built");
        assert_eq!(empty.text(), "");
        assert!(empty.is_blank());
    }

    #[test]
    fn banner_control_refused_and_text_bounded() {
        assert_eq!(
            HintBanner::new(BannerVariant::Info, "bad\ttab"),
            Err(ComponentError::ControlChar)
        );
        let long = "x".repeat(MAX_TEXT_CHARS + 100);
        let banner = HintBanner::new(BannerVariant::Note, &long).expect("built");
        assert_eq!(banner.text().chars().count(), MAX_TEXT_CHARS);
    }

    #[test]
    fn pill_statuses_and_codes() {
        assert_eq!(PillStatus::Ok.code(), "ok");
        assert_eq!(PillStatus::Busy.code(), "busy");
        assert_eq!(PillStatus::Warn.code(), "warn");
        assert_eq!(PillStatus::Error.code(), "error");
        assert_eq!(PillStatus::Off.code(), "off");

        let pill = StatusPill::new(PillStatus::Ok, "  ready  ").expect("built");
        assert_eq!(pill.status(), PillStatus::Ok);
        // The label is trimmed.
        assert_eq!(pill.label(), "ready");

        assert_eq!(
            StatusPill::new(PillStatus::Busy, "   "),
            Err(ComponentError::BlankText)
        );
        assert_eq!(
            StatusPill::new(PillStatus::Busy, "a\nb"),
            Err(ComponentError::ControlChar)
        );

        let long = "y".repeat(MAX_TEXT_CHARS + 5);
        let long_pill = StatusPill::new(PillStatus::Warn, &long).expect("built");
        assert_eq!(long_pill.label().chars().count(), MAX_TEXT_CHARS);
    }

    #[test]
    fn chip_selected_and_removable() {
        let mut chip = TagChip::new(" vector ", true, false).expect("built");
        assert_eq!(chip.label(), "vector");
        assert!(chip.is_selected());
        assert!(!chip.is_removable());

        chip.toggle_selected();
        assert!(!chip.is_selected());
        chip.set_selected(true);
        assert!(chip.is_selected());

        let removable = TagChip::new("tag", false, true).expect("built");
        assert!(!removable.is_selected());
        assert!(removable.is_removable());

        assert_eq!(
            TagChip::new("", false, true),
            Err(ComponentError::BlankText)
        );
        assert_eq!(
            TagChip::new("bad\r", false, true),
            Err(ComponentError::ControlChar)
        );
    }

    #[test]
    fn text_lines_ascii() {
        assert_eq!(text_lines("", 5), 0);
        assert_eq!(text_lines("hello", 5), 1);
        assert_eq!(text_lines("hello", 4), 2);
        assert_eq!(text_lines("hello", 2), 3);
        assert_eq!(text_lines("hello", 1), 5);
        assert_eq!(text_lines("hello", 100), 1);
    }

    #[test]
    fn text_lines_chinese() {
        // Ten Chinese characters, three per line, need four lines.
        let text = "一二三四五六七八九十";
        assert_eq!(text.chars().count(), 10);
        assert_eq!(text_lines(text, 3), 4);
        assert_eq!(text_lines(text, 5), 2);
        assert_eq!(text_lines(text, 10), 1);
    }

    #[test]
    fn text_lines_width_zero_is_deterministic() {
        assert_eq!(text_lines("abc", 0), 1);
        assert_eq!(text_lines("hello world", 0), 1);
        assert_eq!(text_lines("一二三", 0), 1);
        assert_eq!(text_lines("", 0), 0);
    }

    #[test]
    fn text_lines_is_bounded() {
        let huge = "z".repeat(MAX_TEXT_LINES * 4);
        assert_eq!(text_lines(&huge, 1), MAX_TEXT_LINES);
        // usize::MAX width never overflows and yields one line for non-empty.
        assert_eq!(text_lines(&huge, usize::MAX), 1);
    }

    #[test]
    fn blank_rules_are_documented() {
        // A banner tolerates blank text.
        assert!(HintBanner::new(BannerVariant::Info, "   ").is_ok());
        // Pills and chips refuse blank labels, including whitespace only.
        assert_eq!(
            StatusPill::new(PillStatus::Ok, "   "),
            Err(ComponentError::BlankText)
        );
        assert_eq!(
            TagChip::new("\t", false, false),
            Err(ComponentError::ControlChar)
        );
        assert_eq!(
            TagChip::new("   ", false, false),
            Err(ComponentError::BlankText)
        );
    }

    #[test]
    fn error_codes_are_unique_and_non_empty() {
        let variants = all_error_variants();
        let mut codes: Vec<&'static str> = variants.iter().map(|error| error.code()).collect();
        let original_len = codes.len();
        codes.sort_unstable();
        codes.dedup();
        assert_eq!(codes.len(), original_len);
        for code in codes {
            assert!(!code.is_empty());
        }
    }

    #[test]
    fn error_display_and_error_trait() {
        assert_eq!(
            ComponentError::PaddingOutOfRange.to_string(),
            "the padding is outside the allowed range"
        );
        assert_eq!(
            ComponentError::RadiusOutOfRange.to_string(),
            "the radius is outside the allowed range"
        );
        assert_eq!(
            ComponentError::BorderOutOfRange.to_string(),
            "the border is outside the allowed range"
        );
        assert_eq!(ComponentError::BlankText.to_string(), "the text is blank");
        assert_eq!(
            ComponentError::ControlChar.to_string(),
            "the text contains a control character"
        );

        // Usable as a boxed std error.
        let boxed: Box<dyn std::error::Error> = Box::new(ComponentError::ControlChar);
        assert_eq!(boxed.to_string(), "the text contains a control character");
    }

    #[test]
    fn extreme_input_never_panics() {
        // Extreme spec fields validate (and are refused) without panicking.
        let extreme = SectionCardSpec {
            padding: u16::MAX,
            radius: u16::MAX,
            border: u16::MAX,
            title_bar: true,
        };
        assert!(extreme.validate().is_err());
        assert!(!extreme.is_valid());

        // Huge text is bounded; control characters are refused.
        let huge = "z".repeat(MAX_TEXT_CHARS * 8);
        assert_eq!(
            HintBanner::new(BannerVariant::Error, &huge)
                .expect("built")
                .text()
                .chars()
                .count(),
            MAX_TEXT_CHARS
        );
        assert_eq!(
            StatusPill::new(PillStatus::Busy, &huge)
                .expect("built")
                .label()
                .chars()
                .count(),
            MAX_TEXT_CHARS
        );

        // Width extremes of the line estimate are safe.
        assert_eq!(text_lines(&huge, 0), 1);
        assert_eq!(text_lines(&huge, usize::MAX), 1);
        assert_eq!(text_lines("", usize::MAX), 0);
    }
}
