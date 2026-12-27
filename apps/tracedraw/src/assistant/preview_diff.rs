//! Preview and applied change comparison (E68): a standalone, pure-logic
//! model of the assistant's change comparison card.
//!
//! The card shows the steps of a multi-step preview as rows, one row per
//! step, with a checkbox on each row deciding whether the host applies
//! that step. This module owns only the data and the small set of
//! operations the card needs; it never renders, never edits the drawing
//! and never reads the clock, the file system, the environment, the
//! network or the process. It is therefore safe on `wasm32`, deterministic
//! and cheap to test.
//!
//! The rules the module encodes:
//! - A [`PreviewDiff`] is built from a real [`SequencePreview`],
//!   so every row is backed by an actual step and its before and after
//!   boxes; a row also carries a bounded label derived from the step kind
//!   (a move direction and distance, or a font-size factor). The step
//!   kind is the only source of the label, so no user free text is echoed
//!   and the label length is capped at [`MAX_LABEL_CHARS`].
//! - Every row starts checked; the host applies exactly the checked rows.
//!   [`PreviewDiff::apply_scope`] returns the ordered, distinct step
//!   indices to hand to the existing sequence or batch executor, so one
//!   undo restores the original and unchecked rows are left untouched.
//! - While a preview is being shown the notice is [`DiffNotice::NotYetChanged`]:
//!   the original has not been changed yet. Applying switches it to
//!   [`DiffNotice::Applied`]; cancelling or closing switches it to
//!   [`DiffNotice::Cancelled`]. [`PreviewDiff::cancel`] never mutates the
//!   document (this module holds no `&mut App`) and returns no application
//!   scope.
//! - The layout is chosen by [`layout`] from the available width: side by
//!   side at or above [`STACK_BELOW_PX`], stacked below it.
//!
//! The host is responsible for the actual edit: it calls
//! [`PreviewDiff::apply_scope`] and passes the returned step indices to the
//! existing `sequence` or `batch` executor. That executor runs the steps
//! as one plan, so a single undo restores the original, and any unchecked
//! row is simply not in the scope and is therefore not applied.

use crate::assistant::intent::Intent;
use crate::assistant::movement::MoveDirection;
use crate::assistant::sequence::{SequencePreview, StepPreview};
use std::fmt;
use tracedraw_core::geometry::Rect;

/// Most rows one diff may carry. It matches the plan limits
/// (`batch::MAX_STEPS`, re-used by `sequence`), so a real preview never
/// exceeds it; a caller that hands in more rows has the tail truncated
/// and the flag set instead of growing without bound.
pub const MAX_ROWS: usize = crate::assistant::batch::MAX_STEPS;

/// Longest label kept per row, in characters. The label is built from the
/// step kind, and this cap keeps it bounded even if a future step kind
/// carries more text.
pub const MAX_LABEL_CHARS: usize = 48;

/// Widest width, in pixels, at which the card still stacks vertically.
/// The layout is stacked strictly below this width and side by side at
/// this width or above, so exactly at the threshold it is
/// [`DiffLayout::SideBySide`].
pub const STACK_BELOW_PX: f32 = 480.0;

/// How far apart two boxes must be, in mm, before they count as changed.
/// It absorbs floating-point noise so a near-identical box is unchanged.
const BOUNDS_EPS: f64 = 1e-6;

/// One row of the comparison card: one step of the preview.
#[derive(Debug, Clone, PartialEq)]
pub struct DiffRow {
    /// Stable id of the row: the step index in the preview. Distinct
    /// across the rows of one diff.
    pub step: usize,
    /// Bounded label built from the step kind, never user free text.
    pub label: String,
    /// The box the step acts on before it runs, when known.
    pub before: Option<Rect>,
    /// The box the step acts on after it runs, when known.
    pub after: Option<Rect>,
    /// Whether the step changes the geometry (before and after differ
    /// beyond a small tolerance).
    pub changed: bool,
    /// Whether the host applies this row. Defaults to true.
    pub checked: bool,
}

