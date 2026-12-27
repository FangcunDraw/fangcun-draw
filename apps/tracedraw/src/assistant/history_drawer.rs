#![allow(dead_code)]

//! Assistant session history drawer logic (E67).
//!
//! This module holds the pure rules behind the assistant's session history
//! drawer: the session row model, the title search, the pinned and recent
//! grouping, the two-step delete with a pending-confirmation token, a
//! one-level undo, and the bounded list and empty state.
//!
//! Everything here is caller-driven. The host owns the interface, the
//! stored sessions and the timestamps: [`SessionRow::new`] receives the
//! caller-supplied `updated_at_ms`, and [`HistoryDrawer`] only stores and
//! orders rows it is given. There is no interface rendering, no network,
//! no clock, no environment, no process, no thread and no file access, so
//! the module builds for `wasm32` unchanged. Every collection and string
//! is bounded: the drawer holds at most [`MAX_SESSIONS`] rows, a title is
//! at most [`MAX_TITLE_CHARS`] characters, and a search query is cut to
//! [`MAX_QUERY_CHARS`] characters.

use std::error::Error;
use std::fmt;

/// The most sessions the drawer holds at once. Adding past this limit is
/// refused with [`HistoryError::SessionLimit`].
pub const MAX_SESSIONS: usize = 256;

/// The largest session title, in characters. A longer title is refused
/// when the row is built.
pub const MAX_TITLE_CHARS: usize = 120;

/// The largest search query, in characters. A longer query is cut on a
/// character boundary to this length before it is used.
pub const MAX_QUERY_CHARS: usize = 64;

/// One assistant session as the drawer shows it.
///
/// The `updated_at_ms` value is supplied by the caller; the module never
/// reads a clock. A row is built with [`SessionRow::new`], which checks
/// the id and the bounded title.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionRow {
    /// The stable identifier the host uses to recognise the session.
    pub id: String,
    /// The title shown in the drawer, at most [`MAX_TITLE_CHARS`]
    /// characters.
    pub title: String,
    /// When the session last changed, in milliseconds, supplied by the
    /// caller.
    pub updated_at_ms: u64,
    /// Whether the session is pinned to the top of the drawer.
    pub pinned: bool,
    /// How many messages the session holds.
    pub message_count: u32,
}

impl SessionRow {
    /// Build a session row, checking the id and the title.
    ///
    /// The id must be non-empty after trimming and free of control
    /// characters. The title must be non-empty after trimming, at most
    /// [`MAX_TITLE_CHARS`] characters and free of control characters.
    pub fn new(
        id: &str,
        title: &str,
        updated_at_ms: u64,
        pinned: bool,
        message_count: u32,
    ) -> Result<SessionRow, HistoryError> {
        if id.trim().is_empty() {
            return Err(HistoryError::EmptyId);
        }
        if has_control(id) {
            return Err(HistoryError::ControlCharacter);
        }
        if title.trim().is_empty() {
            return Err(HistoryError::EmptyTitle);
        }
        if title.chars().count() > MAX_TITLE_CHARS {
            return Err(HistoryError::TitleTooLong);
        }
        if has_control(title) {
            return Err(HistoryError::ControlCharacter);
        }
        Ok(SessionRow {
            id: id.to_string(),
            title: title.to_string(),
            updated_at_ms,
            pinned,
            message_count,
        })
    }
}

/// A bounded, validated search query.
///
/// Build one with [`SearchQuery::new`] from raw typed text. A query that
/// holds a control character is refused; a longer query is cut to
/// [`MAX_QUERY_CHARS`] characters. An empty query matches every session.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SearchQuery {
    text: String,
}

impl SearchQuery {
    /// Build a query from raw text, refusing control characters and
    /// cutting the text to [`MAX_QUERY_CHARS`] characters.
    pub fn new(raw: &str) -> Result<SearchQuery, HistoryError> {
        if has_control(raw) {
            return Err(HistoryError::ControlCharacter);
        }
        Ok(SearchQuery {
            text: bound_chars(raw, MAX_QUERY_CHARS),
        })
    }

    /// The bounded query text.
    pub fn as_str(&self) -> &str {
        &self.text
    }

    /// Whether the query is empty (matches everything).
    pub fn is_empty(&self) -> bool {
        self.text.is_empty()
    }
}

/// Which sessions a listing keeps.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HistoryFilter {
    /// Every session.
    All,
    /// Only pinned sessions.
    Pinned,
}

