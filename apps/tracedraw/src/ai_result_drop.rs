#![allow(dead_code)]
//! Dragging a generated result onto the canvas (E108).
//!
//! A result thumbnail of the AI panel can be dragged onto the canvas: the
//! preview follows the pointer, the drop position snaps to a grid step and
//! to guide positions, the placement is kept inside the page, and Esc takes
//! the whole drag back without a trace. This module is the pure logic
//! behind that: the state machine of one drag, the preview rectangle, the
//! snapping, the page bounds and the fallback for a platform that cannot
//! drag. It builds no interface and holds no language strings, no clock,
//! no files, no network and no threads, so the browser build gets it
//! unchanged and it is tested on its own.
//!
//! What it offers:
//! - [`CanvasPoint`], [`CanvasSize`] and [`CanvasRect`]: millimetre values
//!   that are checked when they are built, so a value of these types is
//!   always finite and inside the bounds of the module.
//! - [`preview_rect`]: the rectangle a carried result covers while its top
//!   left corner follows the pointer.
//! - [`SnapOptions`], [`snap_value`] and [`snap_point`]: the snapping of a
//!   drop position to a grid step and to explicit guide positions.
//! - [`PageFit`] and [`fit_to_page`]: whether a placement lies inside a
//!   page rectangle, moved inside when it can be and refused when the
//!   carried result is larger than the page.
//! - [`DragSupport`], [`FallbackAction`] and [`fallback_action`]: what a
//!   host does where the platform cannot drag a thumbnail.
//! - [`DropPhase`], [`DropMachine`] and [`DropOutcome`]: the state machine
//!   of one drag. `begin`, `pointer_moved`, `enter_target`, `leave_target`,
//!   `place`, `cancel` and `reset` are its only transitions; an illegal one
//!   is refused with [`DropError::IllegalTransition`] and leaves the
//!   machine exactly as it was.
//! - [`DropPlacement`]: the plain value a drag ends in, the position and
//!   the size the host turns into one undoable command.
//! - [`DropError`]: the typed refusal, each with a unique stable snake_case
//!   [`DropError::code`], English [`Display`](std::fmt::Display) and
//!   [`std::error::Error`].
//!
//! Rules the model keeps:
//! - Every transition is checked against the current phase; nothing here
//!   panics on input, and a refused transition changes no state.
//! - The preview is the carried size with its top left corner on the
//!   pointer, so the same pointer always gives the same rectangle.
//! - The grid stop of a coordinate is the nearest multiple of the step; a
//!   coordinate exactly half a step between two stops goes to the one
//!   further from zero. A guide wins only when it is nearer to the
//!   coordinate than the grid stop and no further than half a step away;
//!   of two equally near guides the first in the list wins, and a guide
//!   exactly as near as the grid stop loses to the grid.
//! - A placement is moved inside the page when it can be and refused with
//!   [`DropError::PageTooSmall`] when the carried result is wider or
//!   taller than the page; the size is never changed.
//! - Esc leaves nothing behind: the machine is idle again, the preview is
//!   cleared and no carried result, size or target survives.
//! - Nothing here changes a drawing. A placement is returned as a value,
//!   so the host builds one command from it and can take it back the same
//!   way.

use std::fmt;

/// The largest distance from zero any coordinate may have, in millimetres.
pub const MAX_COORDINATE_MM: f64 = 100_000.0;

/// The smallest side a carried result may have, in millimetres.
pub const MIN_SIZE_MM: f64 = 0.01;

/// The largest side a carried result may have, in millimetres.
pub const MAX_SIZE_MM: f64 = 20_000.0;

/// The smallest snapping step, in millimetres.
pub const MIN_SNAP_STEP_MM: f64 = 0.001;

/// The largest snapping step, in millimetres.
pub const MAX_SNAP_STEP_MM: f64 = 1_000.0;

/// The most guide positions one [`SnapOptions`] may hold.
pub const MAX_GUIDES: usize = 64;

/// The typed refusal of the result drop model.
///
/// The messages are fixed English sentences: no input value is ever
/// echoed back, so a log line or a status bar never repeats a coordinate.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DropError {
    /// A value was NaN or an infinity.
    NotFinite,
    /// A coordinate, or the edge of a rectangle, lay outside the bound.
    CoordinateOutOfRange,
    /// A side of a carried result lay outside the size bounds.
    SizeOutOfRange,
    /// The snapping step lay outside the step bounds.
    StepOutOfRange,
    /// More guide positions were given than [`MAX_GUIDES`].
    TooManyGuides,
    /// The transition is not allowed in the current phase.
    IllegalTransition,
    /// The platform cannot drag a result onto the canvas.
    DragUnsupported,
    /// The placement is larger than the page it would go on.
    PageTooSmall,
}

impl DropError {
    /// Every refusal, in declaration order.
    pub const ALL: [DropError; 8] = [
        DropError::NotFinite,
        DropError::CoordinateOutOfRange,
        DropError::SizeOutOfRange,
        DropError::StepOutOfRange,
        DropError::TooManyGuides,
        DropError::IllegalTransition,
        DropError::DragUnsupported,
        DropError::PageTooSmall,
    ];

    /// The refusal as a stable snake_case code, for logs and tests.
    pub fn code(&self) -> &'static str {
        match self {
            DropError::NotFinite => "not_finite",
            DropError::CoordinateOutOfRange => "coordinate_out_of_range",
            DropError::SizeOutOfRange => "size_out_of_range",
            DropError::StepOutOfRange => "step_out_of_range",
            DropError::TooManyGuides => "too_many_guides",
            DropError::IllegalTransition => "illegal_transition",
            DropError::DragUnsupported => "drag_unsupported",
            DropError::PageTooSmall => "page_too_small",
        }
    }
}

impl fmt::Display for DropError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let message = match self {
            DropError::NotFinite => "a value is not a finite number",
            DropError::CoordinateOutOfRange => "a coordinate lies outside the accepted range",
            DropError::SizeOutOfRange => "a size lies outside the accepted range",
            DropError::StepOutOfRange => "the snapping step lies outside the accepted range",
            DropError::TooManyGuides => "too many guide positions were given",
            DropError::IllegalTransition => "the transition is not allowed in this phase",
            DropError::DragUnsupported => "the platform cannot drag a result onto the canvas",
            DropError::PageTooSmall => "the placement is larger than the page",
        };
        f.write_str(message)
    }
}

impl std::error::Error for DropError {}

/// A coordinate that is finite and no further from zero than
/// [`MAX_COORDINATE_MM`].
fn check_coordinate(value: f64) -> Result<f64, DropError> {
    if !value.is_finite() {
        return Err(DropError::NotFinite);
    }
    if value.abs() > MAX_COORDINATE_MM {
        return Err(DropError::CoordinateOutOfRange);
    }
    Ok(value)
}

/// A side that is finite and lies inside [`MIN_SIZE_MM`]..=[`MAX_SIZE_MM`].
fn check_size(value: f64) -> Result<f64, DropError> {
    if !value.is_finite() {
        return Err(DropError::NotFinite);
    }
    if !(MIN_SIZE_MM..=MAX_SIZE_MM).contains(&value) {
        return Err(DropError::SizeOutOfRange);
    }
    Ok(value)
}

/// A step that is finite and lies inside
/// [`MIN_SNAP_STEP_MM`]..=[`MAX_SNAP_STEP_MM`].
fn check_step(value: f64) -> Result<f64, DropError> {
    if !value.is_finite() {
        return Err(DropError::NotFinite);
    }
    if !(MIN_SNAP_STEP_MM..=MAX_SNAP_STEP_MM).contains(&value) {
        return Err(DropError::StepOutOfRange);
    }
    Ok(value)
}

/// Keep `value` inside `low..=high`. A value that is not finite falls back
/// to `low`, so the answer is always a finite number inside the bounds.
fn clamp_into(value: f64, low: f64, high: f64) -> f64 {
    if !value.is_finite() || value < low {
        low
    } else if value > high {
        high
    } else {
        value
    }
}

/// A negative zero as a plain zero, so the same input always reads the
/// same way.
fn tidy(value: f64) -> f64 {
    if value == 0.0 {
        0.0
    } else {
        value
    }
}

/// A point on the canvas, in millimetres.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CanvasPoint {
    x: f64,
    y: f64,
}

impl CanvasPoint {
    /// A point from its two coordinates.
    ///
    /// A coordinate that is not finite is refused with
    /// [`DropError::NotFinite`] and one further from zero than
    /// [`MAX_COORDINATE_MM`] with [`DropError::CoordinateOutOfRange`]; the
    /// x coordinate is checked first.
    pub fn new(x: f64, y: f64) -> Result<CanvasPoint, DropError> {
        Ok(CanvasPoint {
            x: check_coordinate(x)?,
            y: check_coordinate(y)?,
        })
    }

    /// The x coordinate, in millimetres.
    pub fn x(&self) -> f64 {
        self.x
    }

