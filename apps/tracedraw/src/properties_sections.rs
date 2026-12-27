#![allow(dead_code)]

//! E76: the Properties panel's grouped section cards and their in-panel
//! search (GitHub Issue #293).
//!
//! The Properties docker draws the selected object's settings as a
//! stack of collapsible cards: Appearance, Transform, Text, Outline,
//! Fill, Transparency, Corners, Effects and a read-only Summary (and a
//! QR card for a QR object). This module is the plain logic behind those
//! cards, kept away from the interface, with no rendering:
//!
//! - [`SectionId`] names the real property groups and gives each a
//!   stable snake_case identifier ([`SectionId::id`], [`SectionId::parse`],
//!   [`SectionId::ALL`]).
//! - [`PropertyId`] is the bounded static catalogue that maps every
//!   property to its machine name, its display label, the i18n key that
//!   will hold the translated text, and the section that owns it.
//! - [`PropertySectionModel`] remembers which cards are collapsed for
//!   the current session and answers three questions: which sections are
//!   collapsed, which properties a search matches, and which properties a
//!   per-section reset would restore.
//!
//! Three rules shape the module:
//!
//! - The collapse memory belongs to the panel's own state (this model),
//!   never to a global variable, so it survives closing and reopening the
//!   docker inside the same session. It is *per session*: it is not
//!   written to disk and not carried to the next program start.
//! - A search only locates and highlights. It never folds or unfolds a
//!   card, so typing in the search box cannot change what the panel shows
//!   beyond the highlight it reports.
//! - A per-section reset is expressed as the list of properties to
//!   restore. The host applies that list as a single edit with a single
//!   undo step; this module never mutates a document.
//!
//! Everything here is plain logic: no file access, no clock, no network,
//! no threads, so the same code runs in the native and browser builds.
//! Every input is bounded and nothing here can panic on caller input.

use std::fmt;

/// The most characters a search query may hold before it is refused.
///
/// The query is counted in `char`s, not bytes, so a Chinese query gets the
/// same room as an ASCII one. A longer query is refused with
/// [`SectionError::QueryTooLong`] rather than silently cut.
pub const MAX_QUERY_CHARS: usize = 64;

/// The most matches one section may report for a single search.
///
/// The catalogue is small, so the bound is generous; it keeps the result
/// bounded whatever the host later adds to it.
pub const MAX_MATCHES: usize = 64;

/// The most properties the catalogue and any single result may hold.
pub const MAX_PROPERTIES: usize = 64;

/// The most collapsed sections the model keeps.
///
/// A section is stored at most once, so this only needs to be as large as
/// [`SectionId::ALL`]; it is a little larger as a safety margin.
pub const MAX_COLLAPSED: usize = 16;

/// One group of properties in the Properties panel, drawn as a card.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum SectionId {
    /// The object's general look: opacity and colour.
    Appearance,
    /// Position, size, rotation and skew.
    Transform,
    /// Text paragraph and character settings (the panel's Character card).
    Text,
    /// Outline pen, width and joins.
    Outline,
    /// Fill type and its geometry.
    Fill,
    /// Uniform and per-fill transparency.
    Transparency,
    /// Rectangle corner style and offsets.
    Corners,
    /// Bitmap and vector effects.
    Effects,
    /// QR Code generation settings.
    Qr,
    /// The read-only summary of the selection. It has nothing to reset.
    Summary,
}

impl SectionId {
    /// Every section, in the order the panel draws the cards.
    pub const ALL: [SectionId; 10] = [
        SectionId::Appearance,
        SectionId::Transform,
        SectionId::Text,
        SectionId::Outline,
        SectionId::Fill,
        SectionId::Transparency,
        SectionId::Corners,
        SectionId::Effects,
        SectionId::Qr,
        SectionId::Summary,
    ];