impl DiffRow {
    /// Build a row, deriving the change flag from the before and after
    /// boxes and bounding the label to [`MAX_LABEL_CHARS`].
    pub fn new(
        step: usize,
        label: impl Into<String>,
        before: Option<Rect>,
        after: Option<Rect>,
    ) -> DiffRow {
        DiffRow {
            step,
            label: bound_label(label.into()),
            before,
            after,
            changed: bounds_differ(before, after),
            checked: true,
        }
    }

    /// Build a row from a real step of a preview.
    fn from_step(step: usize, preview: &StepPreview) -> DiffRow {
        DiffRow::new(
            step,
            label_of(&preview.intent),
            Some(preview.before),
            Some(preview.after),
        )
    }
}

/// The notice state of the card: whether the original has been changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiffNotice {
    /// A preview is shown and the original has not been changed yet.
    NotYetChanged,
    /// The checked changes have been applied to the original.
    Applied,
    /// The preview was cancelled or closed; nothing was applied.
    Cancelled,
}

impl DiffNotice {
    /// A stable short code for the notice, never changing.
    pub fn code(self) -> &'static str {
        match self {
            DiffNotice::NotYetChanged => "not_yet_changed",
            DiffNotice::Applied => "applied",
            DiffNotice::Cancelled => "cancelled",
        }
    }

    /// The fixed English message shown for the notice.
    pub fn message(self) -> &'static str {
        match self {
            DiffNotice::NotYetChanged => "The original has not been changed yet.",
            DiffNotice::Applied => "The changes have been applied to the original.",
            DiffNotice::Cancelled => "The preview was cancelled. The original is unchanged.",
        }
    }
}

/// Why a diff refused a row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiffError {
    /// Two rows carry the same step id.
    DuplicateStep(usize),
    /// The row index or step id does not exist.
    UnknownRow(usize),
}

impl DiffError {
    /// A stable snake_case code, unique across the variants.
    pub fn code(self) -> &'static str {
        match self {
            DiffError::DuplicateStep(_) => "duplicate_step",
            DiffError::UnknownRow(_) => "unknown_row",
        }
    }
}

impl fmt::Display for DiffError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            DiffError::DuplicateStep(index) => {
                write!(f, "duplicate step id at row {index}")
            }
            DiffError::UnknownRow(index) => write!(f, "unknown row {index}"),
        }
    }
}

impl std::error::Error for DiffError {}

/// Which way the comparison card lays its before and after boxes out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiffLayout {
    /// Before and after side by side (wide card).
    SideBySide,
    /// Before above after (narrow card).
    Stacked,
}

/// Choose the layout for a card of the given width in pixels. The card
/// stacks strictly below [`STACK_BELOW_PX`] and is side by side at or
/// above it, so exactly at the threshold it is [`DiffLayout::SideBySide`].
pub fn layout(width_px: f32) -> DiffLayout {
    if width_px < STACK_BELOW_PX {
        DiffLayout::Stacked
    } else {
        DiffLayout::SideBySide
    }
}

/// The comparison card: the rows of a preview and whether the changes
/// have been applied.
#[derive(Debug, Clone, PartialEq)]
pub struct PreviewDiff {
    rows: Vec<DiffRow>,
    notice: DiffNotice,
    truncated: bool,
}

impl PreviewDiff {
    /// Build the card from a real preview, one row per step, all checked.
    /// A preview longer than [`MAX_ROWS`] has its tail truncated and the
    /// flag set (a real preview never exceeds the limit).
    pub fn from_preview(preview: &SequencePreview) -> PreviewDiff {
        Self::from_steps(&preview.steps)
    }

    pub(super) fn from_steps(steps: &[StepPreview]) -> PreviewDiff {
        let mut rows: Vec<DiffRow> = Vec::new();
        let mut truncated = false;
        for (index, step) in steps.iter().enumerate() {
            if index >= MAX_ROWS {
                truncated = true;
                break;
            }
            rows.push(DiffRow::from_step(index, step));
        }
        PreviewDiff {
            rows,
            notice: DiffNotice::NotYetChanged,
            truncated,
        }
    }

