//! The left category navigation and the right content cards of the settings
//! panel (E92, issue #309).
//!
//! This module is pure logic only. It holds the catalogue of settings
//! categories and their items, the selected-category linkage, a search over
//! every setting item that filters and jumps to the owning category and item,
//! the per-item reset metadata, and the narrow-window stacked-navigation
//! threshold. It does not draw anything, reads no file, no environment, no
//! clock and no network, and starts no thread, so it compiles for wasm32 and is
//! tested without a running app. The panel rendering, the 24 language packs and
//! the screenshot come in a later pull request; this module only offers the
//! data and the decisions the panel will follow.
//!
//! The host performs a reset: [`SettingsNav::reset_target`] only says which
//! category an item belongs to and what its default is. A reset restores only
//! the given item and never any other item, and the host persists that default
//! through the ordinary settings save. Items backed by user data (saved
//! presets, installed plugins) are flagged `resettable = false`, so the host
//! keeps them instead of overwriting them.

// The panel and tests use the catalogue and accessors directly; the module is
// wired to the panel in a later pull request, so unused-in-tree items are fine.
#![allow(dead_code)]

use std::fmt;
use std::ops::Range;

/// The most catalogue items this module holds. The static catalogue stays
/// within this bound and every search, listing and locate call is bounded by
/// it.
pub const MAX_ITEMS: usize = 64;

/// The most characters a search query may hold, counted as characters (one
/// Chinese character is one). A longer query is refused with
/// [`SettingsError::QueryTooLong`].
pub const MAX_QUERY_CHARS: usize = 64;

/// A settings category has at most this many characters in its label.
const MAX_LABEL_CHARS: usize = 80;

/// The window width, in pixels, under which the settings panel stacks the
/// category navigation above the content cards instead of showing them side by
/// side. A width below this threshold is [`SettingsLayout::Stacked`]; a width
/// at or above it (the boundary is inclusive) is [`SettingsLayout::Split`].
pub const STACK_BELOW_PX: u32 = 760;

/// The categories of the settings panel, in the order the navigation lists
/// them.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum SettingsCategory {
    General,
    Appearance,
    Tools,
    Documents,
    Assistant,
    Plugins,
    Shortcuts,
}

impl SettingsCategory {
    /// Every category, in navigation order.
    pub const ALL: [SettingsCategory; 7] = [
        SettingsCategory::General,
        SettingsCategory::Appearance,
        SettingsCategory::Tools,
        SettingsCategory::Documents,
        SettingsCategory::Assistant,
        SettingsCategory::Plugins,
        SettingsCategory::Shortcuts,
    ];

    /// The stable snake_case id used to store and compare a category.
    pub const fn id(self) -> &'static str {
        match self {
            SettingsCategory::General => "general",
            SettingsCategory::Appearance => "appearance",
            SettingsCategory::Tools => "tools",
            SettingsCategory::Documents => "documents",
            SettingsCategory::Assistant => "assistant",
            SettingsCategory::Plugins => "plugins",
            SettingsCategory::Shortcuts => "shortcuts",
        }
    }

    /// The category with this id, or `None` when the id is unknown.
    pub fn parse(text: &str) -> Option<SettingsCategory> {
        SettingsCategory::ALL.iter().copied().find(|c| c.id() == text)
    }

    /// The bounded English display label of the category.
    pub const fn label(self) -> &'static str {
        match self {
            SettingsCategory::General => "General",
            SettingsCategory::Appearance => "Appearance",
            SettingsCategory::Tools => "Tools",
            SettingsCategory::Documents => "Documents",
            SettingsCategory::Assistant => "Assistant",
            SettingsCategory::Plugins => "Plugins",
            SettingsCategory::Shortcuts => "Shortcuts",
        }
    }

    /// The i18n key of the category label. The key table is filled in by the
    /// translation pull request; here it is only a stable name.
    pub const fn i18n_key(self) -> &'static str {
        match self {
            SettingsCategory::General => "settings.category.general",
            SettingsCategory::Appearance => "settings.category.appearance",
            SettingsCategory::Tools => "settings.category.tools",
            SettingsCategory::Documents => "settings.category.documents",
            SettingsCategory::Assistant => "settings.category.assistant",
            SettingsCategory::Plugins => "settings.category.plugins",
            SettingsCategory::Shortcuts => "settings.category.shortcuts",
        }
    }
}

/// The stable identifier of one setting item. It wraps the item's setting key,
/// which matches a real field name in `settings.rs` where one exists, so the
/// same id can be compared and stored across runs.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct SettingsItemId(&'static str);

