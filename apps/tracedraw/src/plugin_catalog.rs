//! Offline plugin catalog for the card grid (E94, issue #311).
//!
//! Pure logic only: no file system, no network, no clock, no threads, so
//! it compiles for `wasm32-unknown-unknown` and runs on any host. The
//! module holds a bounded list of catalog entries (one per plugin card)
//! and answers the questions the card grid asks: which entries match the
//! current category filter and search text, in which deterministic order,
//! how many entries each category holds, what install button a card
//! shows, whether the result is empty, and whether the grid is a single
//! column at the current width.
//!
//! The catalog data is offline and bounded: it never reaches the network
//! and never grows past [`MAX_ENTRIES`]. Installing a plugin is not done
//! here; when the user presses an install button the host runs the
//! existing plugin install flow (`assistant::plugin_install`), and this
//! module only reports the button state ([`InstallButton`]).
//!
//! Plugin identifiers are validated with
//! [`crate::assistant::plugin_manifest::valid_name`] so that a catalog
//! card and an installed plugin always agree on what a name may be.

// Wired to the card grid UI in a later PR (this PR adds the pure logic and
// its tests only), so the public surface is not used by the crate yet.
#![allow(dead_code)]

use std::fmt;

use crate::assistant::plugin_manifest::valid_name;

/// Most catalog entries a [`PluginCatalog`] holds.
pub const MAX_ENTRIES: usize = 512;
/// Longest display name of an entry, in characters.
pub const MAX_NAME_CHARS: usize = 64;
/// Longest short description of an entry, in characters.
pub const MAX_DESCRIPTION_CHARS: usize = 160;
/// Most tags an entry may carry.
pub const MAX_TAGS: usize = 8;
/// Longest single tag, in characters.
pub const MAX_TAG_CHARS: usize = 24;
/// Longest icon key of an entry, in characters.
pub const MAX_ICON_CHARS: usize = 32;
/// Longest search query, in characters.
pub const MAX_QUERY_CHARS: usize = 64;
/// Below this width, in pixels, the grid is a single column.
pub const SINGLE_COLUMN_BELOW_PX: u32 = 480;

/// The category of a catalog card, shown as a top filter tag.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CatalogCategory {
    /// Page layout and imposition helpers.
    Layout,
    /// Exporting and file output helpers.
    Export,
    /// QR code helpers.
    Qr,
    /// Text and typography helpers.
    Text,
    /// Imaging and bitmap helpers.
    Imaging,
    /// Miscellaneous tools.
    Utilities,
}

impl CatalogCategory {
    /// Every category, in filter and ordering order.
    pub const ALL: [CatalogCategory; 6] = [
        CatalogCategory::Layout,
        CatalogCategory::Export,
        CatalogCategory::Qr,
        CatalogCategory::Text,
        CatalogCategory::Imaging,
        CatalogCategory::Utilities,
    ];

    /// The stable snake_case identifier of the category.
    pub fn id(self) -> &'static str {
        match self {
            CatalogCategory::Layout => "layout",
            CatalogCategory::Export => "export",
            CatalogCategory::Qr => "qr",
            CatalogCategory::Text => "text",
            CatalogCategory::Imaging => "imaging",
            CatalogCategory::Utilities => "utilities",
        }
    }

    /// The category named `id`, if it is one of [`CatalogCategory::ALL`].
    pub fn parse(id: &str) -> Option<CatalogCategory> {
        CatalogCategory::ALL
            .into_iter()
            .find(|category| category.id() == id)
    }

    /// A bounded human label for the category tag.
    pub fn label(self) -> &'static str {
        match self {
            CatalogCategory::Layout => "Layout",
            CatalogCategory::Export => "Export",
            CatalogCategory::Qr => "QR",
            CatalogCategory::Text => "Text",
            CatalogCategory::Imaging => "Imaging",
            CatalogCategory::Utilities => "Utilities",
        }
    }

    /// The i18n table key of the category label.
    pub fn i18n_key(self) -> &'static str {
        match self {
            CatalogCategory::Layout => "plugin_catalog.category.layout",
            CatalogCategory::Export => "plugin_catalog.category.export",
            CatalogCategory::Qr => "plugin_catalog.category.qr",
            CatalogCategory::Text => "plugin_catalog.category.text",
            CatalogCategory::Imaging => "plugin_catalog.category.imaging",
            CatalogCategory::Utilities => "plugin_catalog.category.utilities",
        }
    }

    /// The position of the category in [`CatalogCategory::ALL`], used to
    /// order results deterministically.
    pub fn order(self) -> usize {
        match self {
            CatalogCategory::Layout => 0,
            CatalogCategory::Export => 1,
            CatalogCategory::Qr => 2,
            CatalogCategory::Text => 3,
            CatalogCategory::Imaging => 4,
            CatalogCategory::Utilities => 5,
        }
    }
}

