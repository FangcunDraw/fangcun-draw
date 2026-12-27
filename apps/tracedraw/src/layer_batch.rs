#![allow(dead_code)]
//! Layer panel bottom floating batch action bar (E75, issue #292).
//!
//! The bar floats at the bottom of the Objects panel and turns the current
//! selection into one atomic batch: lock, unlock, show, hide, group or
//! delete every selected object as a single edit with a single undo step.
//! This module is pure logic and builds no interface. It answers three
//! questions:
//! - how many objects are selected, and whether the bar should show at all;
//! - which of the six actions make sense for the current selection, for one
//!   object versus many (the availability table below);
//! - one validated [`BatchPlan`] that the host runs through the real batch
//!   executor, so the whole change is one edit and one `App::undo()` puts
//!   the drawing back exactly as it was.
//!
//! The plan carries the selection snapshot it was built from, so a plan
//! made for one selection is refused once the drawing, the page or the
//! objects change (stale), and a plan id succeeds at most once (a double
//! click commits once). The bounds [`MAX_STEPS`] and [`MAX_TARGETS`] are the
//! assistant batch limits (`crate::assistant::batch`).
//!
//! The commands run through `Engine::run_batch`, the same
//! entry point the Objects panel uses for a multi-object lock, hide, group
//! or delete: it applies every command in one history step and, if any
//! command fails, leaves the drawing and the undo history as they were.
//!
//! Availability, by the current selection (the selection is never widened):
//!
//! | Action | Available when                                   |
//! |--------|--------------------------------------------------|
//! | Lock   | at least one selected object is unlocked         |
//! | Unlock | at least one selected object is locked           |
//! | Show   | at least one selected object is hidden           |
//! | Hide   | at least one selected object is visible          |
//! | Group  | at least two objects are selected                |
//! | Delete | at least one object is selected                  |
//!
//! With no selection nothing is available and the bar is hidden.

use crate::app::App;
use crate::assistant::batch::{MAX_STEPS, MAX_TARGETS};
use crate::assistant::guard::{self, GuardPolicy};
use crate::assistant::snapshot::SelectionSnapshot;
use std::collections::BTreeSet;
use std::fmt;
use tracedraw_core::{Command, ShapeId};

/// One batch action the bottom bar offers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BatchAction {
    /// Lock every selected object.
    Lock,
    /// Unlock every selected object.
    Unlock,
    /// Show every selected object.
    Show,
    /// Hide every selected object.
    Hide,
    /// Group the selected objects into one group.
    Group,
    /// Delete every selected object.
    Delete,
}

impl BatchAction {
    /// Every action, in the bar's left-to-right order.
    pub const ALL: [BatchAction; 6] = [
        BatchAction::Lock,
        BatchAction::Unlock,
        BatchAction::Show,
        BatchAction::Hide,
        BatchAction::Group,
        BatchAction::Delete,
    ];

    /// The stable snake_case identifier used by scripts and tests.
    pub fn id(self) -> &'static str {
        match self {
            BatchAction::Lock => "lock",
            BatchAction::Unlock => "unlock",
            BatchAction::Show => "show",
            BatchAction::Hide => "hide",
            BatchAction::Group => "group",
            BatchAction::Delete => "delete",
        }
    }

    /// The action for identifier `id`, or `None` when it names no action.
    pub fn parse(id: &str) -> Option<BatchAction> {
        BatchAction::ALL.iter().copied().find(|a| a.id() == id)
    }

    /// The history label of a plan that runs this action.
    fn history_label(self) -> &'static str {
        match self {
            BatchAction::Lock => "Lock Objects",
            BatchAction::Unlock => "Unlock Objects",
            BatchAction::Show => "Show Objects",
            BatchAction::Hide => "Hide Objects",
            BatchAction::Group => "Group Objects",
            BatchAction::Delete => "Delete Objects",
        }
    }
}

