//! A drag owns its disclosure state until the document accepts the move.
//! The panel draws the document front first. The command engine and the
//! controller both count siblings from the back, including filtered rows.

use super::{
    can_clip_into, dragged_objects, paint_drop_line, tree_row, Actions, App, Pos2, Rect, RowDrag,
    RowDrop, ShapeId, ShapeKind, Stroke, Tokens, Ui, ROW_DRAG,
};
use crate::layer_drag_expand::{DragController, Indicator, Placement, RowState, EDGE_BAND, MAX_DEPTH};
use crate::layer_tree::{row_kind, RowId, RowKind};
use std::{sync::Arc, time::Duration};

/// Six samples including the first, 400 ms from entry to disclosure.
/// Sample on egui time so a fast display cannot shorten the wait.
const TICK: f64 = 0.08;

#[derive(Clone)]
pub(super) struct Preview {
    pub(super) source: ShapeId,
    drawing: (u64, u64),
    carried: Arc<Vec<ShapeId>>,
    controller: DragController,
    next_tick: f64,
}

pub(super) fn start(app: &App, ui: &Ui, source: ShapeId) {
    let doc = app.doc();
    let Some((layer, _)) = doc.top_level_of(source).and_then(|id| doc.shape(id).ok()) else {
        return;
    };
    if layer.locked
        || doc.find_shape(source).is_none_or(|s| s.locked)
        || doc.ancestors(source).iter().any(|id| doc.find_shape(*id).is_none_or(|s| s.locked))
    {
        return;
    }
    let mut controller = DragController::default();
    if controller.begin(RowId::Shape(source)).is_err() {
        return;
    }
    let preview = Preview {
        source,
        drawing: (app.engine.instance(), app.engine.revision()),
        carried: Arc::new(dragged_objects(app, source)),
        controller,
        next_tick: 0.,
    };
    ui.data_mut(|d| d.insert_temp(egui::Id::new(ROW_DRAG), RowDrag::Object(Box::new(preview))));
}

/// Paint only a preview. Escape, an outside release, a closed panel or a
/// document switch cannot write transient expansions into the drawing.
pub(super) fn open_rows(app: &App, ui: &Ui) -> Vec<RowId> {
    let drag = ui.data(|d| d.get_temp::<RowDrag>(egui::Id::new(ROW_DRAG)));
    match drag {
        Some(RowDrag::Object(preview)) if preview.current(app) => {
            preview.controller.auto_expanded().to_vec()
        }
        _ => Vec::new(),
    }
}

pub(super) struct Target {
    line: Indicator,
    fraction: f64,
    clip: bool,
    rect: Rect,
    bottom: f32,
    indent: f32,
}

impl Target {
    pub(super) fn paint(&self, ui: &Ui) {
        if self.clip || self.line.placement == Placement::Inside {
            ui.painter().rect_stroke(
                self.rect.shrink(1.),
                3.,
                Stroke::new(2., Tokens::accent()),
                egui::StrokeKind::Inside,
            );
        }
        // A clip is a separate action, not an insertion between siblings.
        if self.clip {
            return;
        }
        let y = match self.line.placement {
            Placement::Inside => self.rect.bottom(),
            Placement::After => self.rect.top(),
            Placement::Before => self.bottom,
        };
        let mut line = self.rect.intersect(ui.clip_rect());
        line.min.x += self.indent;
        if line.width() >= 6. {
            paint_drop_line(ui, line, y);
        }
    }
}

impl Preview {
    pub(super) fn current(&self, app: &App) -> bool {
        self.drawing == (app.engine.instance(), app.engine.revision())
    }

    pub(super) fn leave(&mut self) {
        let _ = self.controller.leave();
    }

    pub(super) fn cancel(&mut self, ui: &Ui) {
        if self.controller.cancel().is_ok_and(|opened| !opened.is_empty()) {
            ui.ctx().request_repaint();
        }
    }

    pub(super) fn keep_open(&self, app: &mut App) {
        for id in self.controller.auto_expanded() {
            match id {
                RowId::Shape(group) => {
                    app.objects_open_groups.insert(*group);
                }
                RowId::Layer(layer) => {
                    app.objects_collapsed.remove(layer);
                }
            }
        }
    }

    /// Relative commands resolve the anchor again after taking out the
    /// selected objects. This also handles a selection spanning the slot.
    pub(super) fn commit(&mut self, target: Target) -> Option<RowDrop> {
        let line = self.controller.commit(target.fraction).ok()?;
        if line != target.line {
            return None;
        }
        match (line.target, line.placement) {
            (RowId::Layer(id), Placement::Inside) => Some(RowDrop::Layer(id)),
            (RowId::Layer(_), _) => None,
            (RowId::Shape(id), _) if target.clip => Some(RowDrop::Clip(id)),
            (RowId::Shape(id), Placement::Inside) => Some(RowDrop::Into(id)),
            (RowId::Shape(reference), placement) => Some(RowDrop::Object {
                reference,
                in_front: placement == Placement::After,
            }),
        }
    }