/// The install state of a catalog entry, which decides its button.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum InstallState {
    /// The plugin is not installed; the card offers to install it.
    NotInstalled,
    /// The plugin is installed and up to date.
    Installed,
    /// The plugin is installed but a newer version is offered.
    UpdateAvailable,
}

impl InstallState {
    /// Every install state, in documentation order.
    pub const ALL: [InstallState; 3] = [
        InstallState::NotInstalled,
        InstallState::Installed,
        InstallState::UpdateAvailable,
    ];

    /// The stable snake_case code of the state.
    pub fn code(self) -> &'static str {
        match self {
            InstallState::NotInstalled => "not_installed",
            InstallState::Installed => "installed",
            InstallState::UpdateAvailable => "update_available",
        }
    }

    /// The state named `code`, if it is one of [`InstallState::ALL`].
    pub fn parse(code: &str) -> Option<InstallState> {
        InstallState::ALL.into_iter().find(|state| state.code() == code)
    }
}

/// The install button a card shows, derived from its [`InstallState`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum InstallButton {
    /// Offer to install the plugin.
    Installable,
    /// The plugin is installed; nothing to do.
    Installed,
    /// Offer to update the plugin.
    Update,
}

impl InstallButton {
    /// The button for an install state.
    pub fn from_state(state: InstallState) -> InstallButton {
        match state {
            InstallState::NotInstalled => InstallButton::Installable,
            InstallState::Installed => InstallButton::Installed,
            InstallState::UpdateAvailable => InstallButton::Update,
        }
    }

    /// The stable snake_case code of the button.
    pub fn code(self) -> &'static str {
        match self {
            InstallButton::Installable => "installable",
            InstallButton::Installed => "installed",
            InstallButton::Update => "update",
        }
    }

    /// A bounded human label for the button.
    pub fn label(self) -> &'static str {
        match self {
            InstallButton::Installable => "Install",
            InstallButton::Installed => "Installed",
            InstallButton::Update => "Update",
        }
    }

    /// The i18n table key of the button label.
    pub fn i18n_key(self) -> &'static str {
        match self {
            InstallButton::Installable => "plugin_catalog.button.install",
            InstallButton::Installed => "plugin_catalog.button.installed",
            InstallButton::Update => "plugin_catalog.button.update",
        }
    }
}

/// The grid shape of the catalog card grid at a given width.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CatalogLayout {
    /// A multi-column card grid.
    Grid,
    /// A single column, one card per row.
    SingleColumn,
}

impl CatalogLayout {
    /// Whether this layout is the single column one.
    pub fn is_single_column(self) -> bool {
        matches!(self, CatalogLayout::SingleColumn)
    }
}

/// One catalog card: a plugin with the fields the card grid shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CatalogEntry {
    id: String,
    name: String,
    description: String,
    category: CatalogCategory,
    tags: Vec<String>,
    icon: String,
    install: InstallState,
}

