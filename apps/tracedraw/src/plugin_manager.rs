//! Plugin manager panel card model (E93).
//!
//! The assistant shows installed plugins in a manager panel that lists one
//! card per plugin: the plugin identifier, its display name and version,
//! whether it is enabled, the permissions it asks for and whether an update
//! is waiting. The host renders the cards; this module holds the card data,
//! the bounded list and the small decisions the panel needs (enable and
//! disable, uninstall availability, a permission summary and a text and
//! status filter).
//!
//! The module is pure logic and self-contained: no interface, no file system,
//! no environment, no clock, no threads and no network, so it compiles and
//! runs the same in the browser build. Every collection and every text is
//! bounded: at most [`MAX_PLUGINS`] rows, [`MAX_NAME_CHARS`] name characters,
//! [`MAX_VERSION_CHARS`] version characters, at most [`MAX_PERMISSIONS`]
//! permission entries per row and [`MAX_QUERY_CHARS`] query characters, all
//! cut on a character boundary. Nothing here panics on caller input.
//!
//! Identifiers are validated with
//! [`crate::assistant::plugin_manifest::valid_name`], so a row's `id` is the
//! same lower-case identifier a manifest carries. The permission summary is
//! built only from [`crate::assistant::plugin_manifest::Permission::name`]
//! and is therefore free of any secret; it is bounded to
//! [`MAX_SUMMARY_CHARS`] characters.
//!
//! See `docs/fangcun/e93-plugin-manager.md`.

#![allow(dead_code)]

use std::fmt;

use crate::assistant::plugin_manifest::{valid_name, Permission};

/// Most rows the manager keeps in its list.
pub const MAX_PLUGINS: usize = 256;

/// Longest accepted display name, in characters.
pub const MAX_NAME_CHARS: usize = 80;

/// Longest accepted version text, in characters.
pub const MAX_VERSION_CHARS: usize = 32;

/// Most permission entries one row may list. The manifest defines five
/// permissions, so a longer list repeats one and is refused.
pub const MAX_PERMISSIONS: usize = 5;

/// Longest accepted search query, in characters; longer text is cut on a
/// character boundary.
pub const MAX_QUERY_CHARS: usize = 64;

/// Longest permission summary, in characters.
pub const MAX_SUMMARY_CHARS: usize = 120;

/// The summary shown for a plugin that declares no permission.
pub const NO_PERMISSIONS: &str = "no permissions";

/// One plugin card in the manager panel.
///
/// `id` is the manifest identifier ([`valid_name`]); `name` and `version` are
/// bounded display text; `permissions` is the bounded, de-duplicated and
/// name-sorted permission list; `has_update` marks a waiting update.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PluginRow {
    pub id: String,
    pub name: String,
    pub version: String,
    pub enabled: bool,
    pub permissions: Vec<Permission>,
    pub has_update: bool,
}

impl PluginRow {
    /// Build a row. The values are not validated here on purpose: [`add`]
    /// checks the identifier and the bounds, so a caller may build a row for
    /// display or for a validation test and let the manager refuse a bad one.
    ///
    /// [`add`]: PluginManager::add
    pub fn new(
        id: impl Into<String>,
        name: impl Into<String>,
        version: impl Into<String>,
        enabled: bool,
        permissions: Vec<Permission>,
        has_update: bool,
    ) -> Self {
        PluginRow {
            id: id.into(),
            name: name.into(),
            version: version.into(),
            enabled,
            permissions,
            has_update,
        }
    }
}

/// The status filter the panel offers next to the search box.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ManagerFilter {
    /// Every installed plugin.
    All,
    /// Only enabled plugins.
    Enabled,
    /// Only disabled plugins.
    Disabled,
    /// Only plugins with a waiting update.
    UpdateAvailable,
}

impl ManagerFilter {
    /// Every filter, in the order the panel shows them.
    pub const ALL: [ManagerFilter; 4] = [
        ManagerFilter::All,
        ManagerFilter::Enabled,
        ManagerFilter::Disabled,
        ManagerFilter::UpdateAvailable,
    ];

