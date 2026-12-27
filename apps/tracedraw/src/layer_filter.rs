//! Layer panel search and type filter (E74, issue #291).
//!
//! The layer panel offers a search box and a bar of type toggles (text,
//! shape, image, locked, hidden and the opposite states). This module
//! carries only the rules behind them: what a query means, how a query
//! combines with the toggles, what an empty result is, and how the
//! hierarchy is reported or flattened. There is no interface, no
//! language pack, no clock, no file access and no network here, so the
//! same code runs on the desktop and in the browser.
//!
//! The host builds a [`LayerFilter`] from its widgets, calls
//! [`filter_document`] with the drawing, and paints the bounded
//! [`LayerFilterResult`]. [`LayerFilter::clear`] gives back the default
//! (everything matches) filter, and [`LayerFilter::is_default`] tells the
//! host whether anything is filtered. A drawing is only ever read: no
//! `&mut Document` crosses this boundary and no shape reference is kept.
//!
//! Matching rules:
//! - The search text is trimmed, bounded by [`MAX_QUERY_CHARS`], and any
//!   control character is refused with [`LayerFilterError`].
//! - ASCII letters compare case-insensitively; Chinese and every other
//!   non-ASCII character compare exactly, and the query is a substring.
//! - A shape matches the search when the query is a substring of its own
//!   name or of the name of the layer that holds it.
//! - The family toggles (text / shape / image) are OR-combined with each
//!   other; the state toggles (locked / unlocked / hidden / visible) are
//!   AND-combined and combine with the family toggles and the search.
//! - An empty filter (no search, no toggle) matches everything.

use std::collections::BTreeSet;
use tracedraw_core::document::{Document, Layer, Shape, ShapeKind};
use tracedraw_core::ShapeId;

/// The most characters the search text may keep, after trimming.
pub const MAX_QUERY_CHARS: usize = 64;

/// The most entries a [`LayerFilterResult`] holds; a larger result is cut
/// and its `truncated` flag is set.
pub const MAX_RESULTS: usize = 200;

/// The most ancestors kept on one entry's path; a deeper shape keeps the
/// last [`MAX_PATH_DEPTH`] ancestors and its result is marked truncated.
pub const MAX_PATH_DEPTH: usize = 8;

/// The most characters a display name (shape, layer or path step) keeps;
/// a longer name is cut and ends with `...`.
pub const MAX_NAME_CHARS: usize = 80;

/// What a matched object is, for the type toggles and the kind tag.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Family {
    /// Artistic or paragraph text.
    Text,
    /// A drawn object: rectangle, ellipse, polygon, curve, group, clip
    /// frame, table or symbol instance.
    Shape,
    /// A placed bitmap.
    Image,
}

impl Family {
    /// The stable snake_case tag of the family.
    pub fn id(self) -> &'static str {
        match self {
            Family::Text => "text",
            Family::Shape => "shape",
            Family::Image => "image",
        }
    }
}

/// One toggle of the type filter bar.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum LayerFilterKind {
    /// Keep text objects.
    Text,
    /// Keep drawn objects (everything that is not text or a bitmap).
    Shape,
    /// Keep placed bitmaps.
    Image,
    /// Keep locked objects (locked themselves or on a locked layer).
    Locked,
    /// Keep unlocked objects.
    Unlocked,
    /// Keep hidden objects (hidden themselves or on a hidden layer).
    Hidden,
    /// Keep visible objects.
    Visible,
}

impl LayerFilterKind {
    /// Every toggle, in the bar's order.
    pub const ALL: &[LayerFilterKind] = &[
        LayerFilterKind::Text,
        LayerFilterKind::Shape,
        LayerFilterKind::Image,
        LayerFilterKind::Locked,
        LayerFilterKind::Unlocked,
        LayerFilterKind::Hidden,
        LayerFilterKind::Visible,
    ];

