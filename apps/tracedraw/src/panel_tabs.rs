//! Right-side panel tab bar (E54, issue #271).
//!
//! The right side of the window can hold several panels (properties, layers,
//! and others) shown as a row of tabs. This module carries the rules behind
//! that row and nothing that draws it: the tab definitions, the selected tab,
//! switching, the overflow menu when the tabs are wider than the bar, whether a
//! tab may be closed or pinned, and the keyboard state machine that moves the
//! selection with Left and Right, activates with Enter and returns the focus
//! with Esc.
//!
//! Everything here is pure logic: no interface, no language pack, no file
//! system, no environment, no clock, no threads and no network, so the same
//! code runs on the desktop and in the browser and can be tested on its own.
//! The host renders the tabs, paints the overflow button and reads the bounded
//! results of the methods below. Text is never echoed back to the caller: a
//! title is bounded when the spec is built and the errors carry fixed English
//! messages.
//!
//! Bounds:
//! - [`MAX_TABS`] caps how many tabs a bar may hold.
//! - [`MAX_TITLE_CHARS`] caps a tab title; a longer title is refused, never
//!   silently cut.
//! - A title must not be empty and must not contain a control character.
//! - Tab ids are unique within a bar.
//!
//! Overflow rule:
//! - If every tab fits within the width, they are all shown and there is no
//!   overflow button.
//! - Otherwise the overflow button is reserved at the end and as many tabs as
//!   fit in the rest of the width are shown; the remaining tabs go to the
//!   overflow menu in their original order.
//!
//! Close and pin rules:
//! - The last remaining tab cannot be closed.
//! - A pinned tab cannot be closed.
//! - A tab marked not closable cannot be closed.
//! - Only a pinnable tab can be pinned.

// The tab bar is not wired into a panel yet; its public surface is used by the
// future host and by the tests below.
#![allow(dead_code)]

/// The most tabs one bar may hold.
pub const MAX_TABS: usize = 12;

/// The most characters a tab title may hold; a longer title is refused.
pub const MAX_TITLE_CHARS: usize = 40;

/// The stable identifier of a tab within a bar.
///
/// Ids only have to be unique within one bar; the value is opaque to this
/// module and only compared for equality.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct TabId(u32);

impl TabId {
    /// A tab id from a raw value.
    pub fn new(raw: u32) -> TabId {
        TabId(raw)
    }

    /// The raw value behind this id.
    pub fn raw(self) -> u32 {
        self.0
    }
}

/// The fixed definition of one tab: its id, its bounded title and whether the
/// host may close or pin it.
///
/// The fields are private and set through [`TabSpec::new`], so a title is
/// always non-empty, free of control characters and within [`MAX_TITLE_CHARS`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TabSpec {
    id: TabId,
    title: String,
    closable: bool,
    pinnable: bool,
}

impl TabSpec {
    /// A tab definition, with its title trimmed and validated.
    ///
    /// The title is trimmed of leading and trailing whitespace, then refused if
    /// it is empty ([`TabError::TitleEmpty`]), if it still holds a control
    /// character ([`TabError::TitleControlChar`]), or if it is longer than
    /// [`MAX_TITLE_CHARS`] characters ([`TabError::TitleTooLong`]). A title that
    /// passes is stored trimmed.
    pub fn new(
        id: TabId,
        title: &str,
        closable: bool,
        pinnable: bool,
    ) -> Result<TabSpec, TabError> {
        let trimmed = title.trim();
        if trimmed.is_empty() {
            return Err(TabError::TitleEmpty);
        }
        if trimmed.chars().any(char::is_control) {
            return Err(TabError::TitleControlChar);
        }
        if trimmed.chars().count() > MAX_TITLE_CHARS {
            return Err(TabError::TitleTooLong);
        }
        Ok(TabSpec {
            id,
            title: trimmed.to_string(),
            closable,
            pinnable,
        })
    }

    /// The id of this tab.
    pub fn id(&self) -> TabId {
        self.id
    }