    /// Whether `row` passes this filter.
    fn accepts(self, row: &PluginRow) -> bool {
        match self {
            ManagerFilter::All => true,
            ManagerFilter::Enabled => row.enabled,
            ManagerFilter::Disabled => !row.enabled,
            ManagerFilter::UpdateAvailable => row.has_update,
        }
    }
}

/// Counts shown in the panel header.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ManagerCounts {
    pub total: usize,
    pub enabled: usize,
    pub disabled: usize,
    pub update_available: usize,
}

/// A reason an operation on the manager is refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ManagerError {
    /// The identifier is not a valid plugin name.
    InvalidId,
    /// The display name is empty.
    EmptyName,
    /// The display name exceeds [`MAX_NAME_CHARS`] characters.
    NameTooLong,
    /// The version text is empty.
    EmptyVersion,
    /// The version text exceeds [`MAX_VERSION_CHARS`] characters.
    VersionTooLong,
    /// The row lists more than [`MAX_PERMISSIONS`] permission entries.
    TooManyPermissions,
    /// A plugin with the same identifier is already present.
    DuplicateId,
    /// The list already holds [`MAX_PLUGINS`] rows.
    Full,
}

impl ManagerError {
    /// A stable short code for logs and tests.
    pub fn code(self) -> &'static str {
        match self {
            ManagerError::InvalidId => "invalid_id",
            ManagerError::EmptyName => "empty_name",
            ManagerError::NameTooLong => "name_too_long",
            ManagerError::EmptyVersion => "empty_version",
            ManagerError::VersionTooLong => "version_too_long",
            ManagerError::TooManyPermissions => "too_many_permissions",
            ManagerError::DuplicateId => "duplicate_id",
            ManagerError::Full => "full",
        }
    }
}

impl fmt::Display for ManagerError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let text = match self {
            ManagerError::InvalidId => "the plugin id is not a valid name",
            ManagerError::EmptyName => "the plugin name is empty",
            ManagerError::NameTooLong => "the plugin name is too long",
            ManagerError::EmptyVersion => "the plugin version is empty",
            ManagerError::VersionTooLong => "the plugin version is too long",
            ManagerError::TooManyPermissions => "the plugin lists too many permissions",
            ManagerError::DuplicateId => "a plugin with this id is already installed",
            ManagerError::Full => "the plugin list is full",
        };
        f.write_str(text)
    }
}

impl std::error::Error for ManagerError {}

/// The plugin manager panel model: a bounded list of rows plus the queries
/// the panel makes over it.
#[derive(Debug, Clone, Default)]
pub struct PluginManager {
    rows: Vec<PluginRow>,
}

impl PluginManager {
    /// An empty manager.
    pub fn new() -> Self {
        PluginManager::default()
    }

    /// Add a row.
    ///
    /// The identifier must be a valid plugin name, the name and version must
    /// be non-empty and within their bounds, the permission list may hold at
    /// most [`MAX_PERMISSIONS`] entries, the identifier must be unique and the
    /// list may hold at most [`MAX_PLUGINS`] rows. The stored permission list
    /// is de-duplicated and sorted by permission name. A refused row is not
    /// stored and leaves the list unchanged.
    pub fn add(&mut self, mut row: PluginRow) -> Result<(), ManagerError> {
        if !valid_name(&row.id) {
            return Err(ManagerError::InvalidId);
        }
        if row.name.is_empty() {
            return Err(ManagerError::EmptyName);
        }
        if row.name.chars().count() > MAX_NAME_CHARS {
            return Err(ManagerError::NameTooLong);
        }
        if row.version.is_empty() {
            return Err(ManagerError::EmptyVersion);
        }
        if row.version.chars().count() > MAX_VERSION_CHARS {
            return Err(ManagerError::VersionTooLong);
        }
        if row.permissions.len() > MAX_PERMISSIONS {
            return Err(ManagerError::TooManyPermissions);
        }
        if self.rows.iter().any(|existing| existing.id == row.id) {
            return Err(ManagerError::DuplicateId);
        }
        if self.rows.len() >= MAX_PLUGINS {
            return Err(ManagerError::Full);
        }
        let permissions = normalize_permissions(&row.permissions);
        row.permissions = permissions;
        self.rows.push(row);
        Ok(())
    }