    /// The stable snake_case id of the toggle.
    pub fn id(self) -> &'static str {
        match self {
            LayerFilterKind::Text => "text",
            LayerFilterKind::Shape => "shape",
            LayerFilterKind::Image => "image",
            LayerFilterKind::Locked => "locked",
            LayerFilterKind::Unlocked => "unlocked",
            LayerFilterKind::Hidden => "hidden",
            LayerFilterKind::Visible => "visible",
        }
    }

    /// The toggle an id names, if any.
    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "text" => Some(LayerFilterKind::Text),
            "shape" => Some(LayerFilterKind::Shape),
            "image" => Some(LayerFilterKind::Image),
            "locked" => Some(LayerFilterKind::Locked),
            "unlocked" => Some(LayerFilterKind::Unlocked),
            "hidden" => Some(LayerFilterKind::Hidden),
            "visible" => Some(LayerFilterKind::Visible),
            _ => None,
        }
    }

    /// The family this toggle keeps, or `None` for a state toggle.
    pub fn family(self) -> Option<Family> {
        match self {
            LayerFilterKind::Text => Some(Family::Text),
            LayerFilterKind::Shape => Some(Family::Shape),
            LayerFilterKind::Image => Some(Family::Image),
            LayerFilterKind::Locked
            | LayerFilterKind::Unlocked
            | LayerFilterKind::Hidden
            | LayerFilterKind::Visible => None,
        }
    }
}

/// The search box plus the type filter bar's toggles and the flatten flag.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LayerFilter {
    /// The search text as typed; trimmed before use and bounded by
    /// [`MAX_QUERY_CHARS`].
    pub search: String,
    /// The toggles switched on.
    pub kinds: BTreeSet<LayerFilterKind>,
    /// Report a flat list (empty paths) instead of the hierarchy.
    pub flatten: bool,
}

impl LayerFilter {
    /// A filter that matches everything.
    pub fn new() -> Self {
        Self::default()
    }

    /// The default filter, for the host that wants to clear back to
    /// everything.
    pub fn clear(&self) -> Self {
        Self::default()
    }

    /// Whether nothing is filtered: no search, no toggle and no flatten.
    pub fn is_default(&self) -> bool {
        self.search.trim().is_empty() && self.kinds.is_empty() && !self.flatten
    }

    /// This filter with `search` set.
    pub fn with_search(mut self, search: impl Into<String>) -> Self {
        self.search = search.into();
        self
    }

    /// This filter with `kind` switched on.
    pub fn with_kind(mut self, kind: LayerFilterKind) -> Self {
        self.kinds.insert(kind);
        self
    }

    /// This filter with `kind` switched off.
    pub fn without_kind(mut self, kind: LayerFilterKind) -> Self {
        self.kinds.remove(&kind);
        self
    }

    /// This filter with `kind` flipped.
    pub fn toggle(mut self, kind: LayerFilterKind) -> Self {
        if !self.kinds.remove(&kind) {
            self.kinds.insert(kind);
        }
        self
    }

    /// This filter with the flatten flag set.
    pub fn with_flatten(mut self, flatten: bool) -> Self {
        self.flatten = flatten;
        self
    }
}

/// One ancestor of a matched object, kept when the hierarchy is not
/// flattened.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PathStep {
    /// The ancestor's kind tag: `group`, `clip_frame` or `shape`.
    pub kind: &'static str,
    /// The ancestor's display name, bounded by [`MAX_NAME_CHARS`].
    pub name: String,
}

/// One object that passed the filter.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MatchedShape {
    /// The page's index in `Document::pages`.
    pub page: usize,
    /// The layer's index in the page's layers.
    pub layer: usize,
    /// The holding layer's display name, bounded by [`MAX_NAME_CHARS`].
    pub layer_name: String,
    /// The object's stable id.
    pub shape: ShapeId,
    /// The object's display name (its name, or its kind), bounded by
    /// [`MAX_NAME_CHARS`].
    pub name: String,
    /// The kind tag used by the type toggles.
    pub kind: Family,
    /// Locked itself or on a locked layer.
    pub locked: bool,
    /// Hidden itself or on a hidden layer.
    pub hidden: bool,
    /// How many ancestors the object has, capped at [`MAX_PATH_DEPTH`];
    /// zero when the result is flattened.
    pub depth: usize,
    /// The enclosing groups and clip frames, outermost first, capped at
    /// [`MAX_PATH_DEPTH`]; empty when the result is flattened.
    pub path: Vec<PathStep>,
}