    /// The bounded title of this tab.
    pub fn title(&self) -> &str {
        &self.title
    }

    /// Whether the host may close this tab.
    pub fn closable(&self) -> bool {
        self.closable
    }

    /// Whether the host may pin this tab.
    pub fn pinnable(&self) -> bool {
        self.pinnable
    }
}

/// How many tabs fit in a bar of a given width and whether an overflow button
/// is needed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VisibleTabs {
    /// How many tabs are shown, counted from the start of the bar.
    pub visible: usize,
    /// Whether the remaining tabs are reached through an overflow button.
    pub overflow: bool,
}

/// The keys the tab bar handles.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TabKey {
    /// Move the selection to the previous visible tab, wrapping at the start.
    Left,
    /// Move the selection to the next visible tab, wrapping at the end.
    Right,
    /// Activate the selected tab.
    Enter,
    /// Close the overflow menu and give the focus back to the parent.
    Esc,
}

/// What a handled key did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyboardOutcome {
    /// The selection moved to the carried tab.
    Selection(TabId),
    /// Enter activated the carried tab.
    Activated(TabId),
    /// Esc was handled: the overflow menu closed and the focus goes back to the
    /// parent.
    Dismissed,
    /// Nothing happened, for example a move with no visible tab.
    Ignored,
}

/// One tab held by a bar: its definition and its current pinned state.
#[derive(Debug, Clone)]
struct TabEntry {
    spec: TabSpec,
    pinned: bool,
}

/// The tab bar model: the tabs, the selected one and whether the overflow menu
/// is open.
#[derive(Debug, Clone)]
pub struct TabBar {
    entries: Vec<TabEntry>,
    selected: usize,
    overflow_open: bool,
}

impl TabBar {
    /// A bar from a set of tab definitions, with the first tab selected.
    ///
    /// The set is refused if it is empty ([`TabError::EmptyTabs`]), if it holds
    /// more than [`MAX_TABS`] tabs ([`TabError::TooManyTabs`]), or if two tabs
    /// share an id ([`TabError::DuplicateId`]). Every title was already bounded
    /// by [`TabSpec::new`].
    pub fn new(tabs: Vec<TabSpec>) -> Result<TabBar, TabError> {
        if tabs.is_empty() {
            return Err(TabError::EmptyTabs);
        }
        if tabs.len() > MAX_TABS {
            return Err(TabError::TooManyTabs);
        }
        let mut seen: Vec<TabId> = Vec::with_capacity(tabs.len());
        for tab in tabs.iter() {
            if seen.contains(&tab.id()) {
                return Err(TabError::DuplicateId);
            }
            seen.push(tab.id());
        }
        let entries = tabs
            .into_iter()
            .map(|spec| TabEntry { spec, pinned: false })
            .collect();
        Ok(TabBar {
            entries,
            selected: 0,
            overflow_open: false,
        })
    }

    /// How many tabs the bar holds.
    pub fn tab_count(&self) -> usize {
        self.entries.len()
    }

    /// The ids of every tab, in bar order.
    pub fn ids(&self) -> Vec<TabId> {
        self.entries.iter().map(|entry| entry.spec.id()).collect()
    }

    /// The definition of the tab with `id`, if the bar holds it.
    pub fn tab(&self, id: TabId) -> Option<&TabSpec> {
        self.entries
            .iter()
            .find(|entry| entry.spec.id() == id)
            .map(|entry| &entry.spec)
    }

    /// The selected tab id.
    pub fn selected(&self) -> TabId {
        if let Some(entry) = self.entries.get(self.selected) {
            return entry.spec.id();
        }
        if let Some(entry) = self.entries.first() {
            return entry.spec.id();
        }
        TabId::new(0)
    }

    /// Select the tab with `id`.
    ///
    /// An unknown id is refused with [`TabError::UnknownTab`] and leaves the
    /// selection as it was.
    pub fn select(&mut self, id: TabId) -> Result<(), TabError> {
        let Some(index) = self
            .entries
            .iter()
            .position(|entry| entry.spec.id() == id)
        else {
            return Err(TabError::UnknownTab);
        };
        self.selected = index;
        Ok(())
    }