impl HistoryFilter {
    /// A stable snake_case code for the filter, safe to store or send.
    pub fn code(&self) -> &'static str {
        match self {
            HistoryFilter::All => "all",
            HistoryFilter::Pinned => "pinned",
        }
    }

    fn includes(&self, row: &SessionRow) -> bool {
        match self {
            HistoryFilter::All => true,
            HistoryFilter::Pinned => row.pinned,
        }
    }
}

/// The group a set of rows is shown under.
///
/// Pinned rows come first, then the recent (unpinned) rows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HistoryGroup {
    /// Sessions the user pinned to the top.
    Pinned,
    /// The remaining sessions, most recently updated first.
    Recent,
}

impl HistoryGroup {
    /// A stable snake_case code for the group, safe to store or send.
    pub fn code(&self) -> &'static str {
        match self {
            HistoryGroup::Pinned => "pinned",
            HistoryGroup::Recent => "recent",
        }
    }
}

/// One group of the drawer together with its ordered rows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HistoryGroupSection {
    /// Which group this section holds.
    pub group: HistoryGroup,
    /// The rows of the group, ordered most recently updated first.
    pub rows: Vec<SessionRow>,
}

/// An opaque token returned by [`HistoryDrawer::request_delete`].
///
/// A token names the pending deletion it belongs to. The drawer only
/// confirms or cancels a deletion whose token matches the pending one, so
/// a stale token from an earlier request is refused instead of removing
/// the wrong session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeleteToken {
    id: String,
    serial: u64,
}

impl DeleteToken {
    /// The session id the token was issued for.
    pub fn id(&self) -> &str {
        &self.id
    }

    /// The serial that distinguishes this request from an earlier one.
    pub fn serial(&self) -> u64 {
        self.serial
    }
}

/// The assistant session history drawer.
///
/// The drawer stores at most [`MAX_SESSIONS`] rows with unique ids. Rows
/// are shown in a stable order: pinned rows first, then by `updated_at_ms`
/// descending, and equal timestamps by id ascending. A delete is a
/// two-step flow: [`HistoryDrawer::request_delete`] issues a typed token,
/// then [`HistoryDrawer::confirm_delete`] removes the row or
/// [`HistoryDrawer::cancel_delete`] discards the request. At most one
/// deleted row can be restored by [`HistoryDrawer::undo_delete`].
#[derive(Debug, Clone, Default)]
pub struct HistoryDrawer {
    sessions: Vec<SessionRow>,
    pending: Option<DeleteToken>,
    last_deleted: Option<SessionRow>,
    next_serial: u64,
}

impl HistoryDrawer {
    /// An empty drawer with no sessions and no pending deletion.
    pub fn new() -> HistoryDrawer {
        HistoryDrawer {
            sessions: Vec::new(),
            pending: None,
            last_deleted: None,
            next_serial: 0,
        }
    }

    /// Whether the drawer holds no sessions.
    pub fn is_empty(&self) -> bool {
        self.sessions.is_empty()
    }

    /// How many sessions the drawer holds.
    pub fn len(&self) -> usize {
        self.sessions.len()
    }

    /// The row with this id, if any.
    pub fn get(&self, id: &str) -> Option<&SessionRow> {
        self.sessions.iter().find(|row| row.id == id)
    }

    /// Add a session.
    ///
    /// The id must be unique and the drawer must have room, otherwise the
    /// row is refused with [`HistoryError::DuplicateId`] or
    /// [`HistoryError::SessionLimit`].
    pub fn add(&mut self, row: SessionRow) -> Result<(), HistoryError> {
        if self.sessions.iter().any(|existing| existing.id == row.id) {
            return Err(HistoryError::DuplicateId);
        }
        if self.sessions.len() >= MAX_SESSIONS {
            return Err(HistoryError::SessionLimit);
        }
        self.sessions.push(row);
        Ok(())
    }

    /// Remove the session with this id without a confirmation step.
    ///
    /// Returns the removed row, or [`HistoryError::NotFound`] when no
    /// session has the id. This does not touch the pending deletion or
    /// the one-level undo slot.
    pub fn remove(&mut self, id: &str) -> Result<SessionRow, HistoryError> {
        let position = self
            .sessions
            .iter()
            .position(|row| row.id == id)
            .ok_or(HistoryError::NotFound)?;
        Ok(self.sessions.remove(position))
    }