/// Why a batch plan could not be built or applied. Every variant has a
/// stable snake_case [`code`](BatchBarError::code) for scripts and a fixed
/// English message for the interface; no variant carries user data, so no
/// selection text or file name is ever echoed back.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BatchBarError {
    /// Nothing is selected, so the bar is hidden and no plan exists.
    EmptySelection,
    /// The action does not apply to the current selection (see the table).
    ActionUnavailable,
    /// The selection lists the same object more than once.
    DuplicateIds,
    /// The selection has more objects than one batch allows.
    TooManyTargets,
    /// The plan has more steps than one batch allows.
    TooManySteps,
    /// This plan id already succeeded once (a double click).
    AlreadyApplied,
    /// The drawing, the page or the objects changed since the plan was made.
    Stale,
    /// The drawing's source file is read-only.
    ReadOnly,
    /// The selection cannot be edited (locked, hidden or nested targets for
    /// the destructive actions).
    Blocked,
    /// The batch executor refused or a command failed; nothing changed.
    Failed,
}

impl BatchBarError {
    /// The stable snake_case code of this error.
    pub fn code(self) -> &'static str {
        match self {
            BatchBarError::EmptySelection => "empty_selection",
            BatchBarError::ActionUnavailable => "action_unavailable",
            BatchBarError::DuplicateIds => "duplicate_ids",
            BatchBarError::TooManyTargets => "too_many_targets",
            BatchBarError::TooManySteps => "too_many_steps",
            BatchBarError::AlreadyApplied => "already_applied",
            BatchBarError::Stale => "stale",
            BatchBarError::ReadOnly => "read_only",
            BatchBarError::Blocked => "blocked",
            BatchBarError::Failed => "batch_failed",
        }
    }
}

impl fmt::Display for BatchBarError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let message = match self {
            BatchBarError::EmptySelection => "Nothing is selected.",
            BatchBarError::ActionUnavailable => "The action is not available for this selection.",
            BatchBarError::DuplicateIds => "The selection lists the same object more than once.",
            BatchBarError::TooManyTargets => "The selection has more objects than one batch allows.",
            BatchBarError::TooManySteps => "The plan has more steps than one batch allows.",
            BatchBarError::AlreadyApplied => "This plan was already applied.",
            BatchBarError::Stale => "The drawing or the selection changed; build the plan again.",
            BatchBarError::ReadOnly => "The drawing's file is read-only.",
            BatchBarError::Blocked => "The selection cannot be edited.",
            BatchBarError::Failed => "The batch could not be applied.",
        };
        f.write_str(message)
    }
}

impl std::error::Error for BatchBarError {}

/// The bottom bar's view of the current selection: how many objects there
/// are and, for each, whether it is locked and whether it is shown. It is
/// built from a [`SelectionSnapshot`], so it can answer availability and
/// build a plan that is bound to the exact selection it was made for.
#[derive(Debug, Clone, PartialEq)]
pub struct BatchBar {
    snapshot: SelectionSnapshot,
}

impl BatchBar {
    /// Build the bar from the current selection of `app`. Never widens the
    /// selection to the page; reads the drawing only.
    pub fn from_selection(app: &App) -> BatchBar {
        BatchBar {
            snapshot: SelectionSnapshot::take(app),
        }
    }

    /// How many objects are selected.
    pub fn count(&self) -> usize {
        self.snapshot.len()
    }

    /// Whether the bar is empty and must stay hidden (nothing selected).
    pub fn is_empty(&self) -> bool {
        self.snapshot.is_empty()
    }

    /// A fixed English sentence with the selection count, for the bar's
    /// leading label. It holds no object names, only the count.
    pub fn label(&self) -> String {
        match self.count() {
            1 => "1 object selected".to_string(),
            n => format!("{n} objects selected"),
        }
    }

    /// The selected ids, in the selection's own order (the drawing's order).
    pub fn ids(&self) -> Vec<ShapeId> {
        self.snapshot.objects.iter().map(|o| o.id).collect()
    }

    /// Whether `action` makes sense for the current selection (see the
    /// table in the module documentation).
    pub fn available(&self, action: BatchAction) -> bool {
        let n = self.count();
        if n == 0 {
            return false;
        }
        let locked = self.snapshot.objects.iter().filter(|o| o.locked).count();
        let hidden = self.snapshot.objects.iter().filter(|o| !o.visible).count();
        Self::available_for(action, n, locked, hidden)
    }