    /// Remove the plugin with `id`. Returns whether a row was removed;
    /// removing an unknown id is a no-op.
    pub fn remove(&mut self, id: &str) -> bool {
        match self.rows.iter().position(|row| row.id == id) {
            Some(position) => {
                self.rows.remove(position);
                true
            }
            None => false,
        }
    }

    /// Whether the list holds no rows.
    pub fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }

    /// The header counts: total, enabled, disabled and update-available rows.
    pub fn counts(&self) -> ManagerCounts {
        let total = self.rows.len();
        let enabled = self.rows.iter().filter(|row| row.enabled).count();
        let update_available = self.rows.iter().filter(|row| row.has_update).count();
        ManagerCounts {
            total,
            enabled,
            disabled: total - enabled,
            update_available,
        }
    }

    /// Every row, in the panel's deterministic order, bounded to
    /// [`MAX_PLUGINS`].
    ///
    /// The order is enabled rows first, then by name, then by id. The result
    /// is a read-only view so the caller cannot change the manager through it.
    pub fn rows(&self) -> Vec<&PluginRow> {
        let mut ordered: Vec<&PluginRow> = self.rows.iter().collect();
        sort_rows(&mut ordered);
        ordered.truncate(MAX_PLUGINS);
        ordered
    }

    /// The rows matching `query` and `filter`, in the panel's deterministic
    /// order, bounded to [`MAX_PLUGINS`].
    ///
    /// The query is cut to [`MAX_QUERY_CHARS`] characters and matched against
    /// each row's display name, ASCII case-insensitively and by substring, so
    /// a Chinese fragment matches by substring too. An empty query matches
    /// every name.
    pub fn search(&self, query: &str, filter: ManagerFilter) -> Vec<&PluginRow> {
        let needle = ascii_lower(&clamp_chars(query, MAX_QUERY_CHARS));
        let mut ordered: Vec<&PluginRow> = self
            .rows
            .iter()
            .filter(|row| filter.accepts(*row))
            .filter(|row| needle.is_empty() || ascii_lower(&row.name).contains(needle.as_str()))
            .collect();
        sort_rows(&mut ordered);
        ordered.truncate(MAX_PLUGINS);
        ordered
    }

    /// Turn a plugin on or off. Returns whether the state changed; an unknown
    /// id or the already-current state is a no-op that returns `false`.
    pub fn set_enabled(&mut self, id: &str, enabled: bool) -> bool {
        match self.rows.iter_mut().find(|row| row.id == id) {
            Some(row) if row.enabled != enabled => {
                row.enabled = enabled;
                true
            }
            _ => false,
        }
    }

    /// Whether the plugin may be uninstalled now.
    ///
    /// A plugin has to be disabled before it is removed, so this is true only
    /// for a known, currently disabled plugin. An unknown id returns false.
    pub fn can_uninstall(&self, id: &str) -> bool {
        self.rows
            .iter()
            .find(|row| row.id == id)
            .is_some_and(|row| !row.enabled)
    }

    /// The bounded permission summary for the plugin with `id`, or `None` for
    /// an unknown id.
    ///
    /// The summary joins the permission names and is bounded to
    /// [`MAX_SUMMARY_CHARS`] characters. It is built only from the fixed
    /// permission names, so it never carries a secret.
    pub fn permission_summary(&self, id: &str) -> Option<String> {
        self.rows
            .iter()
            .find(|row| row.id == id)
            .map(|row| summarize_permissions(&row.permissions))
    }

    /// Whether the plugin with `id` has a waiting update. An unknown id
    /// returns false.
    pub fn update_available(&self, id: &str) -> bool {
        self.rows
            .iter()
            .find(|row| row.id == id)
            .is_some_and(|row| row.has_update)
    }
}