impl SettingsItemId {
    /// Wrap a stable setting key. Used only to build the catalogue.
    const fn new(key: &'static str) -> Self {
        Self(key)
    }

    /// The stable setting key this id stands for.
    pub const fn as_str(self) -> &'static str {
        self.0
    }
}

/// One setting item: its stable id and key, its category, its bounded label and
/// label key, and its reset metadata.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct SettingsItem {
    /// The stable item id (the setting key).
    pub id: SettingsItemId,
    /// The category the item lives in.
    pub category: SettingsCategory,
    /// The bounded English display label.
    pub label: &'static str,
    /// The i18n key of the label.
    pub label_i18n: &'static str,
    /// A bounded description of the item's default value, shown beside a
    /// per-item reset.
    pub default_value: &'static str,
    /// Whether a reset applies to this item. False for items backed by user
    /// data (saved presets, installed plugins), which the host keeps.
    pub resettable: bool,
}

/// The catalogue of every setting item, in category order and then in the order
/// the cards show them. Stays within [`MAX_ITEMS`].
const ITEMS: &[SettingsItem] = &[
    // General.
    SettingsItem {
        id: SettingsItemId::new("language"),
        category: SettingsCategory::General,
        label: "Interface language",
        label_i18n: "settings.general.language",
        default_value: "Follows the system language",
        resettable: true,
    },
    SettingsItem {
        id: SettingsItemId::new("interface_terms"),
        category: SettingsCategory::General,
        label: "Interface terms (界面用语)",
        label_i18n: "settings.general.interface_terms",
        default_value: "No custom terms",
        resettable: true,
    },
    SettingsItem {
        id: SettingsItemId::new("show_welcome_on_start"),
        category: SettingsCategory::General,
        label: "Welcome screen at start",
        label_i18n: "settings.general.show_welcome_on_start",
        default_value: "On",
        resettable: true,
    },
    SettingsItem {
        id: SettingsItemId::new("show_splash"),
        category: SettingsCategory::General,
        label: "Splash screen",
        label_i18n: "settings.general.show_splash",
        default_value: "On",
        resettable: true,
    },
    SettingsItem {
        id: SettingsItemId::new("splash_seconds"),
        category: SettingsCategory::General,
        label: "Splash screen least time",
        label_i18n: "settings.general.splash_seconds",
        default_value: "0 seconds",
        resettable: true,
    },
    SettingsItem {
        id: SettingsItemId::new("assistant_panel"),
        category: SettingsCategory::General,
        label: "Assistant panel offered",
        label_i18n: "settings.general.assistant_panel",
        default_value: "On",
        resettable: true,
    },
    SettingsItem {
        id: SettingsItemId::new("show_new_document_dialog"),
        category: SettingsCategory::General,
        label: "New document dialog",
        label_i18n: "settings.general.show_new_document_dialog",
        default_value: "On",
        resettable: true,
    },
    SettingsItem {
        id: SettingsItemId::new("recent_documents"),
        category: SettingsCategory::General,
        label: "Recent documents kept",
        label_i18n: "settings.general.recent_documents",
        default_value: "10",
        resettable: true,
    },
    SettingsItem {
        id: SettingsItemId::new("macros_keep_going"),
        category: SettingsCategory::General,
        label: "Macros keep going",
        label_i18n: "settings.general.macros_keep_going",
        default_value: "On",
        resettable: true,
    },
    SettingsItem {
        id: SettingsItemId::new("hardware_acceleration"),
        category: SettingsCategory::General,
        label: "Hardware acceleration",
        label_i18n: "settings.general.hardware_acceleration",
        default_value: "On",
        resettable: true,
    },
    SettingsItem {
        id: SettingsItemId::new("gpu_effects"),
        category: SettingsCategory::General,
        label: "GPU effects",
        label_i18n: "settings.general.gpu_effects",
        default_value: "Off",
        resettable: true,
    },
    // Appearance.
    SettingsItem {
        id: SettingsItemId::new("desktop_rgb"),
        category: SettingsCategory::Appearance,
        label: "Desktop colour",
        label_i18n: "settings.appearance.desktop_rgb",
        default_value: "White",
        resettable: true,
    },
    SettingsItem {
        id: SettingsItemId::new("ui_size"),
        category: SettingsCategory::Appearance,
        label: "Interface size",
        label_i18n: "settings.appearance.ui_size",
        default_value: "100 percent",
        resettable: true,
    },
    SettingsItem {
        id: SettingsItemId::new("sharp_ui"),
        category: SettingsCategory::Appearance,
        label: "Sharp interface",
        label_i18n: "settings.appearance.sharp_ui",
        default_value: "Off",
        resettable: true,
    },
    SettingsItem {
        id: SettingsItemId::new("symbol_handles_blue"),
        category: SettingsCategory::Appearance,
        label: "Blue handles on symbols",
        label_i18n: "settings.appearance.symbol_handles_blue",
        default_value: "Off",
        resettable: true,
    },
    SettingsItem {
        id: SettingsItemId::new("tall_number_boxes"),
        category: SettingsCategory::Appearance,
        label: "Taller number boxes",
        label_i18n: "settings.appearance.tall_number_boxes",
        default_value: "Off",
        resettable: true,
    },
    SettingsItem {
        id: SettingsItemId::new("value_bars"),
        category: SettingsCategory::Appearance,
        label: "Number boxes as value bars",
        label_i18n: "settings.appearance.value_bars",
        default_value: "Off",
        resettable: true,
    },
    SettingsItem {
        id: SettingsItemId::new("graduated_sliders"),
        category: SettingsCategory::Appearance,
        label: "Sliders beside number boxes",
        label_i18n: "settings.appearance.graduated_sliders",
        default_value: "Off",
        resettable: true,
    },
    SettingsItem {
        id: SettingsItemId::new("help_strip"),
        category: SettingsCategory::Appearance,
        label: "Help strip",
        label_i18n: "settings.appearance.help_strip",
        default_value: "Off",
        resettable: true,
    },
    SettingsItem {
        id: SettingsItemId::new("effect_rows_alike"),
        category: SettingsCategory::Appearance,
        label: "Effect rows alike",
        label_i18n: "settings.appearance.effect_rows_alike",
        default_value: "Off",
        resettable: true,
    },
    // Tools.
    SettingsItem {
        id: SettingsItemId::new("nudge_mm"),
        category: SettingsCategory::Tools,
        label: "Nudge distance",
        label_i18n: "settings.tools.nudge_mm",
        default_value: "2.54 mm",
        resettable: true,
    },
    SettingsItem {
        id: SettingsItemId::new("super_nudge_mm"),
        category: SettingsCategory::Tools,
        label: "Super nudge distance",
        label_i18n: "settings.tools.super_nudge_mm",
        default_value: "5.08 mm",
        resettable: true,
    },
    SettingsItem {
        id: SettingsItemId::new("micro_nudge_mm"),
        category: SettingsCategory::Tools,
        label: "Micro nudge distance",
        label_i18n: "settings.tools.micro_nudge_mm",
        default_value: "0.254 mm",
        resettable: true,
    },
    SettingsItem {
        id: SettingsItemId::new("wheel_zooms"),
        category: SettingsCategory::Tools,
        label: "Mouse wheel zooms",
        label_i18n: "settings.tools.wheel_zooms",
        default_value: "On",
        resettable: true,
    },
    SettingsItem {
        id: SettingsItemId::new("similar_tolerance"),
        category: SettingsCategory::Tools,
        label: "Select similar tolerance",
        label_i18n: "settings.tools.similar_tolerance",
        default_value: "10 percent",
        resettable: true,
    },
    SettingsItem {
        id: SettingsItemId::new("crop_picture_pixels"),
        category: SettingsCategory::Tools,
        label: "Crop picture pixels",
        label_i18n: "settings.tools.crop_picture_pixels",
        default_value: "On",
        resettable: true,
    },
    SettingsItem {
        id: SettingsItemId::new("outline_units"),
        category: SettingsCategory::Tools,
        label: "Outline units",
        label_i18n: "settings.tools.outline_units",
        default_value: "Points",
        resettable: true,
    },
    SettingsItem {
        id: SettingsItemId::new("units"),
        category: SettingsCategory::Tools,
        label: "Measurement units",
        label_i18n: "settings.tools.units",
        default_value: "Millimetres",
        resettable: true,
    },
    // Documents.
    SettingsItem {
        id: SettingsItemId::new("default_dpi"),
        category: SettingsCategory::Documents,
        label: "Default resolution",
        label_i18n: "settings.documents.default_dpi",
        default_value: "300 dpi",
        resettable: true,
    },
    SettingsItem {
        id: SettingsItemId::new("show_scrollbars"),
        category: SettingsCategory::Documents,
        label: "Scrollbars",
        label_i18n: "settings.documents.show_scrollbars",
        default_value: "On",
        resettable: true,
    },
    SettingsItem {
        id: SettingsItemId::new("duplicate_offset_mm"),
        category: SettingsCategory::Documents,
        label: "Duplicate offset",
        label_i18n: "settings.documents.duplicate_offset_mm",
        default_value: "0 mm",
        resettable: true,
    },
    // Assistant.
    SettingsItem {
        id: SettingsItemId::new("assistant_presets"),
        category: SettingsCategory::Assistant,
        label: "Assistant presets",
        label_i18n: "settings.assistant.assistant_presets",
        default_value: "None saved",
        resettable: false,
    },
    // Plugins.
    SettingsItem {
        id: SettingsItemId::new("plugins"),
        category: SettingsCategory::Plugins,
        label: "Installed plugins",
        label_i18n: "settings.plugins.plugins",
        default_value: "None installed",
        resettable: false,
    },
    // Shortcuts.
    SettingsItem {
        id: SettingsItemId::new("shortcuts"),
        category: SettingsCategory::Shortcuts,
        label: "Command shortcuts",
        label_i18n: "settings.shortcuts.shortcuts",
        default_value: "Built-in shortcuts",
        resettable: true,
    },
    SettingsItem {
        id: SettingsItemId::new("node_shortcuts"),
        category: SettingsCategory::Shortcuts,
        label: "Node editing shortcuts",
        label_i18n: "settings.shortcuts.node_shortcuts",
        default_value: "Built-in shortcuts",
        resettable: true,
    },
    SettingsItem {
        id: SettingsItemId::new("text_shortcuts"),
        category: SettingsCategory::Shortcuts,
        label: "Text editing shortcuts",
        label_i18n: "settings.shortcuts.text_shortcuts",
        default_value: "Built-in shortcuts",
        resettable: true,
    },
    SettingsItem {
        id: SettingsItemId::new("effect_shortcuts"),
        category: SettingsCategory::Shortcuts,
        label: "Effect shortcuts",
        label_i18n: "settings.shortcuts.effect_shortcuts",
        default_value: "Built-in shortcuts",
        resettable: true,
    },
];