    /// Shared availability check for the interactive bar. Avoid materializing
    /// text, bounds or styles for thousands of selected shapes during paint.
    pub(crate) fn available_for(action: BatchAction, n: usize, locked: usize, hidden: usize) -> bool {
        if n == 0 || locked > n || hidden > n {
            return false;
        }
        let unlocked = n - locked;
        let visible = n - hidden;
        match action {
            BatchAction::Lock => unlocked >= 1,
            BatchAction::Unlock => locked >= 1,
            BatchAction::Show => hidden >= 1,
            BatchAction::Hide => visible >= 1,
            BatchAction::Group => n >= 2,
            BatchAction::Delete => n >= 1,
        }
    }

    /// Every available action, in the bar's order.
    pub fn available_actions(&self) -> Vec<BatchAction> {
        BatchAction::ALL
            .iter()
            .copied()
            .filter(|a| self.available(*a))
            .collect()
    }

    /// Build the one atomic plan that carries out `action` on the whole
    /// selection under `plan_id`. Reads only; the drawing is not changed
    /// until the plan runs. Refuses an empty selection, an unavailable
    /// action, duplicate ids and an oversized selection, so no partial
    /// mutation can ever happen.
    pub fn plan(&self, action: BatchAction, plan_id: u64) -> Result<BatchPlan, BatchBarError> {
        if self.is_empty() {
            return Err(BatchBarError::EmptySelection);
        }
        if !self.available(action) {
            return Err(BatchBarError::ActionUnavailable);
        }
        let targets = self.ids();
        if !all_distinct(&targets) {
            return Err(BatchBarError::DuplicateIds);
        }
        if targets.len() > MAX_TARGETS {
            return Err(BatchBarError::TooManyTargets);
        }
        let commands = command_for(action, &targets);
        if commands.is_empty() {
            return Err(BatchBarError::EmptySelection);
        }
        if commands.len() > MAX_STEPS {
            return Err(BatchBarError::TooManySteps);
        }
        Ok(BatchPlan {
            id: plan_id,
            action,
            snapshot: self.snapshot.clone(),
            commands,
            targets,
        })
    }
}

/// One validated batch plan: the selection snapshot it was made for, the
/// commands that carry out the action on every selected object, and the
/// distinct target ids. Run it with [`apply`].
#[derive(Debug, Clone, PartialEq)]
pub struct BatchPlan {
    id: u64,
    action: BatchAction,
    snapshot: SelectionSnapshot,
    commands: Vec<Command>,
    targets: Vec<ShapeId>,
}

impl BatchPlan {
    /// The plan's identifier: a plan id succeeds at most once.
    pub fn id(&self) -> u64 {
        self.id
    }

    /// The action the plan carries out.
    pub fn action(&self) -> BatchAction {
        self.action
    }

    /// The commands the plan runs, in order, as one edit.
    pub fn commands(&self) -> &[Command] {
        &self.commands
    }

    /// The distinct target ids, in the selection's order.
    pub fn targets(&self) -> &[ShapeId] {
        &self.targets
    }

    /// How many distinct objects the plan targets.
    pub fn len(&self) -> usize {
        self.targets.len()
    }

    /// Whether the plan targets no object (never, for a built plan).
    pub fn is_empty(&self) -> bool {
        self.targets.is_empty()
    }
}

/// Build the plan for `action` on the current selection and run it through
/// the batch executor, returning how many distinct objects it changed. This
/// is [`BatchBar::from_selection`], [`BatchBar::plan`] and [`apply`] one
/// after another: `let bar = BatchBar::from_selection(&app);`
/// `let plan = bar.plan(action, id)?;` `apply(&mut app, &plan)?;`.
pub fn run(app: &mut App, action: BatchAction, plan_id: u64) -> Result<usize, BatchBarError> {
    let bar = BatchBar::from_selection(app);
    let plan = bar.plan(action, plan_id)?;
    apply(app, &plan)
}

