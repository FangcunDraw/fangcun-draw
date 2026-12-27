// This is a Draft module not yet drawn by any menu; the interface wiring
// comes in a later change, so nothing in the crate reads it yet.
#![allow(dead_code)]

//! The unified right-click context menu model (E99, issue #316).
//!
//! This module describes a menu as pure data and pure logic: the rows of
//! a pop-up menu with their icon key, right-aligned shortcut text, group
//! separators, danger styling, disabled rows with a fixed reason, submenu
//! arrows, bounded scrolling segments for long menus, and a keyboard
//! navigation state machine (Up, Down, Enter, Esc, Left, Right).
//!
//! There is no interface here and no rendering: a canvas, layer or
//! history panel builds a [`MenuModel`], draws it, and feeds keys to a
//! [`MenuState`]. The module never touches the file system, the clock,
//! the environment, processes, threads or the network, so it builds for
//! the browser (wasm32) as it does for the desktop. Nothing here panics
//! on bad input: a bad row comes back as a typed [`MenuError`].
//!
//! Links, shortcuts and ids are bounded and refused when they carry
//! control characters. The canonical order keeps the caller's order
//! within a group, puts a separator between groups, and moves every
//! danger row to one final group so that a destructive action is always
//! drawn last, away from the rows people reach for by habit.

use std::collections::HashSet;
use std::fmt;

/// Longest accepted menu item id, in characters.
pub const MAX_ID_CHARS: usize = 64;

/// Longest accepted menu label, in characters. Labels are ASCII or
/// Chinese (or any other script); the count is in characters, not bytes.
pub const MAX_LABEL_CHARS: usize = 120;

/// Longest accepted shortcut text, in characters (for example `Ctrl+C`).
pub const MAX_SHORTCUT_CHARS: usize = 32;

/// Longest accepted icon key, in characters.
pub const MAX_ICON_CHARS: usize = 48;

/// Most rows a single scrolling segment shows before the menu scrolls.
pub const MAX_VISIBLE_ITEMS: usize = 12;

/// Most rows one menu may hold in total.
pub const MAX_ITEMS: usize = 256;

/// Why a row cannot run. The codes are stable and meant for logs and
/// tests; the text is a short English sentence for a hover tip.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DisabledReason {
    /// The command needs a selection and nothing is selected.
    SelectionRequired,
    /// The object is locked and cannot be changed.
    Locked,
    /// The document is read-only.
    ReadOnly,
    /// There is nothing on the clipboard to paste.
    EmptyClipboard,
    /// There is nothing to undo.
    NothingToUndo,
}

impl DisabledReason {
    /// Every reason, in documentation order.
    pub const ALL: [DisabledReason; 5] = [
        DisabledReason::SelectionRequired,
        DisabledReason::Locked,
        DisabledReason::ReadOnly,
        DisabledReason::EmptyClipboard,
        DisabledReason::NothingToUndo,
    ];

    /// A stable snake_case code for logs and tests.
    pub fn code(self) -> &'static str {
        match self {
            DisabledReason::SelectionRequired => "selection_required",
            DisabledReason::Locked => "locked",
            DisabledReason::ReadOnly => "read_only",
            DisabledReason::EmptyClipboard => "empty_clipboard",
            DisabledReason::NothingToUndo => "nothing_to_undo",
        }
    }

    /// A fixed English sentence for a disabled row's hover tip.
    pub fn message(self) -> &'static str {
        match self {
            DisabledReason::SelectionRequired => "Select something first",
            DisabledReason::Locked => "This object is locked",
            DisabledReason::ReadOnly => "The document is read-only",
            DisabledReason::EmptyClipboard => "The clipboard is empty",
            DisabledReason::NothingToUndo => "There is nothing to undo",
        }
    }
}

impl fmt::Display for DisabledReason {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.message())
    }
}

/// Why a row or a whole menu was refused. Each variant carries a stable
/// snake_case code; the messages are fixed and never echo the offending
/// input.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MenuError {
    /// The id is empty or only whitespace.
    EmptyId,
    /// The id is longer than [`MAX_ID_CHARS`].
    IdTooLong,
    /// The id holds a control character.
    InvalidId,
    /// The label is empty or only whitespace.
    EmptyLabel,
    /// The label is longer than [`MAX_LABEL_CHARS`].
    LabelTooLong,
    /// The label holds a control character.
    InvalidLabel,
    /// The icon key is longer than [`MAX_ICON_CHARS`].
    IconTooLong,
    /// The icon key is empty or holds a control character.
    InvalidIcon,
    /// The shortcut is longer than [`MAX_SHORTCUT_CHARS`].
    ShortcutTooLong,
    /// The shortcut is empty or holds a control character.
    InvalidShortcut,
    /// A disabled row has no reason.
    MissingDisabledReason,
    /// An enabled row carries a disabled reason.
    UnexpectedDisabledReason,
    /// The submenu id is longer than [`MAX_ID_CHARS`].
    SubmenuIdTooLong,
    /// The submenu id is empty or holds a control character.
    InvalidSubmenuId,
    /// A submenu id is set on a row that is not a submenu.
    UnusedSubmenuId,
    /// Two rows share an id.
    DuplicateId,
    /// The menu holds more than [`MAX_ITEMS`] rows.
    TooManyItems,
}

