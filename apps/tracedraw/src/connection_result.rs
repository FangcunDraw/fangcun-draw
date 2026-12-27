//! The per-capability result area of the connection manager (E71).
//!
//! The connection manager checks four capabilities ([`Capability`]) through
//! [`super::assistant::capability_check`]. This module turns the outcomes of
//! those checks into a row model for a result table: one row per capability
//! with its status, elapsed time, a bounded failure reason and an optional
//! bounded detail text. It is pure logic only: no interface, no file system,
//! no clock, no network and no threads, so it compiles for wasm32 and can be
//! tested without a running app.
//!
//! What it offers:
//! - [`CheckStatus`]: `NotDeclared`, `Pending`, `Success`, `Failure`, each with
//!   a stable snake_case [`CheckStatus::code`].
//! - [`CheckRow`]: the row model, holding the capability, the status, the
//!   elapsed milliseconds (bounded by [`MAX_ELAPSED_MS`]), a failure reason
//!   (bounded by [`MAX_REASON_CHARS`]) and an optional detail text (bounded by
//!   [`MAX_DETAIL_CHARS`]). Rows are built through constructors so the bounds
//!   always hold.
//! - [`ConnectionResultView`]: the whole table. It is built either from a slice
//!   of real check outcomes ([`Outcome`]) with [`ConnectionResultView::from_outcomes`],
//!   from the real container ([`CapabilityChecks`]) with
//!   [`ConnectionResultView::from_checks`], or from a caller-supplied set of
//!   rows with [`ConnectionResultView::from_rows`]. It filters by status, keeps
//!   per-status counts, tracks which rows are expanded and can be refreshed
//!   after a re-check while keeping the user's filter and expansion state.
//! - [`ResultFilter`]: `All`, `Success`, `Failure`, `Undeclared`, each with a
//!   stable snake_case [`ResultFilter::code`].
//! - [`ConnectionResultError`]: the typed refusals of a refresh, each with a
//!   unique stable snake_case [`ConnectionResultError::code`], English
//!   [`Display`](std::fmt::Display) and [`std::error::Error`].
//!
//! The module never echoes unbounded input: a caller's reason or detail text is
//! cut to its bound at a character boundary, and the errors carry fixed English
//! messages. Long reasons can be wrapped for a narrow panel with
//! [`ConnectionResultView::reason_lines`], which splits at character boundaries
//! (ASCII and Chinese) without ever splitting a character, limits the number of
//! lines and marks a truncated tail with an ellipsis line.

// The result table of the connections panel is wired to this module in a later
// PR (E71 is a logic-only Draft), so the API here is not called by the app yet.
// The repo allows dead code for such not-yet-wired code on every target.
#![allow(dead_code)]

use crate::assistant::capability_check::{Capability, CapabilityChecks, Outcome};

/// The most elapsed milliseconds a row keeps. A longer timing, for example a
/// service that hung before it was given up on, is clamped to this value so a
/// row never shows an absurd number.
pub const MAX_ELAPSED_MS: u64 = 600_000;

/// The most characters a failure reason keeps. Longer input is cut at a
/// character boundary, never in the middle of a multibyte character.
pub const MAX_REASON_CHARS: usize = 400;

/// The most characters an optional detail text keeps.
pub const MAX_DETAIL_CHARS: usize = 400;

/// The most lines [`ConnectionResultView::reason_lines`] returns for a reason.
/// A reason that needs more lines is cut to this many, the last line being the
/// ellipsis line.
pub const MAX_REASON_LINES: usize = 4;

/// The most capabilities a view can expand at once. It equals the number of
/// capabilities, so every capability can be open together.
pub const MAX_EXPANDED: usize = Capability::ALL.len();

/// The line that marks a reason cut short by [`MAX_REASON_LINES`].
pub const ELLIPSIS: &str = "...";

/// The status of one capability in the result area.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CheckStatus {
    /// The connection does not declare the capability, so it was never sent
    /// and is shown as unavailable.
    NotDeclared,
    /// The capability is declared but not checked yet.
    Pending,
    /// The check passed.
    Success,
    /// The check failed.
    Failure,
}

impl CheckStatus {
    /// The status as a stable snake_case code, for the interface table and
    /// for tests.
    pub fn code(self) -> &'static str {
        match self {
            CheckStatus::NotDeclared => "not_declared",
            CheckStatus::Pending => "pending",
            CheckStatus::Success => "success",
            CheckStatus::Failure => "failure",
        }
    }
}