    /// Whether the tab with `id` is pinned, or `None` if the bar does not hold
    /// it.
    pub fn is_pinned(&self, id: TabId) -> Option<bool> {
        self.entries
            .iter()
            .find(|entry| entry.spec.id() == id)
            .map(|entry| entry.pinned)
    }

    /// Pin or unpin the tab with `id`.
    ///
    /// An unknown id is refused with [`TabError::UnknownTab`]. Pinning a tab
    /// that is not pinnable is refused with [`TabError::NotPinnable`]; unpinning
    /// is always allowed.
    pub fn set_pinned(&mut self, id: TabId, pinned: bool) -> Result<(), TabError> {
        let Some(index) = self
            .entries
            .iter()
            .position(|entry| entry.spec.id() == id)
        else {
            return Err(TabError::UnknownTab);
        };
        let Some(entry) = self.entries.get_mut(index) else {
            return Err(TabError::UnknownTab);
        };
        if pinned && !entry.spec.pinnable() {
            return Err(TabError::NotPinnable);
        }
        entry.pinned = pinned;
        Ok(())
    }

    /// Close the tab with `id`.
    ///
    /// The refusal order is fixed and deterministic:
    /// 1. an unknown id is [`TabError::UnknownTab`];
    /// 2. the last remaining tab is [`TabError::LastTab`];
    /// 3. a pinned tab is [`TabError::PinnedTab`];
    /// 4. a tab marked not closable is [`TabError::NotClosable`].
    ///
    /// A refused close leaves the bar unchanged. A successful close keeps the
    /// selection on a valid tab.
    pub fn close(&mut self, id: TabId) -> Result<(), TabError> {
        let Some(index) = self
            .entries
            .iter()
            .position(|entry| entry.spec.id() == id)
        else {
            return Err(TabError::UnknownTab);
        };
        if self.entries.len() == 1 {
            return Err(TabError::LastTab);
        }
        let Some(entry) = self.entries.get(index) else {
            return Err(TabError::UnknownTab);
        };
        if entry.pinned {
            return Err(TabError::PinnedTab);
        }
        if !entry.spec.closable() {
            return Err(TabError::NotClosable);
        }
        self.entries.remove(index);
        if index < self.selected {
            self.selected -= 1;
        } else if index == self.selected {
            self.selected = self.entries.len().saturating_sub(1);
        }
        Ok(())
    }

    /// How many tabs fit in `width_px` with each tab `tab_width_px` wide and the
    /// overflow button `overflow_button_px` wide, and whether an overflow
    /// button is needed.
    ///
    /// The result is deterministic and never negative. When every tab fits, no
    /// overflow button is shown. Otherwise the overflow button is reserved at
    /// the end and the tabs are counted in the rest of the width. A tab of zero
    /// width means every tab fits; a width of zero with a non-zero tab means no
    /// tab fits and the overflow button is shown.
    pub fn visible_count(
        &self,
        width_px: u32,
        tab_width_px: u32,
        overflow_button_px: u32,
    ) -> VisibleTabs {
        let total = self.entries.len();
        if total == 0 {
            return VisibleTabs {
                visible: 0,
                overflow: false,
            };
        }
        if tab_width_px == 0 {
            return VisibleTabs {
                visible: total,
                overflow: false,
            };
        }
        let needed = (total as u64) * u64::from(tab_width_px);
        if needed <= u64::from(width_px) {
            return VisibleTabs {
                visible: total,
                overflow: false,
            };
        }
        let available = width_px.saturating_sub(overflow_button_px);
        let capacity = (available / tab_width_px) as usize;
        VisibleTabs {
            visible: capacity.min(total),
            overflow: true,
        }
    }