impl MenuError {
    /// A stable snake_case code for logs and tests.
    pub fn code(&self) -> &'static str {
        match self {
            MenuError::EmptyId => "empty_id",
            MenuError::IdTooLong => "id_too_long",
            MenuError::InvalidId => "invalid_id",
            MenuError::EmptyLabel => "empty_label",
            MenuError::LabelTooLong => "label_too_long",
            MenuError::InvalidLabel => "invalid_label",
            MenuError::IconTooLong => "icon_too_long",
            MenuError::InvalidIcon => "invalid_icon",
            MenuError::ShortcutTooLong => "shortcut_too_long",
            MenuError::InvalidShortcut => "invalid_shortcut",
            MenuError::MissingDisabledReason => "missing_disabled_reason",
            MenuError::UnexpectedDisabledReason => "unexpected_disabled_reason",
            MenuError::SubmenuIdTooLong => "submenu_id_too_long",
            MenuError::InvalidSubmenuId => "invalid_submenu_id",
            MenuError::UnusedSubmenuId => "unused_submenu_id",
            MenuError::DuplicateId => "duplicate_id",
            MenuError::TooManyItems => "too_many_items",
        }
    }
}

impl fmt::Display for MenuError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let text = match self {
            MenuError::EmptyId => "menu item id must not be empty",
            MenuError::IdTooLong => "menu item id is too long",
            MenuError::InvalidId => "menu item id contains control characters",
            MenuError::EmptyLabel => "menu item label must not be empty",
            MenuError::LabelTooLong => "menu item label is too long",
            MenuError::InvalidLabel => "menu item label contains control characters",
            MenuError::IconTooLong => "menu item icon key is too long",
            MenuError::InvalidIcon => "menu item icon key is invalid",
            MenuError::ShortcutTooLong => "menu item shortcut is too long",
            MenuError::InvalidShortcut => "menu item shortcut is invalid",
            MenuError::MissingDisabledReason => "a disabled menu item needs a reason",
            MenuError::UnexpectedDisabledReason => {
                "an enabled menu item must not carry a disabled reason"
            }
            MenuError::SubmenuIdTooLong => "submenu id is too long",
            MenuError::InvalidSubmenuId => "submenu id is invalid",
            MenuError::UnusedSubmenuId => "a submenu id is set on an item that is not a submenu",
            MenuError::DuplicateId => "duplicate menu item id",
            MenuError::TooManyItems => "too many menu items",
        };
        f.write_str(text)
    }
}

impl std::error::Error for MenuError {}

/// One row of a menu.
///
/// The fields are private so the invariants (a disabled row always has a
/// reason, an enabled row never does, a submenu id only on a submenu row)
/// hold for every row a [`MenuModel`] accepts. Build one with [`MenuItem::new`]
/// and the chainable setters.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MenuItem {
    id: String,
    label: String,
    icon: Option<String>,
    shortcut: Option<String>,
    danger: bool,
    enabled: bool,
    reason: Option<DisabledReason>,
    submenu: bool,
    submenu_id: Option<String>,
}

impl MenuItem {
    /// A plain enabled row with a stable `id` and a `label`. Every field
    /// is set here so no later change can leave one unset.
    pub fn new(id: impl Into<String>, label: impl Into<String>) -> MenuItem {
        MenuItem {
            id: id.into(),
            label: label.into(),
            icon: None,
            shortcut: None,
            danger: false,
            enabled: true,
            reason: None,
            submenu: false,
            submenu_id: None,
        }
    }

    /// The icon key drawn in the row's gutter.
    pub fn with_icon(mut self, icon: impl Into<String>) -> MenuItem {
        self.icon = Some(icon.into());
        self
    }

    /// The right-aligned shortcut text, for example `Ctrl+C`.
    pub fn with_shortcut(mut self, shortcut: impl Into<String>) -> MenuItem {
        self.shortcut = Some(shortcut.into());
        self
    }

    /// A danger (destructive) row, moved to the last group.
    pub fn as_danger(mut self) -> MenuItem {
        self.danger = true;
        self
    }