    /// Build the card from caller-supplied rows plus the preview they
    /// belong to. Rows beyond [`MAX_ROWS`] are truncated with the flag
    /// set, duplicate step ids are refused, and a step id the preview does
    /// not have is refused.
    pub fn from_rows(
        rows: Vec<DiffRow>,
        preview: &SequencePreview,
    ) -> Result<PreviewDiff, DiffError> {
        let mut kept = rows;
        let mut truncated = false;
        if kept.len() > MAX_ROWS {
            kept.truncate(MAX_ROWS);
            truncated = true;
        }
        for row in &mut kept {
            row.label = bound_label(std::mem::take(&mut row.label));
        }
        let mut seen: Vec<usize> = Vec::with_capacity(kept.len());
        for row in &kept {
            if seen.contains(&row.step) {
                return Err(DiffError::DuplicateStep(row.step));
            }
            seen.push(row.step);
        }
        for row in &kept {
            if row.step >= preview.steps.len() {
                return Err(DiffError::UnknownRow(row.step));
            }
        }
        Ok(PreviewDiff {
            rows: kept,
            notice: DiffNotice::NotYetChanged,
            truncated,
        })
    }

    /// The rows, in step order.
    pub fn rows(&self) -> &[DiffRow] {
        &self.rows
    }

    /// The rows the host will apply (checked), in step order.
    pub fn checked_rows(&self) -> Vec<&DiffRow> {
        self.rows.iter().filter(|row| row.checked).collect()
    }

    /// How many rows are unchecked.
    pub fn unchecked_count(&self) -> usize {
        self.rows.iter().filter(|row| !row.checked).count()
    }

    /// How many rows change the geometry.
    pub fn changed_count(&self) -> usize {
        self.rows.iter().filter(|row| row.changed).count()
    }

    /// How many rows the card has.
    pub fn total(&self) -> usize {
        self.rows.len()
    }

    /// Whether the card has no row.
    pub fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }

    /// Whether the tail of the supplied rows was truncated.
    pub fn truncated(&self) -> bool {
        self.truncated
    }

    /// The current notice state.
    pub fn notice(&self) -> DiffNotice {
        self.notice
    }

    /// Whether the original has not been changed yet (still previewing).
    pub fn is_not_yet_changed(&self) -> bool {
        self.notice == DiffNotice::NotYetChanged
    }

    /// Check or uncheck one row by its index. A missing index is refused
    /// with [`DiffError::UnknownRow`].
    pub fn set_checked(&mut self, index: usize, checked: bool) -> Result<(), DiffError> {
        match self.rows.get_mut(index) {
            Some(row) => {
                row.checked = checked;
                Ok(())
            }
            None => Err(DiffError::UnknownRow(index)),
        }
    }

    /// Check every row.
    pub fn check_all(&mut self) {
        for row in &mut self.rows {
            row.checked = true;
        }
    }

    /// Uncheck every row.
    pub fn uncheck_all(&mut self) {
        for row in &mut self.rows {
            row.checked = false;
        }
    }

    /// The ordered, distinct step indices the host will apply. While the
    /// original has not been changed yet this is the checked rows in step
    /// order; after applying or cancelling it is empty, because there is
    /// nothing left to apply. Unchecked rows are never in the scope.
    pub fn apply_scope(&self) -> Vec<usize> {
        if self.notice != DiffNotice::NotYetChanged {
            return Vec::new();
        }
        let mut scope: Vec<usize> = Vec::new();
        for row in &self.rows {
            if row.checked && !scope.contains(&row.step) {
                scope.push(row.step);
            }
        }
        scope
    }

    /// Mark the changes as applied to the original (the host calls this
    /// after the executor succeeds). Afterwards the scope is empty.
    pub fn mark_applied(&mut self) {
        self.notice = DiffNotice::Applied;
    }

    /// Cancel or close the preview. The notice becomes
    /// [`DiffNotice::Cancelled`] and no application scope is returned. It
    /// never mutates the document: this module holds no `&mut App`.
    pub fn cancel(&mut self) -> Vec<usize> {
        self.notice = DiffNotice::Cancelled;
        Vec::new()
    }
}

