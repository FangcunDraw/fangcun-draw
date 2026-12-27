//! Style resources panel rules (E86, issue #303).
//!
//! The style resources panel lists reusable fills, strokes, text styles,
//! effects and layer presets, offers a search box and a category filter,
//! and lets the user apply one style to the selection. This module carries
//! only the rules behind that panel: what a style entry is, which category
//! an entry belongs to, how a query and a category combine, the order the
//! rows are shown in, what an empty result is, how many entries each
//! category holds, which part of an object a style applies to, and the one
//! line summary shown for a row. There is no interface, no language pack,
//! no clock, no file access, no environment, no thread and no network
//! here, so the same code runs on the desktop and in the browser.
//!
//! The host builds a [`StylePanel`] once from its style list with
//! [`StylePanel::build`], calls [`StylePanel::search`] with the search box
//! text and the chosen category, and paints the bounded [`StyleMatch`].
//! [`StylePanel::counts_by_category`] feeds the category chips,
//! [`StylePanel::apply_target`] tells the host what to apply a chosen entry
//! to, and [`StylePanel::preview_line`] gives the bounded one line summary
//! of a row. Building and searching never panic on bad input: they return
//! a [`StyleError`] instead.
//!
//! Rules:
//! - An entry has a stable id, a bounded name, a category, a bounded
//!   description, a `builtin` flag and a bounded list of tags. Empty or
//!   over long ids, empty or over long names, over long descriptions, too
//!   many tags, an over long tag and any control character are refused.
//! - The search text is trimmed, bounded by [`MAX_QUERY_CHARS`], and any
//!   control character is refused with [`StyleError::ControlChar`]. ASCII
//!   letters compare case-insensitively; Chinese and every other non-ASCII
//!   character compare exactly, and the query is a substring of the name,
//!   the description or any tag.
//! - The query and the optional category combine with AND.
//! - Rows are ordered builtin first, then by category, then by name, then
//!   by id, so the order is deterministic for the same input.
//! - The result is bounded by [`MAX_RESULTS`]; a larger match sets its
//!   `truncated` flag. An empty match is the stable empty state.

#![allow(dead_code)]

use std::cmp::Ordering;
use std::collections::BTreeSet;
use std::fmt;

/// The most entries a [`StylePanel`] holds.
pub const MAX_STYLES: usize = 256;

/// The most tags one entry may carry.
pub const MAX_TAGS: usize = 8;

/// The most characters one tag keeps.
pub const MAX_TAG_CHARS: usize = 24;

/// The most characters an entry name keeps.
pub const MAX_NAME_CHARS: usize = 48;

/// The most characters an entry description keeps.
pub const MAX_DESCRIPTION_CHARS: usize = 120;

/// The most characters an entry id keeps.
pub const MAX_ID_CHARS: usize = 64;

/// The most characters the search text may keep, after trimming.
pub const MAX_QUERY_CHARS: usize = 64;

/// The most entries a [`StyleMatch`] holds; a larger match is cut and its
/// `truncated` flag is set.
pub const MAX_RESULTS: usize = 100;

/// The most characters a row's [`StylePanel::preview_line`] keeps.
pub const MAX_PREVIEW_CHARS: usize = 80;

/// The family a style entry belongs to. The declaration order is the
/// order the category chips and the row order use.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum StyleCategory {
    /// A fill style.
    Fill,
    /// A stroke or outline style.
    Stroke,
    /// A text style.
    Text,
    /// An effect style.
    Effect,
    /// A layer preset.
    Layer,
}

impl StyleCategory {
    /// How many categories there are.
    pub const COUNT: usize = 5;

    /// Every category, in the chip and row order.
    pub const ALL: [StyleCategory; StyleCategory::COUNT] = [
        StyleCategory::Fill,
        StyleCategory::Stroke,
        StyleCategory::Text,
        StyleCategory::Effect,
        StyleCategory::Layer,
    ];

    /// The stable snake_case id of the category.
    pub fn id(self) -> &'static str {
        match self {
            StyleCategory::Fill => "fill",
            StyleCategory::Stroke => "stroke",
            StyleCategory::Text => "text",
            StyleCategory::Effect => "effect",
            StyleCategory::Layer => "layer",
        }
    }

    /// The category an id names, if any. The comparison is exact: case and
    /// surrounding spaces matter.
    pub fn parse(text: &str) -> Option<StyleCategory> {
        match text {
            "fill" => Some(StyleCategory::Fill),
            "stroke" => Some(StyleCategory::Stroke),
            "text" => Some(StyleCategory::Text),
            "effect" => Some(StyleCategory::Effect),
            "layer" => Some(StyleCategory::Layer),
            _ => None,
        }
    }

    /// The category's place in [`StyleCategory::ALL`], used to index the
    /// counts and to order rows.
    pub fn index(self) -> usize {
        match self {
            StyleCategory::Fill => 0,
            StyleCategory::Stroke => 1,
            StyleCategory::Text => 2,
            StyleCategory::Effect => 3,
            StyleCategory::Layer => 4,
        }
    }
}