    /// Pin or unpin the session with this id.
    pub fn set_pinned(&mut self, id: &str, pinned: bool) -> Result<(), HistoryError> {
        let row = self
            .sessions
            .iter_mut()
            .find(|row| row.id == id)
            .ok_or(HistoryError::NotFound)?;
        row.pinned = pinned;
        Ok(())
    }

    /// Every session in display order, truncated to [`MAX_SESSIONS`].
    pub fn rows(&self) -> Vec<SessionRow> {
        let mut list: Vec<SessionRow> = self.sessions.clone();
        sort_rows(&mut list);
        if list.len() > MAX_SESSIONS {
            list.truncate(MAX_SESSIONS);
        }
        list
    }

    /// Sessions whose title matches `query`, in display order.
    ///
    /// Matching is ASCII case-insensitive and works for Chinese text as a
    /// plain substring. An empty query returns every session.
    pub fn search(&self, query: &SearchQuery) -> Vec<SessionRow> {
        self.filtered(HistoryFilter::All, query)
    }

    /// Sessions kept by `filter` whose title matches `query`, in display
    /// order and truncated to [`MAX_SESSIONS`].
    pub fn filtered(&self, filter: HistoryFilter, query: &SearchQuery) -> Vec<SessionRow> {
        let mut list: Vec<SessionRow> = self
            .sessions
            .iter()
            .filter(|row| filter.includes(row))
            .filter(|row| title_matches(&row.title, query.as_str()))
            .cloned()
            .collect();
        sort_rows(&mut list);
        if list.len() > MAX_SESSIONS {
            list.truncate(MAX_SESSIONS);
        }
        list
    }

    /// Sessions kept by `filter` whose title matches `query`, split into
    /// the pinned group then the recent group. Empty groups are omitted.
    pub fn grouped(
        &self,
        filter: HistoryFilter,
        query: &SearchQuery,
    ) -> Vec<HistoryGroupSection> {
        let visible = self.filtered(filter, query);
        let mut pinned: Vec<SessionRow> = Vec::new();
        let mut recent: Vec<SessionRow> = Vec::new();
        for row in visible {
            if row.pinned {
                pinned.push(row);
            } else {
                recent.push(row);
            }
        }
        let mut sections: Vec<HistoryGroupSection> = Vec::new();
        if !pinned.is_empty() {
            sections.push(HistoryGroupSection {
                group: HistoryGroup::Pinned,
                rows: pinned,
            });
        }
        if !recent.is_empty() {
            sections.push(HistoryGroupSection {
                group: HistoryGroup::Recent,
                rows: recent,
            });
        }
        sections
    }

    /// Ask to delete the session with this id, returning a typed token.
    ///
    /// The token must be passed to [`HistoryDrawer::confirm_delete`] or
    /// [`HistoryDrawer::cancel_delete`]. A second request supersedes the
    /// first, so an older token becomes stale.
    pub fn request_delete(&mut self, id: &str) -> Result<DeleteToken, HistoryError> {
        if !self.sessions.iter().any(|row| row.id == id) {
            return Err(HistoryError::NotFound);
        }
        self.next_serial = self.next_serial.wrapping_add(1);
        let token = DeleteToken {
            id: id.to_string(),
            serial: self.next_serial,
        };
        self.pending = Some(token.clone());
        Ok(token)
    }

    /// Confirm the pending deletion named by `token`, removing the row.
    ///
    /// The removed row becomes the one row [`HistoryDrawer::undo_delete`]
    /// can restore. A token that does not match the pending request is
    /// refused with [`HistoryError::StaleToken`]; with no pending request
    /// the call fails with [`HistoryError::NoPendingDeletion`].
    pub fn confirm_delete(&mut self, token: &DeleteToken) -> Result<SessionRow, HistoryError> {
        let (pending_id, pending_serial) = match self.pending.as_ref() {
            Some(pending) => (pending.id.clone(), pending.serial),
            None => return Err(HistoryError::NoPendingDeletion),
        };
        if pending_id != token.id || pending_serial != token.serial {
            return Err(HistoryError::StaleToken);
        }
        let position = self
            .sessions
            .iter()
            .position(|row| row.id == token.id)
            .ok_or(HistoryError::NotFound)?;
        let removed = self.sessions.remove(position);
        self.last_deleted = Some(removed.clone());
        self.pending = None;
        Ok(removed)
    }