    /// The section's stable snake_case identifier.
    pub fn id(self) -> &'static str {
        match self {
            SectionId::Appearance => "appearance",
            SectionId::Transform => "transform",
            SectionId::Text => "text",
            SectionId::Outline => "outline",
            SectionId::Fill => "fill",
            SectionId::Transparency => "transparency",
            SectionId::Corners => "corners",
            SectionId::Effects => "effects",
            SectionId::Qr => "qr",
            SectionId::Summary => "summary",
        }
    }

    /// The section a stable identifier names.
    ///
    /// An identifier that names no section is refused with
    /// [`SectionError::UnknownSection`]; the refused text is never echoed.
    pub fn parse(id: &str) -> Result<SectionId, SectionError> {
        SectionId::ALL
            .iter()
            .copied()
            .find(|known| known.id() == id)
            .ok_or(SectionError::UnknownSection)
    }
}

/// One property row in the Properties panel.
///
/// A sheet object owns the rows too, through [`PropertyId::name`] as its
/// stable key and [`PropertyId::section`] as its card.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum PropertyId {
    // Transform.
    PositionX,
    PositionY,
    Width,
    Height,
    Rotation,
    Skew,
    // Appearance.
    Opacity,
    Colour,
    // Outline.
    OutlineWidth,
    OutlineColour,
    MiterLimit,
    Hairline,
    // Fill.
    FillType,
    FillBlur,
    FillGrow,
    InvertColours,
    // Transparency.
    Transparency,
    FillTransparency,
    // Corners.
    CornerRadius,
    CornerOffset,
    CornersTogether,
    // Text.
    Paragraph,
    MoreCharacter,
    LetterCase,
    // Effects.
    EffectBlur,
    LayerEffects,
    EffectAmplitude,
    // QR Code.
    QrErrorCorrection,
    QrMargin,
    QrPixelSize,
    QrDarkFill,
}

impl PropertyId {
    /// Every property, in the order the panel draws them inside a card.
    pub const ALL: [PropertyId; 31] = [
        PropertyId::PositionX,
        PropertyId::PositionY,
        PropertyId::Width,
        PropertyId::Height,
        PropertyId::Rotation,
        PropertyId::Skew,
        PropertyId::Opacity,
        PropertyId::Colour,
        PropertyId::OutlineWidth,
        PropertyId::OutlineColour,
        PropertyId::MiterLimit,
        PropertyId::Hairline,
        PropertyId::FillType,
        PropertyId::FillBlur,
        PropertyId::FillGrow,
        PropertyId::InvertColours,
        PropertyId::Transparency,
        PropertyId::FillTransparency,
        PropertyId::CornerRadius,
        PropertyId::CornerOffset,
        PropertyId::CornersTogether,
        PropertyId::Paragraph,
        PropertyId::MoreCharacter,
        PropertyId::LetterCase,
        PropertyId::EffectBlur,
        PropertyId::LayerEffects,
        PropertyId::EffectAmplitude,
        PropertyId::QrErrorCorrection,
        PropertyId::QrMargin,
        PropertyId::QrPixelSize,
        PropertyId::QrDarkFill,
    ];