/// The filter of the result area: which rows the table shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ResultFilter {
    /// Every row.
    #[default]
    All,
    /// Only passed rows.
    Success,
    /// Only failed rows.
    Failure,
    /// Only rows for capabilities the connection does not declare.
    Undeclared,
}

impl ResultFilter {
    /// The filter as a stable snake_case code.
    pub fn code(self) -> &'static str {
        match self {
            ResultFilter::All => "all",
            ResultFilter::Success => "success",
            ResultFilter::Failure => "failure",
            ResultFilter::Undeclared => "undeclared",
        }
    }

    /// Whether a row with `status` belongs to this filter.
    pub fn matches(self, status: CheckStatus) -> bool {
        match self {
            ResultFilter::All => true,
            ResultFilter::Success => status == CheckStatus::Success,
            ResultFilter::Failure => status == CheckStatus::Failure,
            ResultFilter::Undeclared => status == CheckStatus::NotDeclared,
        }
    }
}

/// Per-status counts of a view.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct StatusCounts {
    not_declared: usize,
    pending: usize,
    success: usize,
    failure: usize,
}

impl StatusCounts {
    /// How many rows are `NotDeclared`.
    pub fn not_declared(&self) -> usize {
        self.not_declared
    }

    /// How many rows are `Pending`.
    pub fn pending(&self) -> usize {
        self.pending
    }

    /// How many rows are `Success`.
    pub fn success(&self) -> usize {
        self.success
    }

    /// How many rows are `Failure`.
    pub fn failure(&self) -> usize {
        self.failure
    }

    /// How many rows are counted in total.
    pub fn total(&self) -> usize {
        self.not_declared + self.pending + self.success + self.failure
    }

    /// How many rows carry `status`.
    pub fn get(&self, status: CheckStatus) -> usize {
        match status {
            CheckStatus::NotDeclared => self.not_declared,
            CheckStatus::Pending => self.pending,
            CheckStatus::Success => self.success,
            CheckStatus::Failure => self.failure,
        }
    }
}

/// One row of the result area: a capability with its status, timing, a bounded
/// failure reason and an optional bounded detail text.
///
/// The fields are private and set through the constructors, so the elapsed time
/// stays within [`MAX_ELAPSED_MS`] and the reason and detail stay within
/// [`MAX_REASON_CHARS`] and [`MAX_DETAIL_CHARS`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CheckRow {
    capability: Capability,
    status: CheckStatus,
    elapsed_ms: Option<u64>,
    reason: Option<String>,
    detail: Option<String>,
}

impl CheckRow {
    /// A row for `capability` that is declared but not checked yet.
    pub fn pending(capability: Capability) -> CheckRow {
        CheckRow {
            capability,
            status: CheckStatus::Pending,
            elapsed_ms: None,
            reason: None,
            detail: None,
        }
    }

    /// A row for `capability` that a capability does not declare, so it was
    /// never sent.
    pub fn not_declared(capability: Capability) -> CheckRow {
        CheckRow {
            capability,
            status: CheckStatus::NotDeclared,
            elapsed_ms: None,
            reason: None,
            detail: None,
        }
    }

    /// A passed row for `capability` that took `elapsed_ms` (clamped to
    /// [`MAX_ELAPSED_MS`]).
    pub fn success(capability: Capability, elapsed_ms: Option<u64>) -> CheckRow {
        CheckRow {
            capability,
            status: CheckStatus::Success,
            elapsed_ms: clamp_elapsed(elapsed_ms),
            reason: None,
            detail: None,
        }
    }

    /// A failed row for `capability` that took `elapsed_ms` (clamped to
    /// [`MAX_ELAPSED_MS`]) and carries `reason` (bounded to
    /// [`MAX_REASON_CHARS`] at a character boundary).
    pub fn failure(capability: Capability, elapsed_ms: Option<u64>, reason: &str) -> CheckRow {
        CheckRow {
            capability,
            status: CheckStatus::Failure,
            elapsed_ms: clamp_elapsed(elapsed_ms),
            reason: Some(bound_chars(reason, MAX_REASON_CHARS)),
            detail: None,
        }
    }

    /// The same row with an optional detail text `detail`, bounded to
    /// [`MAX_DETAIL_CHARS`] at a character boundary.
    pub fn with_detail(mut self, detail: &str) -> CheckRow {
        self.detail = Some(bound_chars(detail, MAX_DETAIL_CHARS));
        self
    }