    pub(super) fn target(&mut self, app: &App, ui: &Ui, act: &Actions, pos: Pos2) -> Option<Target> {
        let (row, rect, bottom, fraction, clip) = if let Some(&(id, rect)) =
            act.object_rows.iter().find(|(_, rect)| rect.contains(pos))
        {
            let end = act.subtree_ends.iter().find(|(s, _)| *s == id);
            let mut row = self.controller.hovered_row()
                .filter(|row| row.id == RowId::Shape(id))
                .cloned()
                .or_else(|| self.object_state(app, id))?;
            let group = row.kind == RowKind::Group;
            let fraction = f64::from((rect.bottom() - pos.y) / rect.height());
            let inside = (EDGE_BAND..=1. - EDGE_BAND).contains(&fraction);
            if group && inside && row.depth >= MAX_DEPTH {
                return None;
            }
            row.collapsed = group && inside && end.is_none() && row.child_count > 0;
            // Keep the existing middle-third clip gesture on non-groups.
            // Other parts of a clip frame act as ordinary sibling edges.
            let clip = !group && (pos.y - rect.center().y).abs() < rect.height() / 6.
                && can_clip_into(app, &self.carried, id);
            let fraction = if group {
                fraction
            } else if pos.y < rect.center().y {
                1.
            } else {
                0.
            };
            (row, rect, end.map_or(rect.bottom(), |(_, y)| *y), fraction, clip)
        } else {
            let &(id, rect) = act.layer_drop_rows.iter().find(|(_, rect)| rect.contains(pos))?;
            let layer = app.doc().layer(id).ok()?;
            // A nested move to a layer needs a sibling anchor for PlaceBeside.
            if layer.locked || (layer.shapes.is_empty()
                && self.carried.iter().any(|id| app.doc().is_nested(*id)))
            {
                return None;
            }
            let row = RowState {
                id: RowId::Layer(id),
                kind: RowKind::Layer,
                depth: 0,
                parent: None,
                // Layer headers accept only an insertion inside the layer.
                index: 0,
                child_count: layer.shapes.len(),
                ancestors: Vec::new(),
                collapsed: !layer.shapes.is_empty() && app.objects_collapsed.contains(&id)
                    && !app.settings.objects_layers_only,
                label: String::new(),
            };
            (row, rect, rect.bottom(), 0.5, false)
        };
        let depth = row.depth + 1;
        let now = ui.input(|i| i.time);
        if !row.collapsed || self.controller.hovered() != Some(row.id)
            || self.controller.dwell() == 0 || now >= self.next_tick
        {
            let event = self.controller.hover_document(row).ok()?;
            if event.expanded {
                ui.ctx().request_repaint();
            }
            self.next_tick = now + TICK;
        }
        if self.controller.dwell() > 0 && self.controller.dwell() < self.controller.threshold() {
            let wait = (self.next_tick - now).clamp(0., TICK);
            if wait.is_finite() {
                ui.ctx().request_repaint_after(Duration::from_secs_f64(wait));
            }
        }
        let line = self.controller.indicator(fraction).ok()?;
        let depth = depth + usize::from(line.placement == Placement::Inside);
        let indent = tree_row::layout(rect.width(), 48., depth, act.thumb_size).indent;
        Some(Target { line, fraction, clip, rect, bottom, indent })
    }

    /// Query only the hit row. Never calculate a slot from visible row
    /// numbers, which can omit hidden siblings and off-screen objects.
    fn object_state(&self, app: &App, id: ShapeId) -> Option<RowState> {
        let doc = app.doc();
        let shape = doc.find_shape(id)?;
        if shape.locked || id == self.source || self.carried.contains(&id) {
            return None;
        }
        let path = doc.ancestors(id);
        if path.len() >= MAX_DEPTH {
            return None;
        }
        let top = path.first().copied().unwrap_or(id);
        let (layer, mut index) = doc.locate(top).ok()?;
        if doc.layer(layer).ok()?.locked {
            return None;
        }
        let mut ancestors = vec![RowId::Layer(layer)];
        for &ancestor in &path {
            let parent = doc.find_shape(ancestor)?;
            if parent.locked || ancestor == self.source || self.carried.contains(&ancestor) {
                return None;
            }
            let siblings = match &parent.kind {
                ShapeKind::Group { children } => children,
                // A drag within a frame enters the frame editor on release.
                ShapeKind::ClipFrame { contents, .. } if doc.ancestors(self.source).contains(&ancestor) => contents,
                _ => return None,
            };
            if path.last() == Some(&ancestor) {
                index = siblings.iter().position(|s| s.id == id)?;
            }
            ancestors.push(RowId::Shape(ancestor));
        }
        Some(RowState {
            id: RowId::Shape(id),
            kind: row_kind(&shape.kind),
            depth: ancestors.len(),
            parent: ancestors.last().copied(),
            index,
            child_count: match &shape.kind {
                ShapeKind::Group { children } => children.len(),
                ShapeKind::ClipFrame { contents, .. } => contents.len(),
                _ => 0,
            },
            ancestors,
            collapsed: false,
            // The row already paints its name, so the line needs no text.
            label: String::new(),
        })
    }
}