    /// The property's stable snake_case machine name.
    pub fn name(self) -> &'static str {
        match self {
            PropertyId::PositionX => "position_x",
            PropertyId::PositionY => "position_y",
            PropertyId::Width => "width",
            PropertyId::Height => "height",
            PropertyId::Rotation => "rotation",
            PropertyId::Skew => "skew",
            PropertyId::Opacity => "opacity",
            PropertyId::Colour => "colour",
            PropertyId::OutlineWidth => "outline_width",
            PropertyId::OutlineColour => "outline_colour",
            PropertyId::MiterLimit => "miter_limit",
            PropertyId::Hairline => "hairline",
            PropertyId::FillType => "fill_type",
            PropertyId::FillBlur => "fill_blur",
            PropertyId::FillGrow => "fill_grow",
            PropertyId::InvertColours => "invert_colours",
            PropertyId::Transparency => "transparency",
            PropertyId::FillTransparency => "fill_transparency",
            PropertyId::CornerRadius => "corner_radius",
            PropertyId::CornerOffset => "corner_offset",
            PropertyId::CornersTogether => "corners_together",
            PropertyId::Paragraph => "paragraph",
            PropertyId::MoreCharacter => "more_character",
            PropertyId::LetterCase => "letter_case",
            PropertyId::EffectBlur => "effect_blur",
            PropertyId::LayerEffects => "layer_effects",
            PropertyId::EffectAmplitude => "effect_amplitude",
            PropertyId::QrErrorCorrection => "qr_error_correction",
            PropertyId::QrMargin => "qr_margin",
            PropertyId::QrPixelSize => "qr_pixel_size",
            PropertyId::QrDarkFill => "qr_dark_fill",
        }
    }

    /// The display label searched and highlighted. It is a placeholder for
    /// the test catalogue: the real text comes from [`PropertyId::label_key`].
    pub fn label(self) -> &'static str {
        match self {
            PropertyId::PositionX => "X position 横坐标",
            PropertyId::PositionY => "Y position 纵坐标",
            PropertyId::Width => "Width 宽度",
            PropertyId::Height => "Height 高度",
            PropertyId::Rotation => "Rotation 旋转",
            PropertyId::Skew => "Skew 倾斜",
            PropertyId::Opacity => "Opacity 不透明度",
            PropertyId::Colour => "Colour 颜色",
            PropertyId::OutlineWidth => "Line width 线宽",
            PropertyId::OutlineColour => "Outline colour 轮廓颜色",
            PropertyId::MiterLimit => "Miter limit 斜接限制",
            PropertyId::Hairline => "Hairline 极细线",
            PropertyId::FillType => "Fill type 填充类型",
            PropertyId::FillBlur => "Fill blur 填充羽化",
            PropertyId::FillGrow => "Fill grow 填充扩展",
            PropertyId::InvertColours => "Invert colours 反转颜色",
            PropertyId::Transparency => "Transparency 透明度",
            PropertyId::FillTransparency => "Fill transparency 填充透明度",
            PropertyId::CornerRadius => "Corner radius 圆角",
            PropertyId::CornerOffset => "Centre offset 中心偏移",
            PropertyId::CornersTogether => "Corners together 同步圆角",
            PropertyId::Paragraph => "Paragraph 段落",
            PropertyId::MoreCharacter => "More character 更多字符",
            PropertyId::LetterCase => "Letter case 大小写",
            PropertyId::EffectBlur => "Blur 模糊",
            PropertyId::LayerEffects => "Layer effects 图层效果",
            PropertyId::EffectAmplitude => "Amplitude 振幅",
            PropertyId::QrErrorCorrection => "Error correction 纠错级别",
            PropertyId::QrMargin => "Margin 边距",
            PropertyId::QrPixelSize => "Pixel size 像素尺寸",
            PropertyId::QrDarkFill => "Dark fill 深色填充",
        }
    }

    /// The i18n key that will hold the translated label.
    pub fn label_key(self) -> &'static str {
        match self {
            PropertyId::PositionX => "docker.x",
            PropertyId::PositionY => "docker.y",
            PropertyId::Width => "docker.w",
            PropertyId::Height => "docker.h",
            PropertyId::Rotation => "docker.rotation",
            PropertyId::Skew => "docker.skew",
            PropertyId::Opacity => "docker.object_opacity",
            PropertyId::Colour => "docker.colour",
            PropertyId::OutlineWidth => "docker.line_width_mm",
            PropertyId::OutlineColour => "docker.outline",
            PropertyId::MiterLimit => "docker.miter_limit",
            PropertyId::Hairline => "docker.hairline",
            PropertyId::FillType => "docker.fill",
            PropertyId::FillBlur => "docker.fill_blur",
            PropertyId::FillGrow => "docker.fill_grow",
            PropertyId::InvertColours => "docker.invert_colours",
            PropertyId::Transparency => "docker.transparency",
            PropertyId::FillTransparency => "docker.fill_transparency",
            PropertyId::CornerRadius => "toolbar.relative_corners",
            PropertyId::CornerOffset => "docker.centre_offset",
            PropertyId::CornersTogether => "toolbar.corners_together",
            PropertyId::Paragraph => "docker.paragraph",
            PropertyId::MoreCharacter => "docker.more_character",
            PropertyId::LetterCase => "edit_text.case",
            PropertyId::EffectBlur => "docker.fx",
            PropertyId::LayerEffects => "docker.props_layer_effects",
            PropertyId::EffectAmplitude => "docker.amplitude_pct",
            PropertyId::QrErrorCorrection => "qr.ec",
            PropertyId::QrMargin => "qr.margin",
            PropertyId::QrPixelSize => "qr.pixel_size",
            PropertyId::QrDarkFill => "qr.dark_fill",
        }
    }

    /// The section that owns the property.
    pub fn section(self) -> SectionId {
        match self {
            PropertyId::PositionX
            | PropertyId::PositionY
            | PropertyId::Width
            | PropertyId::Height
            | PropertyId::Rotation
            | PropertyId::Skew => SectionId::Transform,
            PropertyId::Opacity | PropertyId::Colour => SectionId::Appearance,
            PropertyId::OutlineWidth
            | PropertyId::OutlineColour
            | PropertyId::MiterLimit
            | PropertyId::Hairline => SectionId::Outline,
            PropertyId::FillType
            | PropertyId::FillBlur
            | PropertyId::FillGrow
            | PropertyId::InvertColours => SectionId::Fill,
            PropertyId::Transparency | PropertyId::FillTransparency => SectionId::Transparency,
            PropertyId::CornerRadius | PropertyId::CornerOffset | PropertyId::CornersTogether => {
                SectionId::Corners
            }
            PropertyId::Paragraph | PropertyId::MoreCharacter | PropertyId::LetterCase => {
                SectionId::Text
            }
            PropertyId::EffectBlur | PropertyId::LayerEffects | PropertyId::EffectAmplitude => {
                SectionId::Effects
            }
            PropertyId::QrErrorCorrection
            | PropertyId::QrMargin
            | PropertyId::QrPixelSize
            | PropertyId::QrDarkFill => SectionId::Qr,
        }
    }
}