    /// Build a row from a real check outcome, reusing its status and failure
    /// key. The elapsed time is unknown here, so it is left empty; a passed
    /// outcome keeps its model id as the detail text.
    fn from_outcome(capability: Capability, outcome: &Outcome) -> CheckRow {
        match outcome {
            Outcome::Unchecked => CheckRow::pending(capability),
            Outcome::Passed { model, .. } => {
                let row = CheckRow::success(capability, None);
                match model {
                    Some(model) => row.with_detail(&format!("model={model}")),
                    None => row,
                }
            }
            // The failure key is the stable text the connection manager already
            // uses, so no message or key is duplicated or echoed here.
            Outcome::Failed(failure) => CheckRow::failure(capability, None, failure.key()),
            Outcome::Unsupported(_) => CheckRow::not_declared(capability),
        }
    }

    /// The capability this row is about.
    pub fn capability(&self) -> Capability {
        self.capability
    }

    /// The status of this row.
    pub fn status(&self) -> CheckStatus {
        self.status
    }

    /// The elapsed milliseconds, bounded by [`MAX_ELAPSED_MS`], if known.
    pub fn elapsed_ms(&self) -> Option<u64> {
        self.elapsed_ms
    }

    /// The bounded failure reason, if this row failed.
    pub fn reason(&self) -> Option<&str> {
        self.reason.as_deref()
    }

    /// The bounded detail text, if any.
    pub fn detail(&self) -> Option<&str> {
        self.detail.as_deref()
    }
}

/// The whole result area: one row per capability, a status filter, the counts
/// and the set of expanded capabilities.
#[derive(Debug, Clone, Default)]
pub struct ConnectionResultView {
    rows: Vec<CheckRow>,
    filter: ResultFilter,
    expanded: Vec<Capability>,
}

impl ConnectionResultView {
    /// An empty view: no rows, the `All` filter and nothing expanded.
    pub fn new() -> ConnectionResultView {
        ConnectionResultView::default()
    }

    /// Build a view from the real capability checks, one row per capability in
    /// [`Capability::ALL`] order.
    pub fn from_checks(checks: &CapabilityChecks) -> ConnectionResultView {
        let mut rows = Vec::with_capacity(Capability::ALL.len());
        for capability in Capability::ALL {
            rows.push(CheckRow::from_outcome(capability, checks.outcome(capability)));
        }
        ConnectionResultView {
            rows,
            filter: ResultFilter::All,
            expanded: Vec::new(),
        }
    }

    /// Build a view from a slice of real check outcomes. A missing capability
    /// becomes a `NotDeclared` row so the table always lists every capability in
    /// [`Capability::ALL`] order; a duplicated capability keeps its first entry.
    pub fn from_outcomes(outcomes: &[(Capability, Outcome)]) -> ConnectionResultView {
        let mut rows = Vec::with_capacity(Capability::ALL.len());
        for capability in Capability::ALL {
            let found = outcomes
                .iter()
                .find(|(candidate, _)| *candidate == capability);
            match found {
                Some((_, outcome)) => rows.push(CheckRow::from_outcome(capability, outcome)),
                None => rows.push(CheckRow::not_declared(capability)),
            }
        }
        ConnectionResultView {
            rows,
            filter: ResultFilter::All,
            expanded: Vec::new(),
        }
    }

    /// Build a view from a caller-supplied set of rows. Duplicate capabilities
    /// and more rows than there are capabilities are refused with a
    /// [`ConnectionResultError`]; see [`ConnectionResultView::refresh`].
    pub fn from_rows(rows: Vec<CheckRow>) -> Result<ConnectionResultView, ConnectionResultError> {
        let mut view = ConnectionResultView::new();
        view.refresh(rows)?;
        Ok(view)
    }

    /// Replace the rows with `rows` after a re-check, atomically.
    ///
    /// Kept: the current filter, and the expanded state of every capability
    /// still present (the entries of capabilities no longer present are
    /// dropped). Replaced: the status, elapsed time, reason and detail of every
    /// row. Rows are stored in [`Capability::ALL`] order.
    ///
    /// A duplicate capability or more rows than [`Capability::ALL`] length is
    /// refused with a [`ConnectionResultError`], and a refused refresh leaves
    /// the view exactly as it was.
    pub fn refresh(&mut self, rows: Vec<CheckRow>) -> Result<(), ConnectionResultError> {
        if rows.len() > Capability::ALL.len() {
            return Err(ConnectionResultError::TooManyRows);
        }
        let mut seen: Vec<Capability> = Vec::with_capacity(rows.len());
        for row in rows.iter() {
            if seen.contains(&row.capability()) {
                return Err(ConnectionResultError::DuplicateCapability);
            }
            seen.push(row.capability());
        }
        // Sort into capability order; the duplicate check above makes the key
        // unique.
        let mut ordered = rows;
        ordered.sort_by_key(|row| capability_order(row.capability()));
        // Keep the user's expansion only for capabilities still present.
        self.expanded.retain(|capability| seen.contains(capability));
        self.rows = ordered;
        Ok(())
    }