/// The bounded answer of [`filter_document`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LayerFilterResult {
    /// The matches, in drawing order, at most [`MAX_RESULTS`].
    pub entries: Vec<MatchedShape>,
    /// How many objects matched in total, including any cut by
    /// [`MAX_RESULTS`].
    pub total: usize,
    /// Whether the answer was cut: more matches than [`MAX_RESULTS`], or a
    /// path deeper than [`MAX_PATH_DEPTH`].
    pub truncated: bool,
}

impl LayerFilterResult {
    /// The stable empty state: no entries matched.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

/// Why a filter was refused before it ran.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LayerFilterError {
    /// The trimmed search text is longer than [`MAX_QUERY_CHARS`].
    QueryTooLong,
    /// The search text holds a control character.
    QueryControlChar,
}

impl LayerFilterError {
    /// The stable snake_case error code.
    pub fn code(self) -> &'static str {
        match self {
            LayerFilterError::QueryTooLong => "query_too_long",
            LayerFilterError::QueryControlChar => "query_control_char",
        }
    }
}

impl std::fmt::Display for LayerFilterError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let text = match self {
            LayerFilterError::QueryTooLong => {
                "the search text is longer than the allowed maximum"
            }
            LayerFilterError::QueryControlChar => "the search text contains a control character",
        };
        f.write_str(text)
    }
}

impl std::error::Error for LayerFilterError {}

/// Filter the pages' own layers of `doc` by `filter`, in drawing order
/// (bottom to top). Master layers are out of scope for this first
/// version. Reads the document only and never keeps a reference to it.
pub fn filter_document(
    doc: &Document,
    filter: &LayerFilter,
) -> Result<LayerFilterResult, LayerFilterError> {
    if filter.search.chars().any(char::is_control) {
        return Err(LayerFilterError::QueryControlChar);
    }
    let query = filter.search.trim();
    if query.chars().count() > MAX_QUERY_CHARS {
        return Err(LayerFilterError::QueryTooLong);
    }

    // The family toggles are OR-combined; the state toggles are ANDed.
    let mut wanted_families: Vec<Family> = Vec::new();
    for tag in &filter.kinds {
        if let Some(fam) = tag.family() {
            wanted_families.push(fam);
        }
    }
    let want_locked = filter.kinds.contains(&LayerFilterKind::Locked);
    let want_unlocked = filter.kinds.contains(&LayerFilterKind::Unlocked);
    let want_hidden = filter.kinds.contains(&LayerFilterKind::Hidden);
    let want_visible = filter.kinds.contains(&LayerFilterKind::Visible);

    let mut entries: Vec<MatchedShape> = Vec::new();
    let mut total: usize = 0;
    let mut truncated = false;

    for (page_index, page) in doc.pages.iter().enumerate() {
        for (layer_index, layer) in page.layers.iter().enumerate() {
            walk_layer(
                layer,
                page_index,
                layer_index,
                query,
                &wanted_families,
                want_locked,
                want_unlocked,
                want_hidden,
                want_visible,
                filter.flatten,
                &mut entries,
                &mut total,
                &mut truncated,
            );
        }
    }

    if total > entries.len() {
        truncated = true;
    }
    Ok(LayerFilterResult {
        entries,
        total,
        truncated,
    })
}