/// A byte range inside a property's [`PropertyId::label`] worth drawing a
/// highlight over. `start` and `end` are byte offsets, `end` exclusive, and
/// both are char boundaries of the label.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Highlight {
    /// The byte offset the match starts at.
    pub start: usize,
    /// The byte offset just past the match.
    pub end: usize,
}

/// The matches of one section from a search: the property ids, how many,
/// and the highlight range of the first match.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SectionMatch {
    /// The section that owns the matches.
    pub section: SectionId,
    /// How many properties matched in this section (bounded by
    /// [`MAX_MATCHES`]).
    pub count: usize,
    /// The matched properties, in the panel's draw order.
    pub properties: Vec<PropertyId>,
    /// The highlight range inside the first matched property's label, when
    /// that label carried the query; `None` when the first match came from
    /// the machine name only.
    pub highlight: Option<Highlight>,
}

/// The result of a search: matches grouped by section, a bounded total and
/// an empty flag.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchResult {
    /// The groups with at least one match, in [`SectionId::ALL`] order.
    pub groups: Vec<SectionMatch>,
    /// The total number of matched properties across every group.
    pub total: usize,
    /// Whether the search found nothing (an empty query also lands here).
    pub is_empty: bool,
}

impl SearchResult {
    /// The empty result: no groups, no total.
    fn empty() -> SearchResult {
        SearchResult {
            groups: Vec::new(),
            total: 0,
            is_empty: true,
        }
    }
}

/// Why a search or a section lookup was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SectionError {
    /// The query is longer than [`MAX_QUERY_CHARS`] characters.
    QueryTooLong {
        /// The character bound that was passed.
        max: usize,
    },
    /// The query holds a control character.
    QueryControlChar,
    /// The text names no known section.
    UnknownSection,
}

impl SectionError {
    /// The error's stable snake_case code.
    pub fn code(self) -> &'static str {
        match self {
            SectionError::QueryTooLong { .. } => "query_too_long",
            SectionError::QueryControlChar => "query_control_char",
            SectionError::UnknownSection => "unknown_section",
        }
    }
}

impl fmt::Display for SectionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SectionError::QueryTooLong { max } => {
                write!(f, "the search query is longer than {max} characters")
            }
            SectionError::QueryControlChar => {
                f.write_str("the search query contains a control character")
            }
            SectionError::UnknownSection => {
                f.write_str("the text does not name a known properties section")
            }
        }
    }
}