    /// How many rows the view holds.
    pub fn row_count(&self) -> usize {
        self.rows.len()
    }

    /// The rows matching `filter`, in capability order.
    pub fn rows(&self, filter: ResultFilter) -> Vec<&CheckRow> {
        self.rows
            .iter()
            .filter(|row| filter.matches(row.status()))
            .collect()
    }

    /// The row of `capability`, if the view has one.
    pub fn row(&self, capability: Capability) -> Option<&CheckRow> {
        self.rows.iter().find(|row| row.capability() == capability)
    }

    /// The per-status counts of every row (not of the current filter).
    pub fn counts(&self) -> StatusCounts {
        let mut tally = StatusCounts::default();
        for row in self.rows.iter() {
            match row.status() {
                CheckStatus::NotDeclared => tally.not_declared += 1,
                CheckStatus::Pending => tally.pending += 1,
                CheckStatus::Success => tally.success += 1,
                CheckStatus::Failure => tally.failure += 1,
            }
        }
        tally
    }

    /// Whether no row matches `filter`.
    pub fn is_empty(&self, filter: ResultFilter) -> bool {
        !self.rows.iter().any(|row| filter.matches(row.status()))
    }

    /// Whether any row failed.
    pub fn has_failures(&self) -> bool {
        self.rows
            .iter()
            .any(|row| row.status() == CheckStatus::Failure)
    }

    /// The filter the view keeps across a refresh.
    pub fn filter(&self) -> ResultFilter {
        self.filter
    }

    /// Set the filter the view keeps across a refresh.
    pub fn set_filter(&mut self, filter: ResultFilter) {
        self.filter = filter;
    }

    /// Whether `capability` is expanded.
    pub fn is_expanded(&self, capability: Capability) -> bool {
        self.expanded.iter().any(|candidate| *candidate == capability)
    }

    /// Expand or collapse `capability`. Expansion is bounded by
    /// [`MAX_EXPANDED`]; only real capabilities are stored, so the bound never
    /// rejects a capability that exists.
    pub fn set_expanded(&mut self, capability: Capability, expanded: bool) {
        if !expanded {
            self.expanded.retain(|candidate| *candidate != capability);
        } else if !self.is_expanded(capability) && self.expanded.len() < MAX_EXPANDED {
            self.expanded.push(capability);
        }
    }

    /// Toggle whether `capability` is expanded.
    pub fn toggle_expanded(&mut self, capability: Capability) {
        let open = self.is_expanded(capability);
        self.set_expanded(capability, !open);
    }

    /// How many capabilities are expanded.
    pub fn expanded_count(&self) -> usize {
        self.expanded.len()
    }

    /// Split the failure reason of `capability` into at most [`MAX_REASON_LINES`]
    /// lines of at most `width_chars` characters each.
    ///
    /// Lines are cut at character boundaries, so ASCII and Chinese text are
    /// never split inside a character. A reason that does not fit in the line
    /// budget ends with the [`ELLIPSIS`] line. A row without a reason, and any
    /// `width_chars` of 0 (no room for a character), yield no lines.
    pub fn reason_lines(&self, capability: Capability, width_chars: usize) -> Vec<String> {
        let Some(row) = self.row(capability) else {
            return Vec::new();
        };
        let Some(reason) = row.reason() else {
            return Vec::new();
        };
        wrap_chars(reason, width_chars)
    }
}

/// The refusal of a [`ConnectionResultView::refresh`] (or
/// [`ConnectionResultView::from_rows`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConnectionResultError {
    /// More rows were offered than there are capabilities.
    TooManyRows,
    /// The same capability appeared in more than one row.
    DuplicateCapability,
}

impl ConnectionResultError {
    /// The refusal as a stable snake_case code.
    pub fn code(self) -> &'static str {
        match self {
            ConnectionResultError::TooManyRows => "too_many_rows",
            ConnectionResultError::DuplicateCapability => "duplicate_capability",
        }
    }
}