    /// The ids of the tabs that do not fit and are reached through the overflow
    /// menu, in bar order.
    ///
    /// The list is empty when every tab fits. Its order is the order of the
    /// tabs after the visible ones.
    pub fn overflow_tabs(
        &self,
        width_px: u32,
        tab_width_px: u32,
        overflow_button_px: u32,
    ) -> Vec<TabId> {
        let shown = self.visible_count(width_px, tab_width_px, overflow_button_px);
        if !shown.overflow {
            return Vec::new();
        }
        self.entries
            .iter()
            .skip(shown.visible)
            .map(|entry| entry.spec.id())
            .collect()
    }

    /// Whether the overflow menu is open.
    pub fn overflow_open(&self) -> bool {
        self.overflow_open
    }

    /// Set whether the overflow menu is open.
    pub fn set_overflow_open(&mut self, open: bool) {
        self.overflow_open = open;
    }

    /// Open the overflow menu.
    pub fn open_overflow(&mut self) {
        self.overflow_open = true;
    }

    /// Handle a key from the keyboard state machine.
    ///
    /// `visible` is how many tabs the bar currently shows, as returned by
    /// [`TabBar::visible_count`]; it is clamped to the number of tabs.
    ///
    /// - Left and Right move the selection over the visible tabs, wrapping at
    ///   the ends. When the selected tab is not among the visible tabs, Right
    ///   moves to the first visible tab and Left to the last.
    /// - Enter activates the selected tab and returns its id.
    /// - Esc closes the overflow menu and returns the focus signal.
    ///
    /// A move with no visible tab does nothing and is reported as
    /// [`KeyboardOutcome::Ignored`].
    pub fn keyboard(&mut self, key: TabKey, visible: usize) -> KeyboardOutcome {
        let shown = visible.min(self.entries.len());
        match key {
            TabKey::Right => {
                if shown == 0 {
                    return KeyboardOutcome::Ignored;
                }
                let next = if self.selected < shown {
                    if self.selected + 1 >= shown {
                        0
                    } else {
                        self.selected + 1
                    }
                } else {
                    0
                };
                self.selected = next;
                match self.entries.get(next) {
                    Some(entry) => KeyboardOutcome::Selection(entry.spec.id()),
                    None => KeyboardOutcome::Ignored,
                }
            }
            TabKey::Left => {
                if shown == 0 {
                    return KeyboardOutcome::Ignored;
                }
                let next = if self.selected < shown {
                    if self.selected == 0 {
                        shown - 1
                    } else {
                        self.selected - 1
                    }
                } else {
                    shown - 1
                };
                self.selected = next;
                match self.entries.get(next) {
                    Some(entry) => KeyboardOutcome::Selection(entry.spec.id()),
                    None => KeyboardOutcome::Ignored,
                }
            }
            TabKey::Enter => match self.entries.get(self.selected) {
                Some(entry) => KeyboardOutcome::Activated(entry.spec.id()),
                None => KeyboardOutcome::Ignored,
            },
            TabKey::Esc => {
                self.overflow_open = false;
                KeyboardOutcome::Dismissed
            }
        }
    }
}

/// The typed refusal of a tab rule, each with a unique stable snake_case code
/// and a fixed English message.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TabError {
    /// No tab was given to a bar.
    EmptyTabs,
    /// More tabs than [`MAX_TABS`] were given to a bar.
    TooManyTabs,
    /// Two tabs in a bar share an id.
    DuplicateId,
    /// A tab title is empty after trimming.
    TitleEmpty,
    /// A tab title is longer than [`MAX_TITLE_CHARS`].
    TitleTooLong,
    /// A tab title contains a control character.
    TitleControlChar,
    /// No tab has the given id.
    UnknownTab,
    /// The last remaining tab cannot be closed.
    LastTab,
    /// A pinned tab cannot be closed.
    PinnedTab,
    /// A tab marked not closable cannot be closed.
    NotClosable,
    /// A tab that is not pinnable cannot be pinned.
    NotPinnable,
}