/// The permission names joined in the fixed name order, bounded to
/// [`MAX_SUMMARY_CHARS`] characters.
pub fn summarize_permissions(permissions: &[Permission]) -> String {
    if permissions.is_empty() {
        return NO_PERMISSIONS.to_string();
    }
    let mut summary = String::new();
    for permission in permissions {
        if !summary.is_empty() {
            summary.push_str(", ");
        }
        summary.push_str(permission.name());
    }
    clamp_chars(&summary, MAX_SUMMARY_CHARS)
}

/// De-duplicate and sort a permission list by permission name.
fn normalize_permissions(permissions: &[Permission]) -> Vec<Permission> {
    let mut unique: Vec<Permission> = Vec::new();
    for permission in permissions {
        if !unique.contains(permission) {
            unique.push(*permission);
        }
    }
    unique.sort_by_key(|permission| permission.name());
    unique
}

/// Sort rows into the panel order: enabled first, then name, then id.
fn sort_rows(rows: &mut [&PluginRow]) {
    rows.sort_by(|a, b| {
        b.enabled
            .cmp(&a.enabled)
            .then_with(|| a.name.cmp(&b.name))
            .then_with(|| a.id.cmp(&b.id))
    });
}

/// Keep the first `limit` characters of `text`, cut on a character boundary.
fn clamp_chars(text: &str, limit: usize) -> String {
    text.chars().take(limit).collect()
}

