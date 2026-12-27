//! The Objects panel's flattened layer tree (E73, issue #290).
//!
//! The Objects panel shows pages, layers and objects as an indented tree
//! that the user can collapse and expand. This module carries only the
//! rules behind that tree: how a drawing becomes a bounded list of
//! indented rows, which rows can be collapsed, and how the collapsed
//! state is remembered between rebuilds. There is no interface, no
//! language pack, no clock, no file access and no network here, so the
//! same code runs on the desktop and in the browser.
//!
//! The host owns a [`LayerTree`] (also named [`TreeState`]), calls
//! [`LayerTree::build`] with the app to get a bounded, read-only
//! [`TreeRows`], and paints it. Toggling a disclosure triangle goes
//! through [`LayerTree::toggle`] or [`LayerTree::set_collapsed`], and the
//! next build hides or restores that node's children. A drawing is only
//! ever read: no `&mut Document` crosses this boundary and no shape
//! reference is kept.
//!
//! Shape of the tree:
//! - Page rows are not emitted; each of a page's own layers becomes a
//!   depth 0 row, in page order and bottom to top. Master layers are out
//!   of scope for this first version.
//! - An object below a layer sits one level deeper, in drawing order. A
//!   group's children and a clip frame's frame and contents are one level
//!   deeper again, and so on.
//! - A layer, a group and a clip frame are the only expandable rows;
//!   text, images and plain shapes are leaves.
//! - `locked` and `hidden` are inherited: an object inside a locked or
//!   hidden layer, group or clip frame reads as locked or hidden too.
//! - `selected` reports whether the object is in the app's selection.

use std::collections::{BTreeMap, BTreeSet};

use crate::app::App;
use tracedraw_core::document::{Shape, ShapeKind};
use tracedraw_core::{LayerId, ShapeId};

/// The most rows a [`TreeRows`] holds; a larger tree is cut and its
/// `truncated` flag is set.
pub const MAX_ROWS: usize = 200;

/// The deepest level a row may reach; an object below it is left out and
/// the result is marked truncated. Keeps a pathological nesting from
/// costing unbounded work.
pub const MAX_DEPTH: usize = 32;

/// The most characters a row's display name keeps; a longer name is cut
/// and ends with `...`.
pub const MAX_NAME_CHARS: usize = 80;

/// The most collapsed nodes a [`LayerTree`] remembers; a further new node
/// is refused with [`TreeError::CollapseLimit`], so the map stays bounded.
pub const MAX_COLLAPSED: usize = 4096;

/// What a row stands for, as a stable tag.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RowKind {
    /// A page's own layer.
    Layer,
    /// A group object.
    Group,
    /// A clip frame object.
    ClipFrame,
    /// A plain shape: rectangle, ellipse, polygon, path, table or symbol
    /// instance.
    Shape,
    /// A text object.
    Text,
    /// A placed bitmap.
    Image,
}

impl RowKind {
    /// Every kind, in the order the panel lists the object types.
    pub const ALL: &'static [RowKind] = &[
        RowKind::Layer,
        RowKind::Group,
        RowKind::ClipFrame,
        RowKind::Shape,
        RowKind::Text,
        RowKind::Image,
    ];

    /// The stable snake_case code of the kind.
    pub fn code(self) -> &'static str {
        match self {
            RowKind::Layer => "layer",
            RowKind::Group => "group",
            RowKind::ClipFrame => "clip_frame",
            RowKind::Shape => "shape",
            RowKind::Text => "text",
            RowKind::Image => "image",
        }
    }
}

/// The stable identity a [`TreeRow`] carries and the key the collapse map
/// uses: a layer or an object.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum RowId {
    /// One of a page's own layers.
    Layer(LayerId),
    /// One object: a group, clip frame, shape, text or image.
    Shape(ShapeId),
}