/// The label of a step, built only from its kind and bounded numeric
/// values, so no user free text is echoed. The result is capped by the
/// caller through [`bound_label`].
fn label_of(intent: &Intent) -> String {
    match intent {
        Intent::Move {
            direction,
            distance_mm,
        } => {
            let verb = match direction {
                MoveDirection::Up => "move up",
                MoveDirection::Down => "move down",
                MoveDirection::Left => "move left",
                MoveDirection::Right => "move right",
            };
            format!("{verb} {distance_mm:.1} mm")
        }
        Intent::ScaleFont { factor } => format!("font size x{factor:.2}"),
    }
}

/// Cap a label to [`MAX_LABEL_CHARS`] characters.
fn bound_label(label: String) -> String {
    if label.chars().count() > MAX_LABEL_CHARS {
        label.chars().take(MAX_LABEL_CHARS).collect()
    } else {
        label
    }
}

/// Whether two boxes differ enough to count as changed. A box present on
/// one side only counts as changed; two missing boxes do not.
fn bounds_differ(before: Option<Rect>, after: Option<Rect>) -> bool {
    match (before, after) {
        (Some(a), Some(b)) => {
            (a.x0 - b.x0).abs() > BOUNDS_EPS
                || (a.y0 - b.y0).abs() > BOUNDS_EPS
                || (a.x1 - b.x1).abs() > BOUNDS_EPS
                || (a.y1 - b.y1).abs() > BOUNDS_EPS
        }
        (None, None) => false,
        _ => true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::App;
    use crate::assistant::sequence;
    use tracedraw_core::document::ShapeKind;
    use tracedraw_core::{Point, ShapeId, TextSpan};

    fn text(app: &mut App, content: &str, size: f64) -> ShapeId {
        app.new_shape(ShapeKind::Text {
            spans: vec![TextSpan::new(content, "Arial", size)],
            origin: Point::new(30.0, 40.0),
            frame: None,
            align: Default::default(),
            para: Default::default(),
            on_path: None,
        })
        .expect("a text")
    }

    fn rect(app: &mut App) -> ShapeId {
        app.new_shape(ShapeKind::Rect {
            rect: Rect::new(10.0, 10.0, 40.0, 30.0),
            radius: 0.0,
            corners: None,
        })
        .expect("a rect")
    }

    fn two_step_preview(app: &mut App) -> SequencePreview {
        let id = text(app, "标题", 24.0);
        app.select(vec![id]);
        sequence::from_text(app, "把标题上移 3 毫米，字号增加 20%").expect("a sequence preview")
    }

    /// Rows follow the real preview steps and carry bounded labels built
    /// from the step kind.
    #[test]
    fn rows_follow_the_preview_steps_and_carry_bounded_labels() {
        let mut app = App::headless();
        let preview = two_step_preview(&mut app);
        let diff = PreviewDiff::from_preview(&preview);
        assert_eq!(diff.total(), 2);
        assert!(!diff.is_empty());
        assert!(!diff.truncated());
        assert_eq!(diff.changed_count(), 2);
        assert_eq!(diff.rows()[0].step, 0);
        assert_eq!(diff.rows()[1].step, 1);
        assert!(diff.rows()[0].label.starts_with("move up"));
        assert!(diff.rows()[1].label.starts_with("font size"));
        for row in diff.rows() {
            assert!(row.label.chars().count() <= MAX_LABEL_CHARS);
            assert!(row.before.is_some() && row.after.is_some());
        }
        assert_eq!(diff.notice(), DiffNotice::NotYetChanged);
    }

    /// Every row starts checked.
    #[test]
    fn every_row_starts_checked() {
        let mut app = App::headless();
        let preview = two_step_preview(&mut app);
        let diff = PreviewDiff::from_preview(&preview);
        assert_eq!(diff.checked_rows().len(), diff.total());
        assert_eq!(diff.unchecked_count(), 0);
        assert!(diff.rows().iter().all(|row| row.checked));
    }

    /// Toggling one row updates the counts, and check all and uncheck all
    /// move every row.
    #[test]
    fn toggling_and_bulk_checks_update_the_counts() {
        let mut app = App::headless();
        let preview = two_step_preview(&mut app);
        let mut diff = PreviewDiff::from_preview(&preview);

        assert_eq!(diff.set_checked(0, false), Ok(()));
        assert_eq!(diff.unchecked_count(), 1);
        assert_eq!(diff.checked_rows().len(), 1);

        diff.check_all();
        assert_eq!(diff.unchecked_count(), 0);
        assert_eq!(diff.checked_rows().len(), 2);

        diff.uncheck_all();
        assert_eq!(diff.checked_rows().len(), 0);
        assert_eq!(diff.unchecked_count(), 2);
    }

    /// Unchecked rows are excluded from the apply scope.
    #[test]
    fn unchecked_rows_are_excluded_from_the_apply_scope() {
        let mut app = App::headless();
        let preview = two_step_preview(&mut app);
        let mut diff = PreviewDiff::from_preview(&preview);

        diff.set_checked(1, false).expect("row one");
        assert_eq!(diff.apply_scope(), vec![0]);

        diff.set_checked(1, true).expect("row one");
        diff.set_checked(0, false).expect("row zero");
        assert_eq!(diff.apply_scope(), vec![1]);
    }

    /// The apply scope is the distinct step indices in order.
    #[test]
    fn the_apply_scope_is_ordered_and_distinct() {
        let mut app = App::headless();
        let preview = two_step_preview(&mut app);
        let diff = PreviewDiff::from_preview(&preview);
        let scope = diff.apply_scope();
        assert_eq!(scope, vec![0, 1]);
        let mut unique = scope.clone();
        unique.sort_unstable();
        unique.dedup();
        assert_eq!(unique, scope);
    }

    /// Cancel moves to the cancelled notice and yields no scope, and the
    /// scope stays empty afterwards.
    #[test]
    fn cancel_moves_to_the_cancelled_notice_with_no_scope() {
        let mut app = App::headless();
        let preview = two_step_preview(&mut app);
        let mut diff = PreviewDiff::from_preview(&preview);

        let scope = diff.cancel();
        assert!(scope.is_empty());
        assert_eq!(diff.notice(), DiffNotice::Cancelled);
        assert_eq!(diff.notice().code(), "cancelled");
        assert!(!diff.is_not_yet_changed());
        assert!(diff.apply_scope().is_empty());
    }

    /// The notice starts as not yet changed; applying clears the scope.
    #[test]
    fn the_notice_starts_not_yet_changed_then_applied() {
        let mut app = App::headless();
        let preview = two_step_preview(&mut app);
        let mut diff = PreviewDiff::from_preview(&preview);

        assert_eq!(diff.notice(), DiffNotice::NotYetChanged);
        assert!(diff.is_not_yet_changed());
        assert_eq!(
            diff.notice().message(),
            "The original has not been changed yet."
        );
        assert!(!diff.apply_scope().is_empty());

        diff.mark_applied();
        assert_eq!(diff.notice(), DiffNotice::Applied);
        assert_eq!(diff.notice().code(), "applied");
        assert!(diff.apply_scope().is_empty());
    }

    /// Duplicate step ids, unknown step ids and setting a missing row are
    /// refused.
    #[test]
    fn duplicate_and_unknown_rows_are_refused() {
        let mut app = App::headless();
        let preview = two_step_preview(&mut app);

        let duplicate = vec![
            DiffRow::new(0, "a", None, None),
            DiffRow::new(0, "b", None, None),
        ];
        assert!(matches!(
            PreviewDiff::from_rows(duplicate, &preview),
            Err(DiffError::DuplicateStep(0))
        ));

        let unknown = vec![DiffRow::new(5, "z", None, None)];
        assert!(matches!(
            PreviewDiff::from_rows(unknown, &preview),
            Err(DiffError::UnknownRow(5))
        ));

        let mut diff = PreviewDiff::from_preview(&preview);
        assert_eq!(diff.set_checked(9, true), Err(DiffError::UnknownRow(9)));
        assert_eq!(diff.set_checked(0, false), Ok(()));
    }

    /// Rows beyond the limit are truncated with the flag set and real
    /// step ids stay valid.
    #[test]
    fn rows_beyond_the_limit_are_truncated() {
        let mut app = App::headless();
        let rect_id = rect(&mut app);
        app.select(vec![rect_id]);
        let intents = vec![
            Intent::Move {
                direction: MoveDirection::Up,
                distance_mm: 1.0,
            };
            MAX_ROWS
        ];
        let preview = sequence::build(&app, &intents).expect("a preview");
        assert_eq!(preview.steps.len(), MAX_ROWS);

        let rows: Vec<DiffRow> = (0..(MAX_ROWS + 5))
            .map(|index| DiffRow::new(index, format!("row {index}"), None, None))
            .collect();
        assert_eq!(rows.len(), MAX_ROWS + 5);

        let diff = PreviewDiff::from_rows(rows, &preview).expect("a diff");
        assert_eq!(diff.total(), MAX_ROWS);
        assert!(diff.truncated());
    }

    /// The layout threshold is deterministic, and exactly at the threshold
    /// it is side by side.
    #[test]
    fn layout_threshold_boundaries() {
        assert_eq!(layout(STACK_BELOW_PX), DiffLayout::SideBySide);
        assert_eq!(layout(STACK_BELOW_PX - 1.0), DiffLayout::Stacked);
        assert_eq!(layout(0.0), DiffLayout::Stacked);
        assert_eq!(layout(STACK_BELOW_PX + 1.0), DiffLayout::SideBySide);
    }

    /// Every error code is unique and stable, and the notice codes and
    /// messages are fixed.
    #[test]
    fn error_and_notice_codes_are_unique_and_stable() {
        let duplicate = DiffError::DuplicateStep(0).code();
        let unknown = DiffError::UnknownRow(0).code();
        assert_eq!(duplicate, "duplicate_step");
        assert_eq!(unknown, "unknown_row");
        assert_ne!(duplicate, unknown);

        assert_eq!(DiffNotice::NotYetChanged.code(), "not_yet_changed");
        assert_eq!(DiffNotice::Applied.code(), "applied");
        assert_eq!(DiffNotice::Cancelled.code(), "cancelled");
        assert!(!DiffNotice::Applied.message().is_empty());
    }

    /// The error implements Display and std::error::Error.
    #[test]
    fn the_error_displays_and_is_an_error() {
        let duplicate = DiffError::DuplicateStep(2);
        assert_eq!(duplicate.to_string(), "duplicate step id at row 2");
        let unknown = DiffError::UnknownRow(7);
        assert_eq!(unknown.to_string(), "unknown row 7");
        let boxed: Box<dyn std::error::Error> = Box::new(duplicate);
        assert!(!boxed.to_string().is_empty());
    }

    /// An empty preview yields an empty card without panicking.
    #[test]
    fn an_empty_preview_is_empty_without_panicking() {
        let mut app = App::headless();
        let mut preview = two_step_preview(&mut app);
        preview.steps.clear();

        let diff = PreviewDiff::from_preview(&preview);
        assert!(diff.is_empty());
        assert_eq!(diff.total(), 0);
        assert_eq!(diff.changed_count(), 0);
        assert_eq!(diff.unchecked_count(), 0);
        assert!(diff.checked_rows().is_empty());
        assert!(diff.apply_scope().is_empty());
    }
}