impl TabError {
    /// The refusal as a stable snake_case code.
    pub fn code(self) -> &'static str {
        match self {
            TabError::EmptyTabs => "empty_tabs",
            TabError::TooManyTabs => "too_many_tabs",
            TabError::DuplicateId => "duplicate_id",
            TabError::TitleEmpty => "title_empty",
            TabError::TitleTooLong => "title_too_long",
            TabError::TitleControlChar => "title_control_char",
            TabError::UnknownTab => "unknown_tab",
            TabError::LastTab => "last_tab",
            TabError::PinnedTab => "pinned_tab",
            TabError::NotClosable => "not_closable",
            TabError::NotPinnable => "not_pinnable",
        }
    }
}

impl std::fmt::Display for TabError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let message = match self {
            TabError::EmptyTabs => "no tabs were given",
            TabError::TooManyTabs => "too many tabs for the bar",
            TabError::DuplicateId => "two tabs share the same id",
            TabError::TitleEmpty => "a tab title is empty",
            TabError::TitleTooLong => "a tab title is too long",
            TabError::TitleControlChar => "a tab title contains a control character",
            TabError::UnknownTab => "no tab has that id",
            TabError::LastTab => "the last tab cannot be closed",
            TabError::PinnedTab => "a pinned tab cannot be closed",
            TabError::NotClosable => "this tab cannot be closed",
            TabError::NotPinnable => "this tab cannot be pinned",
        };
        f.write_str(message)
    }
}

impl std::error::Error for TabError {}

#[cfg(test)]
mod tests {
    use super::*;

    fn spec(id: u32, title: &str) -> TabSpec {
        TabSpec::new(TabId::new(id), title, true, true).expect("a valid tab")
    }

    fn bar3() -> TabBar {
        TabBar::new(vec![
            spec(1, "One"),
            spec(2, "Two"),
            spec(3, "Three"),
        ])
        .expect("a valid bar")
    }

    fn bar4() -> TabBar {
        TabBar::new(vec![
            spec(1, "One"),
            spec(2, "Two"),
            spec(3, "Three"),
            spec(4, "Four"),
        ])
        .expect("a valid bar")
    }

    #[test]
    fn tab_spec_validation() {
        let id = TabId::new(1);
        assert_eq!(TabSpec::new(id, "", true, true), Err(TabError::TitleEmpty));
        assert_eq!(
            TabSpec::new(id, "   ", true, true),
            Err(TabError::TitleEmpty)
        );
        assert_eq!(
            TabSpec::new(id, "a\tb", true, true),
            Err(TabError::TitleControlChar)
        );
        assert_eq!(
            TabSpec::new(id, "a\nb", true, true),
            Err(TabError::TitleControlChar)
        );

        let long = "x".repeat(MAX_TITLE_CHARS + 1);
        assert_eq!(
            TabSpec::new(id, &long, true, true),
            Err(TabError::TitleTooLong)
        );

        // Exactly the limit is accepted, and the title is trimmed.
        let exact = "y".repeat(MAX_TITLE_CHARS);
        let at_limit = TabSpec::new(id, &exact, true, false).expect("at the limit");
        assert_eq!(at_limit.title().chars().count(), MAX_TITLE_CHARS);
        assert!(at_limit.closable());
        assert!(!at_limit.pinnable());
        assert_eq!(at_limit.id(), id);

        let trimmed = TabSpec::new(id, "  Panel  ", true, true).expect("valid");
        assert_eq!(trimmed.title(), "Panel");
    }

    #[test]
    fn tab_bar_validation() {
        assert!(matches!(TabBar::new(Vec::new()), Err(TabError::EmptyTabs)));

        let duplicate = vec![spec(1, "a"), spec(1, "b")];
        assert!(matches!(
            TabBar::new(duplicate),
            Err(TabError::DuplicateId)
        ));

        // Exactly the limit is accepted.
        let full: Vec<TabSpec> = (0..MAX_TABS as u32)
            .map(|index| spec(index, "Tab"))
            .collect();
        let bar = TabBar::new(full).expect("a full bar");
        assert_eq!(bar.tab_count(), MAX_TABS);

        // One over the limit is refused.
        let over: Vec<TabSpec> = (0..=MAX_TABS as u32)
            .map(|index| spec(index, "Tab"))
            .collect();
        assert!(matches!(
            TabBar::new(over),
            Err(TabError::TooManyTabs)
        ));
    }