/// One indented row of the tree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TreeRow {
    /// The indent level: 0 for a layer, 1 for an object directly on it,
    /// one more for each enclosing group or clip frame.
    pub depth: usize,
    /// What the row stands for.
    pub kind: RowKind,
    /// The stable id of the layer or object.
    pub id: RowId,
    /// The display name (the layer's name, or the object's name or kind),
    /// bounded by [`MAX_NAME_CHARS`].
    pub name: String,
    /// Locked itself or inside a locked layer, group or clip frame.
    pub locked: bool,
    /// Hidden itself or inside a hidden layer, group or clip frame.
    pub hidden: bool,
    /// Whether the object is in the app's selection (always false for a
    /// layer row).
    pub selected: bool,
    /// Whether the row has children that a disclosure triangle can show or
    /// hide.
    pub expandable: bool,
    /// Whether its children are shown (always false for a leaf).
    pub expanded: bool,
}

/// The bounded answer of [`LayerTree::build`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TreeRows {
    /// The rows, in display order, at most [`MAX_ROWS`].
    pub rows: Vec<TreeRow>,
    /// How many rows the drawing has in total, including any cut by
    /// [`MAX_ROWS`].
    pub total: usize,
    /// Whether the answer was cut: more rows than [`MAX_ROWS`], or a level
    /// deeper than [`MAX_DEPTH`].
    pub truncated: bool,
}

impl TreeRows {
    /// The number of rows kept.
    pub fn len(&self) -> usize {
        self.rows.len()
    }

    /// Whether no row is kept.
    pub fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }

    /// The kept row at `index`, or `None` when out of range. Never panics.
    pub fn row(&self, index: usize) -> Option<&TreeRow> {
        self.rows.get(index)
    }
}

/// Why a collapse change was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TreeError {
    /// The id is not an expandable row of the last built tree, so it cannot
    /// be collapsed: an unknown object, a leaf, or an object now hidden
    /// inside a collapsed parent.
    UnknownNode,
    /// The collapse map is full; this new node would exceed
    /// [`MAX_COLLAPSED`].
    CollapseLimit,
}

impl TreeError {
    /// The stable snake_case error code.
    pub fn code(self) -> &'static str {
        match self {
            TreeError::UnknownNode => "unknown_node",
            TreeError::CollapseLimit => "collapse_limit",
        }
    }
}

impl std::fmt::Display for TreeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let text = match self {
            TreeError::UnknownNode => "the node is not an expandable row of the current tree",
            TreeError::CollapseLimit => "the collapsed node limit has been reached",
        };
        f.write_str(text)
    }
}

impl std::error::Error for TreeError {}

/// The Objects panel's tree state: the collapsed set plus the builder.
///
/// [`TreeState`] is an alias, for hosts that prefer that name; the two are
/// the same type.
#[derive(Debug, Clone, Default)]
pub struct LayerTree {
    /// Collapsed nodes, by id. Only collapsed nodes are stored, so an
    /// absent id reads as expanded.
    collapsed: BTreeMap<RowId, bool>,
    /// The expandable ids seen by the last successful build, which the
    /// collapse methods accept; anything else is [`TreeError::UnknownNode`].
    known: BTreeSet<RowId>,
}

/// Another name for [`LayerTree`].
pub type TreeState = LayerTree;

impl LayerTree {
    /// An empty tree: every expandable row starts expanded.
    pub fn new() -> Self {
        Self::default()
    }

    /// Whether the node is collapsed. An unknown or absent id reads as
    /// expanded.
    pub fn is_collapsed(&self, id: RowId) -> bool {
        self.collapsed.get(&id).copied().unwrap_or(false)
    }

    /// Collapse or expand `id`. Refused with [`TreeError::UnknownNode`]
    /// when the id is not an expandable row of the last build, and with
    /// [`TreeError::CollapseLimit`] when collapsing a new node would push
    /// the map past [`MAX_COLLAPSED`].
    pub fn set_collapsed(&mut self, id: RowId, collapsed: bool) -> Result<(), TreeError> {
        if !self.known.contains(&id) {
            return Err(TreeError::UnknownNode);
        }
        if collapsed {
            if !self.collapsed.contains_key(&id) && self.collapsed.len() >= MAX_COLLAPSED {
                return Err(TreeError::CollapseLimit);
            }
            self.collapsed.insert(id, true);
        } else {
            self.collapsed.remove(&id);
        }
        Ok(())
    }