    /// Cancel the pending deletion named by `token` without removing
    /// anything.
    pub fn cancel_delete(&mut self, token: &DeleteToken) -> Result<(), HistoryError> {
        let (pending_id, pending_serial) = match self.pending.as_ref() {
            Some(pending) => (pending.id.clone(), pending.serial),
            None => return Err(HistoryError::NoPendingDeletion),
        };
        if pending_id != token.id || pending_serial != token.serial {
            return Err(HistoryError::StaleToken);
        }
        self.pending = None;
        Ok(())
    }

    /// The most recently confirmed deletion, while it can still be undone.
    pub fn last_deleted(&self) -> Option<&SessionRow> {
        self.last_deleted.as_ref()
    }

    /// Restore the last confirmed deletion, clearing the undo slot.
    ///
    /// This undoes one deletion only: after it runs there is nothing left
    /// to undo. It fails with [`HistoryError::NothingToUndo`] when no
    /// deleted row is held, with [`HistoryError::UndoConflict`] when a
    /// session with the same id was added in the meantime, and with
    /// [`HistoryError::SessionLimit`] when the drawer is full again.
    pub fn undo_delete(&mut self) -> Result<SessionRow, HistoryError> {
        let restored = self
            .last_deleted
            .take()
            .ok_or(HistoryError::NothingToUndo)?;
        if self.sessions.iter().any(|row| row.id == restored.id) {
            self.last_deleted = Some(restored);
            return Err(HistoryError::UndoConflict);
        }
        if self.sessions.len() >= MAX_SESSIONS {
            self.last_deleted = Some(restored);
            return Err(HistoryError::SessionLimit);
        }
        self.sessions.push(restored.clone());
        Ok(restored)
    }
}

/// Why a session row, query or drawer operation was refused.
///
/// Each variant has a stable snake_case [`HistoryError::code`] and a fixed
/// English [`fmt::Display`]; the message never echoes the offending input.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HistoryError {
    /// The id is empty after trimming.
    EmptyId,
    /// The title is empty after trimming.
    EmptyTitle,
    /// The title is past [`MAX_TITLE_CHARS`].
    TitleTooLong,
    /// A field holds a control character.
    ControlCharacter,
    /// A session with this id already exists.
    DuplicateId,
    /// The drawer is at [`MAX_SESSIONS`].
    SessionLimit,
    /// No session has this id.
    NotFound,
    /// There is no deletion awaiting confirmation.
    NoPendingDeletion,
    /// The token does not match the pending deletion.
    StaleToken,
    /// There is no deleted session to restore.
    NothingToUndo,
    /// A session with the same id was added before the undo ran.
    UndoConflict,
}

impl HistoryError {
    /// A stable snake_case code for the error.
    pub fn code(&self) -> &'static str {
        match self {
            HistoryError::EmptyId => "empty_id",
            HistoryError::EmptyTitle => "empty_title",
            HistoryError::TitleTooLong => "title_too_long",
            HistoryError::ControlCharacter => "control_character",
            HistoryError::DuplicateId => "duplicate_id",
            HistoryError::SessionLimit => "session_limit",
            HistoryError::NotFound => "not_found",
            HistoryError::NoPendingDeletion => "no_pending_deletion",
            HistoryError::StaleToken => "stale_token",
            HistoryError::NothingToUndo => "nothing_to_undo",
            HistoryError::UndoConflict => "undo_conflict",
        }
    }
}

impl fmt::Display for HistoryError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            HistoryError::EmptyId => write!(f, "the session id is empty"),
            HistoryError::EmptyTitle => write!(f, "the session title is empty"),
            HistoryError::TitleTooLong => {
                write!(f, "the session title is past {MAX_TITLE_CHARS} characters")
            }
            HistoryError::ControlCharacter => {
                write!(f, "a session field holds a control character")
            }
            HistoryError::DuplicateId => write!(f, "a session with this id already exists"),
            HistoryError::SessionLimit => {
                write!(f, "the drawer is at its session limit")
            }
            HistoryError::NotFound => write!(f, "no session has this id"),
            HistoryError::NoPendingDeletion => {
                write!(f, "there is no deletion awaiting confirmation")
            }
            HistoryError::StaleToken => {
                write!(f, "the deletion token does not match the pending deletion")
            }
            HistoryError::NothingToUndo => write!(f, "there is no deleted session to restore"),
            HistoryError::UndoConflict => write!(f, "a session with this id already exists"),
        }
    }
}

