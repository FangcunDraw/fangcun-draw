//! Layer drag auto-expand and insertion indicator (E143, issue #459).
//!
//! Dragging an object row over a collapsed group should open that group after
//! the pointer rests on it for a moment, and draw an insertion line where
//! the row would land. Cancelling the drag must put every group that the
//! drag opened back to its earlier collapsed state, exactly. This module
//! carries only the rules behind that behaviour: the drag state machine, a
//! clock-free dwell counter, the bookkeeping of the groups a drag expanded,
//! and the insertion indicator computed from the document tree. There is no
//! interface, no language pack, no clock, no file access and no network
//! here, so the same code runs on the desktop and in the browser.
//!
//! The host owns a [`DragController`], calls [`DragController::begin`] with
//! the dragged row, calls [`DragController::hover`] with each hovered row it
//! reads from the flattened tree (see `crate::layer_tree`), and asks
//! [`DragController::indicator`] for the drop line. On a drop it calls
//! [`DragController::commit`]; on Escape it calls
//! [`DragController::cancel`], which returns the ids of the groups the drag
//! opened so the host can collapse them again.
//!
//! Row identity is `crate::layer_tree::RowId` and a row's kind is
//! `crate::layer_tree::RowKind`, so the ids and the parent/child positions
//! an indicator reports line up with the document tree the panel already
//! builds. This module does not flatten anything: the host passes one
//! [`RowState`] per hovered row.
//!
//! Auto-expand has no clock: a collapsed container expands once the same
//! row has been hovered on `threshold` consecutive updates (the dwell
//! counter). Leaving the row, or hovering a different row, resets the
//! counter, so a quick pass over a group never opens it.

use crate::layer_tree::{RowId, RowKind};

/// The most children a hovered row may report; a larger count is refused
/// with [`DragError::TooManyRows`], so the walk stays bounded.
pub const MAX_ROWS: usize = 200;

/// The deepest level a drop target may reach. A row below it is refused
/// with [`DragError::RowTooDeep`], and dropping inside it would exceed it.
pub const MAX_DEPTH: usize = 32;

/// The most containers one drag may auto-expand; a further group is left
/// closed, so the restore list stays bounded.
pub const MAX_AUTO_EXPANDED: usize = 64;

/// The most characters a row label may keep; a longer label is refused
/// with [`DragError::LabelTooLong`].
pub const MAX_ID_CHARS: usize = 128;

/// The smallest accepted dwell threshold: a group opens on the first hover.
pub const MIN_DWELL: u32 = 1;

/// The largest accepted dwell threshold.
pub const MAX_DWELL: u32 = 600;

/// The dwell threshold a [`DragController`] uses by default.
pub const DEFAULT_DWELL: u32 = 6;

/// The top and bottom fraction of a row that means "drop before" or
/// "drop after"; the middle means "drop inside" a container (or the nearer
/// side of a leaf).
pub const EDGE_BAND: f64 = 0.25;

/// The phase of one drag.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DragPhase {
    /// No drag is running.
    Idle,
    /// A row is being dragged, with no row under the pointer.
    Dragging,
    /// A row is being dragged and a row is under the pointer.
    Hovering,
    /// Terminal: the drop was committed.
    Committed,
    /// Terminal: the drop was cancelled.
    Cancelled,
}

impl DragPhase {
    /// The stable snake_case code of the phase.
    pub fn code(self) -> &'static str {
        match self {
            DragPhase::Idle => "idle",
            DragPhase::Dragging => "dragging",
            DragPhase::Hovering => "hovering",
            DragPhase::Committed => "committed",
            DragPhase::Cancelled => "cancelled",
        }
    }
}

/// Where an insertion indicator lands relative to the hovered row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Placement {
    /// Before the hovered row, among its siblings.
    Before,
    /// After the hovered row, among its siblings.
    After,
    /// Inside the hovered container, as its last child.
    Inside,
}

impl Placement {
    /// The stable snake_case code of the placement.
    pub fn code(self) -> &'static str {
        match self {
            Placement::Before => "before",
            Placement::After => "after",
            Placement::Inside => "inside",
        }
    }
}

/// One hovered row, as the host reads it from the flattened tree. The
/// identifier and kind are the tree's own, so a returned [`Indicator`]
/// matches the document tree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RowState {
    /// The row's stable id.
    pub id: RowId,
    /// The row's kind: decides whether it can hold children.
    pub kind: RowKind,
    /// The row's indent level: 0 for a layer, one more per enclosing group
    /// or clip frame. Must equal `ancestors.len()`.
    pub depth: usize,
    /// The enclosing container, or `None` when the row sits among a page's
    /// layers. This is the parent an indicator on this row reports.
    pub parent: Option<RowId>,
    /// The row's position among its siblings, used for "before" and
    /// "after" indices.
    pub index: usize,
    /// How many children a container has; the index "inside" appends at.
    pub child_count: usize,
    /// The enclosing containers from outermost to innermost; used to refuse
    /// a drop inside the dragged row or one of its descendants.
    pub ancestors: Vec<RowId>,
    /// Whether a container's children are hidden. Meaningful only for a
    /// container; a leaf reads as expanded.
    pub collapsed: bool,
    /// A short display label, bounded by [`MAX_ID_CHARS`]; the indicator
    /// carries it so the host can name the target without a lookup.
    pub label: String,
}