/// Every catalogue item, in category order and then card order.
pub fn all_items() -> &'static [SettingsItem] {
    ITEMS
}

/// The catalogue item with this id, or `None` when it is unknown.
fn item_by_id(id: SettingsItemId) -> Option<&'static SettingsItem> {
    ITEMS.iter().find(|item| item.id == id)
}

/// One matched item inside a search group.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct SearchMatch {
    item: SettingsItemId,
    highlight: Option<Range<usize>>,
}

impl SearchMatch {
    /// The matched item id.
    pub fn item(&self) -> SettingsItemId {
        self.item
    }

    /// The byte range of the first match inside the item's label, for
    /// highlighting, or `None` when the query matched only the item's key.
    pub fn highlight(&self) -> Option<Range<usize>> {
        self.highlight.clone()
    }
}

/// A group of matches belonging to one category.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct SearchGroup {
    category: SettingsCategory,
    matches: Vec<SearchMatch>,
}

impl SearchGroup {
    /// The category this group belongs to.
    pub fn category(&self) -> SettingsCategory {
        self.category
    }

    /// The matched items of this category, in card order.
    pub fn matches(&self) -> &[SearchMatch] {
        &self.matches
    }
}

/// The result of a search: the matched items grouped by category, in category
/// order. A blank query and a query with no match both give an empty search.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct SettingsSearch {
    groups: Vec<SearchGroup>,
}