impl std::error::Error for SectionError {}

/// The collapse state of the Properties panel's section cards, per session.
///
/// A section is stored at most once, so the map stays bounded by
/// [`MAX_COLLAPSED`]. The state belongs to this model (the host keeps one
/// while the program runs); it is a session memory and is neither saved to
/// disk nor shared with the next program start.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PropertySectionModel {
    collapsed: Vec<SectionId>,
}

impl Default for PropertySectionModel {
    fn default() -> Self {
        PropertySectionModel::new()
    }
}

impl PropertySectionModel {
    /// A fresh model with every section expanded (documented default).
    pub fn new() -> PropertySectionModel {
        PropertySectionModel {
            collapsed: Vec::new(),
        }
    }

    /// Every section, in the panel's draw order.
    pub fn sections(&self) -> &'static [SectionId] {
        &SectionId::ALL
    }

    /// Whether the section is collapsed.
    pub fn is_collapsed(&self, section: SectionId) -> bool {
        self.collapsed.contains(&section)
    }

    /// Collapse or expand the section. Collapsing a section that is already
    /// collapsed, or one past [`MAX_COLLAPSED`], changes nothing.
    pub fn set_collapsed(&mut self, section: SectionId, collapsed: bool) {
        if collapsed {
            if !self.is_collapsed(section) && self.collapsed.len() < MAX_COLLAPSED {
                self.collapsed.push(section);
            }
        } else if let Some(at) = self.collapsed.iter().position(|held| *held == section) {
            self.collapsed.remove(at);
        }
    }

    /// Collapse the section, or expand it when it was collapsed.
    pub fn toggle(&mut self, section: SectionId) {
        let collapse = !self.is_collapsed(section);
        self.set_collapsed(section, collapse);
    }

    /// How many sections are collapsed.
    pub fn collapsed_count(&self) -> usize {
        self.collapsed.len()
    }

    /// The collapsed sections, in the order they were collapsed.
    pub fn collapsed_sections(&self) -> &[SectionId] {
        &self.collapsed
    }

    /// The property ids a reset of `section` would restore, bounded by
    /// [`MAX_PROPERTIES`].
    ///
    /// The host applies the list as one edit with one undo step. A section
    /// with nothing to reset (the read-only Summary) returns an empty list,
    /// which is not an error. Reading the collapse state here never mutates
    /// it.
    pub fn reset_scope(&self, section: SectionId) -> Result<Vec<PropertyId>, SectionError> {
        let mut scope: Vec<PropertyId> = Vec::new();
        for property in PropertyId::ALL {
            if property.section() == section && scope.len() < MAX_PROPERTIES {
                scope.push(property);
            }
        }
        Ok(scope)
    }

    /// Search the catalogue for `query`, grouping matches by owning section.
    ///
    /// Matching is ASCII case-insensitive on the machine name and the
    /// display label, and an exact substring on Chinese text. The highlight
    /// of a group is the byte range of the query inside the first matched
    /// property's label. An empty or blank query returns the empty result.
    /// A query with a control character or more than [`MAX_QUERY_CHARS`]
    /// characters is refused. Searching reads but never changes the
    /// collapse state.
    pub fn search(&self, query: &str) -> Result<SearchResult, SectionError> {
        let trimmed = query.trim();
        if trimmed.is_empty() {
            return Ok(SearchResult::empty());
        }
        if query.chars().any(char::is_control) {
            return Err(SectionError::QueryControlChar);
        }
        if query.chars().count() > MAX_QUERY_CHARS {
            return Err(SectionError::QueryTooLong {
                max: MAX_QUERY_CHARS,
            });
        }
        let mut groups: Vec<SectionMatch> = Vec::new();
        let mut total: usize = 0;
        for section in SectionId::ALL {
            let mut properties: Vec<PropertyId> = Vec::new();
            let mut highlight: Option<Highlight> = None;
            for property in PropertyId::ALL {
                if property.section() != section {
                    continue;
                }
                let (matched, label_range) = property_match(property, trimmed);
                if matched && properties.len() < MAX_MATCHES {
                    if highlight.is_none() {
                        highlight = label_range;
                    }
                    properties.push(property);
                }
            }
            if !properties.is_empty() {
                let count = properties.len();
                total = total.saturating_add(count);
                groups.push(SectionMatch {
                    section,
                    count,
                    properties,
                    highlight,
                });
            }
        }
        let is_empty = groups.is_empty();
        Ok(SearchResult {
            groups,
            total,
            is_empty,
        })
    }
}