/// The part of an object a style entry applies to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ApplyTarget {
    /// Apply the entry as a fill.
    Fill,
    /// Apply the entry as a stroke.
    Stroke,
    /// Apply the entry as a text style.
    Text,
    /// Apply the entry as an effect.
    Effect,
    /// Apply the entry to the whole object, such as a layer preset.
    Whole,
}

impl ApplyTarget {
    /// The stable snake_case id of the target.
    pub fn id(self) -> &'static str {
        match self {
            ApplyTarget::Fill => "fill",
            ApplyTarget::Stroke => "stroke",
            ApplyTarget::Text => "text",
            ApplyTarget::Effect => "effect",
            ApplyTarget::Whole => "whole",
        }
    }

    /// The target an entry of `category` applies to.
    fn for_category(category: StyleCategory) -> ApplyTarget {
        match category {
            StyleCategory::Fill => ApplyTarget::Fill,
            StyleCategory::Stroke => ApplyTarget::Stroke,
            StyleCategory::Text => ApplyTarget::Text,
            StyleCategory::Effect => ApplyTarget::Effect,
            StyleCategory::Layer => ApplyTarget::Whole,
        }
    }
}

/// One reusable style the panel lists.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StyleEntry {
    /// The stable id, at most [`MAX_ID_CHARS`] characters.
    pub id: String,
    /// The display name, at most [`MAX_NAME_CHARS`] characters.
    pub name: String,
    /// The category the entry belongs to.
    pub category: StyleCategory,
    /// The description, at most [`MAX_DESCRIPTION_CHARS`] characters.
    pub description: String,
    /// Whether the entry ships with the program.
    pub builtin: bool,
    /// The tags, at most [`MAX_TAGS`], each at most [`MAX_TAG_CHARS`].
    pub tags: Vec<String>,
}

impl StyleEntry {
    /// A validated entry. `id` must be non-empty, at most [`MAX_ID_CHARS`]
    /// and free of control characters. `name` must be non-blank, at most
    /// [`MAX_NAME_CHARS`] and free of control characters. `description`
    /// must be at most [`MAX_DESCRIPTION_CHARS`] and free of control
    /// characters. `tags` must be at most [`MAX_TAGS`], each at most
    /// [`MAX_TAG_CHARS`] and free of control characters.
    pub fn new(
        id: impl Into<String>,
        name: impl Into<String>,
        category: StyleCategory,
        description: impl Into<String>,
        builtin: bool,
        tags: Vec<String>,
    ) -> Result<StyleEntry, StyleError> {
        let entry = StyleEntry {
            id: id.into(),
            name: name.into(),
            category,
            description: description.into(),
            builtin,
            tags,
        };
        validate_entry(&entry)?;
        Ok(entry)
    }

    /// Whether `query` (already trimmed) is a substring of the name, the
    /// description or any tag.
    fn matches(&self, query: &str) -> bool {
        query.is_empty()
            || ascii_ci_contains(&self.name, query)
            || ascii_ci_contains(&self.description, query)
            || self.tags.iter().any(|tag| ascii_ci_contains(tag, query))
    }
}

/// The bounded answer of [`StylePanel::search`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StyleMatch {
    /// The matched entries, in row order, at most [`MAX_RESULTS`].
    pub entries: Vec<StyleEntry>,
    /// How many entries matched in total, including any cut by
    /// [`MAX_RESULTS`].
    pub total: usize,
    /// Whether the answer was cut because more entries matched than
    /// [`MAX_RESULTS`].
    pub truncated: bool,
}

impl StyleMatch {
    /// The stable empty state: no entry matched.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

/// Why a build or a search was refused. The messages are fixed English
/// sentences: no input is echoed back.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum StyleError {
    /// More entries were handed to build than [`MAX_STYLES`].
    TooManyStyles,
    /// An entry id is empty.
    EmptyId,
    /// An entry id is longer than [`MAX_ID_CHARS`].
    IdTooLong,
    /// Two entries share an id.
    DuplicateId,
    /// A text field holds a control character.
    ControlChar,
    /// An entry name is blank.
    EmptyName,
    /// An entry name is longer than [`MAX_NAME_CHARS`].
    NameTooLong,
    /// An entry description is longer than [`MAX_DESCRIPTION_CHARS`].
    DescriptionTooLong,
    /// An entry has more tags than [`MAX_TAGS`].
    TooManyTags,
    /// A tag is longer than [`MAX_TAG_CHARS`].
    TagTooLong,
    /// The trimmed search text is longer than [`MAX_QUERY_CHARS`].
    QueryTooLong,
    /// An operation named an entry id that does not exist.
    UnknownStyle,
}