impl SettingsSearch {
    /// The non-empty groups, in category order.
    pub fn groups(&self) -> &[SearchGroup] {
        &self.groups
    }

    /// Whether the search matched nothing.
    pub fn is_empty(&self) -> bool {
        self.groups.is_empty()
    }

    /// The total number of matched items across every group.
    pub fn matched_count(&self) -> usize {
        self.groups.iter().map(|group| group.matches.len()).sum()
    }
}

/// The default value a per-item reset restores, and where the item lives.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct ResetTarget {
    /// The item being reset.
    pub item: SettingsItemId,
    /// The category the item belongs to.
    pub category: SettingsCategory,
    /// A bounded description of the default the host restores and persists.
    pub description: &'static str,
    /// Whether the reset applies. False for user-data items the host keeps.
    pub resettable: bool,
}

/// How the settings panel arranges the navigation and the cards for a given
/// width.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SettingsLayout {
    /// Navigation and cards side by side, at or above the threshold.
    Split,
    /// Navigation stacked above the cards, below the threshold.
    Stacked,
}

/// The typed refusal of an operation, each with a unique stable snake_case code,
/// a fixed English message and [`std::error::Error`]. No refusal echoes any
/// part of the input.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum SettingsError {
    /// The query is longer than [`MAX_QUERY_CHARS`].
    QueryTooLong,
    /// The query holds a control character.
    ControlCharacter,
    /// The item is not in the catalogue.
    UnknownItem,
}