    /// The y coordinate, in millimetres.
    pub fn y(&self) -> f64 {
        self.y
    }
}

/// The size of a carried result, in millimetres.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CanvasSize {
    width: f64,
    height: f64,
}

impl CanvasSize {
    /// A size from its two sides.
    ///
    /// A side that is not finite is refused with [`DropError::NotFinite`];
    /// a side that is zero, negative, below [`MIN_SIZE_MM`] or above
    /// [`MAX_SIZE_MM`] with [`DropError::SizeOutOfRange`]. The width is
    /// checked first.
    pub fn new(width: f64, height: f64) -> Result<CanvasSize, DropError> {
        Ok(CanvasSize {
            width: check_size(width)?,
            height: check_size(height)?,
        })
    }

    /// The width, in millimetres.
    pub fn width(&self) -> f64 {
        self.width
    }

    /// The height, in millimetres.
    pub fn height(&self) -> f64 {
        self.height
    }
}

/// An upright rectangle on the canvas, in millimetres: its top left
/// corner and its size.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CanvasRect {
    x: f64,
    y: f64,
    width: f64,
    height: f64,
}

impl CanvasRect {
    /// A rectangle from its top left corner and its size.
    ///
    /// The corner and the size are checked as [`CanvasPoint::new`] and
    /// [`CanvasSize::new`] check theirs, and the right and the bottom edge
    /// must lie inside the coordinate bound as well, so a rectangle never
    /// reaches past the canvas it may stand on.
    pub fn new(x: f64, y: f64, width: f64, height: f64) -> Result<CanvasRect, DropError> {
        CanvasRect::from_point_and_size(CanvasPoint::new(x, y)?, CanvasSize::new(width, height)?)
    }

    /// The rectangle whose top left corner is `point` and whose size is
    /// `size`.
    pub fn from_point_and_size(
        point: CanvasPoint,
        size: CanvasSize,
    ) -> Result<CanvasRect, DropError> {
        check_coordinate(point.x() + size.width())?;
        check_coordinate(point.y() + size.height())?;
        Ok(CanvasRect {
            x: point.x(),
            y: point.y(),
            width: size.width(),
            height: size.height(),
        })
    }

    /// The x coordinate of the top left corner, in millimetres.
    pub fn x(&self) -> f64 {
        self.x
    }

    /// The y coordinate of the top left corner, in millimetres.
    pub fn y(&self) -> f64 {
        self.y
    }

    /// The width, in millimetres.
    pub fn width(&self) -> f64 {
        self.width
    }

    /// The height, in millimetres.
    pub fn height(&self) -> f64 {
        self.height
    }

    /// The x coordinate of the right edge, in millimetres.
    pub fn right(&self) -> f64 {
        self.x + self.width
    }

    /// The y coordinate of the bottom edge, in millimetres.
    pub fn bottom(&self) -> f64 {
        self.y + self.height
    }

    /// The top left corner.
    pub fn origin(&self) -> CanvasPoint {
        CanvasPoint {
            x: self.x,
            y: self.y,
        }
    }

    /// The size of the rectangle.
    pub fn size(&self) -> CanvasSize {
        CanvasSize {
            width: self.width,
            height: self.height,
        }
    }
}

/// The rectangle a carried result covers while it follows the pointer: its
/// top left corner sits on `pointer` and it keeps the carried `size`.
///
/// A rectangle that would reach past the coordinate bound is refused with
/// [`DropError::CoordinateOutOfRange`].
pub fn preview_rect(pointer: CanvasPoint, size: CanvasSize) -> Result<CanvasRect, DropError> {
    CanvasRect::from_point_and_size(pointer, size)
}

/// How a drop position is snapped: a grid step and the guide positions the
/// host offers.
#[derive(Debug, Clone, PartialEq)]
pub struct SnapOptions {
    step: f64,
    guides: Vec<f64>,
}

impl SnapOptions {
    /// Snapping with a grid `step` and the given `guides`, in millimetres.
    ///
    /// The step must lie inside [`MIN_SNAP_STEP_MM`]..=[`MAX_SNAP_STEP_MM`]
    /// ([`DropError::StepOutOfRange`]), there may be at most
    /// [`MAX_GUIDES`] guides ([`DropError::TooManyGuides`]) and every guide
    /// must be a finite coordinate inside the bound
    /// ([`DropError::NotFinite`], [`DropError::CoordinateOutOfRange`]).
    /// The step is checked first, then the number of guides, then each
    /// guide in the order it was given.
    pub fn new(step: f64, guides: &[f64]) -> Result<SnapOptions, DropError> {
        let step = check_step(step)?;
        if guides.len() > MAX_GUIDES {
            return Err(DropError::TooManyGuides);
        }
        let mut kept: Vec<f64> = Vec::with_capacity(guides.len());
        for guide in guides {
            kept.push(check_coordinate(*guide)?);
        }
        Ok(SnapOptions { step, guides: kept })
    }

    /// The grid step, in millimetres.
    pub fn step(&self) -> f64 {
        self.step
    }

    /// The guide positions, in millimetres, in the order they were given.
    pub fn guides(&self) -> &[f64] {
        &self.guides
    }
}

/// One coordinate snapped to the grid step and to the guides of `options`.
///
/// The grid stop is the nearest multiple of the step, and a coordinate
/// exactly half a step between two stops goes to the one further from
/// zero. A guide is taken only when it is nearer to the coordinate than
/// the grid stop and no further than half a step away; of two equally near
/// guides the first in the list wins, and a guide exactly as near as the
/// grid stop loses to the grid.
///
/// A coordinate that is not finite is refused with
/// [`DropError::NotFinite`] and one outside the bound with
/// [`DropError::CoordinateOutOfRange`]; so is a snapped value that would
/// leave the bound.
pub fn snap_value(value: f64, options: &SnapOptions) -> Result<f64, DropError> {
    let value = check_coordinate(value)?;
    let step = options.step();
    let grid = tidy((value / step).round() * step);
    let mut best = grid;
    let mut best_distance = (grid - value).abs();
    let reach = step / 2.0;
    for guide in options.guides() {
        let distance = (guide - value).abs();
        if distance <= reach && distance < best_distance {
            best = *guide;
            best_distance = distance;
        }
    }
    check_coordinate(best)
}

/// A point snapped on both axes, as [`snap_value`] snaps one coordinate.
pub fn snap_point(point: CanvasPoint, options: &SnapOptions) -> Result<CanvasPoint, DropError> {
    let x = snap_value(point.x(), options)?;
    let y = snap_value(point.y(), options)?;
    CanvasPoint::new(x, y)
}

/// How a placement sits inside a page.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PageFit {
    /// The placement already lay inside the page and was not moved.
    Inside(CanvasRect),
    /// The placement was moved so that it lies inside the page.
    Clamped(CanvasRect),
}

impl PageFit {
    /// The placement as it stands inside the page.
    pub fn rect(&self) -> CanvasRect {
        match self {
            PageFit::Inside(rect) | PageFit::Clamped(rect) => *rect,
        }
    }

    /// Whether the placement had to be moved to lie inside the page.
    pub fn was_clamped(&self) -> bool {
        matches!(self, PageFit::Clamped(_))
    }
}

/// The placement inside `page`: untouched when it already lies inside,
/// moved inside when it can be, and refused with
/// [`DropError::PageTooSmall`] when the placement is wider or taller than
/// the page, which no move could fit.
///
/// The moved placement keeps the size it came with, and it lies inside the
/// page, so it stays inside the coordinate bound as well.
pub fn fit_to_page(placement: CanvasRect, page: CanvasRect) -> Result<PageFit, DropError> {
    if placement.width() > page.width() || placement.height() > page.height() {
        return Err(DropError::PageTooSmall);
    }
    let room_x = page.x() + page.width() - placement.width();
    let room_y = page.y() + page.height() - placement.height();
    let inside_x = (page.x()..=room_x).contains(&placement.x());
    let inside_y = (page.y()..=room_y).contains(&placement.y());
    if inside_x && inside_y {
        return Ok(PageFit::Inside(placement));
    }
    let rect = CanvasRect {
        x: clamp_into(placement.x(), page.x(), room_x),
        y: clamp_into(placement.y(), page.y(), room_y),
        width: placement.width(),
        height: placement.height(),
    };
    Ok(PageFit::Clamped(rect))
}

/// Whether the platform can drag a result thumbnail onto the canvas.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DragSupport {
    /// The platform can drag a thumbnail onto the canvas.
    Supported,
    /// The platform cannot, so the host places the result with a button.
    Unsupported,
}

impl DragSupport {
    /// Every value, in declaration order.
    pub const ALL: [DragSupport; 2] = [DragSupport::Supported, DragSupport::Unsupported];

    /// The support as a stable snake_case code, for logs and tests.
    pub fn code(self) -> &'static str {
        match self {
            DragSupport::Supported => "supported",
            DragSupport::Unsupported => "unsupported",
        }
    }

    /// Whether a thumbnail can be dragged on this platform.
    pub fn is_supported(self) -> bool {
        matches!(self, DragSupport::Supported)
    }
}