    #[test]
    fn selected_and_select() {
        let mut bar = bar3();
        assert_eq!(bar.selected(), TabId::new(1));
        assert_eq!(bar.ids(), vec![TabId::new(1), TabId::new(2), TabId::new(3)]);
        assert_eq!(bar.tab(TabId::new(2)).map(TabSpec::title), Some("Two"));

        assert!(bar.select(TabId::new(2)).is_ok());
        assert_eq!(bar.selected(), TabId::new(2));

        assert_eq!(bar.select(TabId::new(99)), Err(TabError::UnknownTab));
        assert_eq!(bar.selected(), TabId::new(2));
        assert!(bar.tab(TabId::new(99)).is_none());
    }

    #[test]
    fn visible_boundaries() {
        let bar = bar3();
        // All fit: three tabs of 50 within 1000 points.
        let all = bar.visible_count(1000, 50, 40);
        assert_eq!(all, VisibleTabs { visible: 3, overflow: false });
        // Exact fit: three tabs of 50 fill 150 exactly.
        let exact = bar.visible_count(150, 50, 40);
        assert_eq!(exact, VisibleTabs { visible: 3, overflow: false });
        // None fit: a 40 point bar is narrower than one 50 point tab.
        let none = bar.visible_count(40, 50, 30);
        assert_eq!(none, VisibleTabs { visible: 0, overflow: true });
    }

    #[test]
    fn visible_zero_width_edges() {
        let bar = bar3();
        // A zero width bar shows no tab and offers the overflow button.
        let zero = bar.visible_count(0, 50, 30);
        assert_eq!(zero, VisibleTabs { visible: 0, overflow: true });
        // A zero width tab means every tab fits.
        let flat = bar.visible_count(120, 0, 30);
        assert_eq!(flat, VisibleTabs { visible: 3, overflow: false });
        // An overflow button wider than the bar leaves no room for a tab.
        let tight = bar4().visible_count(100, 30, 200);
        assert_eq!(tight, VisibleTabs { visible: 0, overflow: true });
    }

    #[test]
    fn visible_reserves_the_overflow_button() {
        let bar = bar4();
        // Four tabs of 30 need 120, more than 100, so the button appears.
        // Without a button 100 / 30 gives 3 tabs; with a 40 point button only
        // 60 / 30 gives 2 tabs.
        let with_button = bar.visible_count(100, 30, 40);
        assert_eq!(
            with_button,
            VisibleTabs {
                visible: 2,
                overflow: true
            }
        );
        let no_button = bar.visible_count(100, 30, 0);
        assert_eq!(
            no_button,
            VisibleTabs {
                visible: 3,
                overflow: true
            }
        );
        assert!(with_button.visible < no_button.visible);
    }

    #[test]
    fn overflow_list_keeps_order() {
        let bar = bar4();
        // Two tabs visible, the last two go to the menu in bar order.
        assert_eq!(
            bar.overflow_tabs(100, 30, 40),
            vec![TabId::new(3), TabId::new(4)]
        );
        // When every tab fits there is no overflow list.
        assert!(bar.overflow_tabs(1000, 30, 40).is_empty());
    }