impl SettingsError {
    /// The stable snake_case code of this refusal.
    pub const fn code(self) -> &'static str {
        match self {
            SettingsError::QueryTooLong => "query_too_long",
            SettingsError::ControlCharacter => "control_character",
            SettingsError::UnknownItem => "unknown_item",
        }
    }
}

impl fmt::Display for SettingsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let message = match self {
            SettingsError::QueryTooLong => "the search query is longer than allowed",
            SettingsError::ControlCharacter => "the search query contains a control character",
            SettingsError::UnknownItem => "the setting item is not in the catalogue",
        };
        f.write_str(message)
    }
}

impl std::error::Error for SettingsError {}

/// The settings panel navigation model: the selected category and the queries
/// over the whole catalogue.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct SettingsNav {
    selected: SettingsCategory,
}

impl SettingsNav {
    /// A navigation with the first category selected.
    pub fn new() -> Self {
        let selected = SettingsCategory::ALL
            .first()
            .copied()
            .unwrap_or(SettingsCategory::General);
        Self { selected }
    }

    /// The category currently selected.
    pub fn selected_category(&self) -> SettingsCategory {
        self.selected
    }

    /// Select a category. This changes only the selection; it does not touch
    /// the catalogue or any search.
    pub fn select(&mut self, category: SettingsCategory) {
        self.selected = category;
    }

    /// The items of a category, in card order.
    pub fn items_in(&self, category: SettingsCategory) -> Vec<SettingsItemId> {
        ITEMS
            .iter()
            .filter(|item| item.category == category)
            .map(|item| item.id)
            .collect()
    }

    /// Search every catalogued item by its bounded label and its stable key.
    ///
    /// An ASCII query matches case-insensitively; a query with any non-ASCII
    /// character matches an exact substring (so Chinese text matches exactly).
    /// The result groups matched items by category, in category order, and
    /// lists every item's id with the byte range of the first match inside its
    /// label for highlighting (or `None` when only the key matched). A blank
    /// query returns an empty search. The search never changes the selection.
    pub fn search(&self, query: &str) -> Result<SettingsSearch, SettingsError> {
        if query.chars().any(char::is_control) {
            return Err(SettingsError::ControlCharacter);
        }
        if query.chars().count() > MAX_QUERY_CHARS {
            return Err(SettingsError::QueryTooLong);
        }
        if query.trim().is_empty() {
            return Ok(SettingsSearch::default());
        }
        let mut groups: Vec<SearchGroup> = Vec::new();
        for category in SettingsCategory::ALL.iter().copied() {
            let mut matches: Vec<SearchMatch> = Vec::new();
            for item in ITEMS.iter().filter(|item| item.category == category) {
                let label_range = find_in(item.label, query);
                let key_range = find_in(item.id.as_str(), query);
                if label_range.is_some() || key_range.is_some() {
                    matches.push(SearchMatch {
                        item: item.id,
                        highlight: label_range,
                    });
                }
            }
            if !matches.is_empty() {
                groups.push(SearchGroup { category, matches });
            }
        }
        Ok(SettingsSearch { groups })
    }

    /// Where an item lives: its category and its index inside that category's
    /// card order (the same order [`SettingsNav::items_in`] returns). Unknown
    /// items give `None`.
    pub fn locate(&self, item: SettingsItemId) -> Option<(SettingsCategory, usize)> {
        for category in SettingsCategory::ALL.iter().copied() {
            let mut index = 0;
            for entry in ITEMS.iter().filter(|entry| entry.category == category) {
                if entry.id == item {
                    return Some((category, index));
                }
                index += 1;
            }
        }
        None
    }

    /// The reset metadata of an item: its category, a bounded description of
    /// the default, and whether a reset applies. The host restores and persists
    /// only this item's default. Unknown items are refused with
    /// [`SettingsError::UnknownItem`].
    pub fn reset_target(&self, item: SettingsItemId) -> Result<ResetTarget, SettingsError> {
        let entry = item_by_id(item).ok_or(SettingsError::UnknownItem)?;
        Ok(ResetTarget {
            item: entry.id,
            category: entry.category,
            description: entry.default_value,
            resettable: entry.resettable,
        })
    }
}

impl Default for SettingsNav {
    fn default() -> Self {
        Self::new()
    }
}