/// What a host does in the place of a drag.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FallbackAction {
    /// Place the result with the button of the result card.
    PlaceWithButton,
}

impl FallbackAction {
    /// The action as a stable snake_case code, for logs and tests.
    pub fn code(self) -> &'static str {
        match self {
            FallbackAction::PlaceWithButton => "place_with_button",
        }
    }
}

/// The action that takes the place of a drag on this platform: the button
/// placement where a thumbnail cannot be dragged, and `None` where a drag
/// works and nothing has to take its place.
pub fn fallback_action(support: DragSupport) -> Option<FallbackAction> {
    match support {
        DragSupport::Supported => None,
        DragSupport::Unsupported => Some(FallbackAction::PlaceWithButton),
    }
}

/// The end of a drag: which result was placed, and where.
///
/// It is a plain value, so the host turns it into one undoable command and
/// can take it back the same way; nothing in this module changes a
/// drawing.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DropPlacement {
    result_id: u64,
    rect: CanvasRect,
}

impl DropPlacement {
    /// The id of the placed result.
    pub fn result_id(&self) -> u64 {
        self.result_id
    }

    /// The rectangle the result was placed on: the position and the size.
    pub fn rect(&self) -> CanvasRect {
        self.rect
    }

    /// The top left corner of the placement.
    pub fn origin(&self) -> CanvasPoint {
        self.rect.origin()
    }

    /// The size of the placement.
    pub fn size(&self) -> CanvasSize {
        self.rect.size()
    }
}

/// The phase of one drag of a result onto the canvas.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum DropPhase {
    /// No drag is running.
    Idle,
    /// A result is being dragged over the canvas.
    Dragging {
        /// The id of the carried result.
        result_id: u64,
        /// The size the carried result keeps.
        size: CanvasSize,
    },
    /// The dragged result is over a drop target.
    Hovering {
        /// The id of the carried result.
        result_id: u64,
        /// The size the carried result keeps.
        size: CanvasSize,
        /// The drop target the pointer is over.
        target: CanvasRect,
    },
    /// The drag ended with a placement: a terminal phase.
    Placed {
        /// The placement the drag ended in.
        placement: DropPlacement,
    },
    /// The drag was cancelled: a terminal phase.
    Cancelled,
}

impl DropPhase {
    /// The phase as a stable snake_case code, for logs and tests.
    pub fn code(&self) -> &'static str {
        match self {
            DropPhase::Idle => "idle",
            DropPhase::Dragging { .. } => "dragging",
            DropPhase::Hovering { .. } => "hovering",
            DropPhase::Placed { .. } => "placed",
            DropPhase::Cancelled => "cancelled",
        }
    }

    /// Whether no drag is running.
    pub fn is_idle(&self) -> bool {
        matches!(self, DropPhase::Idle)
    }

    /// Whether the phase ends a drag.
    pub fn is_terminal(&self) -> bool {
        matches!(self, DropPhase::Placed { .. } | DropPhase::Cancelled)
    }

    /// The id of the carried result while a drag runs.
    pub fn carried_id(&self) -> Option<u64> {
        match self {
            DropPhase::Dragging { result_id, .. } | DropPhase::Hovering { result_id, .. } => {
                Some(*result_id)
            }
            _ => None,
        }
    }

    /// The size of the carried result while a drag runs.
    pub fn carried_size(&self) -> Option<CanvasSize> {
        match self {
            DropPhase::Dragging { size, .. } | DropPhase::Hovering { size, .. } => Some(*size),
            _ => None,
        }
    }

    /// The drop target the pointer is over, while hovering.
    pub fn target(&self) -> Option<CanvasRect> {
        match self {
            DropPhase::Hovering { target, .. } => Some(*target),
            _ => None,
        }
    }

    /// The placement a finished drag ended in.
    pub fn placement(&self) -> Option<DropPlacement> {
        match self {
            DropPhase::Placed { placement } => Some(*placement),
            _ => None,
        }
    }
}

/// What a transition of [`DropMachine`] did.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum DropOutcome {
    /// A drag started; the value is its first preview.
    Started(CanvasRect),
    /// The preview followed the pointer; the value is the new preview.
    Moved(CanvasRect),
    /// The pointer entered a drop target; the value is the target.
    EnteredTarget(CanvasRect),
    /// The pointer left the drop target.
    LeftTarget,
    /// The drag ended with a placement.
    Placed(DropPlacement),
    /// The drag was cancelled.
    Cancelled,
}

impl DropOutcome {
    /// The outcome as a stable snake_case code, for logs and tests.
    pub fn code(&self) -> &'static str {
        match self {
            DropOutcome::Started(_) => "started",
            DropOutcome::Moved(_) => "moved",
            DropOutcome::EnteredTarget(_) => "entered_target",
            DropOutcome::LeftTarget => "left_target",
            DropOutcome::Placed(_) => "placed",
            DropOutcome::Cancelled => "cancelled",
        }
    }

    /// Whether the outcome ends the drag.
    pub fn is_terminal(&self) -> bool {
        matches!(self, DropOutcome::Placed(_) | DropOutcome::Cancelled)
    }

    /// The terminal phase the outcome reports, or `None` while the drag
    /// goes on.
    pub fn terminal_phase(&self) -> Option<DropPhase> {
        match self {
            DropOutcome::Placed(placement) => Some(DropPhase::Placed {
                placement: *placement,
            }),
            DropOutcome::Cancelled => Some(DropPhase::Cancelled),
            _ => None,
        }
    }

    /// The placement a finished drag ended in.
    pub fn placement(&self) -> Option<DropPlacement> {
        match self {
            DropOutcome::Placed(placement) => Some(*placement),
            _ => None,
        }
    }
}

/// The state machine of one drag of a result onto the canvas.
///
/// The legal transitions are:
///
/// | From        | Transition      | To         |
/// |-------------|-----------------|------------|
/// | `Idle`      | `begin`         | `Dragging` |
/// | `Dragging`  | `pointer_moved` | `Dragging` |
/// | `Dragging`  | `enter_target`  | `Hovering` |
/// | `Dragging`  | `place`         | `Placed`   |
/// | `Dragging`  | `cancel`        | `Idle`     |
/// | `Hovering`  | `pointer_moved` | `Hovering` |
/// | `Hovering`  | `leave_target`  | `Dragging` |
/// | `Hovering`  | `place`         | `Placed`   |
/// | `Hovering`  | `cancel`        | `Idle`     |
/// | `Placed`    | `reset`         | `Idle`     |
/// | `Cancelled` | `reset`         | `Idle`     |
///
/// Every other transition is refused with
/// [`DropError::IllegalTransition`] and leaves the machine exactly as it
/// was, the preview included. A transition that is refused for another
/// reason, a placement the page cannot hold for one, leaves the drag
/// running so that the host can try again or cancel.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DropMachine {
    phase: DropPhase,
    preview: Option<CanvasRect>,
}

impl Default for DropMachine {
    fn default() -> DropMachine {
        DropMachine::new()
    }
}

impl DropMachine {
    /// A machine with no drag running and no preview.
    pub fn new() -> DropMachine {
        DropMachine {
            phase: DropPhase::Idle,
            preview: None,
        }
    }

    /// The current phase.
    pub fn phase(&self) -> DropPhase {
        self.phase
    }

    /// Whether no drag is running.
    pub fn is_idle(&self) -> bool {
        self.phase.is_idle()
    }

    /// The preview rectangle of the running drag, or `None` when no drag
    /// runs.
    pub fn preview(&self) -> Option<CanvasRect> {
        self.preview
    }

    /// The id of the carried result, or `None` when no drag runs.
    pub fn carried_id(&self) -> Option<u64> {
        self.phase.carried_id()
    }

    /// The size of the carried result, or `None` when no drag runs.
    pub fn carried_size(&self) -> Option<CanvasSize> {
        self.phase.carried_size()
    }

    /// The drop target the pointer is over, or `None`.
    pub fn target(&self) -> Option<CanvasRect> {
        self.phase.target()
    }

    /// Start dragging the result `result_id`, of `size`, with the pointer
    /// at `pointer`.
    ///
    /// The first preview is the carried size with its top left corner on
    /// the pointer. A machine that is not idle refuses with
    /// [`DropError::IllegalTransition`], and a preview that would reach
    /// past the coordinate bound with
    /// [`DropError::CoordinateOutOfRange`]; in both cases the machine stays
    /// as it was.
    pub fn begin(
        &mut self,
        result_id: u64,
        size: CanvasSize,
        pointer: CanvasPoint,
    ) -> Result<DropOutcome, DropError> {
        if !self.phase.is_idle() {
            return Err(DropError::IllegalTransition);
        }
        let rect = preview_rect(pointer, size)?;
        self.phase = DropPhase::Dragging { result_id, size };
        self.preview = Some(rect);
        Ok(DropOutcome::Started(rect))
    }