impl StyleError {
    /// Every error, for a table of the codes.
    pub const ALL: [StyleError; 12] = [
        StyleError::TooManyStyles,
        StyleError::EmptyId,
        StyleError::IdTooLong,
        StyleError::DuplicateId,
        StyleError::ControlChar,
        StyleError::EmptyName,
        StyleError::NameTooLong,
        StyleError::DescriptionTooLong,
        StyleError::TooManyTags,
        StyleError::TagTooLong,
        StyleError::QueryTooLong,
        StyleError::UnknownStyle,
    ];

    /// The stable snake_case code, for logs and tests.
    pub fn code(self) -> &'static str {
        match self {
            StyleError::TooManyStyles => "too_many_styles",
            StyleError::EmptyId => "empty_id",
            StyleError::IdTooLong => "id_too_long",
            StyleError::DuplicateId => "duplicate_id",
            StyleError::ControlChar => "control_char",
            StyleError::EmptyName => "empty_name",
            StyleError::NameTooLong => "name_too_long",
            StyleError::DescriptionTooLong => "description_too_long",
            StyleError::TooManyTags => "too_many_tags",
            StyleError::TagTooLong => "tag_too_long",
            StyleError::QueryTooLong => "query_too_long",
            StyleError::UnknownStyle => "unknown_style",
        }
    }
}

impl fmt::Display for StyleError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            StyleError::TooManyStyles => {
                f.write_str("there are more style entries than the panel allows")
            }
            StyleError::EmptyId => f.write_str("a style entry has an empty id"),
            StyleError::IdTooLong => f.write_str("a style entry id is too long"),
            StyleError::DuplicateId => f.write_str("two style entries share an id"),
            StyleError::ControlChar => f.write_str("a style field contains a control character"),
            StyleError::EmptyName => f.write_str("a style entry has a blank name"),
            StyleError::NameTooLong => f.write_str("a style entry name is too long"),
            StyleError::DescriptionTooLong => f.write_str("a style entry description is too long"),
            StyleError::TooManyTags => f.write_str("a style entry has too many tags"),
            StyleError::TagTooLong => f.write_str("a style tag is too long"),
            StyleError::QueryTooLong => {
                f.write_str("the search text is longer than the allowed maximum")
            }
            StyleError::UnknownStyle => f.write_str("no style entry has that id"),
        }
    }
}

impl std::error::Error for StyleError {}

/// The style resources panel: a validated, bounded list of entries.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StylePanel {
    /// The entries, in build order; searches sort a copy of the matches.
    entries: Vec<StyleEntry>,
}

impl StylePanel {
    /// Build a panel from `entries`. Refuses more than [`MAX_STYLES`]
    /// entries, any entry that fails [`StyleEntry::new`] validation, and
    /// any id that appears twice. A refused build keeps no state and the
    /// caller gets the [`StyleError`] instead.
    pub fn build(entries: Vec<StyleEntry>) -> Result<StylePanel, StyleError> {
        if entries.len() > MAX_STYLES {
            return Err(StyleError::TooManyStyles);
        }
        let mut seen: BTreeSet<String> = BTreeSet::new();
        for entry in &entries {
            validate_entry(entry)?;
            if !seen.insert(entry.id.clone()) {
                return Err(StyleError::DuplicateId);
            }
        }
        Ok(StylePanel { entries })
    }

    /// The entries, in build order.
    pub fn entries(&self) -> &[StyleEntry] {
        &self.entries
    }

    /// How many entries the panel holds.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Whether the panel holds no entry.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// How many entries each category holds, in the order of
    /// [`StyleCategory::ALL`].
    pub fn counts_by_category(&self) -> [usize; StyleCategory::COUNT] {
        let mut counts = [0usize; StyleCategory::COUNT];
        for entry in &self.entries {
            if let Some(slot) = counts.get_mut(entry.category.index()) {
                *slot += 1;
            }
        }
        counts
    }