/// Apply `plan` as one atomic edit and return how many distinct objects it
/// changed. Refuses an already applied plan id, a stale plan, an oversized
/// plan, a read-only source and a blocked selection before touching the
/// drawing. The commands run through `Engine::run_batch`:
/// one undo step, and a failing command leaves the drawing, the selection
/// and the undo history as they were.
pub fn apply(app: &mut App, plan: &BatchPlan) -> Result<usize, BatchBarError> {
    if app.assistant_plans.was_applied(plan.id) {
        return Err(BatchBarError::AlreadyApplied);
    }
    if !plan.snapshot.still_holds(app) {
        return Err(BatchBarError::Stale);
    }
    if plan.targets.is_empty() {
        return Err(BatchBarError::EmptySelection);
    }
    if plan.targets.len() > MAX_TARGETS {
        return Err(BatchBarError::TooManyTargets);
    }
    if plan.commands.len() > MAX_STEPS {
        return Err(BatchBarError::TooManySteps);
    }
    check_guard(app, plan)?;
    let label = plan.action.history_label();
    app.engine
        .run_batch(label, &plan.commands)
        .map_err(|_| BatchBarError::Failed)?;
    app.assistant_plans.mark_applied(plan.id);
    Ok(plan.targets.len())
}

/// Refuse a plan the environment cannot carry out, before any mutation.
/// Every action needs a writable source. The destructive actions (group,
/// delete) also need editable targets: the target guard refuses locked,
/// hidden, read-only and nested objects. The lock and visibility actions
/// skip the object guard on purpose, because the one thing they change is
/// exactly the flag the guard would flag, and the availability table has
/// already checked the selection is in the state they act on.
fn check_guard(app: &App, plan: &BatchPlan) -> Result<(), BatchBarError> {
    if guard::source_file_read_only(app.file.as_deref()) {
        return Err(BatchBarError::ReadOnly);
    }
    if matches!(plan.action, BatchAction::Group | BatchAction::Delete) {
        let report = guard::check_ids(app, &plan.targets, &GuardPolicy::default());
        if !report.can_apply() {
            return Err(BatchBarError::Blocked);
        }
    }
    Ok(())
}

/// The commands that carry out `action` on `ids`, as one step where the
/// command takes every target at once. `ids` is non-empty and distinct by
/// the time this runs.
fn command_for(action: BatchAction, ids: &[ShapeId]) -> Vec<Command> {
    let shapes = ids.to_vec();
    match action {
        BatchAction::Lock => vec![Command::SetLocked {
            shapes,
            locked: true,
        }],
        BatchAction::Unlock => vec![Command::SetLocked {
            shapes,
            locked: false,
        }],
        BatchAction::Show => vec![Command::SetVisible {
            shapes,
            visible: true,
        }],
        BatchAction::Hide => vec![Command::SetVisible {
            shapes,
            visible: false,
        }],
        BatchAction::Group => vec![Command::Group { shapes }],
        BatchAction::Delete => vec![Command::DeleteShapes { shapes }],
    }
}

/// Whether every id appears at most once.
fn all_distinct(ids: &[ShapeId]) -> bool {
    let mut seen = BTreeSet::new();
    ids.iter().all(|id| seen.insert(*id))
}

#[cfg(test)]
mod tests {
    use super::*;
    use tracedraw_core::document::ShapeKind;
    use tracedraw_core::geometry::Rect;

    fn rect(app: &mut App, x: f64) -> ShapeId {
        app.new_shape(ShapeKind::Rect {
            rect: Rect::new(x, 0.0, x + 10.0, 10.0),
            radius: 0.0,
            corners: None,
        })
        .expect("a rectangle")
    }

    fn set_locked(app: &mut App, ids: &[ShapeId], locked: bool) {
        app.run(Command::SetLocked {
            shapes: ids.to_vec(),
            locked,
        });
    }

    fn set_visible(app: &mut App, ids: &[ShapeId], visible: bool) {
        app.run(Command::SetVisible {
            shapes: ids.to_vec(),
            visible,
        });
    }

    fn is_locked(app: &App, id: ShapeId) -> bool {
        app.doc().find_shape(id).map(|s| s.locked).unwrap_or(false)
    }

    fn is_visible(app: &App, id: ShapeId) -> bool {
        app.doc().find_shape(id).map(|s| s.visible).unwrap_or(false)
    }