    #[test]
    fn close_rules() {
        // The last remaining tab cannot be closed.
        let mut single = TabBar::new(vec![spec(1, "Only")]).expect("bar");
        assert_eq!(single.close(TabId::new(1)), Err(TabError::LastTab));

        // Unknown ids are refused.
        let mut bar = bar3();
        assert_eq!(bar.close(TabId::new(99)), Err(TabError::UnknownTab));

        // A pinned tab cannot be closed.
        bar.set_pinned(TabId::new(2), true).expect("pinned");
        assert_eq!(bar.close(TabId::new(2)), Err(TabError::PinnedTab));
        bar.set_pinned(TabId::new(2), false).expect("unpinned");

        // A tab marked not closable cannot be closed.
        let mut locked = TabBar::new(vec![
            spec(1, "One"),
            TabSpec::new(TabId::new(2), "Fixed", false, true).expect("spec"),
        ])
        .expect("bar");
        assert_eq!(locked.close(TabId::new(2)), Err(TabError::NotClosable));

        // A normal close works and keeps the selection valid.
        assert!(bar.select(TabId::new(2)).is_ok());
        assert!(bar.close(TabId::new(1)).is_ok());
        assert_eq!(bar.tab_count(), 2);
        assert_eq!(bar.selected(), TabId::new(2));

        // Closing the selected last tab moves the selection back.
        assert!(bar.select(TabId::new(3)).is_ok());
        assert!(bar.close(TabId::new(3)).is_ok());
        assert_eq!(bar.tab_count(), 1);
        assert_eq!(bar.selected(), TabId::new(2));
    }

    #[test]
    fn pin_rules() {
        let mut bar = bar3();
        assert_eq!(bar.is_pinned(TabId::new(1)), Some(false));
        assert!(bar.set_pinned(TabId::new(1), true).is_ok());
        assert_eq!(bar.is_pinned(TabId::new(1)), Some(true));
        assert!(bar.set_pinned(TabId::new(1), false).is_ok());
        assert_eq!(bar.is_pinned(TabId::new(1)), Some(false));

        // A tab that is not pinnable refuses a pin but accepts an unpin.
        let mut mixed = TabBar::new(vec![
            spec(1, "One"),
            TabSpec::new(TabId::new(9), "Fixed", true, false).expect("spec"),
        ])
        .expect("bar");
        assert_eq!(
            mixed.set_pinned(TabId::new(9), true),
            Err(TabError::NotPinnable)
        );
        assert_eq!(mixed.is_pinned(TabId::new(9)), Some(false));
        assert!(mixed.set_pinned(TabId::new(9), false).is_ok());

        // Unknown ids are refused.
        assert_eq!(
            bar.set_pinned(TabId::new(99), true),
            Err(TabError::UnknownTab)
        );
        assert_eq!(bar.is_pinned(TabId::new(99)), None);
    }

    #[test]
    fn keyboard_wraps_both_ways() {
        let mut bar = bar3();
        assert_eq!(bar.selected(), TabId::new(1));
        // Right runs forward and wraps at the end.
        assert_eq!(
            bar.keyboard(TabKey::Right, 3),
            KeyboardOutcome::Selection(TabId::new(2))
        );
        assert_eq!(
            bar.keyboard(TabKey::Right, 3),
            KeyboardOutcome::Selection(TabId::new(3))
        );
        assert_eq!(
            bar.keyboard(TabKey::Right, 3),
            KeyboardOutcome::Selection(TabId::new(1))
        );
        // Left runs backward and wraps at the start.
        assert_eq!(
            bar.keyboard(TabKey::Left, 3),
            KeyboardOutcome::Selection(TabId::new(3))
        );
        assert_eq!(
            bar.keyboard(TabKey::Left, 3),
            KeyboardOutcome::Selection(TabId::new(2))
        );
    }

    #[test]
    fn keyboard_handles_overflow_selection_and_no_visible() {
        let mut bar = bar3();
        // A tab beyond the visible window is pulled back into it.
        assert!(bar.select(TabId::new(3)).is_ok());
        assert_eq!(
            bar.keyboard(TabKey::Right, 2),
            KeyboardOutcome::Selection(TabId::new(1))
        );
        assert!(bar.select(TabId::new(3)).is_ok());
        assert_eq!(
            bar.keyboard(TabKey::Left, 2),
            KeyboardOutcome::Selection(TabId::new(2))
        );
        // With no visible tab a move does nothing.
        assert_eq!(
            bar.keyboard(TabKey::Right, 0),
            KeyboardOutcome::Ignored
        );
        assert_eq!(bar.selected(), TabId::new(2));
    }