    /// The entries that match `query` and, when `category` is `Some`, that
    /// category. A control character in the query is refused with
    /// [`StyleError::ControlChar`]; a trimmed query longer than
    /// [`MAX_QUERY_CHARS`] is refused with [`StyleError::QueryTooLong`].
    /// An empty query matches every entry of the chosen category. Rows are
    /// ordered builtin first, then by category, then by name, then by id,
    /// and the list is cut to [`MAX_RESULTS`].
    pub fn search(
        &self,
        query: &str,
        category: Option<StyleCategory>,
    ) -> Result<StyleMatch, StyleError> {
        if query.chars().any(char::is_control) {
            return Err(StyleError::ControlChar);
        }
        let needle = query.trim();
        if needle.chars().count() > MAX_QUERY_CHARS {
            return Err(StyleError::QueryTooLong);
        }

        let mut matched: Vec<StyleEntry> = Vec::new();
        let mut total: usize = 0;
        for entry in &self.entries {
            let matches_category = match category {
                Some(wanted) => entry.category == wanted,
                None => true,
            };
            if matches_category && entry.matches(needle) {
                total += 1;
                matched.push(entry.clone());
            }
        }
        matched.sort_by(entry_order);
        let truncated = total > MAX_RESULTS;
        if matched.len() > MAX_RESULTS {
            matched.truncate(MAX_RESULTS);
        }
        Ok(StyleMatch {
            entries: matched,
            total,
            truncated,
        })
    }

    /// The [`ApplyTarget`] of the entry `id`. An unknown id is refused with
    /// [`StyleError::UnknownStyle`].
    pub fn apply_target(&self, id: &str) -> Result<ApplyTarget, StyleError> {
        let entry = self
            .entries
            .iter()
            .find(|entry| entry.id.as_str() == id)
            .ok_or(StyleError::UnknownStyle)?;
        Ok(ApplyTarget::for_category(entry.category))
    }

    /// The bounded one line summary of the entry `id`: its name, its
    /// category and, when it has one, its description, cut to
    /// [`MAX_PREVIEW_CHARS`] characters. An unknown id is refused with
    /// [`StyleError::UnknownStyle`].
    pub fn preview_line(&self, id: &str) -> Result<String, StyleError> {
        let entry = self
            .entries
            .iter()
            .find(|entry| entry.id.as_str() == id)
            .ok_or(StyleError::UnknownStyle)?;
        let mut line = String::new();
        line.push_str(&entry.name);
        line.push_str(" (");
        line.push_str(entry.category.id());
        line.push(')');
        if !entry.description.is_empty() {
            line.push_str(": ");
            line.push_str(&entry.description);
        }
        Ok(bound_chars(&line, MAX_PREVIEW_CHARS))
    }
}

/// Validate one entry's fields against the module's bounds and control
/// character rule.
fn validate_entry(entry: &StyleEntry) -> Result<(), StyleError> {
    if entry.id.is_empty() {
        return Err(StyleError::EmptyId);
    }
    if entry.id.chars().any(char::is_control) {
        return Err(StyleError::ControlChar);
    }
    if entry.id.chars().count() > MAX_ID_CHARS {
        return Err(StyleError::IdTooLong);
    }
    if entry.name.trim().is_empty() {
        return Err(StyleError::EmptyName);
    }
    if entry.name.chars().any(char::is_control) {
        return Err(StyleError::ControlChar);
    }
    if entry.name.chars().count() > MAX_NAME_CHARS {
        return Err(StyleError::NameTooLong);
    }
    if entry.description.chars().any(char::is_control) {
        return Err(StyleError::ControlChar);
    }
    if entry.description.chars().count() > MAX_DESCRIPTION_CHARS {
        return Err(StyleError::DescriptionTooLong);
    }
    if entry.tags.len() > MAX_TAGS {
        return Err(StyleError::TooManyTags);
    }
    for tag in &entry.tags {
        if tag.chars().any(char::is_control) {
            return Err(StyleError::ControlChar);
        }
        if tag.chars().count() > MAX_TAG_CHARS {
            return Err(StyleError::TagTooLong);
        }
    }
    Ok(())
}

/// The row order: builtin first, then category, then name, then id.
fn entry_order(a: &StyleEntry, b: &StyleEntry) -> Ordering {
    let builtin_order = (!a.builtin).cmp(&(!b.builtin));
    if builtin_order != Ordering::Equal {
        return builtin_order;
    }
    let category_order = a.category.cmp(&b.category);
    if category_order != Ordering::Equal {
        return category_order;
    }
    let a_name = a.name.to_ascii_lowercase();
    let b_name = b.name.to_ascii_lowercase();
    let name_order = a_name.cmp(&b_name);
    if name_order != Ordering::Equal {
        return name_order;
    }
    a.id.cmp(&b.id)
}