impl RowState {
    /// Whether the row can hold children.
    pub fn is_container(&self) -> bool {
        kind_is_container(self.kind)
    }
}

/// The result of one hover update.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HoverEvent {
    /// Whether this update auto-expanded the hovered container.
    pub expanded: bool,
    /// The dwell count after the update (0 when no container is pending).
    pub dwell: u32,
}

/// One insertion indicator: where the dragged row would land.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Indicator {
    /// Before, after or inside the hovered row.
    pub placement: Placement,
    /// The parent the row would join, or `None` for the page's layer list.
    pub parent: Option<RowId>,
    /// The index the row would take among its new siblings.
    pub index: usize,
    /// The hovered row the indicator was drawn against.
    pub target: RowId,
    /// The hovered row's bounded display label.
    pub label: String,
}

/// Why a drag action was refused. Every variant has a stable snake_case
/// [`code`](DragError::code) and a fixed English message; no variant carries
/// user data, so no label or id is ever echoed back.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DragError {
    /// The action is not allowed in the current drag phase.
    IllegalTransition,
    /// The drop target is deeper than [`MAX_DEPTH`].
    RowTooDeep,
    /// The row reports more children than [`MAX_ROWS`].
    TooManyRows,
    /// The row's depth and its ancestor path disagree.
    MalformedRow,
    /// The row label is longer than [`MAX_ID_CHARS`] characters.
    LabelTooLong,
    /// The row label contains a control character.
    LabelControlChar,
    /// The dwell threshold is outside [`MIN_DWELL`] to [`MAX_DWELL`].
    BadThreshold,
    /// There is no hovered row to compute a drop against.
    NoDropTarget,
    /// The pointer fraction is not a finite number.
    NonFiniteFraction,
    /// The pointer fraction is outside the range zero to one.
    FractionOutOfRange,
    /// A row cannot be dropped onto itself.
    SelfDrop,
    /// A row cannot be dropped inside itself or one of its descendants.
    DescendantDrop,
}

impl DragError {
    /// The stable snake_case code of this error.
    pub fn code(self) -> &'static str {
        match self {
            DragError::IllegalTransition => "illegal_transition",
            DragError::RowTooDeep => "row_too_deep",
            DragError::TooManyRows => "too_many_rows",
            DragError::MalformedRow => "malformed_row",
            DragError::LabelTooLong => "label_too_long",
            DragError::LabelControlChar => "label_control_char",
            DragError::BadThreshold => "bad_threshold",
            DragError::NoDropTarget => "no_drop_target",
            DragError::NonFiniteFraction => "non_finite_fraction",
            DragError::FractionOutOfRange => "fraction_out_of_range",
            DragError::SelfDrop => "self_drop",
            DragError::DescendantDrop => "descendant_drop",
        }
    }
}

impl std::fmt::Display for DragError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let text = match self {
            DragError::IllegalTransition => "the drag is not in a state that allows this action",
            DragError::RowTooDeep => "the drop target is deeper than the allowed maximum",
            DragError::TooManyRows => "the row reports more children than the allowed maximum",
            DragError::MalformedRow => "the row's depth and ancestor path disagree",
            DragError::LabelTooLong => "the row label is longer than the allowed maximum",
            DragError::LabelControlChar => "the row label contains a control character",
            DragError::BadThreshold => "the dwell threshold is outside the allowed range",
            DragError::NoDropTarget => "there is no hovered drop target",
            DragError::NonFiniteFraction => "the pointer fraction is not a finite number",
            DragError::FractionOutOfRange => "the pointer fraction is outside the range zero to one",
            DragError::SelfDrop => "a row cannot be dropped onto itself",
            DragError::DescendantDrop => {
                "a row cannot be dropped inside itself or one of its descendants"
            }
        };
        f.write_str(text)
    }
}

impl std::error::Error for DragError {}

/// One drag's state: the phase, the dragged row, the hovered row, the dwell
/// counter, and the containers this drag auto-expanded.
#[derive(Debug, Clone)]
pub struct DragController {
    phase: DragPhase,
    threshold: u32,
    dragged: Option<RowId>,
    hovered: Option<RowState>,
    dwell_target: Option<RowId>,
    dwell_count: u32,
    auto_expanded: Vec<RowId>,
}

impl Default for DragController {
    fn default() -> Self {
        Self {
            phase: DragPhase::Idle,
            threshold: DEFAULT_DWELL,
            dragged: None,
            hovered: None,
            dwell_target: None,
            dwell_count: 0,
            auto_expanded: Vec::new(),
        }
    }
}