    #[test]
    fn keyboard_enter_and_esc() {
        let mut bar = bar3();
        assert_eq!(
            bar.keyboard(TabKey::Enter, 3),
            KeyboardOutcome::Activated(TabId::new(1))
        );
        assert!(bar.select(TabId::new(3)).is_ok());
        assert_eq!(
            bar.keyboard(TabKey::Enter, 3),
            KeyboardOutcome::Activated(TabId::new(3))
        );

        // Esc closes an open overflow menu and returns the focus signal.
        bar.open_overflow();
        assert!(bar.overflow_open());
        assert_eq!(bar.keyboard(TabKey::Esc, 3), KeyboardOutcome::Dismissed);
        assert!(!bar.overflow_open());
        // Esc without an open menu still returns the focus signal.
        assert_eq!(bar.keyboard(TabKey::Esc, 3), KeyboardOutcome::Dismissed);
    }

    #[test]
    fn error_codes_are_unique_and_snake_case() {
        let errors = [
            TabError::EmptyTabs,
            TabError::TooManyTabs,
            TabError::DuplicateId,
            TabError::TitleEmpty,
            TabError::TitleTooLong,
            TabError::TitleControlChar,
            TabError::UnknownTab,
            TabError::LastTab,
            TabError::PinnedTab,
            TabError::NotClosable,
            TabError::NotPinnable,
        ];
        let mut codes: Vec<&str> = errors.iter().map(|error| error.code()).collect();
        for code in &codes {
            assert!(!code.is_empty());
            assert!(
                code.chars()
                    .all(|c| c.is_ascii_lowercase() || c == '_'),
                "code {code:?} is snake_case"
            );
        }
        codes.sort_unstable();
        codes.dedup();
        assert_eq!(codes.len(), errors.len(), "codes are unique: {codes:?}");
    }

    #[test]
    fn error_display_and_std_error() {
        for error in [
            TabError::EmptyTabs,
            TabError::TooManyTabs,
            TabError::DuplicateId,
            TabError::TitleEmpty,
            TabError::TitleTooLong,
            TabError::TitleControlChar,
            TabError::UnknownTab,
            TabError::LastTab,
            TabError::PinnedTab,
            TabError::NotClosable,
            TabError::NotPinnable,
        ] {
            assert!(!error.to_string().is_empty());
            let as_error: &dyn std::error::Error = &error;
            assert_eq!(as_error.to_string(), error.to_string());
        }
        assert_eq!(TabError::LastTab.to_string(), "the last tab cannot be closed");
        assert_eq!(TabError::PinnedTab.to_string(), "a pinned tab cannot be closed");
        assert_eq!(TabError::UnknownTab.to_string(), "no tab has that id");
    }

    #[test]
    fn extreme_input_never_panics() {
        let bar = bar3();
        // The widest and narrowest bars are handled without panic.
        assert_eq!(
            bar.visible_count(u32::MAX, 1, 0),
            VisibleTabs {
                visible: 3,
                overflow: false
            }
        );
        assert_eq!(
            bar.visible_count(0, u32::MAX, u32::MAX),
            VisibleTabs {
                visible: 0,
                overflow: true
            }
        );
        // Huge visible counts clamp to the tab count.
        let mut moving = bar.clone();
        assert_eq!(
            moving.keyboard(TabKey::Right, usize::MAX),
            KeyboardOutcome::Selection(TabId::new(2))
        );
        // Closing down to one tab then refusing the last never panics.
        let mut shrinking = bar4();
        for id in [4u32, 3, 2] {
            assert!(shrinking.close(TabId::new(id)).is_ok());
        }
        assert_eq!(shrinking.tab_count(), 1);
        assert_eq!(shrinking.close(TabId::new(1)), Err(TabError::LastTab));
    }
}