    fn top_level(app: &App) -> Vec<ShapeId> {
        app.doc().pages[0].layers[0]
            .shapes
            .iter()
            .map(|s| s.id)
            .collect()
    }

    fn has_group(app: &App) -> bool {
        app.doc().pages[0].layers[0]
            .shapes
            .iter()
            .any(|s| matches!(s.kind, ShapeKind::Group { .. }))
    }

    /// The empty selection hides the bar, offers nothing and never panics,
    /// even on a brand new document with no objects.
    #[test]
    fn empty_selection_hides_the_bar() {
        let app = App::headless();
        let bar = BatchBar::from_selection(&app);
        assert_eq!(bar.count(), 0);
        assert!(bar.is_empty());
        assert!(bar.available_actions().is_empty());
        assert!(!bar.available(BatchAction::Lock));
        assert!(!bar.available(BatchAction::Delete));
        assert_eq!(bar.label(), "0 objects selected");
    }

    /// One unlocked, visible object offers Lock, Hide and Delete only.
    #[test]
    fn one_item_availability_table() {
        let mut app = App::headless();
        let id = rect(&mut app, 0.0);
        app.select(vec![id]);
        let bar = BatchBar::from_selection(&app);
        assert_eq!(bar.count(), 1);
        assert_eq!(
            bar.available_actions(),
            vec![BatchAction::Lock, BatchAction::Hide, BatchAction::Delete]
        );
        assert!(!bar.available(BatchAction::Unlock));
        assert!(!bar.available(BatchAction::Show));
        assert!(!bar.available(BatchAction::Group));
        assert_eq!(bar.label(), "1 object selected");
    }

    /// Two unlocked, visible objects add Group to the bar.
    #[test]
    fn many_item_availability_table() {
        let mut app = App::headless();
        let a = rect(&mut app, 0.0);
        let b = rect(&mut app, 20.0);
        app.select(vec![a, b]);
        let bar = BatchBar::from_selection(&app);
        assert_eq!(bar.count(), 2);
        assert_eq!(
            bar.available_actions(),
            vec![
                BatchAction::Lock,
                BatchAction::Hide,
                BatchAction::Group,
                BatchAction::Delete
            ]
        );
        assert_eq!(bar.label(), "2 objects selected");
    }

    /// Locking every target is one edit and one undo restores the locks.
    #[test]
    fn lock_applies_in_one_edit_and_undo_restores() {
        let mut app = App::headless();
        let a = rect(&mut app, 0.0);
        let b = rect(&mut app, 20.0);
        app.select(vec![a, b]);
        let undo_before = app.engine.undo_len();
        let bar = BatchBar::from_selection(&app);
        let plan = bar.plan(BatchAction::Lock, 1).expect("a plan");
        assert_eq!(apply(&mut app, &plan), Ok(2));
        assert_eq!(app.engine.undo_len(), undo_before + 1);
        assert!(is_locked(&app, a) && is_locked(&app, b));

        app.undo();
        assert_eq!(app.engine.undo_len(), undo_before);
        assert!(!is_locked(&app, a) && !is_locked(&app, b));
    }

    /// Unlock is available once the objects are locked, applies once and one
    /// undo puts the locks back.
    #[test]
    fn unlock_applies_when_objects_are_locked() {
        let mut app = App::headless();
        let a = rect(&mut app, 0.0);
        let b = rect(&mut app, 20.0);
        app.select(vec![a, b]);
        set_locked(&mut app, &[a, b], true);
        let bar = BatchBar::from_selection(&app);
        assert!(bar.available(BatchAction::Unlock));
        assert!(!bar.available(BatchAction::Lock));
        let undo_before = app.engine.undo_len();
        let plan = bar.plan(BatchAction::Unlock, 2).expect("a plan");
        assert_eq!(apply(&mut app, &plan), Ok(2));
        assert_eq!(app.engine.undo_len(), undo_before + 1);
        assert!(!is_locked(&app, a) && !is_locked(&app, b));

        app.undo();
        assert!(is_locked(&app, a) && is_locked(&app, b));
    }