/// Lower-case the ASCII letters of `text`, leaving every other character as
/// it is, so a Chinese fragment still matches by substring.
fn ascii_lower(text: &str) -> String {
    text.chars().map(|ch| ch.to_ascii_lowercase()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(id: &str, name: &str, enabled: bool) -> PluginRow {
        PluginRow::new(id, name, "1.0.0", enabled, Vec::new(), false)
    }

    fn row_full(
        id: &str,
        name: &str,
        version: &str,
        enabled: bool,
        permissions: Vec<Permission>,
        has_update: bool,
    ) -> PluginRow {
        PluginRow::new(id, name, version, enabled, permissions, has_update)
    }

    #[test]
    fn add_validates_the_identifier() {
        let mut manager = PluginManager::new();
        assert_eq!(
            manager.add(row("Bad Name", "Bad", true)),
            Err(ManagerError::InvalidId)
        );
        assert_eq!(
            manager.add(row("", "Empty", true)),
            Err(ManagerError::InvalidId)
        );
        assert!(manager.is_empty());
        assert_eq!(manager.add(row("good-id", "Good", true)), Ok(()));
        assert_eq!(manager.counts().total, 1);
    }

    #[test]
    fn add_enforces_the_name_and_version_bounds() {
        let mut manager = PluginManager::new();
        assert_eq!(
            manager.add(row("empty-name", "", true)),
            Err(ManagerError::EmptyName)
        );
        let long_name = "n".repeat(MAX_NAME_CHARS + 1);
        assert_eq!(
            manager.add(row("long-name", &long_name, true)),
            Err(ManagerError::NameTooLong)
        );
        assert_eq!(
            manager.add(row_full("empty-version", "No Version", "", true, Vec::new(), false)),
            Err(ManagerError::EmptyVersion)
        );
        let long_version = "1".repeat(MAX_VERSION_CHARS + 1);
        assert_eq!(
            manager.add(row_full(
                "long-version",
                "Long Version",
                &long_version,
                true,
                Vec::new(),
                false
            )),
            Err(ManagerError::VersionTooLong)
        );
        // The boundary values are accepted.
        let exact_name = "n".repeat(MAX_NAME_CHARS);
        let exact_version = "1".repeat(MAX_VERSION_CHARS);
        assert_eq!(
            manager.add(row_full(
                "at-bound",
                &exact_name,
                &exact_version,
                true,
                Vec::new(),
                false
            )),
            Ok(())
        );
        assert_eq!(manager.counts().total, 1);
    }

    #[test]
    fn duplicate_ids_are_refused() {
        let mut manager = PluginManager::new();
        assert_eq!(manager.add(row("dup", "First", true)), Ok(()));
        assert_eq!(
            manager.add(row("dup", "Second", true)),
            Err(ManagerError::DuplicateId)
        );
        assert_eq!(manager.counts().total, 1);
    }

    #[test]
    fn too_many_permissions_are_refused_and_duplicates_are_collapsed() {
        let mut manager = PluginManager::new();
        let six = vec![
            Permission::LocalRead,
            Permission::LocalEdit,
            Permission::Paid,
            Permission::Outbound,
            Permission::WriteDisk,
            Permission::Paid,
        ];
        assert_eq!(
            manager.add(row_full("six-perms", "Six", "1.0.0", true, six, false)),
            Err(ManagerError::TooManyPermissions)
        );
        let with_dupes = vec![
            Permission::Paid,
            Permission::LocalRead,
            Permission::Paid,
            Permission::LocalRead,
        ];
        assert_eq!(
            manager.add(row_full(
                "dedup",
                "Dedup",
                "1.0.0",
                true,
                with_dupes,
                false
            )),
            Ok(())
        );
        let stored = manager.rows();
        assert_eq!(stored.len(), 1);
        if let Some(first) = stored.first() {
            assert_eq!(first.permissions.len(), 2);
            // Stored sorted by permission name: local_read before paid.
            assert_eq!(first.permissions.first(), Some(&Permission::LocalRead));
            assert_eq!(first.permissions.get(1), Some(&Permission::Paid));
        }
    }

    #[test]
    fn the_list_is_full_at_the_row_limit() {
        let mut manager = PluginManager::new();
        for index in 0..MAX_PLUGINS {
            let id = format!("plugin-{index}");
            assert_eq!(manager.add(row(&id, "Bulk", true)), Ok(()));
        }
        assert_eq!(manager.counts().total, MAX_PLUGINS);
        assert_eq!(manager.add(row("one-too-many", "Extra", true)), Err(ManagerError::Full));
    }

    #[test]
    fn search_is_ascii_case_insensitive_and_matches_chinese() {
        let mut manager = PluginManager::new();
        let _ = manager.add(row("render-pro", "Render Pro", true));
        let _ = manager.add(row_full(
            "chinese-name",
            "批量导出助手",
            "1.0.0",
            true,
            Vec::new(),
            false,
        ));
        // An identifier must be ASCII, so a Chinese id is refused.
        assert_eq!(
            manager.add(row("批量导出", "Batch Export", true)),
            Err(ManagerError::InvalidId)
        );
        // ASCII case-insensitive match.
        assert_eq!(manager.search("render", ManagerFilter::All).len(), 1);
        assert_eq!(manager.search("RENDER", ManagerFilter::All).len(), 1);
        assert_eq!(manager.search("Pro", ManagerFilter::All).len(), 1);
        // Chinese substring match on the display name.
        assert_eq!(manager.search("导出", ManagerFilter::All).len(), 1);
        // A query that matches nothing returns nothing.
        assert!(manager.search("nothing-here", ManagerFilter::All).is_empty());
        // An empty query matches every row.
        assert_eq!(manager.search("", ManagerFilter::All).len(), 2);
    }

    #[test]
    fn the_status_filters_select_the_right_rows() {
        let mut manager = PluginManager::new();
        let _ = manager.add(row("on", "Enabled One", true));
        let _ = manager.add(row("off", "Disabled One", false));
        let mut updating = row("up", "Updating One", true);
        updating.has_update = true;
        let _ = manager.add(updating);

        assert_eq!(manager.search("", ManagerFilter::All).len(), 3);
        assert_eq!(manager.search("", ManagerFilter::Enabled).len(), 2);
        assert_eq!(manager.search("", ManagerFilter::Disabled).len(), 1);
        assert_eq!(manager.search("", ManagerFilter::UpdateAvailable).len(), 1);
    }

    #[test]
    fn the_order_is_enabled_then_name_then_id() {
        let mut manager = PluginManager::new();
        let _ = manager.add(row("zeta", "Zeta", false));
        let _ = manager.add(row("alpha", "Alpha", true));
        let _ = manager.add(row("beta", "Alpha", true));
        let _ = manager.add(row("gamma", "Gamma", false));
        let ordered: Vec<&str> = manager.rows().iter().map(|r| r.id.as_str()).collect();
        // Enabled first (Alpha by id alpha, beta; then Alpha? names) then disabled.
        // Within the enabled group names are Alpha (alpha), Alpha (beta) and
        // Zeta would be disabled. Order: enabled Alpha name, id alpha then beta;
        // then disabled Gamma and Zeta by name.
        assert_eq!(ordered, vec!["alpha", "beta", "gamma", "zeta"]);
    }

    #[test]
    fn counts_report_each_group() {
        let mut manager = PluginManager::new();
        assert_eq!(manager.counts(), ManagerCounts::default());
        let _ = manager.add(row("a", "A", true));
        let mut b = row("b", "B", false);
        b.has_update = true;
        let _ = manager.add(b);
        let counts = manager.counts();
        assert_eq!(counts.total, 2);
        assert_eq!(counts.enabled, 1);
        assert_eq!(counts.disabled, 1);
        assert_eq!(counts.update_available, 1);
    }

    #[test]
    fn enable_and_disable_report_changes_and_skip_no_ops() {
        let mut manager = PluginManager::new();
        let _ = manager.add(row("toggle", "Toggle", false));
        assert!(manager.set_enabled("toggle", true));
        // Setting the same value again is a no-op.
        assert!(!manager.set_enabled("toggle", true));
        assert!(manager.set_enabled("toggle", false));
        assert!(!manager.set_enabled("toggle", false));
        // An unknown id is a no-op.
        assert!(!manager.set_enabled("missing", true));
    }

    #[test]
    fn uninstall_needs_a_known_disabled_plugin() {
        let mut manager = PluginManager::new();
        let _ = manager.add(row("busy", "Busy", true));
        let _ = manager.add(row("idle", "Idle", false));
        // Enabled plugins cannot be uninstalled yet.
        assert!(!manager.can_uninstall("busy"));
        assert!(manager.can_uninstall("idle"));
        assert!(!manager.can_uninstall("missing"));
        // Disable and the plugin becomes removable.
        assert!(manager.set_enabled("busy", false));
        assert!(manager.can_uninstall("busy"));
        // Removing clears the row and frees the id.
        assert!(manager.remove("idle"));
        assert!(!manager.remove("idle"));
        assert!(!manager.can_uninstall("idle"));
    }

    #[test]
    fn permission_summary_is_bounded_and_secret_free() {
        let mut manager = PluginManager::new();
        let _ = manager.add(row_full(
            "with-perms",
            "With Perms",
            "1.0.0",
            true,
            vec![
                Permission::WriteDisk,
                Permission::LocalRead,
                Permission::Paid,
            ],
            false,
        ));
        let _ = manager.add(row("none", "None", true));
        // Stored sorted by name: local_read, paid, write_disk.
        let summary = manager.permission_summary("with-perms");
        assert_eq!(
            summary.as_deref(),
            Some("local_read, paid, write_disk")
        );
        assert_eq!(manager.permission_summary("none").as_deref(), Some(NO_PERMISSIONS));
        assert_eq!(manager.permission_summary("missing"), None);
        // The summary never carries a secret marker.
        let text = manager.permission_summary("with-perms").unwrap_or_default();
        assert!(text.len() <= MAX_SUMMARY_CHARS);
        assert!(!text.contains("secret"));
        assert!(!text.contains("token"));
    }

    #[test]
    fn update_available_reflects_the_row_flag() {
        let mut manager = PluginManager::new();
        let mut updating = row("up", "Up", true);
        updating.has_update = true;
        let _ = manager.add(updating);
        let _ = manager.add(row("down", "Down", true));
        assert!(manager.update_available("up"));
        assert!(!manager.update_available("down"));
        assert!(!manager.update_available("missing"));
    }

    #[test]
    fn an_empty_manager_reports_empty() {
        let manager = PluginManager::new();
        assert!(manager.is_empty());
        assert_eq!(manager.counts().total, 0);
        assert!(manager.rows().is_empty());
        assert!(manager.search("", ManagerFilter::All).is_empty());
        assert_eq!(manager.permission_summary("whatever"), None);
        assert!(!manager.can_uninstall("whatever"));
    }

    #[test]
    fn query_bounds_and_control_characters_are_safe() {
        let mut manager = PluginManager::new();
        // A long name lets a long query still match on its clamped prefix.
        let long_name = "a".repeat(MAX_NAME_CHARS);
        let _ = manager.add(row("long", &long_name, true));
        // A query longer than the bound is cut to MAX_QUERY_CHARS and the
        // clamped prefix still matches the long name.
        let long_query = "a".repeat(MAX_QUERY_CHARS + 40);
        assert_eq!(manager.search(&long_query, ManagerFilter::All).len(), 1);
        // Control characters in a query do not panic and simply do not match.
        let control = "tar\u{0000}get\n\u{0007}";
        let _ = manager.search(control, ManagerFilter::All);
        // A multi-byte query is not split in the middle of a character.
        let wide = "导".repeat(MAX_QUERY_CHARS + 10);
        let _ = manager.search(&wide, ManagerFilter::All);
    }

    #[test]
    fn extreme_inputs_never_panic() {
        let mut manager = PluginManager::new();
        // Huge but valid display text is refused, not stored, and does not panic.
        let huge = "x".repeat(10_000);
        assert!(manager.add(row("huge", &huge, true)).is_err());
        assert!(manager.add(row("huge", &huge, true)).is_err());
        assert!(manager.is_empty());
        // A huge permission slice is refused without touching the list.
        let many = vec![Permission::Paid; MAX_PERMISSIONS + 50];
        assert_eq!(
            manager.add(row_full("many", "Many", "1.0.0", true, many, false)),
            Err(ManagerError::TooManyPermissions)
        );
        // Empty and whitespace queries are fine on an empty manager.
        let _ = manager.search("", ManagerFilter::UpdateAvailable);
        let _ = manager.search("   ", ManagerFilter::Disabled);
    }

    #[test]
    fn error_codes_are_unique_snake_case_and_messages_are_english() {
        let errors = [
            ManagerError::InvalidId,
            ManagerError::EmptyName,
            ManagerError::NameTooLong,
            ManagerError::EmptyVersion,
            ManagerError::VersionTooLong,
            ManagerError::TooManyPermissions,
            ManagerError::DuplicateId,
            ManagerError::Full,
        ];
        let mut seen: Vec<&str> = Vec::new();
        for error in errors {
            let code = error.code();
            assert!(!code.is_empty());
            assert!(code.chars().all(|c| c.is_ascii_lowercase() || c == '_'));
            assert!(!seen.contains(&code), "duplicate code {code}");
            seen.push(code);
            let message = error.to_string();
            assert!(!message.is_empty());
            assert!(message.is_ascii());
            assert!(!message.contains('\u{2014}'));
        }
        assert_eq!(seen.len(), 8);
        // The Error trait is implemented.
        let boxed: Box<dyn std::error::Error> = Box::new(ManagerError::Full);
        assert!(!boxed.to_string().is_empty());
    }

    #[test]
    fn filters_and_the_row_order_are_stable() {
        // Sanity check on ManagerFilter::ALL order and ids.
        assert_eq!(
            ManagerFilter::ALL,
            [
                ManagerFilter::All,
                ManagerFilter::Enabled,
                ManagerFilter::Disabled,
                ManagerFilter::UpdateAvailable,
            ]
        );
        let mut manager = PluginManager::new();
        let _ = manager.add(row("b", "Beta", true));
        let _ = manager.add(row("a", "Beta", true));
        let ordered: Vec<&str> = manager.rows().iter().map(|r| r.id.as_str()).collect();
        // Same name, ordered by id.
        assert_eq!(ordered, vec!["a", "b"]);
    }
}