    /// Flip the collapsed state of `id`, with the same checks as
    /// [`Self::set_collapsed`].
    pub fn toggle(&mut self, id: RowId) -> Result<(), TreeError> {
        if !self.known.contains(&id) {
            return Err(TreeError::UnknownNode);
        }
        let next = !self.is_collapsed(id);
        self.set_collapsed(id, next)
    }

    /// Flatten the pages' own layers and their objects of `app` into a
    /// bounded, read-only list of indented rows, honouring the remembered
    /// collapse state. Reads the document only and never keeps a reference
    /// to it.
    pub fn build(&mut self, app: &App) -> Result<TreeRows, TreeError> {
        let doc = app.doc();
        let selected: BTreeSet<ShapeId> = app.selection.iter().copied().collect();

        let mut rows: Vec<TreeRow> = Vec::new();
        let mut total: usize = 0;
        let mut truncated = false;
        let mut known: BTreeSet<RowId> = BTreeSet::new();

        for page in &doc.pages {
            for layer in &page.layers {
                let layer_id = RowId::Layer(layer.id);
                known.insert(layer_id);
                let layer_expanded = !self.is_collapsed(layer_id);
                record(
                    &mut rows,
                    &mut total,
                    &mut truncated,
                    TreeRow {
                        depth: 0,
                        kind: RowKind::Layer,
                        id: layer_id,
                        name: bound_chars(&layer.name, MAX_NAME_CHARS),
                        locked: layer.locked,
                        hidden: !layer.visible,
                        selected: false,
                        expandable: true,
                        expanded: layer_expanded,
                    },
                );
                if !layer_expanded {
                    continue;
                }

                let layer_locked = layer.locked;
                let layer_hidden = !layer.visible;
                let mut stack: Vec<(&Shape, usize, bool, bool)> = Vec::new();
                for shape in layer.shapes.iter().rev() {
                    stack.push((shape, 1usize, layer_locked, layer_hidden));
                }

                while let Some((shape, depth, parent_locked, parent_hidden)) = stack.pop() {
                    let shape_id = RowId::Shape(shape.id);
                    let kind = row_kind(&shape.kind);
                    let container = is_container(&shape.kind);
                    if container {
                        known.insert(shape_id);
                    }
                    let collapsed = container && self.is_collapsed(shape_id);
                    let locked = shape.locked || parent_locked;
                    let hidden = !shape.visible || parent_hidden;
                    record(
                        &mut rows,
                        &mut total,
                        &mut truncated,
                        TreeRow {
                            depth,
                            kind,
                            id: shape_id,
                            name: display_name(shape),
                            locked,
                            hidden,
                            selected: selected.contains(&shape.id),
                            expandable: container,
                            expanded: container && !collapsed,
                        },
                    );

                    if !container || collapsed {
                        continue;
                    }
                    let child_depth = depth + 1;
                    if child_depth > MAX_DEPTH {
                        truncated = true;
                        continue;
                    }
                    match &shape.kind {
                        ShapeKind::Group { children } => {
                            for child in children.iter().rev() {
                                stack.push((child, child_depth, locked, hidden));
                            }
                        }
                        ShapeKind::ClipFrame { frame, contents } => {
                            for child in contents.iter().rev() {
                                stack.push((child, child_depth, locked, hidden));
                            }
                            stack.push((&**frame, child_depth, locked, hidden));
                        }
                        _ => {}
                    }
                }
            }
        }

        self.known = known;
        Ok(TreeRows {
            rows,
            total,
            truncated,
        })
    }
}

/// Append one row to the bounded output and count it in the total.
fn record(rows: &mut Vec<TreeRow>, total: &mut usize, truncated: &mut bool, row: TreeRow) {
    *total += 1;
    if rows.len() < MAX_ROWS {
        rows.push(row);
    } else {
        *truncated = true;
    }
}