/// Whether `property` answers `query`, and the highlight range inside its
/// label when the label carried the query.
fn property_match(property: PropertyId, query: &str) -> (bool, Option<Highlight>) {
    if let Some((start, end)) = find_in_text(property.label(), query) {
        return (true, Some(Highlight { start, end }));
    }
    let lowered_name = property.name().to_ascii_lowercase();
    let lowered_query = query.to_ascii_lowercase();
    let by_name = lowered_name.contains(lowered_query.as_str());
    (by_name, None)
}

/// Find `needle` in `haystack`, returning its byte range.
///
/// An ASCII query matches case-insensitively; the ASCII fold keeps the byte
/// length, so the returned offsets are valid in the original `haystack`.
/// A query with any non-ASCII character (Chinese) matches as an exact
/// substring.
fn find_in_text(haystack: &str, needle: &str) -> Option<(usize, usize)> {
    if needle.is_empty() {
        return None;
    }
    if needle.is_ascii() {
        let lowered = haystack.to_ascii_lowercase();
        let wanted = needle.to_ascii_lowercase();
        lowered
            .find(wanted.as_str())
            .map(|start| (start, start + wanted.len()))
    } else {
        haystack
            .find(needle)
            .map(|start| (start, start + needle.len()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn group_for(result: &SearchResult, section: SectionId) -> Option<&SectionMatch> {
        result.groups.iter().find(|group| group.section == section)
    }

    #[test]
    fn section_catalogue_round_trips_and_is_unique() {
        let mut seen: Vec<&str> = Vec::new();
        for section in SectionId::ALL {
            let id = section.id();
            assert!(!id.is_empty(), "{section:?} has an empty id");
            assert!(
                id.chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_'),
                "{section:?} id {id} is not snake_case"
            );
            assert!(!seen.contains(&id), "duplicate section id {id}");
            seen.push(id);
            assert_eq!(SectionId::parse(id), Ok(section), "{id} does not parse back");
        }
        assert_eq!(seen.len(), SectionId::ALL.len());
    }

    #[test]
    fn property_catalogue_maps_every_property_to_a_section() {
        assert!(PropertyId::ALL.len() <= MAX_PROPERTIES);
        let mut names: Vec<&str> = Vec::new();
        for property in PropertyId::ALL {
            assert!(
                SectionId::ALL.contains(&property.section()),
                "{:?} maps to a section outside ALL",
                property
            );
            assert!(!property.name().is_empty());
            assert!(!property.label().is_empty());
            assert!(!property.label_key().is_empty());
            assert!(
                !names.contains(&property.name()),
                "duplicate property name {}",
                property.name()
            );
            names.push(property.name());
        }
        assert_eq!(names.len(), PropertyId::ALL.len());
    }

    #[test]
    fn a_new_model_expands_every_section() {
        let model = PropertySectionModel::new();
        for section in SectionId::ALL {
            assert!(!model.is_collapsed(section), "{section:?} starts collapsed");
        }
        assert_eq!(model.collapsed_count(), 0);
        assert_eq!(model.sections(), &SectionId::ALL);
        assert_eq!(model, PropertySectionModel::default());
    }

    #[test]
    fn set_get_toggle_and_remembered_state() {
        let mut model = PropertySectionModel::new();
        model.set_collapsed(SectionId::Fill, true);
        assert!(model.is_collapsed(SectionId::Fill));
        assert_eq!(model.collapsed_count(), 1);
        assert_eq!(model.collapsed_sections(), &[SectionId::Fill]);

        // The choice is remembered: toggling expands it, toggling back
        // collapses it again.
        model.toggle(SectionId::Fill);
        assert!(!model.is_collapsed(SectionId::Fill));
        model.toggle(SectionId::Fill);
        assert!(model.is_collapsed(SectionId::Fill));

        // Setting the same state twice does not double the entry.
        model.set_collapsed(SectionId::Fill, true);
        assert_eq!(model.collapsed_count(), 1);

        model.set_collapsed(SectionId::Fill, false);
        assert!(!model.is_collapsed(SectionId::Fill));
        assert_eq!(model.collapsed_count(), 0);
    }

    #[test]
    fn the_collapse_map_is_bounded() {
        let mut model = PropertySectionModel::new();
        for section in SectionId::ALL {
            model.set_collapsed(section, true);
            model.set_collapsed(section, true);
        }
        assert_eq!(model.collapsed_count(), SectionId::ALL.len());
        assert!(model.collapsed_count() <= MAX_COLLAPSED);
        assert!(
            SectionId::ALL.len() <= MAX_COLLAPSED,
            "every section must fit the bounded map"
        );
    }

    #[test]
    fn search_is_ascii_case_insensitive() {
        let model = PropertySectionModel::new();
        let result = model.search("OPACITY").expect("a plain query is accepted");
        let group = group_for(&result, SectionId::Appearance).expect("Appearance matches");
        assert_eq!(group.count, 1);
        assert_eq!(group.properties, vec![PropertyId::Opacity]);
        assert_eq!(group.highlight, Some(Highlight { start: 0, end: 7 }));
        // A lowercase query reaches the same property.
        let lower = model.search("opacity").expect("a plain query is accepted");
        assert_eq!(lower, result);
    }

    #[test]
    fn search_matches_chinese_by_exact_substring() {
        let model = PropertySectionModel::new();
        let result = model.search("不透").expect("Chinese is accepted");
        let group = group_for(&result, SectionId::Appearance).expect("Appearance matches");
        assert_eq!(group.properties, vec![PropertyId::Opacity]);
        // "Opacity 不透明度": "Opacity" is 7 bytes, one space, so the
        // Chinese term starts at byte 8 and "不透" is 6 bytes.
        assert_eq!(group.highlight, Some(Highlight { start: 8, end: 14 }));
    }

    #[test]
    fn search_groups_by_section_with_counts_and_first_highlight() {
        let model = PropertySectionModel::new();
        let result = model.search("fill").expect("a plain query is accepted");
        assert!(!result.is_empty);
        // Fill, then Transparency, then QR, in the panel's order.
        let sections: Vec<SectionId> = result.groups.iter().map(|g| g.section).collect();
        assert_eq!(
            sections,
            vec![SectionId::Fill, SectionId::Transparency, SectionId::Qr]
        );
        let fill = group_for(&result, SectionId::Fill).expect("Fill matches");
        assert_eq!(
            fill.properties,
            vec![
                PropertyId::FillType,
                PropertyId::FillBlur,
                PropertyId::FillGrow
            ]
        );
        assert_eq!(fill.count, fill.properties.len());
        // The first Fill row is "Fill type 填充类型", so "Fill" is bytes 0..4.
        assert_eq!(fill.highlight, Some(Highlight { start: 0, end: 4 }));
        assert_eq!(result.total, 5);
    }

    #[test]
    fn an_empty_search_returns_an_empty_result() {
        let model = PropertySectionModel::new();
        for query in ["", "   ", "\t\t"] {
            let result = model.search(query).expect("blank queries are accepted");
            assert!(result.is_empty, "{query:?} should be empty");
            assert!(result.groups.is_empty());
            assert_eq!(result.total, 0);
        }
        let none = model.search("zzzznope").expect("a plain query is accepted");
        assert!(none.is_empty);
    }

    #[test]
    fn query_bounds_and_control_chars_are_refused() {
        let model = PropertySectionModel::new();
        let with_control = model.search("fill\n");
        assert_eq!(with_control, Err(SectionError::QueryControlChar));
        let with_tab = model.search("a\tb");
        assert_eq!(with_tab, Err(SectionError::QueryControlChar));

        let overlong = "a".repeat(MAX_QUERY_CHARS + 1);
        assert_eq!(
            model.search(&overlong),
            Err(SectionError::QueryTooLong {
                max: MAX_QUERY_CHARS
            })
        );
        // Exactly at the bound is accepted (it simply matches nothing here).
        let exact = "a".repeat(MAX_QUERY_CHARS);
        assert!(model.search(&exact).is_ok());
    }

    #[test]
    fn search_does_not_change_the_collapse_state() {
        let mut model = PropertySectionModel::new();
        model.set_collapsed(SectionId::Fill, true);
        model.set_collapsed(SectionId::Effects, true);
        let before = model.clone();
        let result = model.search("opacity").expect("a plain query is accepted");
        assert!(!result.is_empty);
        assert_eq!(model, before);
        assert!(model.is_collapsed(SectionId::Fill));
        assert!(model.is_collapsed(SectionId::Effects));
    }

    #[test]
    fn reset_scope_lists_section_properties_and_empty_scope() {
        let model = PropertySectionModel::new();
        let fill = model.reset_scope(SectionId::Fill).expect("Fill is a section");
        assert_eq!(
            fill,
            vec![
                PropertyId::FillType,
                PropertyId::FillBlur,
                PropertyId::FillGrow,
                PropertyId::InvertColours
            ]
        );
        assert!(fill.len() <= MAX_PROPERTIES);

        let transform = model
            .reset_scope(SectionId::Transform)
            .expect("Transform is a section");
        assert!(transform.contains(&PropertyId::Rotation));

        // The read-only Summary has nothing to reset: an empty list, no error.
        let summary = model
            .reset_scope(SectionId::Summary)
            .expect("Summary is a section");
        assert!(summary.is_empty());
    }

    #[test]
    fn an_unknown_section_is_refused() {
        assert_eq!(SectionId::parse("appearance"), Ok(SectionId::Appearance));
        assert_eq!(
            SectionId::parse("no_such_section"),
            Err(SectionError::UnknownSection)
        );
        assert_eq!(SectionId::parse(""), Err(SectionError::UnknownSection));
        assert_eq!(SectionId::parse("FILL"), Err(SectionError::UnknownSection));
    }

    #[test]
    fn error_codes_and_messages_are_unique() {
        let errors = [
            SectionError::QueryTooLong {
                max: MAX_QUERY_CHARS,
            },
            SectionError::QueryControlChar,
            SectionError::UnknownSection,
        ];
        let mut codes: Vec<&str> = Vec::new();
        for error in errors {
            let code = error.code();
            assert!(!code.is_empty());
            assert!(!codes.contains(&code), "duplicate error code {code}");
            codes.push(code);
            let text = error.to_string();
            assert!(!text.is_empty(), "{} has no message", error.code());
            // The error implements std::error::Error.
            let as_error: &dyn std::error::Error = &error;
            assert!(!as_error.to_string().is_empty());
        }
        assert_eq!(codes.len(), 3);
    }

    #[test]
    fn extreme_input_does_not_panic() {
        let mut model = PropertySectionModel::new();
        // A huge query is refused before it is read further.
        let huge = "x".repeat(1_000_000);
        assert_eq!(
            model.search(&huge),
            Err(SectionError::QueryTooLong {
                max: MAX_QUERY_CHARS
            })
        );
        // Mixed scripts, combining marks and emoji-like text do not panic.
        for query in ["é\u{0301}", "🙂", "中文 mix 123", "\u{200b}"] {
            let _ = model.search(query);
        }
        // A control character anywhere is refused, even one character long.
        assert_eq!(model.search("\u{0007}"), Err(SectionError::QueryControlChar));
        // Parsing junk is a clean error.
        assert_eq!(
            SectionId::parse("\u{0000}garbage"),
            Err(SectionError::UnknownSection)
        );
        // Every section resets without panicking, and toggling stays bounded.
        for section in SectionId::ALL {
            let _ = model.reset_scope(section);
            model.toggle(section);
            model.toggle(section);
        }
        assert!(model.collapsed_count() <= MAX_COLLAPSED);
    }
}