    /// [`DropMachine::begin`] for a host that knows what the platform can
    /// do: where a thumbnail cannot be dragged the start is refused with
    /// [`DropError::DragUnsupported`] before anything changes, so the host
    /// takes [`fallback_action`] instead.
    pub fn begin_with(
        &mut self,
        support: DragSupport,
        result_id: u64,
        size: CanvasSize,
        pointer: CanvasPoint,
    ) -> Result<DropOutcome, DropError> {
        if !support.is_supported() {
            return Err(DropError::DragUnsupported);
        }
        self.begin(result_id, size, pointer)
    }

    /// The pointer moved to `pointer`: the preview follows it and the
    /// carried result and its size stay as they are.
    ///
    /// Legal while a drag runs. A machine that is idle or finished refuses
    /// with [`DropError::IllegalTransition`], and a preview that would
    /// reach past the coordinate bound with
    /// [`DropError::CoordinateOutOfRange`]; in both cases the preview stays
    /// as it was.
    pub fn pointer_moved(&mut self, pointer: CanvasPoint) -> Result<DropOutcome, DropError> {
        let size = match self.phase {
            DropPhase::Dragging { size, .. } | DropPhase::Hovering { size, .. } => size,
            _ => return Err(DropError::IllegalTransition),
        };
        let rect = preview_rect(pointer, size)?;
        self.preview = Some(rect);
        Ok(DropOutcome::Moved(rect))
    }

    /// The pointer entered the drop target `target`: the drag hovers over
    /// it, the preview and the carried result stay as they are.
    ///
    /// Legal while dragging. Every other phase refuses with
    /// [`DropError::IllegalTransition`]; a host that wants to change the
    /// target leaves it first.
    pub fn enter_target(&mut self, target: CanvasRect) -> Result<DropOutcome, DropError> {
        let (result_id, size) = match self.phase {
            DropPhase::Dragging { result_id, size } => (result_id, size),
            _ => return Err(DropError::IllegalTransition),
        };
        self.phase = DropPhase::Hovering {
            result_id,
            size,
            target,
        };
        Ok(DropOutcome::EnteredTarget(target))
    }

    /// The pointer left the drop target: the drag goes on over the canvas
    /// and forgets the target.
    ///
    /// Legal while hovering. Every other phase refuses with
    /// [`DropError::IllegalTransition`].
    pub fn leave_target(&mut self) -> Result<DropOutcome, DropError> {
        let (result_id, size) = match self.phase {
            DropPhase::Hovering { result_id, size, .. } => (result_id, size),
            _ => return Err(DropError::IllegalTransition),
        };
        self.phase = DropPhase::Dragging { result_id, size };
        Ok(DropOutcome::LeftTarget)
    }

    /// Resolve a hover and a release with exactly the same geometry.
    /// A host with its own document grid supplies an already snapped
    /// point and passes `None`. No state changes during a preview.
    pub fn preview_on_page(
        &self,
        pointer: CanvasPoint,
        page: CanvasRect,
        snap: Option<&SnapOptions>,
    ) -> Result<DropPlacement, DropError> {
        let (result_id, size) = match self.phase {
            DropPhase::Dragging { result_id, size } => (result_id, size),
            DropPhase::Hovering { result_id, size, .. } => (result_id, size),
            _ => return Err(DropError::IllegalTransition),
        };
        let corner = match snap {
            Some(options) => snap_point(pointer, options)?,
            None => pointer,
        };
        let rect = CanvasRect::from_point_and_size(corner, size)?;
        Ok(DropPlacement {
            result_id,
            rect: fit_to_page(rect, page)?.rect(),
        })
    }

    /// Commit the preview, clearing it only after a successful placement.
    pub fn place(
        &mut self,
        pointer: CanvasPoint,
        page: CanvasRect,
        snap: Option<&SnapOptions>,
    ) -> Result<DropOutcome, DropError> {
        let placement = self.preview_on_page(pointer, page, snap)?;
        self.phase = DropPhase::Placed { placement };
        self.preview = None;
        Ok(DropOutcome::Placed(placement))
    }

    /// The Esc key: the drag is over and nothing of it is left.
    ///
    /// The machine goes back to [`DropPhase::Idle`], the preview is cleared
    /// and the carried result, its size and the drop target are gone, so
    /// the machine is the same as a new one. Legal while a drag runs; a
    /// machine that is idle or finished refuses with
    /// [`DropError::IllegalTransition`] and stays as it was.
    pub fn cancel(&mut self) -> Result<DropOutcome, DropError> {
        match self.phase {
            DropPhase::Dragging { .. } | DropPhase::Hovering { .. } => {
                self.phase = DropPhase::Idle;
                self.preview = None;
                Ok(DropOutcome::Cancelled)
            }
            _ => Err(DropError::IllegalTransition),
        }
    }