/// The row kind of an object kind.
pub(crate) fn row_kind(kind: &ShapeKind) -> RowKind {
    match kind {
        ShapeKind::Group { .. } => RowKind::Group,
        ShapeKind::ClipFrame { .. } => RowKind::ClipFrame,
        ShapeKind::Text { .. } => RowKind::Text,
        ShapeKind::Bitmap { .. } => RowKind::Image,
        _ => RowKind::Shape,
    }
}

/// Whether an object kind holds children a disclosure triangle can show.
pub(crate) fn is_container(kind: &ShapeKind) -> bool {
    matches!(
        kind,
        ShapeKind::Group { .. } | ShapeKind::ClipFrame { .. }
    )
}

/// A short, stable label for an object kind, used when it has no name.
fn kind_label(kind: &ShapeKind) -> &'static str {
    match kind {
        ShapeKind::Rect { .. } => "rect",
        ShapeKind::Ellipse { .. } => "ellipse",
        ShapeKind::Polygon { .. } => "polygon",
        ShapeKind::Path { .. } => "path",
        ShapeKind::Text { .. } => "text",
        ShapeKind::Group { .. } => "group",
        ShapeKind::ClipFrame { .. } => "clip_frame",
        ShapeKind::Table(_) => "table",
        ShapeKind::SymbolInstance { .. } => "symbol",
        ShapeKind::Bitmap { .. } => "image",
    }
}

/// How an object is named to the user: its own name, trimmed, or its kind.
fn display_name(shape: &Shape) -> String {
    match shape.name.as_deref() {
        Some(name) if !name.trim().is_empty() => bound_chars(name.trim(), MAX_NAME_CHARS),
        _ => kind_label(&shape.kind).to_string(),
    }
}