    /// Hiding every target is one edit and one undo shows them again.
    #[test]
    fn hide_applies_in_one_edit_and_undo_restores() {
        let mut app = App::headless();
        let a = rect(&mut app, 0.0);
        let b = rect(&mut app, 20.0);
        app.select(vec![a, b]);
        let undo_before = app.engine.undo_len();
        let bar = BatchBar::from_selection(&app);
        let plan = bar.plan(BatchAction::Hide, 3).expect("a plan");
        assert_eq!(apply(&mut app, &plan), Ok(2));
        assert_eq!(app.engine.undo_len(), undo_before + 1);
        assert!(!is_visible(&app, a) && !is_visible(&app, b));

        app.undo();
        assert!(is_visible(&app, a) && is_visible(&app, b));
    }

    /// Show is available once the objects are hidden and one undo hides them
    /// again.
    #[test]
    fn show_applies_when_objects_are_hidden() {
        let mut app = App::headless();
        let a = rect(&mut app, 0.0);
        let b = rect(&mut app, 20.0);
        app.select(vec![a, b]);
        set_visible(&mut app, &[a, b], false);
        let bar = BatchBar::from_selection(&app);
        assert!(bar.available(BatchAction::Show));
        assert!(!bar.available(BatchAction::Hide));
        let undo_before = app.engine.undo_len();
        let plan = bar.plan(BatchAction::Show, 4).expect("a plan");
        assert_eq!(apply(&mut app, &plan), Ok(2));
        assert_eq!(app.engine.undo_len(), undo_before + 1);
        assert!(is_visible(&app, a) && is_visible(&app, b));

        app.undo();
        assert!(!is_visible(&app, a) && !is_visible(&app, b));
    }

    /// Grouping two objects makes one group in a single edit; one undo puts
    /// the two objects back.
    #[test]
    fn group_applies_in_one_edit_and_undo_restores() {
        let mut app = App::headless();
        let a = rect(&mut app, 0.0);
        let b = rect(&mut app, 20.0);
        app.select(vec![a, b]);
        let undo_before = app.engine.undo_len();
        let bar = BatchBar::from_selection(&app);
        let plan = bar.plan(BatchAction::Group, 5).expect("a plan");
        assert_eq!(apply(&mut app, &plan), Ok(2));
        assert_eq!(app.engine.undo_len(), undo_before + 1);
        assert!(has_group(&app));

        app.undo();
        assert!(!has_group(&app));
        assert_eq!(top_level(&app).len(), 2);
    }

    /// Delete removes every target in one edit; one undo restores them.
    #[test]
    fn delete_removes_and_one_undo_restores() {
        let mut app = App::headless();
        let a = rect(&mut app, 0.0);
        let b = rect(&mut app, 20.0);
        app.select(vec![a, b]);
        let undo_before = app.engine.undo_len();
        let bar = BatchBar::from_selection(&app);
        let plan = bar.plan(BatchAction::Delete, 6).expect("a plan");
        assert_eq!(apply(&mut app, &plan), Ok(2));
        assert_eq!(app.engine.undo_len(), undo_before + 1);
        assert!(app.doc().find_shape(a).is_none());
        assert!(app.doc().find_shape(b).is_none());

        app.undo();
        assert!(app.doc().find_shape(a).is_some());
        assert!(app.doc().find_shape(b).is_some());
    }

    /// An action the selection cannot use is refused with no mutation.
    #[test]
    fn unavailable_action_is_refused() {
        let mut app = App::headless();
        let id = rect(&mut app, 0.0);
        app.select(vec![id]);
        let bar = BatchBar::from_selection(&app);
        let undo_before = app.engine.undo_len();
        assert_eq!(
            bar.plan(BatchAction::Group, 7),
            Err(BatchBarError::ActionUnavailable)
        );
        assert_eq!(
            bar.plan(BatchAction::Unlock, 8),
            Err(BatchBarError::ActionUnavailable)
        );
        assert_eq!(
            bar.plan(BatchAction::Show, 9),
            Err(BatchBarError::ActionUnavailable)
        );
        assert_eq!(app.engine.undo_len(), undo_before);
    }