impl DragController {
    /// A controller that expands a group after `threshold` consecutive
    /// hover updates. The threshold must be between [`MIN_DWELL`] and
    /// [`MAX_DWELL`], else [`DragError::BadThreshold`].
    pub fn new(threshold: u32) -> Result<Self, DragError> {
        if !(MIN_DWELL..=MAX_DWELL).contains(&threshold) {
            return Err(DragError::BadThreshold);
        }
        Ok(Self {
            phase: DragPhase::Idle,
            threshold,
            dragged: None,
            hovered: None,
            dwell_target: None,
            dwell_count: 0,
            auto_expanded: Vec::new(),
        })
    }

    /// The current phase.
    pub fn phase(&self) -> DragPhase {
        self.phase
    }

    /// The dragged row, while a drag runs.
    pub fn dragged(&self) -> Option<RowId> {
        self.dragged
    }

    /// The row currently under the pointer, if any.
    pub fn hovered(&self) -> Option<RowId> {
        self.hovered.as_ref().map(|row| row.id)
    }

    /// The panel can reuse the document path while the revision stays put.
    pub(crate) fn hovered_row(&self) -> Option<&RowState> {
        self.hovered.as_ref()
    }

    /// The current dwell count.
    pub fn dwell(&self) -> u32 {
        self.dwell_count
    }

    /// The dwell threshold in use.
    pub fn threshold(&self) -> u32 {
        self.threshold
    }

    /// The containers this drag auto-expanded so far, oldest first, at most
    /// [`MAX_AUTO_EXPANDED`].
    pub fn auto_expanded(&self) -> &[RowId] {
        &self.auto_expanded
    }

    /// Start dragging `row`. Only legal from [`DragPhase::Idle`].
    pub fn begin(&mut self, row: RowId) -> Result<(), DragError> {
        if self.phase != DragPhase::Idle {
            return Err(DragError::IllegalTransition);
        }
        self.dragged = Some(row);
        self.phase = DragPhase::Dragging;
        self.hovered = None;
        self.dwell_target = None;
        self.dwell_count = 0;
        self.auto_expanded.clear();
        Ok(())
    }

    /// Update the hovered row. Legal from [`DragPhase::Dragging`] and from
    /// [`DragPhase::Hovering`] (moving between rows). Refuses a malformed,
    /// too deep, too wide or badly labelled row before changing any state.
    ///
    /// A collapsed container expands once the same row has been hovered on
    /// `threshold` consecutive updates; the update that expands it reports
    /// `expanded` true. An expanded container or a leaf never changes the
    /// dwell count and never expands anything.
    pub fn hover(&mut self, row: RowState) -> Result<HoverEvent, DragError> {
        self.hover_with_limit(row, MAX_ROWS)
    }

    /// The live panel gets the child count directly from the document.
    /// It is only an insertion offset, never a list to allocate or walk.
    /// Keep the bounded overview API above without clipping large drawings.
    pub(crate) fn hover_document(&mut self, row: RowState) -> Result<HoverEvent, DragError> {
        self.hover_with_limit(row, usize::MAX)
    }

    fn hover_with_limit(&mut self, row: RowState, limit: usize) -> Result<HoverEvent, DragError> {
        if !matches!(self.phase, DragPhase::Dragging | DragPhase::Hovering) {
            return Err(DragError::IllegalTransition);
        }
        validate_row(&row, limit)?;
        self.phase = DragPhase::Hovering;
        let id = row.id;
        let collapsed_container =
            kind_is_container(row.kind) && row.collapsed && !self.auto_expanded.contains(&id);
        let dragging_self = self.dragged == Some(id)
            || self.dragged.is_some_and(|dragged| row.ancestors.contains(&dragged));
        self.hovered = Some(row);

        if dragging_self || !collapsed_container {
            self.dwell_target = None;
            self.dwell_count = 0;
            return Ok(HoverEvent {
                expanded: false,
                dwell: 0,
            });
        }

        if self.dwell_target == Some(id) {
            self.dwell_count = self.dwell_count.saturating_add(1);
        } else {
            self.dwell_target = Some(id);
            self.dwell_count = 1;
        }

        let mut expanded = false;
        if self.dwell_count >= self.threshold
            && self.auto_expanded.len() < MAX_AUTO_EXPANDED
            && !self.auto_expanded.contains(&id)
        {
            self.auto_expanded.push(id);
            expanded = true;
            // Once open, the group no longer needs dwell time.
            self.dwell_target = None;
            self.dwell_count = 0;
        }
        Ok(HoverEvent {
            expanded,
            dwell: self.dwell_count,
        })
    }

    /// The pointer left the rows but the drag goes on: back to
    /// [`DragPhase::Dragging`] and reset the dwell counter. A no-op while
    /// already dragging; otherwise [`DragError::IllegalTransition`].
    pub fn leave(&mut self) -> Result<(), DragError> {
        match self.phase {
            DragPhase::Hovering => {
                self.phase = DragPhase::Dragging;
                self.hovered = None;
                self.dwell_target = None;
                self.dwell_count = 0;
                Ok(())
            }
            DragPhase::Dragging => Ok(()),
            _ => Err(DragError::IllegalTransition),
        }
    }