impl Error for HistoryError {}

fn sort_rows(rows: &mut [SessionRow]) {
    rows.sort_by(|left, right| {
        right
            .pinned
            .cmp(&left.pinned)
            .then_with(|| right.updated_at_ms.cmp(&left.updated_at_ms))
            .then_with(|| left.id.cmp(&right.id))
    });
}

fn title_matches(title: &str, needle: &str) -> bool {
    if needle.is_empty() {
        return true;
    }
    let haystack = fold_ascii_case(title);
    let pattern = fold_ascii_case(needle);
    haystack.contains(&pattern)
}

fn fold_ascii_case(text: &str) -> String {
    text.chars()
        .map(|c| {
            if c.is_ascii() {
                c.to_ascii_lowercase()
            } else {
                c
            }
        })
        .collect()
}

fn bound_chars(text: &str, max_chars: usize) -> String {
    text.chars().take(max_chars).collect()
}

fn has_control(text: &str) -> bool {
    text.chars().any(|c| c.is_control())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::error::Error;

    fn row(id: &str, title: &str, updated_at_ms: u64) -> SessionRow {
        SessionRow::new(id, title, updated_at_ms, false, 0).expect("a valid row")
    }

    fn pinned_row(id: &str, title: &str, updated_at_ms: u64) -> SessionRow {
        SessionRow::new(id, title, updated_at_ms, true, 0).expect("a valid row")
    }

    fn query(text: &str) -> SearchQuery {
        SearchQuery::new(text).expect("a valid query")
    }

    fn ids(rows: &[SessionRow]) -> Vec<String> {
        rows.iter().map(|row| row.id.clone()).collect()
    }

    // 1
    #[test]
    fn add_and_remove_sessions() {
        let mut drawer = HistoryDrawer::new();
        assert!(drawer.is_empty());
        assert!(drawer.add(row("a", "Alpha", 10)).is_ok());
        assert!(drawer.add(row("b", "Beta", 20)).is_ok());
        assert_eq!(drawer.len(), 2);
        assert_eq!(drawer.get("a").map(|row| row.title.as_str()), Some("Alpha"));
        let removed = drawer.remove("a").expect("a removed row");
        assert_eq!(removed.id, "a");
        assert!(drawer.get("a").is_none());
        assert!(drawer.remove("missing").is_err());
        assert_eq!(drawer.len(), 1);
    }

    // 2
    #[test]
    fn duplicate_ids_and_the_session_limit_are_refused() {
        let mut drawer = HistoryDrawer::new();
        assert!(drawer.add(row("a", "Alpha", 1)).is_ok());
        assert_eq!(
            drawer.add(row("a", "Again", 2)),
            Err(HistoryError::DuplicateId)
        );
        let mut full = HistoryDrawer::new();
        for index in 0..MAX_SESSIONS {
            let id = format!("s{index}");
            assert!(full.add(row(&id, "Title", index as u64)).is_ok());
        }
        assert_eq!(full.len(), MAX_SESSIONS);
        assert_eq!(
            full.add(row("overflow", "Overflow", 0)),
            Err(HistoryError::SessionLimit)
        );
    }

    // 3
    #[test]
    fn pin_toggle_moves_a_row_to_the_front() {
        let mut drawer = HistoryDrawer::new();
        assert!(drawer.add(row("a", "Alpha", 10)).is_ok());
        assert!(drawer.add(row("b", "Beta", 20)).is_ok());
        // Without a pin, the most recent comes first.
        assert_eq!(ids(&drawer.rows()), vec!["b".to_string(), "a".to_string()]);
        assert!(drawer.set_pinned("a", true).is_ok());
        // A pinned row leads even though it is older.
        assert_eq!(ids(&drawer.rows()), vec!["a".to_string(), "b".to_string()]);
        assert!(drawer.set_pinned("a", false).is_ok());
        assert_eq!(ids(&drawer.rows()), vec!["b".to_string(), "a".to_string()]);
        assert!(drawer.set_pinned("missing", true).is_err());
    }

    // 4
    #[test]
    fn order_uses_updated_desc_then_id() {
        let mut drawer = HistoryDrawer::new();
        assert!(drawer.add(row("b", "Bee", 50)).is_ok());
        assert!(drawer.add(row("a", "Ay", 50)).is_ok());
        assert!(drawer.add(row("c", "Sea", 99)).is_ok());
        // Updated descending, equal timestamps by id ascending.
        assert_eq!(
            ids(&drawer.rows()),
            vec!["c".to_string(), "a".to_string(), "b".to_string()]
        );
    }

    // 5
    #[test]
    fn search_is_ascii_case_insensitive() {
        let mut drawer = HistoryDrawer::new();
        assert!(drawer.add(row("a", "Rocket Launch", 1)).is_ok());
        assert!(drawer.add(row("b", "number two", 2)).is_ok());
        assert_eq!(ids(&drawer.search(&query("rocket"))), vec!["a".to_string()]);
        assert_eq!(ids(&drawer.search(&query("LAUNCH"))), vec!["a".to_string()]);
        assert_eq!(ids(&drawer.search(&query("NUMBER"))), vec!["b".to_string()]);
    }

    // 6
    #[test]
    fn search_matches_chinese_as_a_substring() {
        let mut drawer = HistoryDrawer::new();
        assert!(drawer.add(row("a", "设计讨论记录", 1)).is_ok());
        assert!(drawer.add(row("b", "circle", 2)).is_ok());
        assert_eq!(ids(&drawer.search(&query("讨论"))), vec!["a".to_string()]);
        assert_eq!(ids(&drawer.search(&query("记录"))), vec!["a".to_string()]);
        // An empty query returns everything.
        assert_eq!(drawer.search(&query("")).len(), 2);
    }

    // 7
    #[test]
    fn search_without_a_match_is_empty() {
        let mut drawer = HistoryDrawer::new();
        assert!(drawer.add(row("a", "Alpha", 1)).is_ok());
        assert!(drawer.search(&query("zzz")).is_empty());
        assert!(drawer.search(&query("汉字")).is_empty());
    }

    // 8
    #[test]
    fn filters_keep_all_or_only_pinned() {
        let mut drawer = HistoryDrawer::new();
        assert!(drawer.add(pinned_row("p", "Pinned one", 1)).is_ok());
        assert!(drawer.add(row("r", "Recent one", 2)).is_ok());
        assert_eq!(
            drawer.filtered(HistoryFilter::All, &query("")).len(),
            2
        );
        let pinned = drawer.filtered(HistoryFilter::Pinned, &query(""));
        assert_eq!(ids(&pinned), vec!["p".to_string()]);
        assert_eq!(HistoryFilter::All.code(), "all");
        assert_eq!(HistoryFilter::Pinned.code(), "pinned");
    }

    // 9
    #[test]
    fn grouping_puts_pinned_before_recent() {
        let mut drawer = HistoryDrawer::new();
        assert!(drawer.add(row("r1", "Recent low", 5)).is_ok());
        assert!(drawer.add(pinned_row("p1", "Pinned", 1)).is_ok());
        assert!(drawer.add(row("r2", "Recent high", 9)).is_ok());
        let sections = drawer.grouped(HistoryFilter::All, &query(""));
        assert_eq!(sections.len(), 2);
        assert_eq!(sections[0].group, HistoryGroup::Pinned);
        assert_eq!(ids(&sections[0].rows), vec!["p1".to_string()]);
        assert_eq!(sections[1].group, HistoryGroup::Recent);
        // Within the recent group the newest comes first.
        assert_eq!(
            ids(&sections[1].rows),
            vec!["r2".to_string(), "r1".to_string()]
        );
        assert_eq!(HistoryGroup::Pinned.code(), "pinned");
        assert_eq!(HistoryGroup::Recent.code(), "recent");
    }

    // 10
    #[test]
    fn grouping_with_pinned_filter_omits_the_recent_section() {
        let mut drawer = HistoryDrawer::new();
        assert!(drawer.add(pinned_row("p1", "Pinned", 1)).is_ok());
        assert!(drawer.add(row("r1", "Recent", 2)).is_ok());
        let sections = drawer.grouped(HistoryFilter::Pinned, &query(""));
        assert_eq!(sections.len(), 1);
        assert_eq!(sections[0].group, HistoryGroup::Pinned);
        assert_eq!(ids(&sections[0].rows), vec!["p1".to_string()]);
    }

    // 11
    #[test]
    fn delete_is_confirmed_with_the_token() {
        let mut drawer = HistoryDrawer::new();
        assert!(drawer.add(row("a", "Alpha", 1)).is_ok());
        assert!(drawer.add(row("b", "Beta", 2)).is_ok());
        let token = drawer.request_delete("a").expect("a token");
        assert_eq!(token.id(), "a");
        // Nothing is removed until the token is confirmed.
        assert_eq!(drawer.len(), 2);
        let removed = drawer.confirm_delete(&token).expect("a removed row");
        assert_eq!(removed.id, "a");
        assert_eq!(drawer.len(), 1);
        assert!(drawer.get("a").is_none());
        // The last deletion is held for undo.
        assert_eq!(drawer.last_deleted().map(|row| row.id.as_str()), Some("a"));
    }

    // 12
    #[test]
    fn delete_can_be_cancelled() {
        let mut drawer = HistoryDrawer::new();
        assert!(drawer.add(row("a", "Alpha", 1)).is_ok());
        let token = drawer.request_delete("a").expect("a token");
        assert!(drawer.cancel_delete(&token).is_ok());
        // The row is still there and nothing is pending.
        assert_eq!(drawer.len(), 1);
        assert!(drawer.last_deleted().is_none());
        assert_eq!(
            drawer.confirm_delete(&token),
            Err(HistoryError::NoPendingDeletion)
        );
    }

    // 13
    #[test]
    fn stale_or_missing_tokens_are_refused() {
        let mut drawer = HistoryDrawer::new();
        assert!(drawer.add(row("a", "Alpha", 1)).is_ok());
        assert!(drawer.add(row("b", "Beta", 2)).is_ok());
        // Requesting a missing session fails.
        assert_eq!(drawer.request_delete("zzz"), Err(HistoryError::NotFound));
        // A second request supersedes the first, so the first token is stale.
        let first = drawer.request_delete("a").expect("first token");
        let second = drawer.request_delete("b").expect("second token");
        assert_eq!(drawer.confirm_delete(&first), Err(HistoryError::StaleToken));
        assert!(drawer.confirm_delete(&second).is_ok());
        assert_eq!(drawer.len(), 1);
    }

    // 14
    #[test]
    fn undo_restores_the_last_deleted_row() {
        let mut drawer = HistoryDrawer::new();
        assert!(drawer.add(row("a", "Alpha", 1)).is_ok());
        let token = drawer.request_delete("a").expect("a token");
        assert!(drawer.confirm_delete(&token).is_ok());
        assert!(drawer.is_empty());
        let restored = drawer.undo_delete().expect("a restored row");
        assert_eq!(restored.id, "a");
        assert_eq!(drawer.len(), 1);
        assert_eq!(drawer.get("a").map(|row| row.title.as_str()), Some("Alpha"));
        // The undo slot is now empty: a second undo fails.
        assert_eq!(drawer.last_deleted(), None);
        assert_eq!(drawer.undo_delete(), Err(HistoryError::NothingToUndo));
    }

    // 15
    #[test]
    fn undo_reports_conflicts_and_an_empty_slot() {
        let mut drawer = HistoryDrawer::new();
        assert_eq!(drawer.undo_delete(), Err(HistoryError::NothingToUndo));
        assert!(drawer.add(row("a", "Alpha", 1)).is_ok());
        let token = drawer.request_delete("a").expect("a token");
        assert!(drawer.confirm_delete(&token).is_ok());
        // Re-adding the same id before undo makes the restore conflict.
        assert!(drawer.add(row("a", "Replacement", 5)).is_ok());
        assert_eq!(drawer.undo_delete(), Err(HistoryError::UndoConflict));
        // The failed undo keeps the row available for a later attempt.
        assert_eq!(drawer.last_deleted().map(|row| row.id.as_str()), Some("a"));
    }

    // 16
    #[test]
    fn query_is_bounded_and_validated() {
        let long = "x".repeat(MAX_QUERY_CHARS + 30);
        let bounded = query(&long);
        assert_eq!(bounded.as_str().chars().count(), MAX_QUERY_CHARS);
        assert!(!bounded.is_empty());
        assert!(SearchQuery::new("").expect("empty query").is_empty());
        // A control character in the query is refused.
        assert_eq!(
            SearchQuery::new("a\u{0001}b"),
            Err(HistoryError::ControlCharacter)
        );
        assert_eq!(
            SearchQuery::new("line\u{0000}"),
            Err(HistoryError::ControlCharacter)
        );
    }

    // 17
    #[test]
    fn session_row_bounds_and_validation() {
        assert_eq!(SessionRow::new("", "T", 0, false, 0), Err(HistoryError::EmptyId));
        assert_eq!(
            SessionRow::new("id", "  ", 0, false, 0),
            Err(HistoryError::EmptyTitle)
        );
        let long = "y".repeat(MAX_TITLE_CHARS + 1);
        assert_eq!(
            SessionRow::new("id", &long, 0, false, 0),
            Err(HistoryError::TitleTooLong)
        );
        assert_eq!(
            SessionRow::new("bad\u{0007}id", "T", 0, false, 0),
            Err(HistoryError::ControlCharacter)
        );
        assert_eq!(
            SessionRow::new("id", "bad\u{0007}title", 0, false, 0),
            Err(HistoryError::ControlCharacter)
        );
        let ok = SessionRow::new("id", "A fine title", 42, true, 3).expect("a valid row");
        assert_eq!(ok.updated_at_ms, 42);
        assert_eq!(ok.message_count, 3);
        assert!(ok.pinned);
    }

    // 18
    #[test]
    fn rows_are_bounded_after_a_bulk_load() {
        let mut drawer = HistoryDrawer::new();
        for index in 0..MAX_SESSIONS {
            let id = format!("s{index}");
            assert!(drawer.add(row(&id, "T", index as u64)).is_ok());
        }
        let list = drawer.rows();
        assert_eq!(list.len(), MAX_SESSIONS);
        // The newest update leads.
        assert_eq!(list[0].id, format!("s{}", MAX_SESSIONS - 1));
    }

    // 19
    #[test]
    fn error_codes_are_unique_and_snake_case() {
        let errors = [
            HistoryError::EmptyId,
            HistoryError::EmptyTitle,
            HistoryError::TitleTooLong,
            HistoryError::ControlCharacter,
            HistoryError::DuplicateId,
            HistoryError::SessionLimit,
            HistoryError::NotFound,
            HistoryError::NoPendingDeletion,
            HistoryError::StaleToken,
            HistoryError::NothingToUndo,
            HistoryError::UndoConflict,
        ];
        let mut seen = std::collections::HashSet::new();
        for error in errors {
            let code = error.code();
            assert!(!code.is_empty());
            assert!(code
                .chars()
                .all(|c| c.is_ascii_lowercase() || c == '_'));
            assert!(seen.insert(code), "duplicate code {code}");
        }
        assert_eq!(seen.len(), errors.len());
    }

    // 20
    #[test]
    fn error_display_and_error_trait_are_fixed_english() {
        let error = HistoryError::TitleTooLong;
        let message = format!("{error}");
        assert!(!message.is_empty());
        assert!(message.contains("title"));
        fn assert_is_error(value: &dyn Error) -> String {
            format!("{value}")
        }
        assert_eq!(assert_is_error(&error), message);
        assert!(error.source().is_none());
        // Each variant has a non-empty fixed message that never echoes input.
        let all = [
            HistoryError::EmptyId,
            HistoryError::EmptyTitle,
            HistoryError::TitleTooLong,
            HistoryError::ControlCharacter,
            HistoryError::DuplicateId,
            HistoryError::SessionLimit,
            HistoryError::NotFound,
            HistoryError::NoPendingDeletion,
            HistoryError::StaleToken,
            HistoryError::NothingToUndo,
            HistoryError::UndoConflict,
        ];
        for item in all {
            assert!(!format!("{item}").is_empty());
        }
    }

    // 21
    #[test]
    fn extreme_inputs_never_panic() {
        let mut drawer = HistoryDrawer::new();
        // A huge title is refused, not truncated or panicked.
        let huge = "z".repeat(100_000);
        assert_eq!(
            SessionRow::new("id", &huge, 0, false, 0),
            Err(HistoryError::TitleTooLong)
        );
        // A huge query is bounded.
        let bounded = query(&huge);
        assert_eq!(bounded.as_str().chars().count(), MAX_QUERY_CHARS);
        // Operations on an empty drawer do nothing harmful.
        assert!(drawer.is_empty());
        assert!(drawer.rows().is_empty());
        assert!(drawer.search(&query("anything")).is_empty());
        assert!(drawer.grouped(HistoryFilter::All, &query("")).is_empty());
        assert_eq!(drawer.undo_delete(), Err(HistoryError::NothingToUndo));
        assert_eq!(drawer.request_delete("nope"), Err(HistoryError::NotFound));
    }
}