/// Walk one layer's shapes in drawing order with an explicit stack (a
/// drawing may nest hundreds of groups, which recursion would overflow).
#[allow(clippy::too_many_arguments)]
fn walk_layer(
    layer: &Layer,
    page_index: usize,
    layer_index: usize,
    query: &str,
    wanted_families: &[Family],
    want_locked: bool,
    want_unlocked: bool,
    want_hidden: bool,
    want_visible: bool,
    flatten: bool,
    entries: &mut Vec<MatchedShape>,
    total: &mut usize,
    truncated: &mut bool,
) {
    let layer_name = bound_chars(&layer.name, MAX_NAME_CHARS);
    let mut stack: Vec<(&Shape, Vec<PathStep>, usize)> = Vec::new();
    for shape in layer.shapes.iter().rev() {
        stack.push((shape, Vec::new(), 0));
    }
    while let Some((shape, path, depth)) = stack.pop() {
        let family = family_of(&shape.kind);
        let locked = shape.locked || layer.locked;
        let hidden = !shape.visible || !layer.visible;

        let name_ok = query.is_empty()
            || ascii_ci_contains(shape.name.as_deref().unwrap_or(""), query)
            || ascii_ci_contains(&layer.name, query);
        let family_ok = wanted_families.is_empty() || wanted_families.contains(&family);
        let state_ok = (!want_locked || locked)
            && (!want_unlocked || !locked)
            && (!want_hidden || hidden)
            && (!want_visible || !hidden);

        if name_ok && family_ok && state_ok {
            *total += 1;
            if depth > MAX_PATH_DEPTH {
                *truncated = true;
            }
            if entries.len() < MAX_RESULTS {
                let mut stored_path = path.clone();
                if flatten {
                    stored_path.clear();
                }
                let stored_depth = stored_path.len();
                entries.push(MatchedShape {
                    page: page_index,
                    layer: layer_index,
                    layer_name: layer_name.clone(),
                    shape: shape.id,
                    name: display_name(shape),
                    kind: family,
                    locked,
                    hidden,
                    depth: stored_depth,
                    path: stored_path,
                });
            }
        }

        match &shape.kind {
            ShapeKind::Group { children } => {
                let next_path = path_with(&path, shape);
                for child in children.iter().rev() {
                    stack.push((child, next_path.clone(), depth + 1));
                }
            }
            ShapeKind::ClipFrame { frame, contents } => {
                let next_path = path_with(&path, shape);
                for child in contents.iter().rev() {
                    stack.push((child, next_path.clone(), depth + 1));
                }
                stack.push((&**frame, next_path, depth + 1));
            }
            _ => {}
        }
    }
}

/// The path of a group's or clip frame's children: the parent path plus
/// this shape as the innermost ancestor, capped at [`MAX_PATH_DEPTH`].
fn path_with(path: &[PathStep], shape: &Shape) -> Vec<PathStep> {
    let mut out = path.to_vec();
    if out.len() < MAX_PATH_DEPTH {
        out.push(PathStep {
            kind: ancestor_tag(&shape.kind),
            name: display_name(shape),
        });
    }
    out
}

/// The tag a shape has as an ancestor.
fn ancestor_tag(kind: &ShapeKind) -> &'static str {
    match kind {
        ShapeKind::Group { .. } => "group",
        ShapeKind::ClipFrame { .. } => "clip_frame",
        _ => "shape",
    }
}

/// The family of a shape kind.
fn family_of(kind: &ShapeKind) -> Family {
    match kind {
        ShapeKind::Text { .. } => Family::Text,
        ShapeKind::Bitmap { .. } => Family::Image,
        _ => Family::Shape,
    }
}

/// A short, stable label for a shape kind, used when a shape has no name.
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

/// How a shape is named to the user: its own name, trimmed, or its kind.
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