    /// A greyed row that cannot run, with the fixed reason it cannot.
    pub fn disabled(mut self, reason: DisabledReason) -> MenuItem {
        self.enabled = false;
        self.reason = Some(reason);
        self
    }

    /// A row that opens a submenu identified by `submenu_id`.
    pub fn as_submenu(mut self, submenu_id: impl Into<String>) -> MenuItem {
        self.submenu = true;
        self.submenu_id = Some(submenu_id.into());
        self
    }

    /// The stable id.
    pub fn id(&self) -> &str {
        &self.id
    }

    /// The displayed label.
    pub fn label(&self) -> &str {
        &self.label
    }

    /// The icon key, when the row has one.
    pub fn icon(&self) -> Option<&str> {
        self.icon.as_deref()
    }

    /// The shortcut text, when the row has one.
    pub fn shortcut(&self) -> Option<&str> {
        self.shortcut.as_deref()
    }

    /// Whether the row is a danger (destructive) row.
    pub fn is_danger(&self) -> bool {
        self.danger
    }

    /// Whether the row can run.
    pub fn is_enabled(&self) -> bool {
        self.enabled
    }

    /// The reason the row cannot run, for a disabled row.
    pub fn disabled_reason(&self) -> Option<DisabledReason> {
        self.reason
    }

    /// Whether the row opens a submenu.
    pub fn is_submenu(&self) -> bool {
        self.submenu
    }

    /// The submenu id, when the row is a submenu with a target.
    pub fn submenu_id(&self) -> Option<&str> {
        self.submenu_id.as_deref()
    }

    /// Check every bounded field and the enabled/reason rule.
    fn validate(&self) -> Result<(), MenuError> {
        if self.id.trim().is_empty() {
            return Err(MenuError::EmptyId);
        }
        if self.id.chars().count() > MAX_ID_CHARS {
            return Err(MenuError::IdTooLong);
        }
        if self.id.chars().any(char::is_control) {
            return Err(MenuError::InvalidId);
        }
        if self.label.trim().is_empty() {
            return Err(MenuError::EmptyLabel);
        }
        if self.label.chars().count() > MAX_LABEL_CHARS {
            return Err(MenuError::LabelTooLong);
        }
        if self.label.chars().any(char::is_control) {
            return Err(MenuError::InvalidLabel);
        }
        if let Some(icon) = &self.icon {
            if icon.trim().is_empty() || icon.chars().any(char::is_control) {
                return Err(MenuError::InvalidIcon);
            }
            if icon.chars().count() > MAX_ICON_CHARS {
                return Err(MenuError::IconTooLong);
            }
        }
        if let Some(shortcut) = &self.shortcut {
            if shortcut.trim().is_empty() || shortcut.chars().any(char::is_control) {
                return Err(MenuError::InvalidShortcut);
            }
            if shortcut.chars().count() > MAX_SHORTCUT_CHARS {
                return Err(MenuError::ShortcutTooLong);
            }
        }
        if self.enabled {
            if self.reason.is_some() {
                return Err(MenuError::UnexpectedDisabledReason);
            }
        } else if self.reason.is_none() {
            return Err(MenuError::MissingDisabledReason);
        }
        if let Some(submenu_id) = &self.submenu_id {
            if !self.submenu {
                return Err(MenuError::UnusedSubmenuId);
            }
            if submenu_id.trim().is_empty() || submenu_id.chars().any(char::is_control) {
                return Err(MenuError::InvalidSubmenuId);
            }
            if submenu_id.chars().count() > MAX_ID_CHARS {
                return Err(MenuError::SubmenuIdTooLong);
            }
        }
        Ok(())
    }
}

/// The canonical, ordered menu built from the caller's rows.
///
/// Construction keeps the caller's order within each group, drops empty
/// groups so no separator is doubled, and moves every danger row into a
/// single final group in their original relative order. The menu is then
/// read through [`MenuModel::groups`], [`MenuModel::find`] and the flat
/// item order, and long menus are broken into bounded
/// [`MenuModel::scrolling`] segments.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MenuModel {
    groups: Vec<Vec<MenuItem>>,
}

impl MenuModel {
    /// Build a menu from a single group of rows.
    pub fn new(items: Vec<MenuItem>) -> Result<MenuModel, MenuError> {
        MenuModel::with_groups(vec![items])
    }