    /// The insertion indicator for the pointer `fraction` down the hovered
    /// row. `fraction` must be finite and between zero and one. Refuses a
    /// drop onto the dragged row ([`DragError::SelfDrop`]) and a drop inside
    /// it or one of its descendants ([`DragError::DescendantDrop`]).
    pub fn indicator(&self, fraction: f64) -> Result<Indicator, DragError> {
        if self.phase != DragPhase::Hovering {
            return Err(DragError::NoDropTarget);
        }
        let Some(hover) = self.hovered.as_ref() else {
            return Err(DragError::NoDropTarget);
        };
        let Some(dragged) = self.dragged else {
            return Err(DragError::NoDropTarget);
        };
        if !fraction.is_finite() {
            return Err(DragError::NonFiniteFraction);
        }
        if !(0.0..=1.0).contains(&fraction) {
            return Err(DragError::FractionOutOfRange);
        }
        if hover.depth > MAX_DEPTH {
            return Err(DragError::RowTooDeep);
        }
        if hover.id == dragged {
            return Err(DragError::SelfDrop);
        }
        if hover.ancestors.contains(&dragged) {
            return Err(DragError::DescendantDrop);
        }

        let (placement, parent, index) = if fraction < EDGE_BAND {
            (Placement::Before, hover.parent, hover.index)
        } else if fraction > 1.0 - EDGE_BAND {
            (Placement::After, hover.parent, hover.index.saturating_add(1))
        } else if kind_is_container(hover.kind) {
            if hover.depth >= MAX_DEPTH {
                return Err(DragError::RowTooDeep);
            }
            (Placement::Inside, Some(hover.id), hover.child_count)
        } else if fraction < 0.5 {
            (Placement::Before, hover.parent, hover.index)
        } else {
            (Placement::After, hover.parent, hover.index.saturating_add(1))
        };

        Ok(Indicator {
            placement,
            parent,
            index,
            target: hover.id,
            label: hover.label.clone(),
        })
    }

    /// Commit the drop at pointer `fraction`, computing its indicator first.
    /// Legal from [`DragPhase::Dragging`] and [`DragPhase::Hovering`]; a
    /// drag with no hovered row is refused with
    /// [`DragError::NoDropTarget`]. On success the phase becomes
    /// [`DragPhase::Committed`]. A refused indicator leaves the phase
    /// unchanged so the user can move and try again.
    pub fn commit(&mut self, fraction: f64) -> Result<Indicator, DragError> {
        if !matches!(self.phase, DragPhase::Dragging | DragPhase::Hovering) {
            return Err(DragError::IllegalTransition);
        }
        let indicator = self.indicator(fraction)?;
        self.phase = DragPhase::Committed;
        Ok(indicator)
    }

    /// Cancel the drag. Legal from [`DragPhase::Dragging`] and
    /// [`DragPhase::Hovering`]. Returns the ids of the containers this drag
    /// auto-expanded, so the host can collapse every one of them again, and
    /// forgets them. The phase becomes [`DragPhase::Cancelled`].
    pub fn cancel(&mut self) -> Result<Vec<RowId>, DragError> {
        if !matches!(self.phase, DragPhase::Dragging | DragPhase::Hovering) {
            return Err(DragError::IllegalTransition);
        }
        let restored = std::mem::take(&mut self.auto_expanded);
        self.phase = DragPhase::Cancelled;
        self.hovered = None;
        self.dwell_target = None;
        self.dwell_count = 0;
        Ok(restored)
    }
}

/// Whether a row kind holds children.
fn kind_is_container(kind: RowKind) -> bool {
    matches!(kind, RowKind::Layer | RowKind::Group | RowKind::ClipFrame)
}