impl std::fmt::Display for ConnectionResultError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let message = match self {
            ConnectionResultError::TooManyRows => "too many rows for the capability set",
            ConnectionResultError::DuplicateCapability => "a capability appears more than once",
        };
        f.write_str(message)
    }
}

impl std::error::Error for ConnectionResultError {}

/// The index of `capability` in [`Capability::ALL`], used to keep rows in
/// capability order.
fn capability_order(capability: Capability) -> usize {
    Capability::ALL
        .iter()
        .position(|candidate| *candidate == capability)
        .unwrap_or(usize::MAX)
}

/// `elapsed_ms` clamped to [`MAX_ELAPSED_MS`].
fn clamp_elapsed(elapsed_ms: Option<u64>) -> Option<u64> {
    elapsed_ms.map(|value| value.min(MAX_ELAPSED_MS))
}

/// The first `max_chars` characters of `text`, never splitting a character.
fn bound_chars(text: &str, max_chars: usize) -> String {
    text.chars().take(max_chars).collect()
}

/// Split `text` into lines of at most `width_chars` characters, at most
/// [`MAX_REASON_LINES`] lines, with an [`ELLIPSIS`] line when the text is cut.
fn wrap_chars(text: &str, width_chars: usize) -> Vec<String> {
    if width_chars == 0 {
        return Vec::new();
    }
    let characters: Vec<char> = text.chars().collect();
    if characters.is_empty() {
        return Vec::new();
    }
    let needed = characters.len().div_ceil(width_chars);
    if needed <= MAX_REASON_LINES {
        return segment_lines(&characters, width_chars, needed);
    }
    // The text needs more lines than fit: the first lines are full lines, the
    // last line is the ellipsis.
    let keep = MAX_REASON_LINES.saturating_sub(1);
    let mut lines = segment_lines(&characters, width_chars, keep);
    lines.push(ELLIPSIS.to_string());
    lines
}