impl CatalogEntry {
    /// Build a validated entry. The identifier must pass
    /// [`valid_name`]; the name and description must be non-empty, within
    /// their bounds and free of control characters; every tag must be
    /// non-empty, within bounds and free of control characters; the icon
    /// key must be non-empty, ASCII, within bounds and free of control
    /// characters.
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        id: &str,
        name: &str,
        description: &str,
        category: CatalogCategory,
        tags: Vec<String>,
        icon: &str,
        install: InstallState,
    ) -> Result<CatalogEntry, CatalogError> {
        if !valid_name(id) {
            return Err(CatalogError::InvalidId);
        }
        let name_ok = !name.is_empty()
            && name.chars().count() <= MAX_NAME_CHARS
            && !name.chars().any(char::is_control);
        if !name_ok {
            return Err(CatalogError::InvalidName);
        }
        let description_ok = !description.is_empty()
            && description.chars().count() <= MAX_DESCRIPTION_CHARS
            && !description.chars().any(char::is_control);
        if !description_ok {
            return Err(CatalogError::InvalidDescription);
        }
        if tags.len() > MAX_TAGS {
            return Err(CatalogError::TooManyTags);
        }
        let tags_ok = tags.iter().all(|tag| {
            !tag.is_empty()
                && tag.chars().count() <= MAX_TAG_CHARS
                && !tag.chars().any(char::is_control)
        });
        if !tags_ok {
            return Err(CatalogError::InvalidTag);
        }
        let icon_ok = !icon.is_empty()
            && icon.is_ascii()
            && icon.chars().count() <= MAX_ICON_CHARS
            && !icon.chars().any(char::is_control);
        if !icon_ok {
            return Err(CatalogError::InvalidIcon);
        }
        Ok(CatalogEntry {
            id: id.to_string(),
            name: name.to_string(),
            description: description.to_string(),
            category,
            tags,
            icon: icon.to_string(),
            install,
        })
    }

    /// The stable plugin identifier.
    pub fn id(&self) -> &str {
        &self.id
    }

    /// The bounded display name.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The bounded short description.
    pub fn description(&self) -> &str {
        &self.description
    }

    /// The category tag.
    pub fn category(&self) -> CatalogCategory {
        self.category
    }

    /// The bounded tags.
    pub fn tags(&self) -> &[String] {
        &self.tags
    }

    /// The bounded icon key.
    pub fn icon(&self) -> &str {
        &self.icon
    }

    /// The install state of the entry.
    pub fn install_state(&self) -> InstallState {
        self.install
    }
}

/// What a [`PluginCatalog::search_and_filter`] call returns: the matched
/// entries in deterministic order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CatalogView {
    entries: Vec<CatalogEntry>,
}

impl CatalogView {
    /// The matched entries, ordered by category then name then id.
    pub fn entries(&self) -> &[CatalogEntry] {
        &self.entries
    }

    /// Whether nothing matched (the no-result / empty state).
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// How many entries matched.
    pub fn len(&self) -> usize {
        self.entries.len()
    }
}

/// The bounded offline catalog that feeds the card grid.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PluginCatalog {
    entries: Vec<CatalogEntry>,
}

impl PluginCatalog {
    /// Build a catalog from a bounded list of entries. More than
    /// [`MAX_ENTRIES`] entries and duplicate identifiers are refused.
    pub fn build(entries: Vec<CatalogEntry>) -> Result<PluginCatalog, CatalogError> {
        if entries.len() > MAX_ENTRIES {
            return Err(CatalogError::TooManyEntries);
        }
        {
            let mut seen: std::collections::HashSet<&str> =
                std::collections::HashSet::with_capacity(entries.len());
            for entry in &entries {
                if !seen.insert(entry.id.as_str()) {
                    return Err(CatalogError::DuplicateId);
                }
            }
        }
        Ok(PluginCatalog { entries })
    }

    /// Every entry in the order it was given.
    pub fn entries(&self) -> &[CatalogEntry] {
        &self.entries
    }