/// Whether `haystack` holds `needle`, ASCII letters case-insensitively and
/// everything else exactly. Byte based: a valid UTF-8 needle can only line
/// up on a character boundary of a valid UTF-8 haystack, and lowering only
/// touches ASCII bytes, so Chinese compares exactly.
fn ascii_ci_contains(haystack: &str, needle: &str) -> bool {
    let hay = haystack.as_bytes();
    let pin = needle.as_bytes();
    if pin.is_empty() {
        return true;
    }
    if pin.len() > hay.len() {
        return false;
    }
    hay.windows(pin.len()).any(|window| {
        window
            .iter()
            .zip(pin)
            .all(|(a, b)| a.to_ascii_lowercase() == b.to_ascii_lowercase())
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::App;
    use tracedraw_core::geometry::{Point, Rect, Size};
    use tracedraw_core::Command;

    fn rect_kind(x0: f64, y0: f64, x1: f64, y1: f64) -> ShapeKind {
        ShapeKind::Rect {
            rect: Rect::new(x0, y0, x1, y1),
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

    fn new_doc() -> Document {
        Document::new("filter test", Size::new(200.0, 200.0))
    }

    fn push(
        doc: &mut Document,
        id: u64,
        kind: ShapeKind,
        name: Option<&str>,
        locked: bool,
        visible: bool,
    ) -> ShapeId {
        let sid = ShapeId(id);
        let mut shape = Shape::new(sid, kind);
        shape.name = name.map(str::to_string);
        shape.locked = locked;
        shape.visible = visible;
        doc.pages[0].layers[0].shapes.push(shape);
        sid
    }

    #[test]
    fn the_default_filter_matches_everything_in_drawing_order() {
        let mut doc = new_doc();
        push(&mut doc, 1, rect_kind(0.0, 0.0, 10.0, 10.0), Some("Rect A"), false, true);
        push(&mut doc, 2, text_kind(), None, false, true);
        push(&mut doc, 3, image_kind(), Some("Photo"), false, true);

        let result = filter_document(&doc, &LayerFilter::default()).expect("filter");
        assert!(!result.is_empty());
        assert!(!result.truncated);
        assert_eq!(result.total, 3);
        assert_eq!(result.entries.len(), 3);
        let ids: Vec<ShapeId> = result.entries.iter().map(|e| e.shape).collect();
        assert_eq!(ids, vec![ShapeId(1), ShapeId(2), ShapeId(3)]);
    }

    #[test]
    fn name_search_is_ascii_case_insensitive() {
        let mut doc = new_doc();
        push(&mut doc, 1, rect_kind(0.0, 0.0, 1.0, 1.0), Some("Rectangle"), false, true);
        push(&mut doc, 2, rect_kind(0.0, 0.0, 1.0, 1.0), Some("Circle"), false, true);

        let lower = filter_document(&doc, &LayerFilter::default().with_search("rect")).expect("filter");
        assert_eq!(lower.total, 1);
        assert_eq!(lower.entries[0].shape, ShapeId(1));

        let mixed = filter_document(&doc, &LayerFilter::default().with_search("ReCt")).expect("filter");
        assert_eq!(mixed.total, 1);
        assert_eq!(mixed.entries[0].shape, ShapeId(1));

        let upper = filter_document(&doc, &LayerFilter::default().with_search("CIRCLE")).expect("filter");
        assert_eq!(upper.total, 1);
        assert_eq!(upper.entries[0].shape, ShapeId(2));
    }

    #[test]
    fn chinese_substring_matches_exactly() {
        let mut doc = new_doc();
        push(&mut doc, 1, rect_kind(0.0, 0.0, 1.0, 1.0), Some("红色矩形"), false, true);
        push(&mut doc, 2, rect_kind(0.0, 0.0, 1.0, 1.0), Some("蓝色圆形"), false, true);

        let whole = filter_document(&doc, &LayerFilter::default().with_search("红色矩形")).expect("filter");
        assert_eq!(whole.total, 1);
        assert_eq!(whole.entries[0].shape, ShapeId(1));

        let part = filter_document(&doc, &LayerFilter::default().with_search("矩形")).expect("filter");
        assert_eq!(part.total, 1);
        assert_eq!(part.entries[0].shape, ShapeId(1));

        let none = filter_document(&doc, &LayerFilter::default().with_search("绿色")).expect("filter");
        assert!(none.is_empty());
    }

    #[test]
    fn a_missing_match_gives_the_empty_state() {
        let mut doc = new_doc();
        push(&mut doc, 1, rect_kind(0.0, 0.0, 1.0, 1.0), Some("Only one"), false, true);

        let result = filter_document(&doc, &LayerFilter::default().with_search("nothing here")).expect("filter");
        assert!(result.is_empty());
        assert_eq!(result.total, 0);
        assert!(!result.truncated);
    }

    #[test]
    fn a_family_toggle_alone_keeps_only_its_family() {
        let mut doc = new_doc();
        push(&mut doc, 1, rect_kind(0.0, 0.0, 1.0, 1.0), Some("Box"), false, true);
        push(&mut doc, 2, text_kind(), Some("Words"), false, true);
        push(&mut doc, 3, image_kind(), Some("Picture"), false, true);

        let only_text = filter_document(&doc, &LayerFilter::default().with_kind(LayerFilterKind::Text)).expect("filter");
        assert_eq!(only_text.total, 1);
        assert_eq!(only_text.entries[0].kind, Family::Text);

        let only_image = filter_document(&doc, &LayerFilter::default().with_kind(LayerFilterKind::Image)).expect("filter");
        assert_eq!(only_image.total, 1);
        assert_eq!(only_image.entries[0].kind, Family::Image);

        let only_shape = filter_document(&doc, &LayerFilter::default().with_kind(LayerFilterKind::Shape)).expect("filter");
        assert_eq!(only_shape.total, 1);
        assert_eq!(only_shape.entries[0].kind, Family::Shape);
    }

    #[test]
    fn a_family_toggle_and_the_search_combine_with_and() {
        let mut doc = new_doc();
        push(&mut doc, 1, rect_kind(0.0, 0.0, 1.0, 1.0), Some("Button"), false, true);
        push(&mut doc, 2, text_kind(), Some("Button label"), false, true);
        push(&mut doc, 3, image_kind(), Some("Button photo"), false, true);

        let search_only = filter_document(&doc, &LayerFilter::default().with_search("button")).expect("filter");
        assert_eq!(search_only.total, 3);

        let text_only = filter_document(
            &doc,
            &LayerFilter::default()
                .with_search("button")
                .with_kind(LayerFilterKind::Text),
        )
        .expect("filter");
        assert_eq!(text_only.total, 1);
        assert_eq!(text_only.entries[0].kind, Family::Text);

        let image_only = filter_document(
            &doc,
            &LayerFilter::default()
                .with_search("button")
                .with_kind(LayerFilterKind::Image),
        )
        .expect("filter");
        assert_eq!(image_only.total, 1);
        assert_eq!(image_only.entries[0].kind, Family::Image);
    }

    #[test]
    fn clear_gives_back_the_default_and_everything_matches() {
        let mut doc = new_doc();
        push(&mut doc, 1, rect_kind(0.0, 0.0, 1.0, 1.0), Some("A"), false, true);
        push(&mut doc, 2, image_kind(), Some("B"), false, true);

        let narrowed = LayerFilter::default()
            .with_search("no such thing")
            .with_kind(LayerFilterKind::Image);
        assert!(!narrowed.is_default());

        let cleared = narrowed.clear();
        assert!(cleared.is_default());

        let result = filter_document(&doc, &cleared).expect("filter");
        assert_eq!(result.total, 2);

        // Toggling a switch twice leaves it off again.
        let toggled = LayerFilter::default()
            .toggle(LayerFilterKind::Text)
            .toggle(LayerFilterKind::Text);
        assert!(toggled.is_default());
    }

    #[test]
    fn locked_and_hidden_toggles_select_their_state() {
        let mut doc = new_doc();
        push(&mut doc, 1, rect_kind(0.0, 0.0, 1.0, 1.0), Some("Locked"), true, true);
        push(&mut doc, 2, rect_kind(0.0, 0.0, 1.0, 1.0), Some("Hidden"), false, false);
        push(&mut doc, 3, rect_kind(0.0, 0.0, 1.0, 1.0), Some("Normal"), false, true);

        let locked = filter_document(&doc, &LayerFilter::default().with_kind(LayerFilterKind::Locked)).expect("filter");
        assert_eq!(locked.total, 1);
        assert!(locked.entries[0].locked);
        assert_eq!(locked.entries[0].shape, ShapeId(1));

        let hidden = filter_document(&doc, &LayerFilter::default().with_kind(LayerFilterKind::Hidden)).expect("filter");
        assert_eq!(hidden.total, 1);
        assert!(hidden.entries[0].hidden);
        assert_eq!(hidden.entries[0].shape, ShapeId(2));

        let unlocked = filter_document(&doc, &LayerFilter::default().with_kind(LayerFilterKind::Unlocked)).expect("filter");
        assert_eq!(unlocked.total, 2);

        let visible = filter_document(&doc, &LayerFilter::default().with_kind(LayerFilterKind::Visible)).expect("filter");
        assert_eq!(visible.total, 2);

        // A locked layer marks its objects locked too.
        let mut layered = new_doc();
        push(&mut layered, 7, rect_kind(0.0, 0.0, 1.0, 1.0), Some("On locked layer"), false, true);
        layered.pages[0].layers[0].locked = true;
        let from_layer = filter_document(&layered, &LayerFilter::default().with_kind(LayerFilterKind::Locked)).expect("filter");
        assert_eq!(from_layer.total, 1);
        assert!(from_layer.entries[0].locked);
    }

    #[test]
    fn the_hierarchy_is_kept_unless_flattened() {
        let mut doc = new_doc();
        let mut child = Shape::new(ShapeId(2), rect_kind(0.0, 0.0, 5.0, 5.0));
        child.name = Some("Child".to_string());
        let mut group = Shape::new(ShapeId(1), ShapeKind::Group { children: vec![child] });
        group.name = Some("Group".to_string());
        doc.pages[0].layers[0].shapes.push(group);

        let kept = filter_document(&doc, &LayerFilter::default()).expect("filter");
        assert_eq!(kept.total, 2);
        let nested = kept
            .entries
            .iter()
            .find(|e| e.shape == ShapeId(2))
            .expect("the child entry");
        assert_eq!(nested.depth, 1);
        assert_eq!(nested.path.len(), 1);
        let first = nested.path.first().expect("one ancestor");
        assert_eq!(first.kind, "group");
        assert_eq!(first.name, "Group");

        let flat = filter_document(&doc, &LayerFilter::default().with_flatten(true)).expect("filter");
        let flattened = flat
            .entries
            .iter()
            .find(|e| e.shape == ShapeId(2))
            .expect("the child entry");
        assert_eq!(flattened.depth, 0);
        assert!(flattened.path.is_empty());
    }

    #[test]
    fn bounds_and_truncation_hold_without_panicking() {
        // More matches than MAX_RESULTS: only MAX_RESULTS are kept.
        let mut many = new_doc();
        for i in 0..(MAX_RESULTS + 5) {
            push(
                &mut many,
                i as u64 + 1,
                rect_kind(0.0, 0.0, 1.0, 1.0),
                None,
                false,
                true,
            );
        }
        let capped = filter_document(&many, &LayerFilter::default()).expect("filter");
        assert_eq!(capped.entries.len(), MAX_RESULTS);
        assert_eq!(capped.total, MAX_RESULTS + 5);
        assert!(capped.truncated);

        // A path deeper than MAX_PATH_DEPTH is cut and marked truncated.
        let mut deep = new_doc();
        let mut nested = Shape::new(ShapeId(9000), rect_kind(0.0, 0.0, 1.0, 1.0));
        for i in 0..(MAX_PATH_DEPTH + 4) {
            nested = Shape::new(
                ShapeId(9100 + i as u64),
                ShapeKind::Group {
                    children: vec![nested],
                },
            );
        }
        deep.pages[0].layers[0].shapes.push(nested);
        let deep_result = filter_document(&deep, &LayerFilter::default()).expect("filter");
        let innermost = deep_result
            .entries
            .iter()
            .find(|e| e.shape == ShapeId(9000))
            .expect("the innermost entry");
        assert_eq!(innermost.depth, MAX_PATH_DEPTH);
        assert_eq!(innermost.path.len(), MAX_PATH_DEPTH);
        assert!(deep_result.truncated);

        // A very long name is bounded in the output.
        let mut named = new_doc();
        let long_name = "x".repeat(500);
        push(&mut named, 1, rect_kind(0.0, 0.0, 1.0, 1.0), Some(&long_name), false, true);
        let named_result = filter_document(&named, &LayerFilter::default()).expect("filter");
        assert!(named_result.entries[0].name.chars().count() <= MAX_NAME_CHARS);
    }

    #[test]
    fn oversized_and_control_queries_are_refused() {
        let doc = new_doc();
        let too_long = "a".repeat(MAX_QUERY_CHARS + 1);
        assert_eq!(
            filter_document(&doc, &LayerFilter::default().with_search(too_long)),
            Err(LayerFilterError::QueryTooLong)
        );

        assert_eq!(
            filter_document(&doc, &LayerFilter::default().with_search("abc\tdef")),
            Err(LayerFilterError::QueryControlChar)
        );

        // The exact maximum is accepted, and plain spaces are trimmed away.
        let exact = "a".repeat(MAX_QUERY_CHARS);
        assert!(filter_document(&doc, &LayerFilter::default().with_search(exact)).is_ok());
        assert!(filter_document(&doc, &LayerFilter::default().with_search("   ")).is_ok());
    }

    #[test]
    fn error_codes_are_unique_and_snake_case() {
        let codes = [
            LayerFilterError::QueryTooLong.code(),
            LayerFilterError::QueryControlChar.code(),
        ];
        let unique: BTreeSet<&str> = codes.iter().copied().collect();
        assert_eq!(unique.len(), codes.len());
        for code in codes {
            assert!(!code.is_empty());
            assert!(code
                .chars()
                .all(|c| c.is_ascii_lowercase() || c == '_'));
        }
    }

    #[test]
    fn errors_display_fixed_english_and_are_std_errors() {
        let long = LayerFilterError::QueryTooLong;
        assert_eq!(long.code(), "query_too_long");
        assert_eq!(
            long.to_string(),
            "the search text is longer than the allowed maximum"
        );
        let control = LayerFilterError::QueryControlChar;
        assert_eq!(control.code(), "query_control_char");
        assert!(control.to_string().is_ascii());

        let dynamic: &dyn std::error::Error = &long;
        assert!(!dynamic.to_string().is_empty());
    }

    #[test]
    fn every_kind_has_a_stable_id_that_parses_back() {
        assert_eq!(LayerFilterKind::ALL.len(), 7);
        for kind in LayerFilterKind::ALL {
            let id = kind.id();
            assert!(!id.is_empty());
            assert_eq!(LayerFilterKind::parse(id), Some(*kind));
        }
        assert_eq!(LayerFilterKind::parse("unknown"), None);
    }

    #[test]
    fn an_empty_document_gives_the_empty_state() {
        let mut doc = new_doc();
        doc.pages.clear();
        let result = filter_document(&doc, &LayerFilter::default()).expect("filter");
        assert!(result.is_empty());
        assert_eq!(result.total, 0);
        assert!(result.entries.is_empty());
        assert!(!result.truncated);

        // A fresh document has a page and a layer but no shapes.
        let fresh = new_doc();
        let again = filter_document(&fresh, &LayerFilter::default()).expect("filter");
        assert!(again.is_empty());
    }

    #[test]
    fn a_headless_app_document_filters_through_the_real_api() {
        let mut app = App::headless();
        let rect = app.new_shape(rect_kind(10.0, 10.0, 40.0, 30.0)).expect("a rectangle");
        let title = app.new_shape(text_kind()).expect("a title");
        app.run(Command::SetShapeName {
            shape: title,
            name: Some("Title".to_string()),
        });

        let all = filter_document(app.doc(), &LayerFilter::default()).expect("filter");
        assert_eq!(all.total, 2);

        let by_name = filter_document(app.doc(), &LayerFilter::default().with_search("title")).expect("filter");
        assert_eq!(by_name.total, 1);
        assert_eq!(by_name.entries[0].shape, title);

        let only_text = filter_document(app.doc(), &LayerFilter::default().with_kind(LayerFilterKind::Text)).expect("filter");
        assert_eq!(only_text.total, 1);
        assert_eq!(only_text.entries[0].shape, title);
        assert_eq!(only_text.entries[0].kind, Family::Text);
        assert_ne!(only_text.entries[0].shape, rect);
    }
}