/// `count` lines of `characters`, each of at most `width_chars` characters,
/// taken from the start.
fn segment_lines(characters: &[char], width_chars: usize, count: usize) -> Vec<String> {
    let mut lines = Vec::with_capacity(count);
    let mut start = 0;
    for _ in 0..count {
        if start >= characters.len() {
            break;
        }
        let line: String = characters
            .iter()
            .skip(start)
            .take(width_chars)
            .copied()
            .collect();
        start += line.chars().count();
        lines.push(line);
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows_of_all_statuses() -> Vec<CheckRow> {
        vec![
            CheckRow::success(Capability::Text, Some(120)),
            CheckRow::failure(Capability::Image, Some(80), "conn.cap_err_unauthorized"),
            CheckRow::not_declared(Capability::Vision),
            CheckRow::pending(Capability::Upscale),
        ]
    }

    #[test]
    fn status_codes_and_row_defaults() {
        assert_eq!(CheckStatus::NotDeclared.code(), "not_declared");
        assert_eq!(CheckStatus::Pending.code(), "pending");
        assert_eq!(CheckStatus::Success.code(), "success");
        assert_eq!(CheckStatus::Failure.code(), "failure");

        let pending = CheckRow::pending(Capability::Text);
        assert_eq!(pending.capability(), Capability::Text);
        assert_eq!(pending.status(), CheckStatus::Pending);
        assert_eq!(pending.elapsed_ms(), None);
        assert_eq!(pending.reason(), None);
        assert_eq!(pending.detail(), None);

        let not_declared = CheckRow::not_declared(Capability::Upscale);
        assert_eq!(not_declared.status(), CheckStatus::NotDeclared);

        // The elapsed time is clamped to the public bound.
        let success = CheckRow::success(Capability::Image, Some(MAX_ELAPSED_MS + 5_000));
        assert_eq!(success.elapsed_ms(), Some(MAX_ELAPSED_MS));

        // The reason is bounded at a character boundary.
        let long = "x".repeat(MAX_REASON_CHARS + 50);
        let failure = CheckRow::failure(Capability::Vision, Some(10), &long);
        let reason = failure.reason().unwrap_or_default();
        assert_eq!(reason.chars().count(), MAX_REASON_CHARS);

        // The detail is bounded too.
        let detail = "y".repeat(MAX_DETAIL_CHARS + 50);
        let with_detail = CheckRow::success(Capability::Text, None).with_detail(&detail);
        let text = with_detail.detail().unwrap_or_default();
        assert_eq!(text.chars().count(), MAX_DETAIL_CHARS);
    }

    #[test]
    fn counts_and_filters() {
        let view = ConnectionResultView::from_rows(rows_of_all_statuses()).expect("built");
        let counts = view.counts();
        assert_eq!(counts.success(), 1);
        assert_eq!(counts.failure(), 1);
        assert_eq!(counts.not_declared(), 1);
        assert_eq!(counts.pending(), 1);
        assert_eq!(counts.total(), 4);
        assert_eq!(counts.get(CheckStatus::Failure), 1);

        assert_eq!(view.rows(ResultFilter::All).len(), 4);
        assert_eq!(view.rows(ResultFilter::Success).len(), 1);
        assert_eq!(view.rows(ResultFilter::Failure).len(), 1);
        assert_eq!(view.rows(ResultFilter::Undeclared).len(), 1);
        assert!(view.has_failures());
        assert!(!view.is_empty(ResultFilter::Failure));
        assert!(ConnectionResultView::new().is_empty(ResultFilter::All));
    }

    #[test]
    fn filtering_keeps_capability_order() {
        // Offered out of order; the view stores them in Capability::ALL order.
        let rows = vec![
            CheckRow::failure(Capability::Upscale, Some(1), "upscale failed"),
            CheckRow::success(Capability::Text, Some(2)),
            CheckRow::failure(Capability::Image, Some(3), "image failed"),
            CheckRow::not_declared(Capability::Vision),
        ];
        let view = ConnectionResultView::from_rows(rows).expect("built");

        let all = view.rows(ResultFilter::All);
        let order: Vec<Capability> = all.iter().map(|row| row.capability()).collect();
        assert_eq!(order, Capability::ALL.to_vec());

        let failures = view.rows(ResultFilter::Failure);
        let failed: Vec<Capability> = failures.iter().map(|row| row.capability()).collect();
        assert_eq!(failed, vec![Capability::Image, Capability::Upscale]);

        let success = view.rows(ResultFilter::Success);
        assert_eq!(success.len(), 1);
        assert_eq!(success[0].capability(), Capability::Text);

        let undeclared = view.rows(ResultFilter::Undeclared);
        assert_eq!(undeclared.len(), 1);
        assert_eq!(undeclared[0].capability(), Capability::Vision);
    }

    #[test]
    fn expansion_toggles_and_stays_bounded() {
        let mut view = ConnectionResultView::from_rows(rows_of_all_statuses()).expect("built");
        assert!(!view.is_expanded(Capability::Text));
        view.toggle_expanded(Capability::Text);
        assert!(view.is_expanded(Capability::Text));
        view.toggle_expanded(Capability::Text);
        assert!(!view.is_expanded(Capability::Text));

        view.set_expanded(Capability::Text, true);
        view.set_expanded(Capability::Vision, true);
        view.set_expanded(Capability::Image, true);
        view.set_expanded(Capability::Upscale, true);
        assert_eq!(view.expanded_count(), MAX_EXPANDED);
        // Expanding again changes nothing and never exceeds the bound.
        view.set_expanded(Capability::Text, true);
        assert_eq!(view.expanded_count(), MAX_EXPANDED);
        view.set_expanded(Capability::Image, false);
        assert!(!view.is_expanded(Capability::Image));
        assert_eq!(view.expanded_count(), MAX_EXPANDED - 1);
    }

    #[test]
    fn expansion_survives_a_refresh() {
        let mut view = ConnectionResultView::from_rows(rows_of_all_statuses()).expect("built");
        view.set_expanded(Capability::Text, true);
        view.set_expanded(Capability::Image, true);

        view.refresh(vec![
            CheckRow::success(Capability::Text, Some(10)),
            CheckRow::failure(Capability::Image, Some(20), "now failing"),
            CheckRow::not_declared(Capability::Vision),
            CheckRow::success(Capability::Upscale, Some(30)),
        ])
        .expect("refreshed");

        assert!(view.is_expanded(Capability::Text));
        assert!(view.is_expanded(Capability::Image));
        assert_eq!(
            view.row(Capability::Image).map(|row| row.status()),
            Some(CheckStatus::Failure)
        );
    }

    #[test]
    fn refresh_replaces_rows_and_drops_stale_expansions() {
        let mut view = ConnectionResultView::from_rows(rows_of_all_statuses()).expect("built");
        view.set_expanded(Capability::Vision, true);
        view.set_expanded(Capability::Image, true);
        view.set_filter(ResultFilter::Failure);

        // The new set no longer has Vision.
        view.refresh(vec![
            CheckRow::success(Capability::Text, Some(11)),
            CheckRow::success(Capability::Image, Some(22)),
        ])
        .expect("refreshed");

        assert_eq!(view.row_count(), 2);
        assert_eq!(
            view.row(Capability::Text).map(|row| row.status()),
            Some(CheckStatus::Success)
        );
        // Vision is gone, so its expansion was dropped; Image stayed.
        assert!(!view.is_expanded(Capability::Vision));
        assert!(view.is_expanded(Capability::Image));
        // The filter is kept.
        assert_eq!(view.filter(), ResultFilter::Failure);
        assert!(view.is_empty(ResultFilter::Failure));
    }

    #[test]
    fn duplicate_capability_is_refused() {
        let mut view = ConnectionResultView::from_rows(rows_of_all_statuses()).expect("built");
        let result = view.refresh(vec![
            CheckRow::success(Capability::Text, Some(1)),
            CheckRow::failure(Capability::Text, Some(2), "twice"),
        ]);
        assert_eq!(result, Err(ConnectionResultError::DuplicateCapability));
        // The view is untouched.
        assert_eq!(view.row_count(), 4);
        assert_eq!(
            view.row(Capability::Text).map(|row| row.status()),
            Some(CheckStatus::Success)
        );
    }

    #[test]
    fn too_many_rows_are_refused() {
        let mut view = ConnectionResultView::from_rows(rows_of_all_statuses()).expect("built");
        let mut rows = vec![
            CheckRow::pending(Capability::Text),
            CheckRow::pending(Capability::Vision),
            CheckRow::pending(Capability::Image),
            CheckRow::pending(Capability::Upscale),
        ];
        rows.push(CheckRow::pending(Capability::Text));
        let result = view.refresh(rows);
        assert_eq!(result, Err(ConnectionResultError::TooManyRows));
        assert_eq!(view.row_count(), 4);
    }

    #[test]
    fn failed_refresh_preserves_state() {
        let mut view = ConnectionResultView::from_rows(rows_of_all_statuses()).expect("built");
        view.set_expanded(Capability::Text, true);
        view.set_filter(ResultFilter::Success);

        let result = view.refresh(vec![
            CheckRow::failure(Capability::Image, Some(5), "a"),
            CheckRow::failure(Capability::Image, Some(6), "b"),
        ]);
        assert!(result.is_err());

        // Rows, expansion and filter are exactly as before.
        assert_eq!(view.row_count(), 4);
        assert!(view.is_expanded(Capability::Text));
        assert_eq!(view.filter(), ResultFilter::Success);
        assert_eq!(
            view.row(Capability::Image).map(|row| row.status()),
            Some(CheckStatus::Failure)
        );
        assert_eq!(
            view.row(Capability::Vision).map(|row| row.status()),
            Some(CheckStatus::NotDeclared)
        );
    }

    #[test]
    fn reason_lines_wrap_ascii_without_splitting_chars() {
        let row = CheckRow::failure(Capability::Text, Some(1), "abcdefghijklmnopqr");
        let view = ConnectionResultView::from_rows(vec![row]).expect("built");
        let lines = view.reason_lines(Capability::Text, 5);
        assert_eq!(lines, vec!["abcde", "fghij", "klmno", "pqr"]);
        // Joined back, the text is whole because it fits in the line budget.
        assert_eq!(lines.concat(), "abcdefghijklmnopqr");
    }

    #[test]
    fn reason_lines_wrap_chinese_without_splitting_chars() {
        let reason = "连接测试失败原因为网络超时";
        let row = CheckRow::failure(Capability::Image, Some(3), reason);
        let view = ConnectionResultView::from_rows(vec![row]).expect("built");
        let lines = view.reason_lines(Capability::Image, 4);
        for line in &lines {
            assert!(line.chars().count() <= 4, "line {line:?} within width");
        }
        assert_eq!(lines.concat(), reason);
        // Four characters per line, never half a character.
        assert_eq!(lines[0].chars().count(), 4);
    }

    #[test]
    fn reason_lines_width_zero_is_empty() {
        let row = CheckRow::failure(Capability::Text, Some(1), "abcdef");
        let view = ConnectionResultView::from_rows(vec![row]).expect("built");
        assert!(view.reason_lines(Capability::Text, 0).is_empty());
        // A row without a reason has no lines at any width.
        assert!(view.reason_lines(Capability::Vision, 10).is_empty());
    }

    #[test]
    fn reason_lines_are_bounded_with_an_ellipsis() {
        let long = "0123456789".repeat(10); // 100 chars, needs 20 lines at width 5.
        let row = CheckRow::failure(Capability::Text, Some(1), &long);
        let view = ConnectionResultView::from_rows(vec![row]).expect("built");
        let lines = view.reason_lines(Capability::Text, 5);
        assert_eq!(lines.len(), MAX_REASON_LINES);
        assert_eq!(lines[MAX_REASON_LINES - 1], ELLIPSIS);
        for line in &lines[..MAX_REASON_LINES - 1] {
            assert_eq!(line.chars().count(), 5);
        }
    }

    #[test]
    fn error_codes_are_unique_and_non_empty() {
        let errors = [
            ConnectionResultError::TooManyRows,
            ConnectionResultError::DuplicateCapability,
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
            ConnectionResultError::TooManyRows,
            ConnectionResultError::DuplicateCapability,
        ] {
            assert!(!error.to_string().is_empty());
            let as_error: &dyn std::error::Error = &error;
            assert_eq!(as_error.to_string(), error.to_string());
        }
        assert_eq!(
            ConnectionResultError::TooManyRows.to_string(),
            "too many rows for the capability set"
        );
        assert_eq!(
            ConnectionResultError::DuplicateCapability.to_string(),
            "a capability appears more than once"
        );
    }

    #[test]
    fn from_outcomes_and_from_checks_map_real_outcomes() {
        let outcomes = vec![
            (
                Capability::Text,
                Outcome::Passed {
                    text: true,
                    tools: false,
                    model: Some("gpt-test".to_string()),
                },
            ),
            (
                Capability::Image,
                Outcome::Failed(crate::assistant::capability_check::Failure::Unauthorized),
            ),
            (
                Capability::Vision,
                Outcome::Unsupported(
                    crate::assistant::capability_check::Unsupported::NotDeclared,
                ),
            ),
            (Capability::Upscale, Outcome::Unchecked),
        ];
        let view = ConnectionResultView::from_outcomes(&outcomes);
        assert_eq!(
            view.row(Capability::Text).map(|row| row.status()),
            Some(CheckStatus::Success)
        );
        assert_eq!(
            view.row(Capability::Text).and_then(|row| row.detail()),
            Some("model=gpt-test")
        );
        assert_eq!(
            view.row(Capability::Image).map(|row| row.status()),
            Some(CheckStatus::Failure)
        );
        assert_eq!(
            view.row(Capability::Image).and_then(|row| row.reason()),
            Some("conn.cap_err_unauthorized")
        );
        assert_eq!(
            view.row(Capability::Vision).map(|row| row.status()),
            Some(CheckStatus::NotDeclared)
        );
        assert_eq!(
            view.row(Capability::Upscale).map(|row| row.status()),
            Some(CheckStatus::Pending)
        );

        // A missing capability becomes NotDeclared.
        let partial = vec![(Capability::Text, Outcome::Unchecked)];
        let partial_view = ConnectionResultView::from_outcomes(&partial);
        assert_eq!(partial_view.row_count(), Capability::ALL.len());
        assert_eq!(
            partial_view.row(Capability::Vision).map(|row| row.status()),
            Some(CheckStatus::NotDeclared)
        );
    }

    #[test]
    fn extreme_input_never_panics() {
        // Empty refresh is fine and clears nothing on a fresh view.
        let mut view = ConnectionResultView::new();
        assert!(view.refresh(Vec::new()).is_ok());
        assert_eq!(view.row_count(), 0);

        // A very long reason is bounded and wraps without panic.
        let huge = "很长的错误信息".repeat(5_000);
        let row = CheckRow::failure(Capability::Text, Some(u64::MAX), &huge);
        let view = ConnectionResultView::from_rows(vec![row]).expect("built");
        assert_eq!(
            view.row(Capability::Text).and_then(|row| row.elapsed_ms()),
            Some(MAX_ELAPSED_MS)
        );
        let lines = view.reason_lines(Capability::Text, usize::MAX);
        assert!(!lines.is_empty());
        assert!(view.reason_lines(Capability::Text, 1).len() <= MAX_REASON_LINES);

        // An empty outcome slice and an empty reason are fine.
        let empty_view = ConnectionResultView::from_outcomes(&[]);
        assert_eq!(empty_view.row_count(), Capability::ALL.len());
        let empty_reason = CheckRow::failure(Capability::Image, None, "");
        let empty_view = ConnectionResultView::from_rows(vec![empty_reason]).expect("built");
        assert!(empty_view.reason_lines(Capability::Image, 8).is_empty());
    }
}