/// `text` cut to at most `max` characters, ending with `...` when cut.
fn bound_chars(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_string();
    }
    let keep = max.saturating_sub(3);
    let mut out: String = text.chars().take(keep).collect();
    out.push_str("...");
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use tracedraw_core::geometry::{Point, Rect};
    use tracedraw_core::Command;

    fn rect_kind() -> ShapeKind {
        ShapeKind::Rect {
            rect: Rect::new(0.0, 0.0, 10.0, 10.0),
            radius: 0.0,
            corners: None,
        }
    }

    fn text_kind() -> ShapeKind {
        ShapeKind::Text {
            spans: vec![tracedraw_core::TextSpan::new("Word", "Arial", 12.0)],
            origin: Point::new(0.0, 0.0),
            frame: None,
            align: Default::default(),
            para: Default::default(),
            on_path: None,
        }
    }

    fn image_kind() -> ShapeKind {
        ShapeKind::Bitmap {
            rect: Rect::new(0.0, 0.0, 10.0, 10.0),
            width_px: 1,
            height_px: 1,
            png: tracedraw_core::SharedBytes::default(),
            fx: None,
        }
    }

    fn shape(id: u64, kind: ShapeKind, name: Option<&str>) -> Shape {
        let mut s = Shape::new(ShapeId(id), kind);
        s.name = name.map(str::to_string);
        s
    }

    fn active_layer(app: &App) -> LayerId {
        app.active_layer().expect("an active layer")
    }

    fn add(app: &mut App, layer: LayerId, s: Shape) -> ShapeId {
        let id = s.id;
        app.run(Command::AddShape { layer, shape: s });
        id
    }

    fn layer_by_name(app: &App, name: &str) -> LayerId {
        app.doc()
            .pages
            .first()
            .and_then(|page| page.layers.iter().find(|layer| layer.name == name))
            .map(|layer| layer.id)
            .expect("a layer with that name")
    }

    fn shape_ids(rows: &TreeRows) -> Vec<u64> {
        rows
            .rows
            .iter()
            .filter_map(|row| match row.id {
                RowId::Shape(id) => Some(id.raw()),
                RowId::Layer(_) => None,
            })
            .collect()
    }

    fn row_for(rows: &TreeRows, id: u64) -> &TreeRow {
        rows
            .rows
            .iter()
            .find(|row| matches!(row.id, RowId::Shape(s) if s.raw() == id))
            .expect("a shape row with that id")
    }

    #[test]
    fn rows_follow_pages_layers_and_drawing_order() {
        let mut app = App::headless();
        let base = active_layer(&app);
        add(&mut app, base, shape(1001, rect_kind(), Some("Bottom rect")));
        add(&mut app, base, shape(1002, text_kind(), Some("Middle text")));
        add(&mut app, base, shape(1003, image_kind(), Some("Top image")));
        let page = app.doc().pages.first().expect("a page").id;
        app.run(Command::AddLayer {
            page,
            name: "Upper".to_string(),
        });
        let upper = layer_by_name(&app, "Upper");
        add(&mut app, upper, shape(1004, rect_kind(), Some("Upper rect")));

        let mut tree = LayerTree::new();
        let rows = tree.build(&app).expect("a tree");

        assert_eq!(rows.total, 6);
        assert!(!rows.truncated);
        assert_eq!(rows.rows.first().expect("a first row").kind, RowKind::Layer);
        let layer_rows = rows
            .rows
            .iter()
            .filter(|row| row.kind == RowKind::Layer)
            .count();
        assert_eq!(layer_rows, 2);
        // Objects come out bottom to top, the base layer before the upper.
        assert_eq!(shape_ids(&rows), vec![1001, 1002, 1003, 1004]);
    }

    #[test]
    fn collapsing_a_group_hides_its_children() {
        let mut app = App::headless();
        let layer = active_layer(&app);
        let child_a = shape(2001, rect_kind(), Some("A"));
        let child_b = shape(2002, text_kind(), Some("B"));
        let group = shape(
            2000,
            ShapeKind::Group {
                children: vec![child_a, child_b],
            },
            Some("Group"),
        );
        add(&mut app, layer, group);

        let mut tree = LayerTree::new();
        let before = tree.build(&app).expect("a tree");
        assert_eq!(shape_ids(&before), vec![2000, 2001, 2002]);

        tree.set_collapsed(RowId::Shape(ShapeId(2000)), true)
            .expect("collapse the group");
        let after = tree.build(&app).expect("a tree");
        assert_eq!(shape_ids(&after), vec![2000]);
        let group_row = row_for(&after, 2000);
        assert!(group_row.expandable);
        assert!(!group_row.expanded);
    }

    #[test]
    fn expanding_a_group_restores_its_children() {
        let mut app = App::headless();
        let layer = active_layer(&app);
        let child = shape(2101, rect_kind(), Some("Child"));
        let group = shape(
            2100,
            ShapeKind::Group {
                children: vec![child],
            },
            Some("Group"),
        );
        add(&mut app, layer, group);

        let mut tree = LayerTree::new();
        let _ = tree.build(&app).expect("a tree");
        tree.set_collapsed(RowId::Shape(ShapeId(2100)), true)
            .expect("collapse");
        let hidden = tree.build(&app).expect("a tree");
        assert_eq!(shape_ids(&hidden), vec![2100]);

        tree.set_collapsed(RowId::Shape(ShapeId(2100)), false)
            .expect("expand");
        let shown = tree.build(&app).expect("a tree");
        assert_eq!(shape_ids(&shown), vec![2100, 2101]);
        assert!(row_for(&shown, 2100).expanded);
    }

    #[test]
    fn toggle_flips_the_collapsed_state() {
        let mut app = App::headless();
        let layer = active_layer(&app);
        let child = shape(2201, rect_kind(), Some("Child"));
        let group = shape(
            2200,
            ShapeKind::Group {
                children: vec![child],
            },
            Some("Group"),
        );
        add(&mut app, layer, group);

        let mut tree = LayerTree::new();
        let _ = tree.build(&app).expect("a tree");
        assert!(!tree.is_collapsed(RowId::Shape(ShapeId(2200))));

        tree.toggle(RowId::Shape(ShapeId(2200))).expect("toggle on");
        assert!(tree.is_collapsed(RowId::Shape(ShapeId(2200))));
        assert!(!row_for(&tree.build(&app).expect("a tree"), 2200).expanded);

        tree.toggle(RowId::Shape(ShapeId(2200))).expect("toggle off");
        assert!(!tree.is_collapsed(RowId::Shape(ShapeId(2200))));
        assert!(row_for(&tree.build(&app).expect("a tree"), 2200).expanded);
    }

    #[test]
    fn flags_report_locked_hidden_and_selected() {
        let mut app = App::headless();
        let layer = active_layer(&app);
        let mut locked = shape(3001, rect_kind(), Some("Locked"));
        locked.locked = true;
        add(&mut app, layer, locked);
        let mut hidden = shape(3002, rect_kind(), Some("Hidden"));
        hidden.visible = false;
        add(&mut app, layer, hidden);
        let normal = add(&mut app, layer, shape(3003, rect_kind(), Some("Normal")));
        app.select(vec![normal]);

        let mut tree = LayerTree::new();
        let rows = tree.build(&app).expect("a tree");

        let locked_row = row_for(&rows, 3001);
        assert!(locked_row.locked);
        assert!(!locked_row.selected);
        let hidden_row = row_for(&rows, 3002);
        assert!(hidden_row.hidden);
        assert!(!hidden_row.selected);
        let normal_row = row_for(&rows, 3003);
        assert!(normal_row.selected);
        assert!(!normal_row.locked);
        assert!(!normal_row.hidden);
    }

    #[test]
    fn layer_state_propagates_to_its_objects() {
        let mut app = App::headless();
        let layer = active_layer(&app);
        add(&mut app, layer, shape(3101, rect_kind(), Some("Child")));
        app.run(Command::SetLayerLocked {
            layer,
            locked: true,
        });
        app.run(Command::SetLayerVisible {
            layer,
            visible: false,
        });

        let mut tree = LayerTree::new();
        let rows = tree.build(&app).expect("a tree");
        let layer_row = rows
            .rows
            .iter()
            .find(|row| matches!(row.id, RowId::Layer(id) if id == layer))
            .expect("the layer row");
        assert!(layer_row.locked);
        assert!(layer_row.hidden);
        let child_row = row_for(&rows, 3101);
        assert!(child_row.locked);
        assert!(child_row.hidden);
    }

    #[test]
    fn clip_frame_listing_puts_the_frame_before_its_contents() {
        let mut app = App::headless();
        let layer = active_layer(&app);
        let frame = shape(4001, rect_kind(), Some("Frame"));
        let content = shape(4002, image_kind(), Some("Content"));
        let clip = shape(
            4000,
            ShapeKind::ClipFrame {
                frame: Box::new(frame),
                contents: vec![content],
            },
            Some("Clip"),
        );
        add(&mut app, layer, clip);
        add(&mut app, layer, shape(4003, text_kind(), Some("Text")));

        let mut tree = LayerTree::new();
        let rows = tree.build(&app).expect("a tree");

        assert_eq!(shape_ids(&rows), vec![4000, 4001, 4002, 4003]);
        let clip_row = row_for(&rows, 4000);
        assert_eq!(clip_row.kind, RowKind::ClipFrame);
        assert!(clip_row.expandable);
        assert_eq!(row_for(&rows, 4001).kind, RowKind::Shape);
        assert_eq!(row_for(&rows, 4002).kind, RowKind::Image);
        assert_eq!(row_for(&rows, 4003).kind, RowKind::Text);
        assert_eq!(row_for(&rows, 4001).depth, clip_row.depth + 1);
    }

    #[test]
    fn depth_grows_with_each_enclosing_container() {
        let mut app = App::headless();
        let layer = active_layer(&app);
        let leaf = shape(5100, rect_kind(), Some("Leaf"));
        let inner = shape(
            5200,
            ShapeKind::Group {
                children: vec![leaf],
            },
            Some("Inner"),
        );
        let outer = shape(
            5300,
            ShapeKind::Group {
                children: vec![inner],
            },
            Some("Outer"),
        );
        add(&mut app, layer, outer);

        let mut tree = LayerTree::new();
        let rows = tree.build(&app).expect("a tree");
        assert_eq!(row_for(&rows, 5300).depth, 1);
        assert_eq!(row_for(&rows, 5200).depth, 2);
        assert_eq!(row_for(&rows, 5100).depth, 3);
        // The leaf is not expandable; the two groups are.
        assert!(!row_for(&rows, 5100).expandable);
        assert!(row_for(&rows, 5300).expandable);
        assert!(row_for(&rows, 5200).expandable);
    }

    #[test]
    fn rows_are_bounded_and_marked_truncated() {
        let mut app = App::headless();
        let layer = active_layer(&app);
        for i in 0..(MAX_ROWS as u64 + 5) {
            add(&mut app, layer, shape(10_000 + i, rect_kind(), None));
        }

        let mut tree = LayerTree::new();
        let rows = tree.build(&app).expect("a tree");
        assert_eq!(rows.len(), MAX_ROWS);
        assert!(rows.truncated);
        assert!(rows.total > MAX_ROWS);
        assert!(rows.row(MAX_ROWS).is_none());
    }

    #[test]
    fn deep_nesting_is_clipped_at_the_max_depth() {
        let mut app = App::headless();
        let layer = active_layer(&app);
        let mut nested = shape(9100, rect_kind(), Some("Leaf"));
        for i in 0..(MAX_DEPTH + 20) {
            nested = shape(
                20_000 + i as u64,
                ShapeKind::Group {
                    children: vec![nested],
                },
                None,
            );
        }
        add(&mut app, layer, nested);

        let mut tree = LayerTree::new();
        let rows = tree.build(&app).expect("a tree");
        let deepest = rows.rows.iter().map(|row| row.depth).max().unwrap_or(0);
        assert_eq!(deepest, MAX_DEPTH);
        assert!(rows.truncated);
        assert_eq!(rows.len(), MAX_DEPTH + 1);
    }

    #[test]
    fn very_deep_nesting_does_not_overflow() {
        let mut app = App::headless();
        let layer = active_layer(&app);
        let mut nested = shape(9200, rect_kind(), Some("Leaf"));
        // 64 levels already clip at MAX_DEPTH; a much deeper tree would
        // overflow the stack when the test drops the recursive shapes.
        for i in 0..64u64 {
            nested = shape(
                30_000 + i,
                ShapeKind::Group {
                    children: vec![nested],
                },
                None,
            );
        }
        // Move the fixture into a fresh document. AddShape recursively
        // clones its argument and can exhaust the test thread's stack
        // before the iterative tree walk even starts.
        let mut doc = app.doc().clone();
        doc.layer_mut(layer).expect("active layer").shapes.push(nested);
        app.engine.replace(doc);

        let mut tree = LayerTree::new();
        let rows = tree.build(&app).expect("a tree without a stack overflow");
        assert!(rows.truncated);
        let deepest = rows.rows.iter().map(|row| row.depth).max().unwrap_or(0);
        assert_eq!(deepest, MAX_DEPTH);
        assert_eq!(rows.len(), MAX_DEPTH + 1);
    }

    #[test]
    fn long_names_are_bounded() {
        let mut app = App::headless();
        let layer = active_layer(&app);
        let long = "y".repeat(500);
        add(&mut app, layer, shape(8001, rect_kind(), Some(&long)));

        let mut tree = LayerTree::new();
        let rows = tree.build(&app).expect("a tree");
        let name = &row_for(&rows, 8001).name;
        assert!(name.chars().count() <= MAX_NAME_CHARS);
        assert!(name.ends_with("..."));
    }

    #[test]
    fn unknown_and_leaf_nodes_are_refused() {
        let mut app = App::headless();
        let layer = active_layer(&app);
        let leaf = add(&mut app, layer, shape(7001, rect_kind(), Some("Leaf")));

        let mut tree = LayerTree::new();
        let _ = tree.build(&app).expect("a tree");

        assert_eq!(
            tree.set_collapsed(RowId::Shape(ShapeId(999_999)), true),
            Err(TreeError::UnknownNode)
        );
        assert_eq!(
            tree.toggle(RowId::Shape(ShapeId(999_999))),
            Err(TreeError::UnknownNode)
        );
        // A leaf object exists but is not expandable, so it is unknown too.
        assert_eq!(
            tree.set_collapsed(RowId::Shape(leaf), true),
            Err(TreeError::UnknownNode)
        );
    }

    #[test]
    fn row_lookup_is_bounded() {
        let mut app = App::headless();
        let layer = active_layer(&app);
        add(&mut app, layer, shape(7101, rect_kind(), Some("One")));

        let mut tree = LayerTree::new();
        let rows = tree.build(&app).expect("a tree");
        assert!(rows.row(0).is_some());
        assert!(rows.row(rows.len()).is_none());
        assert!(rows.row(usize::MAX).is_none());
    }

    #[test]
    fn error_codes_are_unique_and_snake_case() {
        let codes = [TreeError::UnknownNode.code(), TreeError::CollapseLimit.code()];
        let unique: BTreeSet<&str> = codes.iter().copied().collect();
        assert_eq!(unique.len(), codes.len());
        for code in codes {
            assert!(!code.is_empty());
            assert!(code.chars().all(|c| c.is_ascii_lowercase() || c == '_'));
        }
    }

    #[test]
    fn errors_display_fixed_english_and_are_std_errors() {
        let unknown = TreeError::UnknownNode;
        assert_eq!(unknown.code(), "unknown_node");
        assert_eq!(
            unknown.to_string(),
            "the node is not an expandable row of the current tree"
        );
        let limit = TreeError::CollapseLimit;
        assert_eq!(limit.code(), "collapse_limit");
        assert!(limit.to_string().is_ascii());

        let dynamic: &dyn std::error::Error = &unknown;
        assert!(!dynamic.to_string().is_empty());
    }

    #[test]
    fn every_row_kind_has_a_stable_code() {
        assert_eq!(RowKind::ALL.len(), 6);
        let mut codes: BTreeSet<&str> = BTreeSet::new();
        for kind in RowKind::ALL {
            let code = kind.code();
            assert!(!code.is_empty());
            assert!(code.chars().all(|c| c.is_ascii_lowercase() || c == '_'));
            assert!(codes.insert(code), "duplicate code {code}");
        }
        assert_eq!(RowKind::Layer.code(), "layer");
        assert_eq!(RowKind::ClipFrame.code(), "clip_frame");
        assert_eq!(RowKind::Image.code(), "image");
    }

    #[test]
    fn a_document_with_no_objects_has_only_layer_rows() {
        let app = App::headless();
        let mut tree = LayerTree::new();
        let rows = tree.build(&app).expect("a tree");
        assert!(rows.rows.iter().all(|row| row.kind == RowKind::Layer));
        assert!(!rows.truncated);
        assert_eq!(rows.total, rows.len());
    }

    #[test]
    fn a_headless_app_builds_through_the_real_api() {
        let mut app = App::headless();
        let rect = app.new_shape(rect_kind()).expect("a rectangle");
        let text = app.new_shape(text_kind()).expect("a text");
        app.run(Command::SetShapeName {
            shape: text,
            name: Some("Title".to_string()),
        });
        app.select(vec![rect]);

        let mut tree = LayerTree::new();
        let rows = tree.build(&app).expect("a tree");

        let rect_row = rows
            .rows
            .iter()
            .find(|row| matches!(row.id, RowId::Shape(id) if id == rect))
            .expect("the rectangle row");
        assert_eq!(rect_row.kind, RowKind::Shape);
        assert!(rect_row.selected);
        assert!(!rect_row.expandable);

        let text_row = rows
            .rows
            .iter()
            .find(|row| matches!(row.id, RowId::Shape(id) if id == text))
            .expect("the text row");
        assert_eq!(text_row.kind, RowKind::Text);
        assert_eq!(text_row.name, "Title");
        assert!(!text_row.selected);
    }
}