    /// Whether the catalog holds no entries.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// How many entries the catalog holds.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Filter the catalog by search text and, optionally, a category
    /// (the two combine with AND). A blank query keeps everything in the
    /// selected category. Matching is ASCII case-insensitive over the
    /// name, description and tags, and exact substring for non-ASCII text
    /// such as Chinese. Results are ordered by category order, then name,
    /// then id, so the grid is stable across frames.
    ///
    /// The query is bounded by [`MAX_QUERY_CHARS`]; control characters
    /// and overlong queries are refused with a [`CatalogError`].
    pub fn search_and_filter(
        &self,
        query: &str,
        category: Option<CatalogCategory>,
    ) -> Result<CatalogView, CatalogError> {
        let needle = validate_query(query)?;
        let mut matched: Vec<&CatalogEntry> = Vec::new();
        for entry in &self.entries {
            if let Some(wanted) = category {
                if entry.category != wanted {
                    continue;
                }
            }
            if entry_matches(entry, &needle) {
                matched.push(entry);
            }
        }
        matched.sort_by(|a, b| {
            a.category
                .order()
                .cmp(&b.category.order())
                .then_with(|| a.name.cmp(&b.name))
                .then_with(|| a.id.cmp(&b.id))
        });
        let entries: Vec<CatalogEntry> = matched.into_iter().cloned().collect();
        Ok(CatalogView { entries })
    }

    /// The number of entries in each category, in [`CatalogCategory::ALL`]
    /// order (including categories with no entries).
    pub fn counts_by_category(&self) -> Vec<(CatalogCategory, usize)> {
        CatalogCategory::ALL
            .iter()
            .map(|category| {
                let count = self
                    .entries
                    .iter()
                    .filter(|entry| entry.category == *category)
                    .count();
                (*category, count)
            })
            .collect()
    }

    /// The install state of the entry `id`, if the catalog holds it.
    pub fn install_state(&self, id: &str) -> Option<InstallState> {
        self.entries
            .iter()
            .find(|entry| entry.id.as_str() == id)
            .map(|entry| entry.install)
    }

    /// The install button of the entry `id`, if the catalog holds it. An
    /// unknown identifier yields `None`. The host runs the actual
    /// install through the existing plugin install flow; this module has
    /// no network and performs no install.
    pub fn button_state(&self, id: &str) -> Option<InstallButton> {
        self.install_state(id).map(InstallButton::from_state)
    }

    /// The grid shape at `width_px`: a single column below
    /// [`SINGLE_COLUMN_BELOW_PX`], a grid at or above it.
    pub fn layout(width_px: u32) -> CatalogLayout {
        if width_px < SINGLE_COLUMN_BELOW_PX {
            CatalogLayout::SingleColumn
        } else {
            CatalogLayout::Grid
        }
    }
}

/// Whether `entry` matches the already-lowercased needle over its name,
/// description or any tag. An empty needle matches every entry.
fn entry_matches(entry: &CatalogEntry, needle_lower: &str) -> bool {
    if needle_lower.is_empty() {
        return true;
    }
    if ascii_lowercase(&entry.name).contains(needle_lower) {
        return true;
    }
    if ascii_lowercase(&entry.description).contains(needle_lower) {
        return true;
    }
    entry
        .tags
        .iter()
        .any(|tag| ascii_lowercase(tag).contains(needle_lower))
}

/// Validate a search query and return it trimmed and ASCII-lowercased for
/// matching, or a [`CatalogError`] when it is too long or has control
/// characters. A blank query becomes the empty needle, which matches all.
fn validate_query(query: &str) -> Result<String, CatalogError> {
    if query.chars().count() > MAX_QUERY_CHARS {
        return Err(CatalogError::QueryTooLong);
    }
    if query.chars().any(char::is_control) {
        return Err(CatalogError::QueryHasControl);
    }
    Ok(ascii_lowercase(query.trim()))
}

/// Lowercase the ASCII letters of `text`, leaving every other character
/// (including Chinese) unchanged. This gives ASCII case-insensitive
/// matching without disturbing non-ASCII text.
fn ascii_lowercase(text: &str) -> String {
    text.chars().map(|ch| ch.to_ascii_lowercase()).collect()
}