    /// Group needs at least two objects.
    #[test]
    fn group_needs_two_items() {
        let mut app = App::headless();
        let a = rect(&mut app, 0.0);
        let b = rect(&mut app, 20.0);
        app.select(vec![a]);
        let one = BatchBar::from_selection(&app);
        assert!(!one.available(BatchAction::Group));
        assert_eq!(
            one.plan(BatchAction::Group, 10),
            Err(BatchBarError::ActionUnavailable)
        );

        app.select(vec![a, b]);
        let two = BatchBar::from_selection(&app);
        assert!(two.available(BatchAction::Group));
    }

    /// A selection that names the same object twice is refused.
    #[test]
    fn duplicate_ids_are_refused() {
        let mut app = App::headless();
        let id = rect(&mut app, 0.0);
        app.select(vec![id, id]);
        let bar = BatchBar::from_selection(&app);
        let undo_before = app.engine.undo_len();
        assert_eq!(
            bar.plan(BatchAction::Lock, 11),
            Err(BatchBarError::DuplicateIds)
        );
        assert_eq!(app.engine.undo_len(), undo_before);
    }

    /// A plan id succeeds at most once; a second apply changes nothing.
    #[test]
    fn plan_id_reuse_is_refused() {
        let mut app = App::headless();
        let a = rect(&mut app, 0.0);
        let b = rect(&mut app, 20.0);
        app.select(vec![a, b]);
        let bar = BatchBar::from_selection(&app);
        let plan = bar.plan(BatchAction::Hide, 12).expect("a plan");
        assert_eq!(apply(&mut app, &plan), Ok(2));
        let undo_before = app.engine.undo_len();
        assert_eq!(apply(&mut app, &plan), Err(BatchBarError::AlreadyApplied));
        assert_eq!(app.engine.undo_len(), undo_before);
        assert!(!is_visible(&app, a) && !is_visible(&app, b));
    }

    /// A selection over the batch target bound is refused before any edit.
    #[test]
    fn oversized_selection_is_refused() {
        let mut app = App::headless();
        let mut ids = Vec::new();
        for i in 0..=(MAX_TARGETS as i64) {
            ids.push(rect(&mut app, i as f64 * 12.0));
        }
        assert_eq!(ids.len(), MAX_TARGETS + 1);
        app.select(ids);
        let bar = BatchBar::from_selection(&app);
        let undo_before = app.engine.undo_len();
        assert_eq!(
            bar.plan(BatchAction::Delete, 13),
            Err(BatchBarError::TooManyTargets)
        );
        assert_eq!(app.engine.undo_len(), undo_before);
    }

    /// Every error code is unique and non-empty, the Display text is fixed
    /// English, and the type is a std error.
    #[test]
    fn error_codes_and_display_are_stable() {
        let errors = [
            BatchBarError::EmptySelection,
            BatchBarError::ActionUnavailable,
            BatchBarError::DuplicateIds,
            BatchBarError::TooManyTargets,
            BatchBarError::TooManySteps,
            BatchBarError::AlreadyApplied,
            BatchBarError::Stale,
            BatchBarError::ReadOnly,
            BatchBarError::Blocked,
            BatchBarError::Failed,
        ];
        let mut codes = BTreeSet::new();
        for error in errors {
            let code = error.code();
            assert!(!code.is_empty(), "code for {error:?}");
            assert!(codes.insert(code), "duplicate code {code}");
            let text = error.to_string();
            assert!(!text.is_empty(), "display for {error:?}");
        }
        assert_eq!(codes.len(), errors.len());
        let owned = BatchBarError::Stale;
        let as_error: &dyn std::error::Error = &owned;
        assert!(!as_error.to_string().is_empty());
    }

    /// Action ids round-trip through parse and unknown names are refused.
    #[test]
    fn action_ids_round_trip() {
        for action in BatchAction::ALL {
            assert_eq!(BatchAction::parse(action.id()), Some(action));
        }
        assert_eq!(BatchAction::parse("nope"), None);
        assert_eq!(BatchAction::parse(""), None);
        let ids: BTreeSet<&str> = BatchAction::ALL.iter().map(|a| a.id()).collect();
        assert_eq!(ids.len(), BatchAction::ALL.len());
    }
}