    /// Build a menu from several groups of rows. A separator is drawn
    /// between groups. Each row is validated and ids must be unique
    /// across all groups. Danger rows are pulled out of every group and
    /// gathered, in order, into one final group.
    pub fn with_groups(groups: Vec<Vec<MenuItem>>) -> Result<MenuModel, MenuError> {
        let total: usize = groups.iter().map(Vec::len).sum();
        if total > MAX_ITEMS {
            return Err(MenuError::TooManyItems);
        }
        let mut seen: HashSet<String> = HashSet::new();
        for group in &groups {
            for item in group {
                item.validate()?;
                if !seen.insert(item.id.clone()) {
                    return Err(MenuError::DuplicateId);
                }
            }
        }
        let mut kept_groups: Vec<Vec<MenuItem>> = Vec::new();
        let mut danger_rows: Vec<MenuItem> = Vec::new();
        for group in groups {
            let mut kept: Vec<MenuItem> = Vec::new();
            for item in group {
                if item.is_danger() {
                    danger_rows.push(item);
                } else {
                    kept.push(item);
                }
            }
            if !kept.is_empty() {
                kept_groups.push(kept);
            }
        }
        if !danger_rows.is_empty() {
            kept_groups.push(danger_rows);
        }
        Ok(MenuModel {
            groups: kept_groups,
        })
    }

    /// The canonical groups, in draw order.
    pub fn groups(&self) -> &[Vec<MenuItem>] {
        &self.groups
    }

    /// How many group separators the menu draws: one fewer than its
    /// groups.
    pub fn separators(&self) -> usize {
        self.groups.len().saturating_sub(1)
    }

    /// Every row in draw order, groups concatenated with the separators
    /// left out.
    pub fn items(&self) -> impl Iterator<Item = &MenuItem> {
        self.groups.iter().flat_map(|group| group.iter())
    }

    /// How many rows the menu holds across all groups.
    pub fn len(&self) -> usize {
        self.groups.iter().map(Vec::len).sum()
    }

    /// Whether the menu holds no rows.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// The row at a flat index in draw order, or `None` past the end.
    pub fn flat_item(&self, index: usize) -> Option<&MenuItem> {
        let mut remaining = index;
        for group in &self.groups {
            if remaining < group.len() {
                return group.get(remaining);
            }
            remaining -= group.len();
        }
        None
    }

    /// The row with the stable id `id`, if the menu has one.
    pub fn find(&self, id: &str) -> Option<&MenuItem> {
        self.items().find(|item| item.id == id)
    }

    /// Split the menu into bounded segments of at most
    /// [`MAX_VISIBLE_ITEMS`] rows. `selected` is a flat index in draw
    /// order; the returned [`Scrolling`] names the segment that holds it.
    pub fn scrolling(&self, selected: Option<usize>) -> Scrolling {
        let count = self.len();
        let mut segments: Vec<MenuSegment> = Vec::new();
        let mut start = 0;
        while start < count {
            let end = (start + MAX_VISIBLE_ITEMS).min(count);
            segments.push(MenuSegment { start, end });
            start = end;
        }
        let selected_segment =
            selected.and_then(|index| segments.iter().position(|segment| segment.contains(index)));
        Scrolling {
            segments,
            selected_segment,
        }
    }
}

/// One bounded scrolling segment: rows `start` up to `end`, `end`
/// exclusive, over the flat draw order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MenuSegment {
    /// The flat index of the segment's first row.
    pub start: usize,
    /// The flat index just past the segment's last row.
    pub end: usize,
}

impl MenuSegment {
    /// How many rows the segment holds.
    pub fn len(&self) -> usize {
        self.end.saturating_sub(self.start)
    }

    /// Whether the segment holds no rows.
    pub fn is_empty(&self) -> bool {
        self.end <= self.start
    }

    /// Whether the flat index `index` falls in this segment.
    pub fn contains(&self, index: usize) -> bool {
        index >= self.start && index < self.end
    }
}

/// The result of splitting a menu into scrolling segments, along with
/// the segment that holds the selected row, if one was given.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Scrolling {
    segments: Vec<MenuSegment>,
    selected_segment: Option<usize>,
}

impl Scrolling {
    /// The segments, top to bottom.
    pub fn segments(&self) -> &[MenuSegment] {
        &self.segments
    }

    /// How many segments the menu is split into.
    pub fn len(&self) -> usize {
        self.segments.len()
    }

    /// Whether the menu has no segments (it is empty).
    pub fn is_empty(&self) -> bool {
        self.segments.is_empty()
    }

    /// The index of the segment that holds the selected row, when a
    /// selection inside the menu was given.
    pub fn selected_segment(&self) -> Option<usize> {
        self.selected_segment
    }

    /// The segment that holds the selected row, if any.
    pub fn selected(&self) -> Option<&MenuSegment> {
        self.selected_segment.and_then(|index| self.segments.get(index))
    }