/// Why a catalog entry, the catalog or a query was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CatalogError {
    /// The plugin identifier is not a valid plugin name.
    InvalidId,
    /// The display name is empty, too long or carries control characters.
    InvalidName,
    /// The description is empty, too long or carries control characters.
    InvalidDescription,
    /// A tag is empty, too long or carries control characters.
    InvalidTag,
    /// The entry carries more than [`MAX_TAGS`] tags.
    TooManyTags,
    /// The icon key is empty, not ASCII, too long or carries control
    /// characters.
    InvalidIcon,
    /// The catalog was given more than [`MAX_ENTRIES`] entries.
    TooManyEntries,
    /// Two entries share one identifier.
    DuplicateId,
    /// The query is longer than [`MAX_QUERY_CHARS`] characters.
    QueryTooLong,
    /// The query carries control characters.
    QueryHasControl,
}

impl CatalogError {
    /// A stable short code for logs and tests.
    pub fn code(self) -> &'static str {
        match self {
            CatalogError::InvalidId => "invalid_id",
            CatalogError::InvalidName => "invalid_name",
            CatalogError::InvalidDescription => "invalid_description",
            CatalogError::InvalidTag => "invalid_tag",
            CatalogError::TooManyTags => "too_many_tags",
            CatalogError::InvalidIcon => "invalid_icon",
            CatalogError::TooManyEntries => "too_many_entries",
            CatalogError::DuplicateId => "duplicate_id",
            CatalogError::QueryTooLong => "query_too_long",
            CatalogError::QueryHasControl => "query_has_control",
        }
    }
}

impl fmt::Display for CatalogError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let text = match self {
            CatalogError::InvalidId => "invalid plugin id",
            CatalogError::InvalidName => "invalid entry name",
            CatalogError::InvalidDescription => "invalid entry description",
            CatalogError::InvalidTag => "invalid entry tag",
            CatalogError::TooManyTags => "too many tags",
            CatalogError::InvalidIcon => "invalid icon key",
            CatalogError::TooManyEntries => "too many catalog entries",
            CatalogError::DuplicateId => "duplicate plugin id",
            CatalogError::QueryTooLong => "search query too long",
            CatalogError::QueryHasControl => "search query has control characters",
        };
        write!(f, "{text}")
    }
}