/// How the panel arranges itself at a window width in pixels: stacked below
/// [`STACK_BELOW_PX`], split at or above it.
pub fn layout(width_px: u32) -> SettingsLayout {
    if width_px < STACK_BELOW_PX {
        SettingsLayout::Stacked
    } else {
        SettingsLayout::Split
    }
}

/// The byte range of the first match of `needle` in `haystack`. An ASCII needle
/// is matched case-insensitively; a needle with a non-ASCII character is
/// matched as an exact substring. An empty needle matches nothing.
fn find_in(haystack: &str, needle: &str) -> Option<Range<usize>> {
    if needle.is_empty() {
        return None;
    }
    if needle.is_ascii() {
        ascii_find_ci(haystack, needle)
    } else {
        haystack
            .find(needle)
            .map(|start| start..start + needle.len())
    }
}

/// The byte range of the first ASCII case-insensitive match of `needle` in
/// `haystack`. Both are compared byte by byte; since every needle byte is ASCII
/// (below 0x80) a match can only land on an ASCII `haystack` byte, which is a
/// character boundary, so the returned range is always safe to slice.
fn ascii_find_ci(haystack: &str, needle: &str) -> Option<Range<usize>> {
    if needle.is_empty() {
        return None;
    }
    let hay = haystack.as_bytes();
    let pin = needle.as_bytes();
    if pin.len() > hay.len() {
        return None;
    }
    hay.windows(pin.len())
        .position(|window| window.eq_ignore_ascii_case(pin))
        .map(|start| start..start + pin.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn assert_is_error<E: std::error::Error>(error: &E) -> String {
        error.to_string()
    }

    #[test]
    fn category_ids_are_unique_and_round_trip() {
        let mut seen: Vec<&'static str> = Vec::new();
        for category in SettingsCategory::ALL.iter().copied() {
            let id = category.id();
            assert!(!id.is_empty(), "a category id is empty");
            assert!(id.is_ascii(), "a category id is not ASCII: {id}");
            assert!(
                id.chars().all(|c| c == '_' || c.is_ascii_lowercase()),
                "a category id is not snake_case: {id}"
            );
            assert!(!seen.contains(&id), "duplicate category id: {id}");
            seen.push(id);
            assert_eq!(SettingsCategory::parse(id), Some(category));
            assert!(!category.label().is_empty());
            assert!(!category.i18n_key().is_empty());
        }
        assert_eq!(seen.len(), SettingsCategory::ALL.len());
        assert_eq!(SettingsCategory::parse("no_such_category"), None);
        assert_eq!(SettingsCategory::parse(""), None);
    }

    #[test]
    fn every_item_maps_to_a_known_category_with_unique_keys() {
        assert!(all_items().len() <= MAX_ITEMS, "catalogue exceeds MAX_ITEMS");
        let mut seen: Vec<&'static str> = Vec::new();
        for item in all_items() {
            assert!(
                SettingsCategory::ALL.contains(&item.category),
                "item {} has an unknown category",
                item.id.as_str()
            );
            let key = item.id.as_str();
            assert!(!key.is_empty());
            assert!(!seen.contains(&key), "duplicate item key: {key}");
            seen.push(key);
            assert!(!item.label.is_empty());
            assert!(item.label.chars().count() <= MAX_LABEL_CHARS);
            assert!(!item.label_i18n.is_empty());
            assert!(!item.default_value.is_empty());
        }
        // Every category carries at least one item.
        for category in SettingsCategory::ALL.iter().copied() {
            assert!(
                all_items().iter().any(|item| item.category == category),
                "category {} has no items",
                category.id()
            );
        }
    }

    #[test]
    fn default_selection_is_the_first_category() {
        let nav = SettingsNav::new();
        assert_eq!(
            nav.selected_category(),
            SettingsCategory::General,
            "the first category is General"
        );
        assert_eq!(
            nav.selected_category(),
            SettingsCategory::ALL.first().copied().unwrap_or(SettingsCategory::General)
        );
    }

    #[test]
    fn select_changes_only_the_selection() {
        let mut nav = SettingsNav::new();
        let before_general = nav.items_in(SettingsCategory::General);
        let before_tools = nav.items_in(SettingsCategory::Tools);
        nav.select(SettingsCategory::Tools);
        assert_eq!(nav.selected_category(), SettingsCategory::Tools);
        // The catalogue and listings are unaffected by the selection.
        assert_eq!(nav.items_in(SettingsCategory::General), before_general);
        assert_eq!(nav.items_in(SettingsCategory::Tools), before_tools);
    }

    #[test]
    fn items_in_preserve_the_catalogue_order() {
        let nav = SettingsNav::new();
        let general = nav.items_in(SettingsCategory::General);
        assert!(general.len() >= 2);
        assert_eq!(general.first().copied().map(SettingsItemId::as_str), Some("language"));
        // Every listed id really is in that category, and the count matches the
        // catalogue filtered by the category.
        let expected = all_items()
            .iter()
            .filter(|item| item.category == SettingsCategory::General)
            .count();
        assert_eq!(general.len(), expected);
        for id in &general {
            let item = item_by_id(*id).expect("listed id is catalogued");
            assert_eq!(item.category, SettingsCategory::General);
        }
        // A category with no items would give an empty list; all have items.
        assert!(!nav.items_in(SettingsCategory::Plugins).is_empty());
    }

    #[test]
    fn search_is_ascii_case_insensitive_with_highlight() {
        let nav = SettingsNav::new();
        let lower = nav.search("language").expect("query is valid");
        let upper = nav.search("LANGUAGE").expect("query is valid");
        assert_eq!(lower.matched_count(), upper.matched_count());
        assert!(!lower.is_empty());
        let group = lower.groups().first().expect("a matched group");
        let hit = group
            .matches()
            .iter()
            .find(|m| m.item().as_str() == "language")
            .expect("language item matched");
        let range = hit.highlight().expect("label carries the match");
        assert_eq!(&"Interface language"[range.clone()], "language");
        // The same range is found whatever the query case.
        let upper_hit = upper
            .groups()
            .first()
            .expect("a matched group")
            .matches()
            .iter()
            .find(|m| m.item().as_str() == "language")
            .expect("language item matched");
        assert_eq!(upper_hit.highlight(), Some(range));
    }

    #[test]
    fn search_matches_chinese_exactly() {
        let nav = SettingsNav::new();
        let whole = nav.search("界面用语").expect("query is valid");
        assert!(!whole.is_empty(), "the Chinese label should match");
        let part = nav.search("界面").expect("query is valid");
        assert!(!part.is_empty(), "a Chinese substring should match");
        let hit = part
            .groups()
            .first()
            .expect("a matched group")
            .matches()
            .iter()
            .find(|m| m.item().as_str() == "interface_terms")
            .expect("interface_terms matched");
        let range = hit.highlight().expect("label carries the match");
        assert_eq!(&"Interface terms (界面用语)"[range], "界面");
        // A Chinese query that is not present matches nothing.
        let missing = nav.search("不存在的词").expect("query is valid");
        assert!(missing.is_empty());
    }

    #[test]
    fn search_groups_follow_category_order() {
        let nav = SettingsNav::new();
        // "s" appears in the label or key of items across every category, so
        // the result holds several groups whose order can be checked.
        let found = nav.search("s").expect("query is valid");
        assert!(found.groups().len() >= 2, "expected several categories");
        let mut last = None;
        for group in found.groups() {
            if let Some(previous) = last {
                let prev_pos = SettingsCategory::ALL
                    .iter()
                    .position(|c| *c == previous)
                    .unwrap_or(0);
                let this_pos = SettingsCategory::ALL
                    .iter()
                    .position(|c| *c == group.category())
                    .unwrap_or(0);
                assert!(prev_pos < this_pos, "groups are out of category order");
            }
            last = Some(group.category());
            assert!(!group.matches().is_empty());
        }
    }

    #[test]
    fn blank_query_returns_an_empty_search() {
        let nav = SettingsNav::new();
        for blank in ["", " ", "   ", "\t\t", "\n"] {
            // Tab and newline are control characters and are refused before the
            // blank check, so only whitespace without controls is "blank".
            match nav.search(blank) {
                Ok(result) => assert!(result.is_empty(), "blank query {blank:?} not empty"),
                Err(error) => assert_eq!(error, SettingsError::ControlCharacter),
            }
        }
        // A tabs-free blank is unambiguously empty.
        assert!(nav.search("    ").expect("spaces are valid").is_empty());
    }

    #[test]
    fn no_result_query_returns_an_empty_search() {
        let nav = SettingsNav::new();
        let result = nav.search("zzzznotpresent").expect("query is valid");
        assert!(result.is_empty());
        assert_eq!(result.matched_count(), 0);
        assert!(result.groups().is_empty());
    }

    #[test]
    fn query_bounds_and_control_characters_are_refused() {
        let nav = SettingsNav::new();
        let exact = "a".repeat(MAX_QUERY_CHARS);
        assert!(nav.search(&exact).is_ok(), "a query at the bound is allowed");
        let over = "a".repeat(MAX_QUERY_CHARS + 1);
        assert_eq!(nav.search(&over), Err(SettingsError::QueryTooLong));
        assert_eq!(nav.search("bad\tquery"), Err(SettingsError::ControlCharacter));
        assert_eq!(nav.search("bad\nquery"), Err(SettingsError::ControlCharacter));
        assert_eq!(nav.search("\u{0007}"), Err(SettingsError::ControlCharacter));
    }

    #[test]
    fn search_does_not_change_the_selection() {
        let mut nav = SettingsNav::new();
        nav.select(SettingsCategory::Appearance);
        // A query whose only matches live in another category.
        let _ = nav.search("plugins").expect("query is valid");
        assert_eq!(nav.selected_category(), SettingsCategory::Appearance);
        let _ = nav.search("zzzznotpresent").expect("query is valid");
        assert_eq!(nav.selected_category(), SettingsCategory::Appearance);
    }

    #[test]
    fn locate_returns_the_category_and_index() {
        let nav = SettingsNav::new();
        let id = SettingsItemId::new("nudge_mm");
        let (category, index) = nav.locate(id).expect("known item");
        assert_eq!(category, SettingsCategory::Tools);
        let listing = nav.items_in(SettingsCategory::Tools);
        assert_eq!(listing.get(index).copied(), Some(id));
        // The first item of a category is at index 0.
        let first = SettingsItemId::new("language");
        assert_eq!(nav.locate(first), Some((SettingsCategory::General, 0)));
        // An unknown id locates nowhere.
        assert_eq!(nav.locate(SettingsItemId::new("does_not_exist")), None);
    }

    #[test]
    fn reset_target_for_known_and_unknown_items() {
        let nav = SettingsNav::new();
        let target = nav
            .reset_target(SettingsItemId::new("nudge_mm"))
            .expect("known item");
        assert_eq!(target.category, SettingsCategory::Tools);
        assert_eq!(target.item.as_str(), "nudge_mm");
        assert!(target.resettable);
        assert!(!target.description.is_empty());
        // A user-data item is catalogued but flagged not resettable.
        let presets = nav
            .reset_target(SettingsItemId::new("assistant_presets"))
            .expect("known item");
        assert!(!presets.resettable);
        assert_eq!(presets.category, SettingsCategory::Assistant);
        // An unknown item is refused.
        let refused = nav.reset_target(SettingsItemId::new("no_such_item"));
        assert_eq!(refused, Err(SettingsError::UnknownItem));
    }

    #[test]
    fn layout_threshold_boundaries() {
        assert_eq!(layout(0), SettingsLayout::Stacked);
        assert_eq!(layout(STACK_BELOW_PX - 1), SettingsLayout::Stacked);
        // The boundary is inclusive: at the threshold the panel splits.
        assert_eq!(layout(STACK_BELOW_PX), SettingsLayout::Split);
        assert_eq!(layout(STACK_BELOW_PX + 1), SettingsLayout::Split);
        assert_eq!(layout(u32::MAX), SettingsLayout::Split);
    }

    #[test]
    fn error_codes_are_unique_and_displayed() {
        let errors = [
            SettingsError::QueryTooLong,
            SettingsError::ControlCharacter,
            SettingsError::UnknownItem,
        ];
        let mut codes: Vec<&'static str> = Vec::new();
        for error in errors {
            let code = error.code();
            assert!(!code.is_empty());
            assert!(code.chars().all(|c| c == '_' || c.is_ascii_lowercase()));
            assert!(!codes.contains(&code), "duplicate error code: {code}");
            codes.push(code);
            let shown = assert_is_error(&error);
            assert!(!shown.is_empty());
        }
        assert_eq!(codes.len(), 3);
    }

    #[test]
    fn extreme_inputs_do_not_panic() {
        let nav = SettingsNav::new();
        // A very long ASCII query is refused, not panicking.
        let long = "x".repeat(10_000);
        assert_eq!(nav.search(&long), Err(SettingsError::QueryTooLong));
        // Multi-byte and emoji text is handled without splitting a character.
        for query in ["漢字テキスト", "🎨", "Ω", "i", "S"] {
            let result = nav.search(query);
            assert!(result.is_ok(), "query {query:?} should not panic");
        }
        // An empty and a whitespace-only query are empty searches.
        assert!(nav.search("").expect("empty is valid").is_empty());
        // A surrogate-free but unusual control sequence is refused.
        assert_eq!(nav.search("\u{0000}").map(|s| s.is_empty()), Err(SettingsError::ControlCharacter));
    }
}