    /// The index of the segment that holds the flat index `index`.
    pub fn segment_of(&self, index: usize) -> Option<usize> {
        self.segments
            .iter()
            .position(|segment| segment.contains(index))
    }
}

/// The keyboard navigation state machine of one open menu.
///
/// `selected` is a flat index in the model's draw order, and it never
/// points at a disabled row: Up and Down skip disabled rows and wrap
/// around. Disabled rows therefore cannot be focused by the keyboard;
/// their reason is shown only by hover. Right opens the selected row's
/// submenu and returns its id, Left closes an open submenu, Enter
/// returns the selected row's id only when it is enabled and not a
/// submenu, and Esc clears everything.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MenuState {
    open: bool,
    selected: Option<usize>,
    open_submenu: Option<String>,
}

impl MenuState {
    /// A closed menu with nothing selected.
    pub fn new() -> MenuState {
        MenuState::default()
    }

    /// Whether the menu is open.
    pub fn is_open(&self) -> bool {
        self.open
    }

    /// The selected flat index, always an enabled row when set.
    pub fn selected(&self) -> Option<usize> {
        self.selected
    }

    /// The id of the submenu that is open, if one is.
    pub fn open_submenu(&self) -> Option<&str> {
        self.open_submenu.as_deref()
    }

    /// Open the menu and select its first enabled row.
    pub fn open(&mut self, model: &MenuModel) {
        self.open = true;
        self.open_submenu = None;
        self.selected = MenuState::step(model, None, true);
    }

    /// Move to the next enabled row, skipping disabled rows and wrapping.
    /// Changing the highlighted row closes any open submenu.
    pub fn move_down(&mut self, model: &MenuModel) {
        if !self.open {
            return;
        }
        self.open_submenu = None;
        self.selected = MenuState::step(model, self.selected, true);
    }

    /// Move to the previous enabled row, skipping disabled rows and
    /// wrapping. Changing the highlighted row closes any open submenu.
    pub fn move_up(&mut self, model: &MenuModel) {
        if !self.open {
            return;
        }
        self.open_submenu = None;
        self.selected = MenuState::step(model, self.selected, false);
    }

    /// Open the selected row's submenu when it has one, returning its id.
    /// A submenu row without a target id opens nothing and returns `None`.
    pub fn move_right(&mut self, model: &MenuModel) -> Option<String> {
        if !self.open {
            return None;
        }
        let index = self.selected?;
        let row = model.flat_item(index)?;
        if row.is_submenu() {
            let id = row.submenu_id()?;
            let owned = id.to_string();
            self.open_submenu = Some(owned.clone());
            Some(owned)
        } else {
            None
        }
    }

    /// Close the open submenu, if any. Returns whether one was closed.
    pub fn move_left(&mut self) -> bool {
        if self.open_submenu.is_some() {
            self.open_submenu = None;
            true
        } else {
            false
        }
    }

    /// The id of the selected row, returned only when it is enabled and
    /// not a submenu. The state is left as it is; the caller closes the
    /// menu after it acts on the id.
    pub fn confirm(&self, model: &MenuModel) -> Option<String> {
        if !self.open {
            return None;
        }
        let index = self.selected?;
        let row = model.flat_item(index)?;
        if row.is_enabled() && !row.is_submenu() {
            Some(row.id().to_string())
        } else {
            None
        }
    }

    /// Close the menu, clearing the selection and any open submenu.
    pub fn close(&mut self) {
        self.open = false;
        self.selected = None;
        self.open_submenu = None;
    }