/// Check a hovered row before it changes any state.
fn validate_row(row: &RowState, limit: usize) -> Result<(), DragError> {
    if row.depth > MAX_DEPTH {
        return Err(DragError::RowTooDeep);
    }
    if row.ancestors.len() != row.depth {
        return Err(DragError::MalformedRow);
    }
    if row.child_count > limit {
        return Err(DragError::TooManyRows);
    }
    if row.label.chars().any(|c| c.is_control()) {
        return Err(DragError::LabelControlChar);
    }
    if row.label.chars().count() > MAX_ID_CHARS {
        return Err(DragError::LabelTooLong);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tracedraw_core::ShapeId;

    fn sid(n: u64) -> RowId {
        RowId::Shape(ShapeId(n))
    }

    /// A collapsed group at the top of the page, good for dwell tests.
    fn collapsed_group(id: u64, child_count: usize) -> RowState {
        RowState {
            id: sid(id),
            kind: RowKind::Group,
            depth: 0,
            parent: None,
            index: 0,
            child_count,
            ancestors: Vec::new(),
            collapsed: true,
            label: "Group".to_string(),
        }
    }

    /// A group row with an explicit position, for indicator tests.
    fn group_row(
        id: u64,
        depth: usize,
        parent: Option<RowId>,
        index: usize,
        child_count: usize,
        ancestors: Vec<RowId>,
        collapsed: bool,
    ) -> RowState {
        RowState {
            id: sid(id),
            kind: RowKind::Group,
            depth,
            parent,
            index,
            child_count,
            ancestors,
            collapsed,
            label: "Group".to_string(),
        }
    }

    /// A leaf row with an explicit position, for indicator tests.
    fn leaf_row(
        id: u64,
        depth: usize,
        parent: Option<RowId>,
        index: usize,
        ancestors: Vec<RowId>,
    ) -> RowState {
        RowState {
            id: sid(id),
            kind: RowKind::Shape,
            depth,
            parent,
            index,
            child_count: 0,
            ancestors,
            collapsed: false,
            label: "Shape".to_string(),
        }
    }

    #[test]
    fn legal_transitions_reach_each_phase() {
        let mut drag = DragController::new(2).expect("a controller");
        assert_eq!(drag.phase(), DragPhase::Idle);

        drag.begin(sid(1)).expect("begin");
        assert_eq!(drag.phase(), DragPhase::Dragging);
        assert_eq!(drag.dragged(), Some(sid(1)));

        drag.hover(collapsed_group(2, 3)).expect("hover");
        assert_eq!(drag.phase(), DragPhase::Hovering);
        assert_eq!(drag.hovered(), Some(sid(2)));

        drag.leave().expect("leave");
        assert_eq!(drag.phase(), DragPhase::Dragging);
        assert_eq!(drag.hovered(), None);

        drag.hover(collapsed_group(3, 3)).expect("hover again");
        let indicator = drag.commit(0.1).expect("commit");
        assert_eq!(drag.phase(), DragPhase::Committed);
        assert_eq!(indicator.placement, Placement::Before);
        assert_eq!(indicator.target, sid(3));

        // A second controller reaches the cancelled terminal state.
        let mut other = DragController::new(2).expect("a controller");
        other.begin(sid(5)).expect("begin");
        other.hover(collapsed_group(6, 1)).expect("hover");
        let restored = other.cancel().expect("cancel");
        assert_eq!(other.phase(), DragPhase::Cancelled);
        assert!(restored.is_empty());
    }

    #[test]
    fn illegal_transitions_are_refused() {
        let mut drag = DragController::new(3).expect("a controller");

        // Nothing works while idle.
        assert_eq!(drag.hover(collapsed_group(1, 0)), Err(DragError::IllegalTransition));
        assert_eq!(drag.commit(0.5), Err(DragError::IllegalTransition));
        assert_eq!(drag.cancel(), Err(DragError::IllegalTransition));
        assert_eq!(drag.leave(), Err(DragError::IllegalTransition));
        assert_eq!(drag.indicator(0.5), Err(DragError::NoDropTarget));

        // begin only once.
        drag.begin(sid(10)).expect("begin");
        assert_eq!(drag.begin(sid(11)), Err(DragError::IllegalTransition));

        // commit needs a hovered row: a bare drag has no target.
        assert_eq!(drag.commit(0.5), Err(DragError::NoDropTarget));

        // Terminal states are final.
        drag.hover(collapsed_group(12, 0)).expect("hover");
        drag.commit(0.5).expect("commit");
        assert_eq!(drag.begin(sid(13)), Err(DragError::IllegalTransition));
        assert_eq!(drag.hover(collapsed_group(14, 0)), Err(DragError::IllegalTransition));
        assert_eq!(drag.cancel(), Err(DragError::IllegalTransition));

        let mut done = DragController::new(3).expect("a controller");
        done.begin(sid(20)).expect("begin");
        done.cancel().expect("cancel");
        assert_eq!(done.begin(sid(21)), Err(DragError::IllegalTransition));
        assert_eq!(done.hover(collapsed_group(22, 0)), Err(DragError::IllegalTransition));
        assert_eq!(done.commit(0.5), Err(DragError::IllegalTransition));
    }

    #[test]
    fn dwell_below_threshold_does_not_expand() {
        let mut drag = DragController::new(3).expect("a controller");
        drag.begin(sid(1)).expect("begin");
        let first = drag.hover(collapsed_group(2, 4)).expect("hover");
        assert!(!first.expanded);
        assert_eq!(first.dwell, 1);
        let second = drag.hover(collapsed_group(2, 4)).expect("hover");
        assert!(!second.expanded);
        assert_eq!(second.dwell, 2);
        assert!(drag.auto_expanded().is_empty());
    }

    #[test]
    fn dwell_at_threshold_expands() {
        let mut drag = DragController::new(3).expect("a controller");
        drag.begin(sid(1)).expect("begin");
        drag.hover(collapsed_group(2, 4)).expect("hover");
        drag.hover(collapsed_group(2, 4)).expect("hover");
        let last = drag.hover(collapsed_group(2, 4)).expect("hover");
        assert!(last.expanded);
        assert_eq!(drag.auto_expanded().to_vec(), vec![sid(2)]);
    }

    #[test]
    fn dwell_above_threshold_expands_once() {
        let mut drag = DragController::new(2).expect("a controller");
        drag.begin(sid(1)).expect("begin");
        let mut expansions = 0;
        for _ in 0..5 {
            let event = drag.hover(collapsed_group(2, 4)).expect("hover");
            if event.expanded {
                expansions += 1;
            }
        }
        assert_eq!(expansions, 1);
        assert_eq!(drag.auto_expanded().to_vec(), vec![sid(2)]);
    }

    #[test]
    fn leaving_before_threshold_does_not_expand() {
        let mut drag = DragController::new(5).expect("a controller");
        drag.begin(sid(1)).expect("begin");
        drag.hover(collapsed_group(2, 4)).expect("hover");
        drag.hover(collapsed_group(2, 4)).expect("hover");
        drag.hover(collapsed_group(2, 4)).expect("hover");
        drag.leave().expect("leave");
        assert!(drag.auto_expanded().is_empty());
        assert_eq!(drag.dwell(), 0);
        // Back on the row, the count starts over.
        for _ in 0..4 {
            let event = drag.hover(collapsed_group(2, 4)).expect("hover");
            assert!(!event.expanded);
        }
        assert!(drag.auto_expanded().is_empty());
    }

    #[test]
    fn hovering_expanded_group_or_leaf_changes_nothing() {
        let mut drag = DragController::new(2).expect("a controller");
        drag.begin(sid(1)).expect("begin");

        // An already expanded container never dwells.
        let expanded = group_row(2, 1, Some(sid(100)), 0, 4, vec![sid(100)], false);
        for _ in 0..5 {
            let event = drag.hover(expanded.clone()).expect("hover");
            assert!(!event.expanded);
            assert_eq!(event.dwell, 0);
        }
        // A leaf never dwells either.
        let leaf = leaf_row(3, 1, Some(sid(100)), 1, vec![sid(100)]);
        for _ in 0..5 {
            let event = drag.hover(leaf.clone()).expect("hover");
            assert!(!event.expanded);
        }
        assert!(drag.auto_expanded().is_empty());
    }

    #[test]
    fn switching_targets_resets_the_dwell() {
        let mut drag = DragController::new(4).expect("a controller");
        drag.begin(sid(1)).expect("begin");
        drag.hover(collapsed_group(2, 4)).expect("hover");
        drag.hover(collapsed_group(2, 4)).expect("hover");
        // Hover a different collapsed group once.
        drag.hover(collapsed_group(3, 4)).expect("hover");
        // Back on the first row, two more hovers do not yet reach four in a row.
        drag.hover(collapsed_group(2, 4)).expect("hover");
        let back = drag.hover(collapsed_group(2, 4)).expect("hover");
        assert!(!back.expanded);
        assert!(drag.auto_expanded().is_empty());
        // Two further hovers complete four consecutive updates.
        drag.hover(collapsed_group(2, 4)).expect("hover");
        let reached = drag.hover(collapsed_group(2, 4)).expect("hover");
        assert!(reached.expanded);
        assert_eq!(drag.auto_expanded().to_vec(), vec![sid(2)]);
    }

    #[test]
    fn auto_expanded_bookkeeping_is_bounded() {
        let mut drag = DragController::new(1).expect("a controller");
        drag.begin(sid(1)).expect("begin");
        for i in 0..(MAX_AUTO_EXPANDED as u64 + 1) {
            drag.hover(collapsed_group(1000 + i, 0)).expect("hover");
        }
        assert_eq!(drag.auto_expanded().len(), MAX_AUTO_EXPANDED);
        // The last group was refused and is not in the book.
        let last = 1000 + MAX_AUTO_EXPANDED as u64;
        assert!(!drag.auto_expanded().contains(&sid(last)));
    }

    #[test]
    fn cancel_restores_the_exact_collapsed_state() {
        let mut drag = DragController::new(1).expect("a controller");
        drag.begin(sid(900)).expect("begin");
        // A group that was already open before the drag.
        drag.hover(group_row(1, 1, Some(sid(500)), 0, 2, vec![sid(500)], false))
            .expect("hover open group");
        // Two collapsed groups the drag opens.
        drag.hover(group_row(2, 1, Some(sid(500)), 1, 2, vec![sid(500)], true))
            .expect("hover closed one");
        drag.hover(group_row(3, 1, Some(sid(500)), 2, 2, vec![sid(500)], true))
            .expect("hover closed two");
        // A leaf the drag never touches.
        drag.hover(leaf_row(4, 1, Some(sid(500)), 3, vec![sid(500)]))
            .expect("hover leaf");
        assert_eq!(drag.auto_expanded().to_vec(), vec![sid(2), sid(3)]);

        let restored = drag.cancel().expect("cancel");
        assert_eq!(restored, vec![sid(2), sid(3)]);
        // The already open group and the leaf are not restored.
        assert!(!restored.contains(&sid(1)));
        assert!(!restored.contains(&sid(4)));
        assert!(drag.auto_expanded().is_empty());
    }

    #[test]
    fn indicator_before_after_inside_container() {
        let layer = sid(1);
        let mut drag = DragController::new(2).expect("a controller");
        drag.begin(sid(20)).expect("begin");
        drag.hover(group_row(10, 1, Some(layer), 0, 3, vec![layer], true))
            .expect("hover");

        let before = drag.indicator(0.1).expect("before");
        assert_eq!(before.placement, Placement::Before);
        assert_eq!(before.parent, Some(layer));
        assert_eq!(before.index, 0);
        assert_eq!(before.target, sid(10));
        assert_eq!(before.label, "Group");

        let after = drag.indicator(0.9).expect("after");
        assert_eq!(after.placement, Placement::After);
        assert_eq!(after.parent, Some(layer));
        assert_eq!(after.index, 1);

        let inside = drag.indicator(0.5).expect("inside");
        assert_eq!(inside.placement, Placement::Inside);
        assert_eq!(inside.parent, Some(sid(10)));
        assert_eq!(inside.index, 3);
    }

    #[test]
    fn indicator_leaf_middle_falls_before_or_after() {
        let layer = sid(1);
        let mut drag = DragController::new(2).expect("a controller");
        drag.begin(sid(20)).expect("begin");
        drag.hover(leaf_row(11, 1, Some(layer), 2, vec![layer]))
            .expect("hover");

        let upper = drag.indicator(0.2).expect("upper half");
        assert_eq!(upper.placement, Placement::Before);
        assert_eq!(upper.parent, Some(layer));
        assert_eq!(upper.index, 2);

        let lower = drag.indicator(0.5).expect("lower half");
        assert_eq!(lower.placement, Placement::After);
        assert_eq!(lower.parent, Some(layer));
        assert_eq!(lower.index, 3);
    }

    #[test]
    fn dropping_onto_itself_is_refused() {
        let layer = sid(1);
        let mut drag = DragController::new(2).expect("a controller");
        drag.begin(sid(10)).expect("begin");
        // Hovering the dragged row is allowed, but the drop is refused.
        drag.hover(group_row(10, 1, Some(layer), 0, 3, vec![layer], true))
            .expect("hover self");
        assert_eq!(drag.indicator(0.5), Err(DragError::SelfDrop));
        assert_eq!(drag.commit(0.5), Err(DragError::SelfDrop));
        assert_eq!(drag.phase(), DragPhase::Hovering);
    }

    #[test]
    fn dropping_into_a_descendant_is_refused() {
        let outer = sid(1);
        let dragged = sid(10);
        let mut drag = DragController::new(2).expect("a controller");
        drag.begin(dragged).expect("begin");
        // The hovered row sits inside the dragged row (dragged is an ancestor).
        drag.hover(group_row(11, 1, Some(dragged), 0, 2, vec![dragged], true))
            .expect("hover descendant");

        assert_eq!(drag.indicator(0.5), Err(DragError::DescendantDrop));
        assert_eq!(drag.indicator(0.1), Err(DragError::DescendantDrop));
        // A row on the outer level is fine.
        drag.hover(group_row(12, 1, Some(outer), 1, 0, vec![outer], true))
            .expect("hover sibling");
        assert!(drag.indicator(0.5).is_ok());
    }

    #[test]
    fn a_descendant_never_opens_while_its_parent_is_carried() {
        let mut drag = DragController::new(1).expect("controller");
        drag.begin(sid(1)).expect("begin");
        let child = group_row(2, 1, Some(sid(1)), 0, 2, vec![sid(1)], true);
        assert!(!drag.hover(child).expect("hover").expanded);
        assert_eq!(drag.commit(0.5), Err(DragError::DescendantDrop));
        assert!(drag.cancel().expect("cancel").is_empty());
    }

    #[test]
    fn live_document_counts_and_offsets_are_never_truncated_to_the_overview() {
        let mut drag = DragController::default();
        drag.begin(sid(1)).expect("begin");
        let group = group_row(2, 1, Some(sid(3)), 456, 789, vec![sid(3)], false);
        assert_eq!(drag.hover(group.clone()), Err(DragError::TooManyRows));
        drag.hover_document(group).expect("live document row");
        assert_eq!(drag.indicator(0.1).expect("behind").index, 456);
        assert_eq!(drag.indicator(0.9).expect("in front").index, 457);
        assert_eq!(drag.commit(0.5).expect("inside").index, 789);
    }

    #[test]
    fn too_deep_target_and_inside_are_refused() {
        let layer = sid(1);
        let mut drag = DragController::new(2).expect("a controller");
        drag.begin(sid(999)).expect("begin");

        // A row below the depth bound is refused at hover time.
        let deep_ancestors: Vec<RowId> = (0..=MAX_DEPTH as u64).map(sid).collect();
        let too_deep = group_row(
            50,
            MAX_DEPTH + 1,
            Some(layer),
            0,
            0,
            deep_ancestors,
            true,
        );
        assert_eq!(drag.hover(too_deep), Err(DragError::RowTooDeep));

        // A container exactly at the bound cannot take a child inside.
        let at_bound_ancestors: Vec<RowId> = (0..MAX_DEPTH as u64).map(sid).collect();
        let at_bound = group_row(51, MAX_DEPTH, Some(layer), 0, 0, at_bound_ancestors, true);
        drag.hover(at_bound).expect("hover at bound");
        assert_eq!(drag.indicator(0.5), Err(DragError::RowTooDeep));
        // Before and after at the same depth are still fine.
        assert!(drag.indicator(0.1).is_ok());
    }

    #[test]
    fn non_finite_and_out_of_range_fractions_are_refused() {
        let layer = sid(1);
        let mut drag = DragController::new(2).expect("a controller");
        drag.begin(sid(20)).expect("begin");
        drag.hover(leaf_row(11, 1, Some(layer), 0, vec![layer]))
            .expect("hover");

        assert_eq!(drag.indicator(f64::NAN), Err(DragError::NonFiniteFraction));
        assert_eq!(
            drag.indicator(f64::INFINITY),
            Err(DragError::NonFiniteFraction)
        );
        assert_eq!(
            drag.indicator(f64::NEG_INFINITY),
            Err(DragError::NonFiniteFraction)
        );
        assert_eq!(
            drag.indicator(-0.1),
            Err(DragError::FractionOutOfRange)
        );
        assert_eq!(drag.indicator(1.1), Err(DragError::FractionOutOfRange));
        // The exact bounds are accepted.
        assert!(drag.indicator(0.0).is_ok());
        assert!(drag.indicator(1.0).is_ok());
    }

    #[test]
    fn label_control_and_length_are_refused() {
        let mut drag = DragController::new(2).expect("a controller");
        drag.begin(sid(1)).expect("begin");

        let mut with_control = collapsed_group(2, 1);
        with_control.label = "bad\tlabel".to_string();
        assert_eq!(drag.hover(with_control), Err(DragError::LabelControlChar));

        let mut too_long = collapsed_group(3, 1);
        too_long.label = "x".repeat(MAX_ID_CHARS + 1);
        assert_eq!(drag.hover(too_long), Err(DragError::LabelTooLong));

        // A label exactly at the bound is accepted.
        let mut at_bound = collapsed_group(4, 1);
        at_bound.label = "y".repeat(MAX_ID_CHARS);
        assert!(drag.hover(at_bound).is_ok());
    }

    #[test]
    fn row_count_and_malformed_rows_are_refused() {
        let mut drag = DragController::new(2).expect("a controller");
        drag.begin(sid(1)).expect("begin");

        let too_wide = collapsed_group(2, MAX_ROWS + 1);
        assert_eq!(drag.hover(too_wide), Err(DragError::TooManyRows));

        // Depth one with an empty ancestor path is malformed.
        let malformed = group_row(3, 1, Some(sid(9)), 0, 1, Vec::new(), true);
        assert_eq!(drag.hover(malformed), Err(DragError::MalformedRow));
    }

    #[test]
    fn bad_threshold_is_refused() {
        assert_eq!(DragController::new(0).err(), Some(DragError::BadThreshold));
        assert_eq!(
            DragController::new(MAX_DWELL + 1).err(),
            Some(DragError::BadThreshold)
        );
        assert!(DragController::new(MIN_DWELL).is_ok());
        assert!(DragController::new(MAX_DWELL).is_ok());
        assert_eq!(DragController::default().threshold(), DEFAULT_DWELL);
    }

    #[test]
    fn error_codes_and_display_are_stable() {
        let errors = [
            DragError::IllegalTransition,
            DragError::RowTooDeep,
            DragError::TooManyRows,
            DragError::MalformedRow,
            DragError::LabelTooLong,
            DragError::LabelControlChar,
            DragError::BadThreshold,
            DragError::NoDropTarget,
            DragError::NonFiniteFraction,
            DragError::FractionOutOfRange,
            DragError::SelfDrop,
            DragError::DescendantDrop,
        ];
        let mut codes: Vec<&str> = Vec::new();
        for error in errors {
            let code = error.code();
            assert!(!code.is_empty(), "empty code for {error:?}");
            assert!(
                code.chars().all(|c| c.is_ascii_lowercase() || c == '_'),
                "code {code} is not snake_case"
            );
            assert!(!codes.contains(&code), "duplicate code {code}");
            codes.push(code);
            assert!(!error.to_string().is_empty(), "empty display for {error:?}");
            assert!(error.to_string().is_ascii(), "display for {error:?} is not ascii");
        }
        assert_eq!(codes.len(), errors.len());

        let owned = DragError::SelfDrop;
        let as_error: &dyn std::error::Error = &owned;
        assert!(!as_error.to_string().is_empty());

        // Phase and placement codes are unique and snake_case too.
        let phases = [
            DragPhase::Idle,
            DragPhase::Dragging,
            DragPhase::Hovering,
            DragPhase::Committed,
            DragPhase::Cancelled,
        ];
        let mut phase_codes: Vec<&str> = Vec::new();
        for phase in phases {
            let code = phase.code();
            assert!(!phase_codes.contains(&code));
            phase_codes.push(code);
        }
        assert_eq!(Placement::Before.code(), "before");
        assert_eq!(Placement::After.code(), "after");
        assert_eq!(Placement::Inside.code(), "inside");
    }
}