    /// Take a finished drag back to [`DropPhase::Idle`], so the next one
    /// can start.
    ///
    /// Legal in a terminal phase. A machine that is idle or that still
    /// carries a drag refuses with [`DropError::IllegalTransition`] and
    /// stays as it was.
    pub fn reset(&mut self) -> Result<(), DropError> {
        match self.phase {
            DropPhase::Placed { .. } | DropPhase::Cancelled => {
                self.phase = DropPhase::Idle;
                self.preview = None;
                Ok(())
            }
            _ => Err(DropError::IllegalTransition),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A millimetre value in whole micrometres, so that a test compares
    /// whole numbers and never the bits of a float.
    fn micros(value: f64) -> i64 {
        (value * 1_000.0).round() as i64
    }

    /// A point as two whole micrometre values.
    fn point_key(point: CanvasPoint) -> [i64; 2] {
        [micros(point.x()), micros(point.y())]
    }

    /// A size as two whole micrometre values.
    fn size_key(size: CanvasSize) -> [i64; 2] {
        [micros(size.width()), micros(size.height())]
    }

    /// A rectangle as four whole micrometre values.
    fn rect_key(rect: CanvasRect) -> [i64; 4] {
        [
            micros(rect.x()),
            micros(rect.y()),
            micros(rect.width()),
            micros(rect.height()),
        ]
    }

    /// The whole state of a machine as whole numbers.
    fn machine_key(
        machine: DropMachine,
    ) -> (
        &'static str,
        Option<[i64; 4]>,
        Option<u64>,
        Option<[i64; 4]>,
    ) {
        (
            machine.phase().code(),
            machine.preview().map(rect_key),
            machine.carried_id(),
            machine.target().map(rect_key),
        )
    }

    fn point_at(x: f64, y: f64) -> CanvasPoint {
        match CanvasPoint::new(x, y) {
            Ok(point) => point,
            Err(error) => panic!("the test point was refused: {error}"),
        }
    }

    fn size_of(width: f64, height: f64) -> CanvasSize {
        match CanvasSize::new(width, height) {
            Ok(size) => size,
            Err(error) => panic!("the test size was refused: {error}"),
        }
    }

    fn rect_at(x: f64, y: f64, width: f64, height: f64) -> CanvasRect {
        match CanvasRect::new(x, y, width, height) {
            Ok(rect) => rect,
            Err(error) => panic!("the test rectangle was refused: {error}"),
        }
    }

    /// A page of 200 x 100 mm in the corner of the canvas.
    fn page() -> CanvasRect {
        rect_at(0.0, 0.0, 200.0, 100.0)
    }

    #[test]
    fn a_new_machine_is_idle_and_holds_nothing() {
        let machine = DropMachine::new();
        assert!(machine.is_idle());
        assert_eq!(machine.phase().code(), "idle");
        assert!(machine.preview().is_none());
        assert!(machine.carried_id().is_none());
        assert!(machine.carried_size().is_none());
        assert!(machine.target().is_none());
        assert!(machine.phase().placement().is_none());
        assert_eq!(machine, DropMachine::default());
    }

    #[test]
    fn begin_starts_a_drag_with_the_first_preview() {
        let mut machine = DropMachine::new();
        let carried = size_of(40.0, 30.0);
        let outcome = match machine.begin(7, carried, point_at(10.0, 20.0)) {
            Ok(outcome) => outcome,
            Err(error) => panic!("the drag did not start: {error}"),
        };
        assert_eq!(outcome.code(), "started");
        assert!(!outcome.is_terminal());
        assert!(outcome.terminal_phase().is_none());
        assert!(outcome.placement().is_none());
        match outcome {
            DropOutcome::Started(preview) => {
                assert_eq!(rect_key(preview), [10_000, 20_000, 40_000, 30_000]);
            }
            other => panic!("a start gave {other:?}"),
        }
        assert_eq!(machine.phase().code(), "dragging");
        assert!(!machine.phase().is_terminal());
        assert_eq!(machine.carried_id(), Some(7));
        assert_eq!(machine.carried_size().map(size_key), Some([40_000, 30_000]));
        assert_eq!(
            machine.preview().map(rect_key),
            Some([10_000, 20_000, 40_000, 30_000])
        );
        assert!(machine.target().is_none());
    }

    #[test]
    fn begin_is_refused_while_a_drag_runs_and_after_a_placement() {
        let mut machine = DropMachine::new();
        let carried = size_of(40.0, 30.0);
        assert!(machine.begin(7, carried, point_at(10.0, 20.0)).is_ok());

        // A second start while dragging is refused and changes nothing.
        let before = machine;
        assert_eq!(
            machine.begin(8, carried, point_at(0.0, 0.0)),
            Err(DropError::IllegalTransition)
        );
        assert_eq!(machine_key(machine), machine_key(before));

        // The same while hovering.
        assert!(machine.enter_target(page()).is_ok());
        let before = machine;
        assert_eq!(
            machine.begin(8, carried, point_at(0.0, 0.0)),
            Err(DropError::IllegalTransition)
        );
        assert_eq!(machine_key(machine), machine_key(before));

        // And after a placement.
        assert!(machine.place(point_at(10.0, 20.0), page(), None).is_ok());
        let before = machine;
        assert_eq!(
            machine.begin(9, carried, point_at(0.0, 0.0)),
            Err(DropError::IllegalTransition)
        );
        assert_eq!(machine_key(machine), machine_key(before));
        assert!(machine.carried_id().is_none());

        // A preview that would leave the coordinate bound starts no drag.
        let mut fresh = DropMachine::new();
        assert_eq!(
            fresh.begin(1, size_of(10.0, 10.0), point_at(MAX_COORDINATE_MM, 0.0)),
            Err(DropError::CoordinateOutOfRange)
        );
        assert!(fresh.is_idle());
        assert!(fresh.preview().is_none());

        // A cancelled drag starts nothing either.
        let mut cancelled = DropMachine {
            phase: DropPhase::Cancelled,
            preview: None,
        };
        assert_eq!(
            cancelled.begin(1, carried, point_at(0.0, 0.0)),
            Err(DropError::IllegalTransition)
        );
        assert_eq!(cancelled.phase().code(), "cancelled");
    }

    #[test]
    fn the_preview_follows_the_pointer() {
        let mut machine = DropMachine::new();
        let carried = size_of(40.0, 30.0);
        assert!(machine.begin(7, carried, point_at(10.0, 20.0)).is_ok());

        let stops = [(0.0, 0.0), (10.0, 20.0), (-15.5, 40.25), (100.0, 100.0)];
        for (x, y) in stops {
            let outcome = match machine.pointer_moved(point_at(x, y)) {
                Ok(outcome) => outcome,
                Err(error) => panic!("the pointer move was refused: {error}"),
            };
            assert_eq!(outcome.code(), "moved");
            let wanted = [micros(x), micros(y), 40_000, 30_000];
            match outcome {
                DropOutcome::Moved(preview) => assert_eq!(rect_key(preview), wanted),
                other => panic!("a move gave {other:?}"),
            }
            assert_eq!(machine.preview().map(rect_key), Some(wanted));
            // The carried result and its size never change while the
            // pointer moves.
            assert_eq!(machine.carried_id(), Some(7));
            assert_eq!(machine.carried_size().map(size_key), Some([40_000, 30_000]));
            assert_eq!(machine.phase().code(), "dragging");
        }

        // The preview follows the pointer over a drop target as well.
        assert!(machine.enter_target(page()).is_ok());
        let outcome = match machine.pointer_moved(point_at(5.0, 5.0)) {
            Ok(outcome) => outcome,
            Err(error) => panic!("the pointer move was refused: {error}"),
        };
        assert_eq!(outcome.code(), "moved");
        assert_eq!(
            machine.preview().map(rect_key),
            Some([5_000, 5_000, 40_000, 30_000])
        );
        assert_eq!(machine.phase().code(), "hovering");

        // A preview that would leave the coordinate bound is refused and
        // the old preview stays.
        let before = machine;
        assert_eq!(
            machine.pointer_moved(point_at(MAX_COORDINATE_MM, 0.0)),
            Err(DropError::CoordinateOutOfRange)
        );
        assert_eq!(machine_key(machine), machine_key(before));
    }

    #[test]
    fn moving_the_pointer_outside_a_drag_is_refused() {
        let mut machine = DropMachine::new();
        assert_eq!(
            machine.pointer_moved(point_at(1.0, 2.0)),
            Err(DropError::IllegalTransition)
        );
        assert!(machine.is_idle());
        assert!(machine.preview().is_none());

        assert!(machine.begin(7, size_of(10.0, 10.0), point_at(1.0, 2.0)).is_ok());
        assert!(machine.place(point_at(1.0, 2.0), page(), None).is_ok());
        assert_eq!(
            machine.pointer_moved(point_at(3.0, 4.0)),
            Err(DropError::IllegalTransition)
        );
        assert!(machine.preview().is_none());
        assert_eq!(machine.phase().code(), "placed");

        // A terminal cancelled phase takes no pointer move either.
        let mut cancelled = DropMachine {
            phase: DropPhase::Cancelled,
            preview: None,
        };
        assert_eq!(
            cancelled.pointer_moved(point_at(1.0, 2.0)),
            Err(DropError::IllegalTransition)
        );
        assert_eq!(cancelled.phase().code(), "cancelled");
    }

    #[test]
    fn entering_and_leaving_a_drop_target() {
        let mut machine = DropMachine::new();
        let target = page();
        // Nothing to enter or to leave while idle.
        assert_eq!(
            machine.enter_target(target),
            Err(DropError::IllegalTransition)
        );
        assert_eq!(machine.leave_target(), Err(DropError::IllegalTransition));
        assert!(machine.is_idle());

        assert!(machine.begin(7, size_of(40.0, 30.0), point_at(10.0, 20.0)).is_ok());
        // A drag that is not over a target cannot leave one.
        assert_eq!(machine.leave_target(), Err(DropError::IllegalTransition));
        assert_eq!(machine.phase().code(), "dragging");

        let outcome = match machine.enter_target(target) {
            Ok(outcome) => outcome,
            Err(error) => panic!("the target was refused: {error}"),
        };
        assert_eq!(outcome.code(), "entered_target");
        match outcome {
            DropOutcome::EnteredTarget(entered) => {
                assert_eq!(rect_key(entered), rect_key(target));
            }
            other => panic!("entering a target gave {other:?}"),
        }
        assert_eq!(machine.phase().code(), "hovering");
        assert_eq!(machine.target().map(rect_key), Some(rect_key(target)));
        assert_eq!(machine.carried_id(), Some(7));
        assert_eq!(machine.carried_size().map(size_key), Some([40_000, 30_000]));

        // Entering twice is refused: a host leaves the target first.
        let before = machine;
        assert_eq!(
            machine.enter_target(target),
            Err(DropError::IllegalTransition)
        );
        assert_eq!(machine_key(machine), machine_key(before));

        // Leaving goes back to dragging and forgets the target.
        let outcome = match machine.leave_target() {
            Ok(outcome) => outcome,
            Err(error) => panic!("leaving the target was refused: {error}"),
        };
        assert_eq!(outcome.code(), "left_target");
        assert_eq!(machine.phase().code(), "dragging");
        assert!(machine.target().is_none());
        assert_eq!(machine.carried_id(), Some(7));

        // A finished drag takes neither an entering nor a leaving pointer.
        let mut placed = DropMachine::new();
        assert!(placed.begin(1, size_of(10.0, 10.0), point_at(0.0, 0.0)).is_ok());
        assert!(placed.place(point_at(0.0, 0.0), page(), None).is_ok());
        assert_eq!(
            placed.enter_target(target),
            Err(DropError::IllegalTransition)
        );
        assert_eq!(placed.leave_target(), Err(DropError::IllegalTransition));
        let mut cancelled = DropMachine {
            phase: DropPhase::Cancelled,
            preview: None,
        };
        assert_eq!(
            cancelled.enter_target(target),
            Err(DropError::IllegalTransition)
        );
        assert_eq!(cancelled.leave_target(), Err(DropError::IllegalTransition));
    }

    #[test]
    fn placing_from_dragging_and_from_hovering() {
        let carried = size_of(40.0, 30.0);

        // From dragging.
        let mut machine = DropMachine::new();
        assert!(machine.begin(7, carried, point_at(10.0, 20.0)).is_ok());
        let outcome = match machine.place(point_at(10.0, 20.0), page(), None) {
            Ok(outcome) => outcome,
            Err(error) => panic!("the placement was refused: {error}"),
        };
        assert_eq!(outcome.code(), "placed");
        assert!(outcome.is_terminal());
        let placement = match outcome.placement() {
            Some(placement) => placement,
            None => panic!("a placement was promised and not given"),
        };
        assert_eq!(placement.result_id(), 7);
        assert_eq!(rect_key(placement.rect()), [10_000, 20_000, 40_000, 30_000]);
        assert_eq!(point_key(placement.origin()), [10_000, 20_000]);
        assert_eq!(size_key(placement.size()), [40_000, 30_000]);
        assert_eq!(machine.phase().code(), "placed");
        assert!(machine.phase().is_terminal());
        assert!(machine.preview().is_none());
        assert!(machine.carried_id().is_none());
        assert!(machine.target().is_none());
        assert_eq!(machine.phase().placement(), Some(placement));
        match outcome.terminal_phase() {
            Some(DropPhase::Placed { placement: ended }) => {
                assert_eq!(rect_key(ended.rect()), [10_000, 20_000, 40_000, 30_000]);
            }
            other => panic!("the terminal phase was {other:?}"),
        }

        // From hovering.
        let mut machine = DropMachine::new();
        assert!(machine.begin(8, carried, point_at(0.0, 0.0)).is_ok());
        assert!(machine.enter_target(page()).is_ok());
        let outcome = match machine.place(point_at(50.0, 50.0), page(), None) {
            Ok(outcome) => outcome,
            Err(error) => panic!("the placement was refused: {error}"),
        };
        let placement = match outcome.placement() {
            Some(placement) => placement,
            None => panic!("a placement was promised and not given"),
        };
        assert_eq!(placement.result_id(), 8);
        assert_eq!(rect_key(placement.rect()), [50_000, 50_000, 40_000, 30_000]);
        assert_eq!(machine.phase().code(), "placed");
        assert!(machine.target().is_none());
        assert!(machine.preview().is_none());
    }

    #[test]
    fn placing_outside_a_drag_is_refused() {
        let mut machine = DropMachine::new();
        assert_eq!(
            machine.place(point_at(1.0, 1.0), page(), None),
            Err(DropError::IllegalTransition)
        );
        assert!(machine.is_idle());

        assert!(machine.begin(7, size_of(40.0, 30.0), point_at(10.0, 20.0)).is_ok());
        assert!(machine.place(point_at(10.0, 20.0), page(), None).is_ok());
        // A second placement is refused: the drag is over.
        let before = machine;
        assert_eq!(
            machine.place(point_at(10.0, 20.0), page(), None),
            Err(DropError::IllegalTransition)
        );
        assert_eq!(machine_key(machine), machine_key(before));

        // A placement the page cannot hold is refused and the drag goes on.
        let mut machine = DropMachine::new();
        assert!(machine.begin(7, size_of(40.0, 30.0), point_at(10.0, 20.0)).is_ok());
        let small = rect_at(0.0, 0.0, 20.0, 20.0);
        let before = machine;
        assert_eq!(
            machine.place(point_at(10.0, 20.0), small, None),
            Err(DropError::PageTooSmall)
        );
        assert_eq!(machine_key(machine), machine_key(before));
        assert_eq!(machine.phase().code(), "dragging");
        assert!(machine.preview().is_some());

        // A terminal cancelled phase takes no placement either.
        let mut cancelled = DropMachine {
            phase: DropPhase::Cancelled,
            preview: None,
        };
        assert_eq!(
            cancelled.place(point_at(1.0, 1.0), page(), None),
            Err(DropError::IllegalTransition)
        );
        assert_eq!(cancelled.phase().code(), "cancelled");
    }

    #[test]
    fn reset_acknowledges_a_terminal_phase() {
        let mut machine = DropMachine::new();
        // Nothing to acknowledge while idle.
        assert_eq!(machine.reset(), Err(DropError::IllegalTransition));

        assert!(machine.begin(7, size_of(40.0, 30.0), point_at(10.0, 20.0)).is_ok());
        // A running drag is not acknowledged.
        assert_eq!(machine.reset(), Err(DropError::IllegalTransition));
        assert_eq!(machine.phase().code(), "dragging");

        assert!(machine.place(point_at(10.0, 20.0), page(), None).is_ok());
        assert!(machine.reset().is_ok());
        assert!(machine.is_idle());
        assert!(machine.preview().is_none());
        assert!(machine.carried_id().is_none());

        // A cancelled drag is terminal as well.
        let mut cancelled = DropMachine {
            phase: DropPhase::Cancelled,
            preview: None,
        };
        assert!(cancelled.reset().is_ok());
        assert!(cancelled.is_idle());
    }

    #[test]
    fn esc_cancel_leaves_no_residue() {
        let mut machine = DropMachine::new();
        let carried = size_of(40.0, 30.0);
        // Esc with nothing dragged is refused and changes nothing.
        assert_eq!(machine.cancel(), Err(DropError::IllegalTransition));
        assert!(machine.is_idle());

        assert!(machine.begin(7, carried, point_at(10.0, 20.0)).is_ok());
        assert!(machine.pointer_moved(point_at(60.0, 70.0)).is_ok());
        assert!(machine.enter_target(page()).is_ok());
        assert_eq!(machine.carried_id(), Some(7));
        assert!(machine.preview().is_some());
        assert!(machine.target().is_some());

        let outcome = match machine.cancel() {
            Ok(outcome) => outcome,
            Err(error) => panic!("the cancel was refused: {error}"),
        };
        assert_eq!(outcome.code(), "cancelled");
        assert!(outcome.is_terminal());
        assert!(outcome.placement().is_none());
        match outcome.terminal_phase() {
            Some(phase) => assert_eq!(phase.code(), "cancelled"),
            None => panic!("a cancel reported no terminal phase"),
        }

        // Nothing of the drag is left: the machine is idle again, with no
        // preview, no carried result, no size and no target.
        assert!(machine.is_idle());
        assert_eq!(machine.phase().code(), "idle");
        assert!(machine.preview().is_none());
        assert!(machine.carried_id().is_none());
        assert!(machine.carried_size().is_none());
        assert!(machine.target().is_none());
        assert!(machine.phase().placement().is_none());
        assert_eq!(machine, DropMachine::new());

        // A new drag starts from nothing.
        let fresh = match machine.begin(9, size_of(10.0, 10.0), point_at(0.0, 0.0)) {
            Ok(outcome) => outcome,
            Err(error) => panic!("the next drag did not start: {error}"),
        };
        assert_eq!(fresh.code(), "started");
        assert_eq!(machine.carried_id(), Some(9));
        assert!(machine.cancel().is_ok());
        assert!(machine.is_idle());
        assert!(machine.preview().is_none());

        // Cancelling after a placement is refused: the drag is over.
        let mut placed = DropMachine::new();
        assert!(placed.begin(1, size_of(10.0, 10.0), point_at(0.0, 0.0)).is_ok());
        assert!(placed.place(point_at(0.0, 0.0), page(), None).is_ok());
        assert_eq!(placed.cancel(), Err(DropError::IllegalTransition));
        assert_eq!(placed.phase().code(), "placed");

        // A terminal cancelled phase takes no second cancel.
        let mut cancelled = DropMachine {
            phase: DropPhase::Cancelled,
            preview: None,
        };
        assert_eq!(cancelled.cancel(), Err(DropError::IllegalTransition));
        assert_eq!(cancelled.phase().code(), "cancelled");
    }

    #[test]
    fn preview_matches_release_after_snapping_and_clamping_without_touching_the_drag() {
        let mut drag = DropMachine::new();
        let p = point_at(22.1, 91.0);
        let snap = options_of(10.0, &[22.0]);
        drag.begin(3, size_of(30.0, 40.0), p).unwrap();
        drag.enter_target(page()).unwrap();
        let before = drag;
        let preview = drag.preview_on_page(p, page(), Some(&snap)).unwrap();
        assert_eq!(rect_key(preview.rect()), [22_000, 60_000, 30_000, 40_000]);
        let too_small = rect_at(0.0, 0.0, 20.0, 20.0);
        assert_eq!(
            drag.preview_on_page(p, too_small, None),
            Err(DropError::PageTooSmall)
        );
        assert_eq!(drag, before);
        let release = drag.place(p, page(), Some(&snap)).unwrap();
        assert_eq!(release.placement(), Some(preview));
        assert!(drag.preview().is_none());
    }

    #[test]
    fn snapping_rounds_half_steps_away_from_zero() {
        let options = match SnapOptions::new(10.0, &[]) {
            Ok(options) => options,
            Err(error) => panic!("the options were refused: {error}"),
        };
        assert_eq!(micros(options.step()), 10_000);
        assert!(options.guides().is_empty());

        // A multiple of the step stays where it is.
        assert_eq!(micros(snap_ok(20.0, &options)), 20_000);
        assert_eq!(micros(snap_ok(0.0, &options)), 0);
        // Half a step between two stops goes to the one further from zero.
        assert_eq!(micros(snap_ok(15.0, &options)), 20_000);
        assert_eq!(micros(snap_ok(-15.0, &options)), -20_000);
        assert_eq!(micros(snap_ok(25.0, &options)), 30_000);
        // Just under and just over a half step.
        assert_eq!(micros(snap_ok(14.999, &options)), 10_000);
        assert_eq!(micros(snap_ok(15.001, &options)), 20_000);
        // A value that rounds to zero reads as a plain zero.
        assert_eq!(micros(snap_ok(-0.4, &options)), 0);

        // Both axes of a point.
        let snapped = match snap_point(point_at(13.0, -13.0), &options) {
            Ok(point) => point,
            Err(error) => panic!("the point was refused: {error}"),
        };
        assert_eq!(point_key(snapped), [10_000, -10_000]);
    }

    #[test]
    fn a_guide_wins_only_when_it_is_nearer_than_the_grid() {
        // A guide nearer than the grid stop takes the coordinate.
        let near = options_of(10.0, &[12.0]);
        assert_eq!(micros(snap_ok(13.0, &near)), 12_000);
        // A guide exactly as near as the grid stop loses to the grid.
        let tie = options_of(10.0, &[10.0]);
        assert_eq!(micros(snap_ok(15.0, &tie)), 20_000);
        // A guide further than half a step away is not taken.
        let far = options_of(10.0, &[500.0]);
        assert_eq!(micros(snap_ok(13.0, &far)), 10_000);
        // Of two equally near guides the first in the list wins.
        let two = options_of(100.0, &[40.0, 60.0]);
        assert_eq!(micros(snap_ok(50.0, &two)), 40_000);
    }

    #[test]
    fn snapping_refuses_values_outside_the_bounds() {
        let options = options_of(10.0, &[]);
        assert_eq!(snap_value(f64::NAN, &options), Err(DropError::NotFinite));
        assert_eq!(
            snap_value(f64::INFINITY, &options),
            Err(DropError::NotFinite)
        );
        assert_eq!(
            snap_value(f64::NEG_INFINITY, &options),
            Err(DropError::NotFinite)
        );
        assert_eq!(
            snap_value(MAX_COORDINATE_MM + 1.0, &options),
            Err(DropError::CoordinateOutOfRange)
        );
        assert_eq!(
            snap_value(-MAX_COORDINATE_MM - 1.0, &options),
            Err(DropError::CoordinateOutOfRange)
        );
        // The bound itself is fine.
        assert_eq!(micros(snap_ok(MAX_COORDINATE_MM, &options)), 100_000_000);
        // A snapped value that would leave the bound is refused.
        let wide = options_of(700.0, &[]);
        assert_eq!(
            snap_value(99_800.0, &wide),
            Err(DropError::CoordinateOutOfRange)
        );
    }

    #[test]
    fn the_step_and_the_guides_are_bounded() {
        assert_eq!(SnapOptions::new(f64::NAN, &[]), Err(DropError::NotFinite));
        assert_eq!(
            SnapOptions::new(f64::INFINITY, &[]),
            Err(DropError::NotFinite)
        );
        assert_eq!(SnapOptions::new(0.0, &[]), Err(DropError::StepOutOfRange));
        assert_eq!(SnapOptions::new(-1.0, &[]), Err(DropError::StepOutOfRange));
        assert_eq!(
            SnapOptions::new(MIN_SNAP_STEP_MM / 2.0, &[]),
            Err(DropError::StepOutOfRange)
        );
        assert_eq!(
            SnapOptions::new(MAX_SNAP_STEP_MM + 1.0, &[]),
            Err(DropError::StepOutOfRange)
        );
        // The bounds themselves are fine.
        assert!(SnapOptions::new(MIN_SNAP_STEP_MM, &[]).is_ok());
        assert!(SnapOptions::new(MAX_SNAP_STEP_MM, &[]).is_ok());

        // Guides: too many, not finite, out of range.
        let too_many: Vec<f64> = vec![0.0; MAX_GUIDES + 1];
        assert_eq!(
            SnapOptions::new(10.0, &too_many),
            Err(DropError::TooManyGuides)
        );
        let full: Vec<f64> = vec![0.0; MAX_GUIDES];
        let options = options_of(10.0, &full);
        assert_eq!(options.guides().len(), MAX_GUIDES);
        assert_eq!(
            SnapOptions::new(10.0, &[f64::NAN]),
            Err(DropError::NotFinite)
        );
        assert_eq!(
            SnapOptions::new(10.0, &[0.0, MAX_COORDINATE_MM + 1.0]),
            Err(DropError::CoordinateOutOfRange)
        );
        // The step is checked before the guides.
        assert_eq!(
            SnapOptions::new(0.0, &too_many),
            Err(DropError::StepOutOfRange)
        );
    }

    #[test]
    fn points_sizes_and_rects_are_validated() {
        // Points.
        assert_eq!(CanvasPoint::new(f64::NAN, 0.0), Err(DropError::NotFinite));
        assert_eq!(
            CanvasPoint::new(0.0, f64::INFINITY),
            Err(DropError::NotFinite)
        );
        assert_eq!(
            CanvasPoint::new(MAX_COORDINATE_MM + 1.0, 0.0),
            Err(DropError::CoordinateOutOfRange)
        );
        assert_eq!(
            CanvasPoint::new(0.0, -MAX_COORDINATE_MM - 1.0),
            Err(DropError::CoordinateOutOfRange)
        );
        // The x coordinate is checked first.
        assert_eq!(
            CanvasPoint::new(f64::NAN, f64::NAN),
            Err(DropError::NotFinite)
        );
        assert_eq!(
            CanvasPoint::new(MAX_COORDINATE_MM + 1.0, f64::NAN),
            Err(DropError::CoordinateOutOfRange)
        );
        let corner = point_at(MAX_COORDINATE_MM, -MAX_COORDINATE_MM);
        assert_eq!(point_key(corner), [100_000_000, -100_000_000]);

        // Sizes: zero, negative, too small, too large and not finite.
        assert_eq!(CanvasSize::new(0.0, 10.0), Err(DropError::SizeOutOfRange));
        assert_eq!(CanvasSize::new(10.0, 0.0), Err(DropError::SizeOutOfRange));
        assert_eq!(CanvasSize::new(-1.0, 10.0), Err(DropError::SizeOutOfRange));
        assert_eq!(CanvasSize::new(10.0, -0.5), Err(DropError::SizeOutOfRange));
        assert_eq!(
            CanvasSize::new(MIN_SIZE_MM / 2.0, 10.0),
            Err(DropError::SizeOutOfRange)
        );
        assert_eq!(
            CanvasSize::new(MAX_SIZE_MM + 1.0, 10.0),
            Err(DropError::SizeOutOfRange)
        );
        assert_eq!(CanvasSize::new(f64::NAN, 10.0), Err(DropError::NotFinite));
        assert_eq!(size_key(size_of(MIN_SIZE_MM, MAX_SIZE_MM)), [10, 20_000_000]);

        // Rectangles: the right and the bottom edge stay inside the bound.
        assert_eq!(
            CanvasRect::new(MAX_COORDINATE_MM, 0.0, 10.0, 10.0),
            Err(DropError::CoordinateOutOfRange)
        );
        assert_eq!(
            CanvasRect::new(0.0, MAX_COORDINATE_MM, 10.0, 10.0),
            Err(DropError::CoordinateOutOfRange)
        );
        let inside = rect_at(-MAX_COORDINATE_MM, 0.0, 10.0, 10.0);
        assert_eq!(micros(inside.right()), -99_990_000);
        assert_eq!(micros(inside.bottom()), 10_000);

        let whole = rect_at(1.0, 2.0, 3.0, 4.0);
        assert_eq!(rect_key(whole), [1_000, 2_000, 3_000, 4_000]);
        assert_eq!(point_key(whole.origin()), [1_000, 2_000]);
        assert_eq!(size_key(whole.size()), [3_000, 4_000]);
        assert_eq!(
            preview_rect(point_at(1.0, 2.0), size_of(3.0, 4.0)).map(rect_key),
            Ok([1_000, 2_000, 3_000, 4_000])
        );
    }

    #[test]
    fn a_placement_is_kept_inside_the_page_moved_into_it_or_refused() {
        // Already inside: untouched.
        let inside = rect_at(10.0, 20.0, 40.0, 30.0);
        match fit_to_page(inside, page()) {
            Ok(PageFit::Inside(rect)) => assert_eq!(rect_key(rect), rect_key(inside)),
            Ok(PageFit::Clamped(_)) => panic!("a placement inside the page was moved"),
            Err(error) => panic!("the fit was refused: {error}"),
        }
        // A placement exactly as large as the page fits.
        match fit_to_page(rect_at(0.0, 0.0, 200.0, 100.0), page()) {
            Ok(PageFit::Inside(rect)) => {
                assert_eq!(rect_key(rect), [0, 0, 200_000, 100_000]);
            }
            Ok(PageFit::Clamped(_)) => panic!("a placement as large as the page was moved"),
            Err(error) => panic!("the fit was refused: {error}"),
        }

        // Too far right and too low: moved inside, the size kept.
        let moved = match fit_to_page(rect_at(190.0, 90.0, 40.0, 30.0), page()) {
            Ok(fitted) => fitted,
            Err(error) => panic!("the fit was refused: {error}"),
        };
        assert!(moved.was_clamped());
        assert_eq!(rect_key(moved.rect()), [160_000, 70_000, 40_000, 30_000]);
        assert!(moved.rect().x() >= page().x());
        assert!(moved.rect().right() <= page().right());
        assert!(moved.rect().y() >= page().y());
        assert!(moved.rect().bottom() <= page().bottom());

        // Too far left and up: moved to the corner of the page.
        let moved = match fit_to_page(rect_at(-20.0, -10.0, 40.0, 30.0), page()) {
            Ok(fitted) => fitted,
            Err(error) => panic!("the fit was refused: {error}"),
        };
        assert!(moved.was_clamped());
        assert_eq!(rect_key(moved.rect()), [0, 0, 40_000, 30_000]);

        // Wider or taller than the page: refused, no move could fit it.
        let wide = rect_at(0.0, 0.0, 250.0, 30.0);
        let tall = rect_at(0.0, 0.0, 40.0, 150.0);
        assert_eq!(fit_to_page(wide, page()), Err(DropError::PageTooSmall));
        assert_eq!(fit_to_page(tall, page()), Err(DropError::PageTooSmall));

        // The machine refuses the same placement and keeps the drag.
        let mut machine = DropMachine::new();
        assert!(machine.begin(7, size_of(250.0, 30.0), point_at(0.0, 0.0)).is_ok());
        let before = machine;
        assert_eq!(
            machine.place(point_at(0.0, 0.0), page(), None),
            Err(DropError::PageTooSmall)
        );
        assert_eq!(machine_key(machine), machine_key(before));
    }

    #[test]
    fn placing_snaps_and_keeps_the_result_inside_the_page() {
        let mut machine = DropMachine::new();
        let carried = size_of(40.0, 30.0);
        let options = options_of(10.0, &[]);
        assert!(machine.begin(7, carried, point_at(0.0, 0.0)).is_ok());
        let outcome = match machine.place(point_at(195.0, 95.0), page(), Some(&options)) {
            Ok(outcome) => outcome,
            Err(error) => panic!("the placement was refused: {error}"),
        };
        let placement = match outcome.placement() {
            Some(placement) => placement,
            None => panic!("a placement was promised and not given"),
        };
        // 195 snaps to 200 and 95 snaps to 100; the page holds it at its
        // far corner, the size is unchanged.
        assert_eq!(rect_key(placement.rect()), [160_000, 70_000, 40_000, 30_000]);
        assert_eq!(size_key(placement.size()), [40_000, 30_000]);
        assert_eq!(placement.result_id(), 7);
    }

    #[test]
    fn the_fallback_action_follows_the_platform() {
        assert_eq!(fallback_action(DragSupport::Supported), None);
        assert_eq!(
            fallback_action(DragSupport::Unsupported),
            Some(FallbackAction::PlaceWithButton)
        );
        assert_eq!(FallbackAction::PlaceWithButton.code(), "place_with_button");
        assert_eq!(DragSupport::Supported.code(), "supported");
        assert_eq!(DragSupport::Unsupported.code(), "unsupported");
        assert!(DragSupport::Supported.is_supported());
        assert!(!DragSupport::Unsupported.is_supported());
        assert_eq!(DragSupport::ALL.len(), 2);

        // A host that knows the platform cannot drag gets a refusal
        // instead of a drag, and nothing starts.
        let mut machine = DropMachine::new();
        let carried = size_of(40.0, 30.0);
        assert_eq!(
            machine.begin_with(DragSupport::Unsupported, 7, carried, point_at(10.0, 20.0)),
            Err(DropError::DragUnsupported)
        );
        assert!(machine.is_idle());
        assert!(machine.preview().is_none());
        assert!(machine.carried_id().is_none());

        assert!(machine
            .begin_with(DragSupport::Supported, 7, carried, point_at(10.0, 20.0))
            .is_ok());
        assert_eq!(machine.carried_id(), Some(7));
        // The refusal comes before the phase is looked at.
        assert_eq!(
            machine.begin_with(DragSupport::Unsupported, 8, carried, point_at(0.0, 0.0)),
            Err(DropError::DragUnsupported)
        );
        assert_eq!(machine.carried_id(), Some(7));
    }

    #[test]
    fn error_codes_are_unique_and_the_messages_are_english() {
        assert_eq!(DropError::ALL.len(), 8);
        let mut codes: Vec<&str> = Vec::new();
        for error in DropError::ALL {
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
            // A message never repeats an input value.
            assert!(!text.chars().any(|ch| ch.is_ascii_digit()));
            let as_error: &dyn std::error::Error = &error;
            assert!(!as_error.to_string().is_empty());
        }
        assert_eq!(codes.len(), DropError::ALL.len());
        assert_eq!(DropError::NotFinite.code(), "not_finite");
        assert_eq!(
            DropError::CoordinateOutOfRange.code(),
            "coordinate_out_of_range"
        );
        assert_eq!(DropError::SizeOutOfRange.code(), "size_out_of_range");
        assert_eq!(DropError::StepOutOfRange.code(), "step_out_of_range");
        assert_eq!(DropError::TooManyGuides.code(), "too_many_guides");
        assert_eq!(DropError::IllegalTransition.code(), "illegal_transition");
        assert_eq!(DropError::DragUnsupported.code(), "drag_unsupported");
        assert_eq!(DropError::PageTooSmall.code(), "page_too_small");
        assert_eq!(
            DropError::PageTooSmall.to_string(),
            "the placement is larger than the page"
        );
    }

    #[test]
    fn extreme_inputs_never_panic_and_stay_bounded() {
        let extremes = [
            0.0,
            -0.0,
            1e-12,
            -1e-12,
            0.5,
            -0.5,
            1e6,
            -1e6,
            f64::MAX,
            f64::MIN,
            f64::INFINITY,
            f64::NEG_INFINITY,
            f64::NAN,
        ];
        let options = options_of(0.5, &[0.0, 12.5, -30.0]);
        let unit = size_of(1.0, 1.0);

        for value in extremes {
            // A point is either refused or inside the bound.
            match CanvasPoint::new(value, value) {
                Ok(point) => {
                    assert!(point.x().is_finite());
                    assert!(point.y().is_finite());
                    assert!(point.x().abs() <= MAX_COORDINATE_MM);
                    assert!(point.y().abs() <= MAX_COORDINATE_MM);
                }
                Err(error) => assert!(!error.code().is_empty()),
            }
            // A size is either refused or inside the bounds.
            match CanvasSize::new(value, value) {
                Ok(size) => {
                    assert!(size.width() >= MIN_SIZE_MM && size.width() <= MAX_SIZE_MM);
                    assert!(size.height() >= MIN_SIZE_MM && size.height() <= MAX_SIZE_MM);
                }
                Err(error) => assert!(!error.code().is_empty()),
            }
            // A snapped coordinate is either refused or inside the bound.
            match snap_value(value, &options) {
                Ok(snapped) => {
                    assert!(snapped.is_finite());
                    assert!(snapped.abs() <= MAX_COORDINATE_MM);
                }
                Err(error) => assert!(!error.code().is_empty()),
            }
            // A preview is either refused or inside the bound.
            match CanvasPoint::new(value, value).and_then(|point| preview_rect(point, unit)) {
                Ok(rect) => {
                    assert!(rect.right().abs() <= MAX_COORDINATE_MM);
                    assert!(rect.bottom().abs() <= MAX_COORDINATE_MM);
                }
                Err(error) => assert!(!error.code().is_empty()),
            }

            // Every transition is either taken or refused; none panics.
            if let Ok(point) = CanvasPoint::new(value, value) {
                let mut machine = DropMachine::new();
                let _ = machine.begin(1, unit, point);
                let _ = machine.pointer_moved(point);
                let _ = machine.enter_target(page());
                let _ = machine.leave_target();
                let _ = machine.place(point, page(), Some(&options));
                let _ = machine.cancel();
                let _ = machine.reset();
            }
        }

        // Whatever the sweep did, a cancel or a reset leaves the machine
        // idle.
        let mut machine = DropMachine::new();
        let _ = machine.begin(1, unit, point_at(3.0, 4.0));
        let _ = machine.place(point_at(3.0, 4.0), page(), None);
        let _ = machine.cancel();
        let _ = machine.reset();
        assert!(machine.is_idle());
        assert!(machine.preview().is_none());
    }

    /// Snapping that has to work, for the tests that read a snapped value.
    fn snap_ok(value: f64, options: &SnapOptions) -> f64 {
        match snap_value(value, options) {
            Ok(snapped) => snapped,
            Err(error) => panic!("the snapping was refused: {error}"),
        }
    }

    /// Snapping options that have to be accepted.
    fn options_of(step: f64, guides: &[f64]) -> SnapOptions {
        match SnapOptions::new(step, guides) {
            Ok(options) => options,
            Err(error) => panic!("the options were refused: {error}"),
        }
    }
}