    /// Step from `from` (or from the ends when `None`) to the next
    /// enabled row in the given direction, wrapping, and checking at most
    /// one full loop so a menu with no enabled rows returns `None`
    /// instead of looping forever.
    fn step(model: &MenuModel, from: Option<usize>, forward: bool) -> Option<usize> {
        let count = model.len();
        if count == 0 {
            return None;
        }
        let mut index = match from {
            Some(current) => current.min(count - 1),
            None => {
                if forward {
                    count - 1
                } else {
                    0
                }
            }
        };
        for _ in 0..count {
            index = if forward {
                if index + 1 >= count {
                    0
                } else {
                    index + 1
                }
            } else if index == 0 {
                count - 1
            } else {
                index - 1
            };
            if model.flat_item(index).is_some_and(MenuItem::is_enabled) {
                return Some(index);
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(id: &str, label: &str) -> MenuItem {
        MenuItem::new(id, label)
    }

    fn ids(groups: &[Vec<MenuItem>]) -> Vec<Vec<String>> {
        groups
            .iter()
            .map(|group| group.iter().map(|item| item.id().to_string()).collect())
            .collect()
    }

    #[test]
    fn canonical_ordering_inserts_separators_and_moves_danger_last() {
        let model = MenuModel::with_groups(vec![
            vec![
                row("a", "Alpha"),
                row("b", "Beta").as_danger(),
                row("c", "Gamma"),
            ],
            vec![row("d", "Delta"), row("e", "Epsilon").as_danger()],
        ])
        .unwrap();
        let groups = model.groups();
        assert_eq!(groups.len(), 3);
        assert_eq!(ids(groups), vec![
            vec!["a".to_string(), "c".to_string()],
            vec!["d".to_string()],
            vec!["b".to_string(), "e".to_string()],
        ]);
        assert_eq!(model.separators(), 2);
        // The danger rows are the last group.
        let last = groups.last().unwrap();
        assert!(last.iter().all(MenuItem::is_danger));
        assert_eq!(model.len(), 5);
    }

    #[test]
    fn danger_relative_order_is_preserved() {
        let model = MenuModel::with_groups(vec![
            vec![
                row("danger-one", "One").as_danger(),
                row("normal", "Normal"),
                row("danger-two", "Two").as_danger(),
                row("danger-three", "Three").as_danger(),
            ],
        ])
        .unwrap();
        let groups = model.groups();
        let danger_ids: Vec<&str> = groups
            .last()
            .unwrap()
            .iter()
            .map(MenuItem::id)
            .collect();
        assert_eq!(danger_ids, vec!["danger-one", "danger-two", "danger-three"]);
        // A single-vec menu keeps the normal rows in caller order, then
        // puts the one danger group after a separator.
        assert_eq!(model.separators(), 1);
    }

    #[test]
    fn enabled_and_disabled_items_carry_reasons() {
        let ready = row("cut", "Cut").with_shortcut("Ctrl+X");
        assert!(ready.is_enabled());
        assert_eq!(ready.disabled_reason(), None);

        let grey = row("paste", "Paste").disabled(DisabledReason::EmptyClipboard);
        assert!(!grey.is_enabled());
        assert_eq!(grey.disabled_reason(), Some(DisabledReason::EmptyClipboard));

        // A disabled row without a reason is refused.
        let mut no_reason = row("undo", "Undo");
        no_reason.enabled = false;
        no_reason.reason = None;
        assert_eq!(
            MenuModel::new(vec![no_reason]).unwrap_err(),
            MenuError::MissingDisabledReason
        );

        // An enabled row that carries a reason is refused.
        let mut odd = row("redo", "Redo");
        odd.reason = Some(DisabledReason::NothingToUndo);
        assert_eq!(
            MenuModel::new(vec![odd]).unwrap_err(),
            MenuError::UnexpectedDisabledReason
        );
    }

    #[test]
    fn find_returns_the_item_by_id() {
        let model = MenuModel::new(vec![
            row("copy", "Copy"),
            row("paste", "Paste").disabled(DisabledReason::EmptyClipboard),
        ])
        .unwrap();
        assert_eq!(model.find("copy").map(MenuItem::id), Some("copy"));
        assert!(model.find("paste").is_some_and(|item| !item.is_enabled()));
        assert!(model.find("missing").is_none());
    }

    #[test]
    fn duplicate_ids_are_refused() {
        let err = MenuModel::with_groups(vec![
            vec![row("same", "One")],
            vec![row("same", "Two")],
        ])
        .unwrap_err();
        assert_eq!(err, MenuError::DuplicateId);
    }

    #[test]
    fn empty_control_and_oversized_fields_are_refused() {
        assert_eq!(
            MenuModel::new(vec![row("", "Label")]).unwrap_err(),
            MenuError::EmptyId
        );
        assert_eq!(
            MenuModel::new(vec![row("id", "   ")]).unwrap_err(),
            MenuError::EmptyLabel
        );
        assert_eq!(
            MenuModel::new(vec![row("id", "bad\u{7}label")]).unwrap_err(),
            MenuError::InvalidLabel
        );
        assert_eq!(
            MenuModel::new(vec![row("id", "x".repeat(MAX_LABEL_CHARS + 1).as_str())]).unwrap_err(),
            MenuError::LabelTooLong
        );
        assert_eq!(
            MenuModel::new(vec![row("x".repeat(MAX_ID_CHARS + 1).as_str(), "Label")]).unwrap_err(),
            MenuError::IdTooLong
        );
        assert_eq!(
            MenuModel::new(vec![row("id", "Label").with_shortcut("y".repeat(MAX_SHORTCUT_CHARS + 1).as_str())])
                .unwrap_err(),
            MenuError::ShortcutTooLong
        );
        assert_eq!(
            MenuModel::new(vec![row("id", "Label").with_icon("z".repeat(MAX_ICON_CHARS + 1).as_str())])
                .unwrap_err(),
            MenuError::IconTooLong
        );
        // A submenu id on a non-submenu row is refused.
        let mut stray = row("id", "Label");
        stray.submenu_id = Some("some.sub".to_string());
        assert_eq!(
            MenuModel::new(vec![stray]).unwrap_err(),
            MenuError::UnusedSubmenuId
        );
    }

    #[test]
    fn too_many_items_is_refused() {
        let rows: Vec<MenuItem> = (0..=MAX_ITEMS)
            .map(|i| row(&format!("row-{i}"), "Row"))
            .collect();
        assert_eq!(
            MenuModel::new(rows).unwrap_err(),
            MenuError::TooManyItems
        );
        // Exactly MAX_ITEMS is accepted.
        let exact: Vec<MenuItem> = (0..MAX_ITEMS)
            .map(|i| row(&format!("row-{i}"), "Row"))
            .collect();
        assert!(MenuModel::new(exact).is_ok());
    }

    #[test]
    fn scrolling_splits_long_menus_and_finds_the_selected_segment() {
        let rows: Vec<MenuItem> = (0..30)
            .map(|i| row(&format!("row-{i}"), "Row"))
            .collect();
        let model = MenuModel::new(rows).unwrap();
        let scrolling = model.scrolling(Some(25));
        assert_eq!(scrolling.len(), 3);
        let first = scrolling.segments()[0];
        assert_eq!((first.start, first.end), (0, MAX_VISIBLE_ITEMS));
        let last = scrolling.segments()[2];
        assert_eq!(last.start, 2 * MAX_VISIBLE_ITEMS);
        assert_eq!(last.end, 30);
        assert_eq!(scrolling.selected_segment(), Some(2));
        assert_eq!(scrolling.segment_of(0), Some(0));
        assert_eq!(scrolling.segment_of(MAX_VISIBLE_ITEMS), Some(1));
        // A selection past the end names no segment.
        assert_eq!(model.scrolling(Some(99)).selected_segment(), None);
    }

    #[test]
    fn move_up_and_down_skip_disabled_and_wrap() {
        let model = MenuModel::new(vec![
            row("first", "First"),
            row("locked", "Locked").disabled(DisabledReason::Locked),
            row("third", "Third"),
            row("fourth", "Fourth"),
        ])
        .unwrap();
        let mut state = MenuState::new();
        state.open(&model);
        assert_eq!(state.selected(), Some(0));
        state.move_down(&model);
        assert_eq!(state.selected(), Some(2)); // skips index 1 (locked)
        state.move_down(&model);
        assert_eq!(state.selected(), Some(3));
        state.move_down(&model);
        assert_eq!(state.selected(), Some(0)); // wraps
        state.move_up(&model);
        assert_eq!(state.selected(), Some(3)); // wraps backward
        state.move_up(&model);
        assert_eq!(state.selected(), Some(2));
    }

    #[test]
    fn move_right_returns_the_submenu_id() {
        let model = MenuModel::new(vec![
            row("more", "More").as_submenu("sub.more"),
            row("plain", "Plain"),
        ])
        .unwrap();
        let mut state = MenuState::new();
        state.open(&model);
        assert_eq!(state.selected(), Some(0));
        assert_eq!(state.move_right(&model), Some("sub.more".to_string()));
        assert_eq!(state.open_submenu(), Some("sub.more"));
        // A row that is not a submenu opens nothing.
        state.move_down(&model);
        assert_eq!(state.selected(), Some(1));
        assert_eq!(state.move_right(&model), None);
        assert_eq!(state.open_submenu(), None);
    }

    #[test]
    fn move_left_closes_the_submenu() {
        let model = MenuModel::new(vec![row("more", "More").as_submenu("sub.more")]).unwrap();
        let mut state = MenuState::new();
        state.open(&model);
        assert_eq!(state.move_right(&model), Some("sub.more".to_string()));
        assert!(state.move_left());
        assert_eq!(state.open_submenu(), None);
        // Nothing is open, so a second Left does nothing.
        assert!(!state.move_left());
    }

    #[test]
    fn confirm_rules_for_enabled_submenu_and_selected() {
        let model = MenuModel::new(vec![
            row("copy", "Copy"),
            row("more", "More").as_submenu("sub.more"),
            row("gone", "Gone").disabled(DisabledReason::SelectionRequired),
        ])
        .unwrap();
        let mut state = MenuState::new();
        // Closed menus confirm nothing.
        assert_eq!(state.confirm(&model), None);
        state.open(&model);
        assert_eq!(state.selected(), Some(0));
        assert_eq!(state.confirm(&model), Some("copy".to_string()));
        // A submenu row is not confirmed by Enter.
        state.move_down(&model);
        assert_eq!(state.selected(), Some(1));
        assert_eq!(state.confirm(&model), None);
        // The disabled row is never selected, so it is never confirmed.
        state.move_down(&model);
        assert_eq!(state.selected(), Some(0));
    }

    #[test]
    fn escape_closes_and_clears_state() {
        let model = MenuModel::new(vec![row("more", "More").as_submenu("sub.more")]).unwrap();
        let mut state = MenuState::new();
        state.open(&model);
        state.move_right(&model);
        assert!(state.is_open());
        assert!(state.open_submenu().is_some());
        state.close();
        assert!(!state.is_open());
        assert_eq!(state.selected(), None);
        assert_eq!(state.open_submenu(), None);
        // Movement while closed changes nothing.
        state.move_down(&model);
        assert_eq!(state.selected(), None);
    }

    #[test]
    fn error_codes_are_unique_and_display_is_fixed() {
        let errors = [
            MenuError::EmptyId,
            MenuError::IdTooLong,
            MenuError::InvalidId,
            MenuError::EmptyLabel,
            MenuError::LabelTooLong,
            MenuError::InvalidLabel,
            MenuError::IconTooLong,
            MenuError::InvalidIcon,
            MenuError::ShortcutTooLong,
            MenuError::InvalidShortcut,
            MenuError::MissingDisabledReason,
            MenuError::UnexpectedDisabledReason,
            MenuError::SubmenuIdTooLong,
            MenuError::InvalidSubmenuId,
            MenuError::UnusedSubmenuId,
            MenuError::DuplicateId,
            MenuError::TooManyItems,
        ];
        let mut codes: Vec<&str> = errors.iter().map(MenuError::code).collect();
        for code in &codes {
            assert!(!code.is_empty());
            assert!(code
                .chars()
                .all(|c| c.is_ascii_lowercase() || c == '_'));
        }
        codes.sort_unstable();
        codes.dedup();
        assert_eq!(codes.len(), errors.len());
        for err in &errors {
            assert!(!err.to_string().is_empty());
        }
        // MenuError is a standard error.
        let as_error: &dyn std::error::Error = &MenuError::EmptyLabel;
        assert!(!as_error.to_string().is_empty());

        // DisabledReason codes are stable, unique and non-empty too.
        let mut reason_codes: Vec<&str> =
            DisabledReason::ALL.iter().map(|reason| reason.code()).collect();
        reason_codes.sort_unstable();
        reason_codes.dedup();
        assert_eq!(reason_codes.len(), DisabledReason::ALL.len());
        for reason in DisabledReason::ALL {
            assert!(!reason.message().is_empty());
            assert_eq!(reason.to_string(), reason.message());
        }
    }

    #[test]
    fn extreme_inputs_do_not_panic() {
        // Empty menu: every operation is safe and quiet.
        let empty = MenuModel::new(Vec::new()).unwrap();
        assert!(empty.is_empty());
        assert_eq!(empty.separators(), 0);
        assert_eq!(empty.find("anything"), None);
        assert_eq!(empty.flat_item(0), None);
        assert_eq!(empty.scrolling(None).len(), 0);
        let mut state = MenuState::new();
        state.open(&empty);
        assert_eq!(state.selected(), None);
        state.move_down(&empty);
        assert_eq!(state.selected(), None);
        assert_eq!(state.confirm(&empty), None);
        assert_eq!(state.move_right(&empty), None);

        // A menu of only disabled rows never selects anything.
        let all_off = MenuModel::new(vec![
            row("a", "A").disabled(DisabledReason::ReadOnly),
            row("b", "B").disabled(DisabledReason::ReadOnly),
        ])
        .unwrap();
        let mut stuck = MenuState::new();
        stuck.open(&all_off);
        assert_eq!(stuck.selected(), None);
        stuck.move_up(&all_off);
        assert_eq!(stuck.selected(), None);

        // A submenu row without a target id opens nothing.
        let mut dangling = row("more", "More");
        dangling.submenu = true;
        dangling.submenu_id = None;
        let model = MenuModel::new(vec![dangling]).unwrap();
        let mut nav = MenuState::new();
        nav.open(&model);
        assert_eq!(nav.move_right(&model), None);

        // An oversized flat index finds no row and no segment.
        assert_eq!(model.flat_item(usize::MAX), None);
        assert_eq!(model.scrolling(Some(usize::MAX)).selected_segment(), None);
    }
}