impl std::error::Error for CatalogError {}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(id: &str, name: &str, description: &str, category: CatalogCategory) -> CatalogEntry {
        CatalogEntry::new(
            id,
            name,
            description,
            category,
            Vec::new(),
            "generic",
            InstallState::NotInstalled,
        )
        .expect("valid sample entry")
    }

    fn taggy(
        id: &str,
        name: &str,
        description: &str,
        category: CatalogCategory,
        tags: &[&str],
    ) -> CatalogEntry {
        CatalogEntry::new(
            id,
            name,
            description,
            category,
            tags.iter().map(|tag| tag.to_string()).collect(),
            "generic",
            InstallState::NotInstalled,
        )
        .expect("valid sample entry")
    }

    #[test]
    fn category_ids_round_trip() {
        assert_eq!(CatalogCategory::ALL.len(), 6);
        for (index, category) in CatalogCategory::ALL.into_iter().enumerate() {
            assert_eq!(CatalogCategory::parse(category.id()), Some(category));
            assert!(!category.id().is_empty());
            assert!(!category.label().is_empty());
            assert!(category.i18n_key().starts_with("plugin_catalog."));
            assert_eq!(category.order(), index);
        }
        assert_eq!(CatalogCategory::parse("nope"), None);
    }

    #[test]
    fn entry_validation_rejects_bad_fields() {
        let cat = CatalogCategory::Utilities;
        assert_eq!(
            CatalogEntry::new("Bad-Id", "Name", "desc", cat, Vec::new(), "icon", InstallState::NotInstalled)
                .unwrap_err()
                .code(),
            "invalid_id"
        );
        assert_eq!(
            CatalogEntry::new("good", "", "desc", cat, Vec::new(), "icon", InstallState::NotInstalled)
                .unwrap_err()
                .code(),
            "invalid_name"
        );
        let long_desc = "x".repeat(MAX_DESCRIPTION_CHARS + 1);
        assert_eq!(
            CatalogEntry::new("good", "Name", &long_desc, cat, Vec::new(), "icon", InstallState::NotInstalled)
                .unwrap_err()
                .code(),
            "invalid_description"
        );
        let many_tags: Vec<String> = (0..=MAX_TAGS).map(|_| "tag".to_string()).collect();
        assert_eq!(
            CatalogEntry::new("good", "Name", "desc", cat, many_tags, "icon", InstallState::NotInstalled)
                .unwrap_err()
                .code(),
            "too_many_tags"
        );
        let long_tag = "t".repeat(MAX_TAG_CHARS + 1);
        assert_eq!(
            CatalogEntry::new("good", "Name", "desc", cat, vec![long_tag], "icon", InstallState::NotInstalled)
                .unwrap_err()
                .code(),
            "invalid_tag"
        );
        assert_eq!(
            CatalogEntry::new("good", "Name", "desc", cat, Vec::new(), "", InstallState::NotInstalled)
                .unwrap_err()
                .code(),
            "invalid_icon"
        );
        // A well-formed entry still builds.
        assert!(sample("good", "Name", "desc", cat).id() == "good");
    }

    #[test]
    fn duplicate_id_is_refused() {
        let entries = vec![
            sample("dup", "One", "first", CatalogCategory::Text),
            sample("dup", "Two", "second", CatalogCategory::Text),
        ];
        assert_eq!(
            PluginCatalog::build(entries).unwrap_err().code(),
            "duplicate_id"
        );
    }

    #[test]
    fn entry_bound_is_refused() {
        let entries: Vec<CatalogEntry> = (0..=MAX_ENTRIES)
            .map(|i| {
                sample(
                    &format!("p{i}"),
                    "Name",
                    "desc",
                    CatalogCategory::Utilities,
                )
            })
            .collect();
        assert_eq!(entries.len(), MAX_ENTRIES + 1);
        assert_eq!(
            PluginCatalog::build(entries).unwrap_err().code(),
            "too_many_entries"
        );
    }

    #[test]
    fn filter_by_category_only() {
        let catalog = PluginCatalog::build(vec![
            sample("lay-one", "Grid", "page", CatalogCategory::Layout),
            sample("exp-one", "SVG", "output", CatalogCategory::Export),
            sample("lay-two", "Margins", "page", CatalogCategory::Layout),
        ])
        .expect("build");
        let view = catalog
            .search_and_filter("", Some(CatalogCategory::Layout))
            .expect("filter");
        let ids: Vec<&str> = view.entries().iter().map(|entry| entry.id()).collect();
        assert_eq!(ids, vec!["lay-one", "lay-two"]);
        let empty = catalog
            .search_and_filter("", Some(CatalogCategory::Qr))
            .expect("filter");
        assert!(empty.is_empty());
    }

    #[test]
    fn search_matches_ascii_case_chinese_and_tags() {
        let catalog = PluginCatalog::build(vec![
            sample("contour", "Contour Tool", "trace edges", CatalogCategory::Imaging),
            sample("outline", "轮廓工具", "沿路径生成", CatalogCategory::Layout),
            taggy("scan", "Scan", "read codes", CatalogCategory::Qr, &["barcode", "qr"]),
        ])
        .expect("build");

        let ascii = catalog.search_and_filter("contour", None).expect("search");
        assert_eq!(ascii.entries()[0].id(), "contour");
        let upper = catalog.search_and_filter("CONTOUR", None).expect("search");
        assert_eq!(upper.entries()[0].id(), "contour");

        let chinese = catalog.search_and_filter("轮廓", None).expect("search");
        assert_eq!(chinese.entries().len(), 1);
        assert_eq!(chinese.entries()[0].id(), "outline");
        let partial = catalog.search_and_filter("路径", None).expect("search");
        assert_eq!(partial.entries()[0].id(), "outline");

        let by_tag = catalog.search_and_filter("barcode", None).expect("search");
        assert_eq!(by_tag.entries().len(), 1);
        assert_eq!(by_tag.entries()[0].id(), "scan");
    }

    #[test]
    fn combined_search_and_category() {
        let catalog = PluginCatalog::build(vec![
            sample("lay-qr", "QR Grid", "page qr", CatalogCategory::Layout),
            sample("exp-qr", "QR Export", "output qr", CatalogCategory::Export),
            sample("txt-qr", "QR Text", "text qr", CatalogCategory::Text),
        ])
        .expect("build");
        let view = catalog
            .search_and_filter("qr", Some(CatalogCategory::Export))
            .expect("filter");
        assert_eq!(view.entries().len(), 1);
        assert_eq!(view.entries()[0].id(), "exp-qr");
        // Search with no match under a category is empty.
        let none = catalog
            .search_and_filter("grid", Some(CatalogCategory::Export))
            .expect("filter");
        assert!(none.is_empty());
    }

    #[test]
    fn results_are_in_deterministic_order() {
        let catalog = PluginCatalog::build(vec![
            sample("zeta", "Alpha", "x", CatalogCategory::Export),
            sample("beta", "Beta", "x", CatalogCategory::Layout),
            sample("alpha", "Beta", "x", CatalogCategory::Layout),
            sample("gamma", "Gamma", "x", CatalogCategory::Qr),
        ])
        .expect("build");
        // Layout (order 0) before Export (1) before Qr (2); within Layout
        // the two "Beta" entries are ordered by id.
        let view = catalog.search_and_filter("", None).expect("all");
        let ids: Vec<&str> = view.entries().iter().map(|entry| entry.id()).collect();
        assert_eq!(ids, vec!["alpha", "beta", "zeta", "gamma"]);
    }

    #[test]
    fn empty_state_when_nothing_matches() {
        let catalog = PluginCatalog::build(vec![
            sample("a", "Alpha", "x", CatalogCategory::Text),
        ])
        .expect("build");
        let view = catalog
            .search_and_filter("nothing", None)
            .expect("search");
        assert!(view.is_empty());
        assert_eq!(view.len(), 0);
        assert!(view.entries().is_empty());
    }

    #[test]
    fn counts_by_category_reports_all() {
        let catalog = PluginCatalog::build(vec![
            sample("a", "A", "x", CatalogCategory::Layout),
            sample("b", "B", "x", CatalogCategory::Layout),
            sample("c", "C", "x", CatalogCategory::Qr),
        ])
        .expect("build");
        let counts = catalog.counts_by_category();
        let found = |cat: CatalogCategory| -> usize {
            counts
                .iter()
                .find(|pair| pair.0 == cat)
                .map(|pair| pair.1)
                .unwrap_or(0)
        };
        assert_eq!(counts.len(), CatalogCategory::ALL.len());
        assert_eq!(found(CatalogCategory::Layout), 2);
        assert_eq!(found(CatalogCategory::Qr), 1);
        assert_eq!(found(CatalogCategory::Text), 0);
    }

    #[test]
    fn install_state_and_button_state() {
        let catalog = PluginCatalog::build(vec![
            CatalogEntry::new(
                "ready",
                "Ready",
                "desc",
                CatalogCategory::Utilities,
                Vec::new(),
                "icon",
                InstallState::UpdateAvailable,
            )
            .expect("entry"),
            sample("fresh", "Fresh", "desc", CatalogCategory::Utilities),
        ])
        .expect("build");
        assert_eq!(
            catalog.install_state("ready"),
            Some(InstallState::UpdateAvailable)
        );
        assert_eq!(catalog.button_state("ready"), Some(InstallButton::Update));
        assert_eq!(catalog.button_state("fresh"), Some(InstallButton::Installable));
        assert_eq!(catalog.install_state("missing"), None);
        assert_eq!(catalog.button_state("missing"), None);
        assert_eq!(InstallButton::from_state(InstallState::Installed), InstallButton::Installed);
        assert_eq!(InstallButton::from_state(InstallState::Installed).code(), "installed");
    }

    #[test]
    fn query_bounds_and_control_chars_refused() {
        let catalog = PluginCatalog::build(vec![sample("a", "Alpha", "x", CatalogCategory::Text)])
            .expect("build");
        let too_long = "a".repeat(MAX_QUERY_CHARS + 1);
        assert_eq!(
            catalog.search_and_filter(&too_long, None).unwrap_err().code(),
            "query_too_long"
        );
        assert_eq!(
            catalog
                .search_and_filter("bad\u{7}query", None)
                .unwrap_err()
                .code(),
            "query_has_control"
        );
        // Blank and whitespace queries return everything.
        assert_eq!(catalog.search_and_filter("", None).expect("blank").len(), 1);
        assert_eq!(catalog.search_and_filter("   ", None).expect("spaces").len(), 1);
    }

    #[test]
    fn layout_threshold_is_deterministic() {
        assert_eq!(
            PluginCatalog::layout(SINGLE_COLUMN_BELOW_PX - 1),
            CatalogLayout::SingleColumn
        );
        assert_eq!(
            PluginCatalog::layout(SINGLE_COLUMN_BELOW_PX),
            CatalogLayout::Grid
        );
        assert_eq!(PluginCatalog::layout(0), CatalogLayout::SingleColumn);
        assert!(PluginCatalog::layout(320).is_single_column());
        assert!(!PluginCatalog::layout(1024).is_single_column());
    }

    #[test]
    fn error_codes_are_unique_and_display() {
        let errors = [
            CatalogError::InvalidId,
            CatalogError::InvalidName,
            CatalogError::InvalidDescription,
            CatalogError::InvalidTag,
            CatalogError::TooManyTags,
            CatalogError::InvalidIcon,
            CatalogError::TooManyEntries,
            CatalogError::DuplicateId,
            CatalogError::QueryTooLong,
            CatalogError::QueryHasControl,
        ];
        let mut codes: Vec<&str> = Vec::new();
        for error in errors {
            let code = error.code();
            assert!(!code.is_empty());
            assert!(!codes.contains(&code), "duplicate code {code}");
            codes.push(code);
            assert!(!error.to_string().is_empty());
        }
        assert_eq!(codes.len(), 10);
        let as_error: &dyn std::error::Error = &CatalogError::InvalidId;
        assert_eq!(as_error.to_string(), "invalid plugin id");
    }

    #[test]
    fn extreme_input_does_not_panic() {
        let cat = CatalogCategory::Utilities;
        // Over-long tag list and description are refused, not panicked on.
        let many_tags: Vec<String> = (0..1000).map(|i| format!("t{i}")).collect();
        assert!(CatalogEntry::new("ok", "Name", "desc", cat, many_tags, "icon", InstallState::NotInstalled).is_err());
        let huge_desc = "d".repeat(10_000);
        assert!(CatalogEntry::new("ok", "Name", &huge_desc, cat, Vec::new(), "icon", InstallState::NotInstalled).is_err());
        // Over-long and control-heavy queries are refused.
        let catalog = PluginCatalog::build(vec![sample("a", "Alpha", "x", cat)]).expect("build");
        let huge_query = "q".repeat(10_000);
        assert!(catalog.search_and_filter(&huge_query, None).is_err());
        let controls = "\u{1}\u{2}\u{3}\u{4}";
        assert!(catalog.search_and_filter(controls, None).is_err());
        // Layout at the extremes is deterministic.
        assert_eq!(PluginCatalog::layout(u32::MAX), CatalogLayout::Grid);
    }
}