/// `text` cut to at most `max` characters, ending with `...` when cut.
fn bound_chars(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_string();
    }
    let keep = max.saturating_sub(3);
    let mut out: String = text.chars().take(keep).collect();
    out.push_str("...");
    out
}

/// Whether `haystack` holds `needle`, ASCII letters case-insensitively and
/// everything else exactly. Byte based: a valid UTF-8 needle can only line
/// up on a character boundary of a valid UTF-8 haystack, and lowering only
/// touches ASCII bytes, so Chinese compares exactly.
fn ascii_ci_contains(haystack: &str, needle: &str) -> bool {
    let hay = haystack.as_bytes();
    let pin = needle.as_bytes();
    if pin.is_empty() {
        return true;
    }
    if pin.len() > hay.len() {
        return false;
    }
    hay.windows(pin.len()).any(|window| {
        window
            .iter()
            .zip(pin)
            .all(|(a, b)| a.to_ascii_lowercase() == b.to_ascii_lowercase())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A valid entry built through the real constructor.
    fn entry(
        id: &str,
        name: &str,
        category: StyleCategory,
        description: &str,
        builtin: bool,
        tags: &[&str],
    ) -> StyleEntry {
        let owned: Vec<String> = tags.iter().map(|tag| tag.to_string()).collect();
        StyleEntry::new(id, name, category, description, builtin, owned).expect("a valid entry")
    }

    /// A panel with a small, mixed catalog.
    fn sample_panel() -> StylePanel {
        let entries = vec![
            entry(
                "fill.red",
                "Sunset Red",
                StyleCategory::Fill,
                "Warm solid red fill",
                true,
                &["warm", "solid"],
            ),
            entry(
                "fill.blue",
                "Ocean Blue",
                StyleCategory::Fill,
                "Cool solid blue fill",
                false,
                &["cool", "solid"],
            ),
            entry(
                "stroke.thin",
                "Hairline",
                StyleCategory::Stroke,
                "A very thin stroke",
                true,
                &["thin"],
            ),
            entry(
                "text.title",
                "Bold Title",
                StyleCategory::Text,
                "Heavy display text",
                false,
                &["heavy", "display"],
            ),
            entry(
                "effect.glow",
                "Soft Glow",
                StyleCategory::Effect,
                "A gentle outer glow",
                true,
                &["glow"],
            ),
            entry(
                "layer.base",
                "Base Layer",
                StyleCategory::Layer,
                "A plain base layer preset",
                false,
                &["base"],
            ),
        ];
        StylePanel::build(entries).expect("a valid panel")
    }

    #[test]
    fn category_ids_are_stable_and_parse_back() {
        assert_eq!(StyleCategory::ALL.len(), StyleCategory::COUNT);
        let mut seen: Vec<&str> = Vec::new();
        for (position, category) in StyleCategory::ALL.into_iter().enumerate() {
            assert_eq!(category.index(), position);
            let id = category.id();
            assert!(!id.is_empty());
            assert!(!seen.contains(&id));
            seen.push(id);
            assert_eq!(StyleCategory::parse(id), Some(category));
        }
        assert_eq!(seen.len(), StyleCategory::COUNT);
        for bad in ["", "Fill", "fill ", " fill", "fill.", "unknown"] {
            assert_eq!(StyleCategory::parse(bad), None);
        }
    }

    #[test]
    fn new_accepts_bounds_and_refuses_bad_fields() {
        // At the exact limits every field is accepted.
        let long_name = "n".repeat(MAX_NAME_CHARS);
        let long_desc = "d".repeat(MAX_DESCRIPTION_CHARS);
        let long_id = "i".repeat(MAX_ID_CHARS);
        let long_tag = "t".repeat(MAX_TAG_CHARS);
        let tags: Vec<String> = (0..MAX_TAGS).map(|_| long_tag.clone()).collect();
        let ok = StyleEntry::new(
            long_id,
            long_name,
            StyleCategory::Fill,
            long_desc,
            true,
            tags,
        );
        assert!(ok.is_ok());

        assert_eq!(
            StyleEntry::new("", "Name", StyleCategory::Fill, "", false, Vec::new()),
            Err(StyleError::EmptyId)
        );
        assert_eq!(
            StyleEntry::new("  ", "  ", StyleCategory::Fill, "", false, Vec::new()),
            Err(StyleError::EmptyName)
        );
        assert_eq!(
            StyleEntry::new(
                "i".repeat(MAX_ID_CHARS + 1),
                "Name",
                StyleCategory::Fill,
                "",
                false,
                Vec::new()
            ),
            Err(StyleError::IdTooLong)
        );
        assert_eq!(
            StyleEntry::new(
                "id",
                "n".repeat(MAX_NAME_CHARS + 1),
                StyleCategory::Fill,
                "",
                false,
                Vec::new()
            ),
            Err(StyleError::NameTooLong)
        );
        assert_eq!(
            StyleEntry::new(
                "id",
                "Name",
                StyleCategory::Fill,
                "d".repeat(MAX_DESCRIPTION_CHARS + 1),
                false,
                Vec::new()
            ),
            Err(StyleError::DescriptionTooLong)
        );
        let too_many: Vec<String> = (0..(MAX_TAGS + 1)).map(|_| "t".to_string()).collect();
        assert_eq!(
            StyleEntry::new("id", "Name", StyleCategory::Fill, "", false, too_many),
            Err(StyleError::TooManyTags)
        );
        assert_eq!(
            StyleEntry::new(
                "id",
                "Name",
                StyleCategory::Fill,
                "",
                false,
                vec!["t".repeat(MAX_TAG_CHARS + 1)]
            ),
            Err(StyleError::TagTooLong)
        );
        assert_eq!(
            StyleEntry::new("id\nx", "Name", StyleCategory::Fill, "", false, Vec::new()),
            Err(StyleError::ControlChar)
        );
        assert_eq!(
            StyleEntry::new("id", "Na\nme", StyleCategory::Fill, "", false, Vec::new()),
            Err(StyleError::ControlChar)
        );
        assert_eq!(
            StyleEntry::new("id", "Name", StyleCategory::Fill, "a\tb", false, Vec::new()),
            Err(StyleError::ControlChar)
        );
        assert_eq!(
            StyleEntry::new(
                "id",
                "Name",
                StyleCategory::Fill,
                "",
                false,
                vec!["a\tb".to_string()]
            ),
            Err(StyleError::ControlChar)
        );
    }

    #[test]
    fn build_refuses_duplicates_and_too_many_entries() {
        let a = entry("dup", "First", StyleCategory::Fill, "", false, &[]);
        let b = entry("dup", "Second", StyleCategory::Stroke, "", false, &[]);
        assert_eq!(
            StylePanel::build(vec![a, b]),
            Err(StyleError::DuplicateId)
        );

        let many: Vec<StyleEntry> = (0..(MAX_STYLES + 1))
            .map(|i| {
                let id = format!("style.{i}");
                entry(&id, "Name", StyleCategory::Fill, "", false, &[])
            })
            .collect();
        assert_eq!(StylePanel::build(many), Err(StyleError::TooManyStyles));
    }

    #[test]
    fn build_accepts_valid_entries_and_reports_length() {
        let panel = sample_panel();
        assert_eq!(panel.len(), 6);
        assert!(!panel.is_empty());
        assert_eq!(panel.entries().len(), 6);

        // A direct struct literal with a bad field is refused by build.
        let bad = StyleEntry {
            id: "x".to_string(),
            name: "  ".to_string(),
            category: StyleCategory::Fill,
            description: String::new(),
            builtin: false,
            tags: Vec::new(),
        };
        assert_eq!(StylePanel::build(vec![bad]), Err(StyleError::EmptyName));

        let empty = StylePanel::build(Vec::new()).expect("an empty panel");
        assert!(empty.is_empty());
        assert_eq!(empty.len(), 0);
    }

    #[test]
    fn search_filters_by_category() {
        let panel = sample_panel();
        let only_fill = panel
            .search("", Some(StyleCategory::Fill))
            .expect("search");
        assert_eq!(only_fill.total, 2);
        for entry in &only_fill.entries {
            assert_eq!(entry.category, StyleCategory::Fill);
        }

        let only_effect = panel
            .search("", Some(StyleCategory::Effect))
            .expect("search");
        assert_eq!(only_effect.total, 1);
        assert_eq!(only_effect.entries[0].id, "effect.glow");

        let layer_only = panel
            .search("", Some(StyleCategory::Layer))
            .expect("search");
        assert_eq!(layer_only.total, 1);
    }

    #[test]
    fn search_is_ascii_case_insensitive_over_name() {
        let panel = sample_panel();
        assert_eq!(panel.search("sunset", None).expect("search").total, 1);
        let mixed = panel.search("SuNsEt", None).expect("search");
        assert_eq!(mixed.total, 1);
        assert_eq!(mixed.entries[0].id, "fill.red");
        let upper = panel.search("OCEAN", None).expect("search");
        assert_eq!(upper.total, 1);
        assert_eq!(upper.entries[0].id, "fill.blue");
    }

    #[test]
    fn search_matches_chinese_substring_in_description_and_tags() {
        let entries = vec![
            entry(
                "a",
                "晨光",
                StyleCategory::Fill,
                "温暖的橙红色",
                true,
                &["暖色"],
            ),
            entry(
                "b",
                "夜色",
                StyleCategory::Fill,
                "冷色调的深蓝",
                false,
                &["冷色"],
            ),
        ];
        let panel = StylePanel::build(entries).expect("panel");

        // Chinese substring over the name.
        assert_eq!(panel.search("晨", None).expect("search").total, 1);
        // Chinese substring over the description.
        let by_desc = panel.search("橙红", None).expect("search");
        assert_eq!(by_desc.total, 1);
        assert_eq!(by_desc.entries[0].id, "a");
        // Chinese substring over a tag.
        let by_tag = panel.search("冷色", None).expect("search");
        assert_eq!(by_tag.total, 1);
        assert_eq!(by_tag.entries[0].id, "b");
        // No match is the empty state.
        assert!(panel.search("绿色", None).expect("search").is_empty());
    }

    #[test]
    fn search_combines_query_and_category_with_and() {
        let panel = sample_panel();
        // "solid" alone hits both fills.
        assert_eq!(panel.search("solid", None).expect("search").total, 2);
        // Adding the Fill category keeps both.
        let fill = panel
            .search("solid", Some(StyleCategory::Fill))
            .expect("search");
        assert_eq!(fill.total, 2);
        // A category with no solid entry gives nothing.
        let stroke = panel
            .search("solid", Some(StyleCategory::Stroke))
            .expect("search");
        assert!(stroke.is_empty());
        // The right category and the right word.
        let thin = panel
            .search("thin", Some(StyleCategory::Stroke))
            .expect("search");
        assert_eq!(thin.total, 1);
        assert_eq!(thin.entries[0].id, "stroke.thin");
    }

    #[test]
    fn search_orders_builtin_first_then_category_name_id() {
        // Same query matches everything, so the order is the pure row
        // order. Builtin comes first, then category, then name, then id.
        let panel = sample_panel();
        let all = panel.search("", None).expect("search");
        let ids: Vec<&str> = all.entries.iter().map(|e| e.id.as_str()).collect();
        assert_eq!(
            ids,
            vec![
                "fill.red",    // builtin, Fill
                "stroke.thin", // builtin, Stroke
                "effect.glow", // builtin, Effect
                "fill.blue",   // user, Fill
                "text.title",  // user, Text
                "layer.base",  // user, Layer
            ]
        );
    }

    #[test]
    fn search_bounds_results_and_sets_truncated() {
        let many: Vec<StyleEntry> = (0..(MAX_RESULTS + 7))
            .map(|i| {
                let id = format!("style.{i:03}");
                entry(&id, "Name", StyleCategory::Fill, "", true, &[])
            })
            .collect();
        let panel = StylePanel::build(many).expect("panel");
        let result = panel.search("", None).expect("search");
        assert_eq!(result.entries.len(), MAX_RESULTS);
        assert_eq!(result.total, MAX_RESULTS + 7);
        assert!(result.truncated);

        // A small match is not truncated.
        let small = sample_panel();
        let small_result = small.search("sunset", None).expect("search");
        assert!(!small_result.truncated);
        assert_eq!(small_result.entries.len(), 1);
    }

    #[test]
    fn counts_by_category_counts_every_entry() {
        let panel = sample_panel();
        let counts = panel.counts_by_category();
        assert_eq!(counts.len(), StyleCategory::COUNT);
        // Two fills, one stroke, one text, one effect, one layer.
        assert_eq!(counts[StyleCategory::Fill.index()], 2);
        assert_eq!(counts[StyleCategory::Stroke.index()], 1);
        assert_eq!(counts[StyleCategory::Text.index()], 1);
        assert_eq!(counts[StyleCategory::Effect.index()], 1);
        assert_eq!(counts[StyleCategory::Layer.index()], 1);
        // The counts sum to the entry total.
        let sum: usize = counts.iter().sum();
        assert_eq!(sum, panel.len());

        // An empty panel counts zero everywhere.
        let empty = StylePanel::build(Vec::new()).expect("panel");
        assert_eq!(empty.counts_by_category(), [0usize; StyleCategory::COUNT]);
    }

    #[test]
    fn empty_panel_gives_the_empty_state() {
        let panel = StylePanel::build(Vec::new()).expect("panel");
        assert!(panel.is_empty());
        let result = panel.search("anything", None).expect("search");
        assert!(result.is_empty());
        assert_eq!(result.total, 0);
        assert!(result.entries.is_empty());
        assert!(!result.truncated);
        // An empty query on an empty panel is still empty, not an error.
        assert!(panel.search("", None).expect("search").is_empty());
    }

    #[test]
    fn apply_target_maps_categories_and_refuses_unknown() {
        let panel = sample_panel();
        assert_eq!(
            panel.apply_target("fill.red"),
            Ok(ApplyTarget::Fill)
        );
        assert_eq!(
            panel.apply_target("stroke.thin"),
            Ok(ApplyTarget::Stroke)
        );
        assert_eq!(
            panel.apply_target("text.title"),
            Ok(ApplyTarget::Text)
        );
        assert_eq!(
            panel.apply_target("effect.glow"),
            Ok(ApplyTarget::Effect)
        );
        assert_eq!(
            panel.apply_target("layer.base"),
            Ok(ApplyTarget::Whole)
        );
        assert_eq!(
            panel.apply_target("does.not.exist"),
            Err(StyleError::UnknownStyle)
        );
        // Every target has a stable id.
        assert_eq!(ApplyTarget::Fill.id(), "fill");
        assert_eq!(ApplyTarget::Stroke.id(), "stroke");
        assert_eq!(ApplyTarget::Text.id(), "text");
        assert_eq!(ApplyTarget::Effect.id(), "effect");
        assert_eq!(ApplyTarget::Whole.id(), "whole");
    }

    #[test]
    fn preview_line_is_bounded_and_single_line() {
        let panel = sample_panel();
        let short_line = panel.preview_line("fill.red").expect("preview");
        assert!(short_line.contains("Sunset Red"));
        assert!(short_line.contains("fill"));
        assert!(!short_line.is_empty());
        assert!(short_line.chars().count() <= MAX_PREVIEW_CHARS);

        // A long text is cut to the bound and ends with an ellipsis.
        let long = entry(
            "long",
            "A very long style name indeed",
            StyleCategory::Text,
            &"d".repeat(MAX_DESCRIPTION_CHARS),
            false,
            &[],
        );
        let long_panel = StylePanel::build(vec![long]).expect("panel");
        let long_line = long_panel.preview_line("long").expect("preview");
        assert!(long_line.chars().count() <= MAX_PREVIEW_CHARS);
        assert!(long_line.ends_with("..."));

        assert_eq!(
            long_panel.preview_line("missing"),
            Err(StyleError::UnknownStyle)
        );
    }

    #[test]
    fn query_bounds_and_control_are_refused() {
        let panel = sample_panel();
        // The exact maximum is accepted.
        let exact = "a".repeat(MAX_QUERY_CHARS);
        assert!(panel.search(&exact, None).is_ok());
        // One over the maximum is refused.
        let too_long = "a".repeat(MAX_QUERY_CHARS + 1);
        assert_eq!(
            panel.search(&too_long, None),
            Err(StyleError::QueryTooLong)
        );
        // A control character anywhere is refused.
        assert_eq!(
            panel.search("a\tb", None),
            Err(StyleError::ControlChar)
        );
        assert_eq!(
            panel.search("x\ny", None),
            Err(StyleError::ControlChar)
        );
        // Plain surrounding spaces are trimmed away.
        assert!(panel.search("   ", None).is_ok());
    }

    #[test]
    fn error_codes_are_unique_and_messages_are_english() {
        let mut codes: Vec<&str> = Vec::new();
        for error in StyleError::ALL {
            let code = error.code();
            assert!(!code.is_empty());
            assert!(code
                .chars()
                .all(|ch| ch.is_ascii_lowercase() || ch == '_'));
            assert!(!codes.contains(&code));
            codes.push(code);
            let text = error.to_string();
            assert!(!text.is_empty());
            assert!(text.is_ascii());
            let dynamic: &dyn std::error::Error = &error;
            assert!(!dynamic.to_string().is_empty());
        }
        assert_eq!(codes.len(), StyleError::ALL.len());
    }

    #[test]
    fn extreme_inputs_never_panic() {
        let panel = sample_panel();
        // Very long queries are refused without scanning the entries.
        let huge = "z".repeat(100_000);
        assert_eq!(
            panel.search(&huge, None),
            Err(StyleError::QueryTooLong)
        );
        // Unicode and emoji compare exactly and never panic.
        assert!(panel.search("", None).is_ok());
        assert!(panel.search("漢字", None).is_ok());
        assert!(panel.search("\u{1F600}", None).is_ok());
        // Unknown ids never panic.
        assert_eq!(panel.apply_target(""), Err(StyleError::UnknownStyle));
        assert_eq!(panel.preview_line(""), Err(StyleError::UnknownStyle));
        // Every category search is safe.
        for category in StyleCategory::ALL {
            assert!(panel.search("", Some(category)).is_ok());
        }
    }
}
