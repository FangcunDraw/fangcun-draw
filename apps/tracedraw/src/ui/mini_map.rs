//! The canvas's mini map (E147, issue #463): a small picture of the
//! drawing and the current view in the canvas's bottom right corner.
//!
//! The panel maps the scene (the page and everything on it, one box) into
//! a little rectangle of its own proportions, draws every object as its
//! box's wireframe (at most [`MAX_OBJECTS`] of them) and the current view
//! as a box in the accent colour. Dragging or clicking the picture moves
//! the view: the page point under the pointer becomes the view's centre.
//! The ◤ button folds the panel into a ◢ button in the corner; the fold
//! is kept in the settings, so it comes back as it was next time.

use crate::app::App;
use crate::theme::Tokens;
use crate::ui::tips::RichTip;
use egui::{Color32, Pos2, Rect as ERect, Sense, Stroke, StrokeKind, Ui, Vec2};
use std::sync::Arc;
use tracedraw_core::document::{Shape, ShapeKind};
use tracedraw_core::geometry::{Point, Rect};

/// The panel's size in points; the little rectangle inside keeps the
/// scene's proportions within it.
pub const SIZE: Vec2 = egui::vec2(150.0, 104.0);
/// How far the panel keeps from the canvas's bottom right corner.
const MARGIN: f32 = 6.0;
/// The fold button's side.
const FOLD: f32 = 16.0;
/// The most objects drawn: past it the map shows the first ones only (it
/// is a rough picture, not a complete one).
pub const MAX_OBJECTS: usize = 2000;

/// The page-space rectangle the map shows: the page and everything on it
/// on the current page, so objects off the page show too.
pub(crate) fn scene_rect(app: &App) -> Rect {
    let page = app.page_rect();
    let content = app.doc().content_bounds(app.page).ok().flatten();
    match content {
        Some(content) => page.union(content),
        None => page,
    }
}

/// `scene` with degenerate sides grown to a millimetre: the mapping never
/// divides by zero, and a drawing of one point still shows as a little box.
fn normalized(scene: Rect) -> Rect {
    let w = scene.width().max(1.0);
    let h = scene.height().max(1.0);
    let c = scene.center();
    Rect::new(c.x - w / 2.0, c.y - h / 2.0, c.x + w / 2.0, c.y + h / 2.0)
}

/// The little rectangle `scene` occupies in `area`: as large as fits,
/// keeping the scene's proportions, centred.
pub(crate) fn mini_rect_of(scene: Rect, area: ERect) -> ERect {
    let scene = normalized(scene);
    let scale = (area.width() / scene.width() as f32).min(area.height() / scene.height() as f32);
    let size = Vec2::new(scene.width() as f32 * scale, scene.height() as f32 * scale);
    ERect::from_min_size(area.center() - size * 0.5, size)
}

/// A page point in the little rectangle (page Y grows upwards, screen Y
/// downwards).
pub(crate) fn page_to_mini(scene: Rect, mini: ERect, p: Point) -> Pos2 {
    let scene = normalized(scene);
    let fx = (p.x - scene.x0) / scene.width();
    let fy = (p.y - scene.y0) / scene.height();
    Pos2::new(
        (mini.min.x as f64 + fx * mini.width() as f64) as f32,
        (mini.max.y as f64 - fy * mini.height() as f64) as f32,
    )
}

/// The page point under `s` in the little rectangle: [`page_to_mini`] back.
pub(crate) fn mini_to_page(scene: Rect, mini: ERect, s: Pos2) -> Point {
    let scene = normalized(scene);
    // The stored edges are f32. Anchor the inverse at the same screen
    // centre even when those edges round in different directions.
    let middle = mini.center();
    let fx = 0.5 + (s.x as f64 - middle.x as f64) / (mini.width() as f64).max(1e-3);
    let fy = 0.5 + (middle.y as f64 - s.y as f64) / (mini.height() as f64).max(1e-3);
    Point::new(
        scene.x0 + fx * scene.width(),
        scene.y0 + fy * scene.height(),
    )
}

/// Move the view so the page point `p` sits in the middle of `canvas`.
pub(crate) fn centre_view_on(app: &mut App, canvas: ERect, p: Point) {
    // Compute the new origin directly, without rounding a potentially
    // large pan from the previous view to screen coordinates first.
    let centre = canvas.center();
    let zoom = app.view.zoom as f64;
    app.view.origin = Pos2::new(
        (centre.x as f64 - p.x * zoom) as f32,
        (centre.y as f64 + p.y * zoom) as f32,
    );
}

/// Hide the overlay while a narrow canvas cannot contain it. Resizing
/// the canvas must not change the user's stored fold preference.
fn overlay_rect(canvas: ERect, collapsed: bool) -> Option<ERect> {
    let room = canvas.shrink(MARGIN);
    // Only offer the expand button if the open panel would also fit.
    if room.width() < SIZE.x || room.height() < SIZE.y {
        return None;
    }
    let size = if collapsed { Vec2::splat(FOLD) } else { SIZE };
    Some(ERect::from_min_size(room.max - size, size))
}

/// The mini map in the canvas's bottom right corner: the drawing's
/// contents and the current view, and a way to move the view by dragging
/// or clicking.
pub(crate) fn mini_map(app: &mut App, ui: &mut Ui, canvas: ERect) {
    if !app.has_document() || !matches!(app.dialog, crate::ui::dialogs::Dialog::None) {
        return;
    }
    let collapsed = app.settings.mini_map_collapsed;
    let Some(panel) = overlay_rect(canvas.intersect(ui.ctx().content_rect()), collapsed) else {
        return;
    };
    // Its own layer, so a press on the map is not a press on the drawing
    // under it, as with the crop tool's buttons.
    egui::Area::new(egui::Id::new("mini_map"))
        .order(egui::Order::Foreground)
        .movable(false)
        .sense(Sense::hover())
        .fixed_pos(panel.min)
        .default_size(panel.size())
        .show(ui.ctx(), |ui| {
            ui.set_min_size(panel.size());
            // Pointer controls on the drawing must not take Tab from an
            // editor, the canvas or a floating window.
            if collapsed {
                let corner = panel;
                let resp = ui.interact(corner, egui::Id::new("mini_map_fold"), Sense::CLICK);
                let painter = ui.painter_at(corner);
                painter.rect_filled(corner, 3.0, Tokens::panel());
                painter.rect_stroke(
                    corner,
                    3.0,
                    Stroke::new(1.0, Tokens::border()),
                    StrokeKind::Inside,
                );
                paint_fold_arrow(&painter, corner.center(), true);
                let resp = resp.rich_tip(crate::i18n::tr("ui.minimap_expand"));
                if resp.clicked() {
                    app.settings.mini_map_collapsed = false;
                    app.settings.save();
                }
                return;
            }
            let resp = ui
                .interact(
                    panel,
                    egui::Id::new("mini_map_panel"),
                    Sense::CLICK | Sense::DRAG,
                )
                .rich_tip(crate::i18n::tr("status_hint.pan"));
            let painter = ui.painter_at(panel);
            painter.rect_filled(panel, 3.0, Tokens::panel());
            painter.rect_stroke(
                panel,
                3.0,
                Stroke::new(1.0, Tokens::border()),
                StrokeKind::Inside,
            );

            let geometry = map_geometry(app, ui.ctx());
            let scene = geometry.scene;
            let inner = ERect::from_min_max(
                Pos2::new(panel.min.x + 4.0, panel.min.y + 4.0),
                Pos2::new(panel.max.x - 4.0, panel.max.y - 4.0),
            );
            let mini = mini_rect_of(scene, inner);
            let painter = painter.with_clip_rect(panel);
            draw_page_box(app, &painter, scene, mini);
            draw_objects(&geometry, &painter, mini);
            draw_view_box(app, &painter, canvas, scene, mini);

            // The fold button, on the panel's top right corner, above
            // everything drawn on the map.
            let fold_rect = ERect::from_min_size(
                Pos2::new(panel.max.x - FOLD - 2.0, panel.min.y + 2.0),
                Vec2::splat(FOLD),
            );
            let fold = ui.interact(fold_rect, egui::Id::new("mini_map_fold"), Sense::CLICK);
            paint_fold_arrow(&ui.painter_at(fold_rect), fold_rect.center(), false);
            let fold = fold.rich_tip(crate::i18n::tr("ui.minimap_collapse"));
            if fold.clicked() {
                app.settings.mini_map_collapsed = true;
                app.settings.save();
            }

            // Dragging or clicking the picture moves the view: the page
            // point under the pointer becomes the view's centre.
            if resp.dragged() || resp.clicked() {
                if let Some(p) = resp.interact_pointer_pos() {
                    let p = clamped(p, mini);
                    centre_view_on(app, canvas, mini_to_page(scene, mini, p));
                }
            }
        });
}

/// The page's outline on the map, so the paper is told from what lies
/// around it.
fn draw_page_box(app: &App, painter: &egui::Painter, scene: Rect, mini: ERect) {
    let page = app.page_rect();
    let a = page_to_mini(scene, mini, Point::new(page.x0, page.y1));
    let b = page_to_mini(scene, mini, Point::new(page.x1, page.y0));
    painter.rect_stroke(
        ERect::from_two_pos(a, b),
        0.0,
        Stroke::new(1.0, Tokens::text_dim()),
        StrokeKind::Middle,
    );
}

/// One entry per UI context. Cache page-space geometry only: zoom, pan,
/// panel size and colours are applied anew on each paint.
struct MapGeometry {
    key: (u64, u64, tracedraw_core::PageId, u64),
    scene: Rect,
    objects: Vec<Rect>,
}

fn map_geometry(app: &App, ctx: &egui::Context) -> Arc<MapGeometry> {
    let id = egui::Id::new("mini_map_geometry");
    let key = (app.engine.instance(), app.engine.revision(), app.page, app.font_generation);
    let cacheable = !app.engine.in_preview();
    if cacheable {
        if let Some(entry) = ctx.data(|d| d.get_temp::<Arc<MapGeometry>>(id)) {
            if entry.key == key {
                return entry;
            }
        }
    }

    // The wireframe limit never clips the extent used for navigation.
    let scene = scene_rect(app);
    let mut objects = Vec::new();
    for layer in app.page_layers() {
        if !layer.visible || layer.guides {
            continue;
        }
        if !layer.shapes.iter().all(|s| collect_object(s, &mut objects)) {
            break;
        }
    }
    let entry = Arc::new(MapGeometry { key, scene, objects });
    if cacheable {
        ctx.data_mut(|d| d.insert_temp(id, Arc::clone(&entry)));
    }
    entry
}

/// False stops every enclosing traversal, including a clip frame's contents.
fn collect_object(shape: &Shape, objects: &mut Vec<Rect>) -> bool {
    if objects.len() >= MAX_OBJECTS {
        return false;
    }
    if !shape.visible {
        return true;
    }
    match &shape.kind {
        ShapeKind::Group { children } => children.iter().all(|s| collect_object(s, objects)),
        ShapeKind::ClipFrame { frame, contents } => {
            collect_object(frame, objects) && contents.iter().all(|s| collect_object(s, objects))
        }
        _ => {
            objects.push(shape.bounds());
            objects.len() < MAX_OBJECTS
        }
    }
}

fn draw_objects(geometry: &MapGeometry, painter: &egui::Painter, mini: ERect) {
    let dim = Tokens::text_dim();
    let stroke = Stroke::new(
        0.5,
        Color32::from_rgba_unmultiplied(dim.r(), dim.g(), dim.b(), 150),
    );
    for r in &geometry.objects {
        let a = page_to_mini(geometry.scene, mini, Point::new(r.x0, r.y1));
        let b = page_to_mini(geometry.scene, mini, Point::new(r.x1, r.y0));
        painter.rect_stroke(ERect::from_two_pos(a, b), 0.0, stroke, StrokeKind::Middle);
    }
}

/// The current view as a box on the map: a 1-point accent outline with a
/// translucent fill.
fn draw_view_box(app: &App, painter: &egui::Painter, canvas: ERect, scene: Rect, mini: ERect) {
    let visible = app.view.visible_page_rect(canvas);
    let a = page_to_mini(scene, mini, Point::new(visible.x0, visible.y1));
    let b = page_to_mini(scene, mini, Point::new(visible.x1, visible.y0));
    let r = ERect::from_two_pos(a, b);
    let accent = Tokens::accent();
    painter.rect_filled(
        r,
        0.0,
        Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), 40),
    );
    painter.rect_stroke(r, 0.0, Stroke::new(1.0, accent), StrokeKind::Middle);
}

/// A filled triangle pointing into the corner (fold, ◤) or out of it
/// (expand, ◢).
fn paint_fold_arrow(painter: &egui::Painter, at: Pos2, expand: bool) {
    let s = 3.5;
    let points: Vec<Pos2> = if expand {
        vec![
            at + egui::vec2(-s, s),
            at + egui::vec2(s, s),
            at + egui::vec2(s, -s),
        ]
    } else {
        vec![
            at + egui::vec2(-s, -s),
            at + egui::vec2(s, -s),
            at + egui::vec2(-s, s),
        ]
    };
    painter.add(egui::Shape::convex_polygon(
        points,
        Tokens::text_dim(),
        Stroke::NONE,
    ));
}

fn clamped(p: Pos2, r: ERect) -> Pos2 {
    Pos2::new(p.x.clamp(r.min.x, r.max.x), p.y.clamp(r.min.y, r.max.y))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::App;
    use tracedraw_core::geometry::Rect;

    fn area() -> ERect {
        ERect::from_min_size(Pos2::new(0.0, 0.0), SIZE)
    }

    fn box_shape(id: tracedraw_core::ShapeId) -> Shape {
        Shape::new(id, ShapeKind::Rect {
            rect: Rect::new(-500.0, -500.0, -490.0, -490.0),
            radius: 0.0,
            corners: None,
        })
    }

    #[test]
    fn the_last_visible_box_stops_nested_traversal() {
        use tracedraw_core::ShapeId;
        let mut hidden = box_shape(ShapeId(1));
        hidden.visible = false;
        let mut boxes = Vec::new();
        assert!(collect_object(&hidden, &mut boxes));
        assert!(boxes.is_empty());
        let frame = box_shape(ShapeId(2));
        let expected = frame.bounds();
        let clip = Shape::new(ShapeId(3), ShapeKind::ClipFrame {
            frame: Box::new(frame),
            contents: vec![box_shape(ShapeId(4))],
        });
        let group = Shape::new(ShapeId(5), ShapeKind::Group { children: vec![hidden, clip] });
        boxes.resize(MAX_OBJECTS - 1, Rect::new(0., 0., 1., 1.));
        assert!(!collect_object(&group, &mut boxes));
        assert_eq!(boxes.len(), MAX_OBJECTS);
        assert_eq!(boxes.last(), Some(&expected));
    }

    #[test]
    fn geometry_tracks_the_document_page_and_edits_but_not_the_camera() {
        let mut app = App::headless();
        let ctx = egui::Context::default();
        let first = map_geometry(&app, &ctx);
        app.view.origin.x += 10.0;
        app.view.zoom *= 1.5;
        assert!(Arc::ptr_eq(&first, &map_geometry(&app, &ctx)));
        let other = map_geometry(&App::headless(), &ctx);
        assert!(!Arc::ptr_eq(&first, &other));
        app.add_page();
        let second = map_geometry(&app, &ctx);
        app.goto_page(0);
        let original = map_geometry(&app, &ctx);
        assert!(!Arc::ptr_eq(&second, &original));
        app.font_generation = app.font_generation.wrapping_add(1);
        assert!(!Arc::ptr_eq(&original, &map_geometry(&app, &ctx)));

        let layer = app.active_layer().expect("layer");
        app.engine.begin_preview();
        let shape = box_shape(app.engine.new_shape_id());
        app.engine.run(&tracedraw_core::Command::AddShape { layer, shape }).expect("preview");
        let preview = map_geometry(&app, &ctx);
        assert!(preview.scene.x0 <= -500.0);
        assert!(!Arc::ptr_eq(&preview, &map_geometry(&app, &ctx)));
        app.engine.withdraw_preview();
        assert_eq!(map_geometry(&app, &ctx).scene, original.scene);

        let shape = box_shape(app.engine.new_shape_id());
        app.engine.run(&tracedraw_core::Command::AddShape { layer, shape }).expect("edit");
        let edited = map_geometry(&app, &ctx);
        assert_eq!(edited.scene, preview.scene);
        assert_eq!(edited.objects.len(), original.objects.len() + 1);
        app.engine.undo().expect("undo");
        assert_eq!(map_geometry(&app, &ctx).scene, original.scene);
        app.engine.redo().expect("redo");
        assert_eq!(map_geometry(&app, &ctx).scene, edited.scene);
    }

    #[test]
    fn the_overlay_must_fit_the_drawing_area() {
        let canvas = ERect::from_min_size(Pos2::new(40., 60.), egui::vec2(320., 200.));
        for collapsed in [true, false] {
            let panel = overlay_rect(canvas, collapsed).expect("room on a wide canvas");
            assert!(canvas.contains_rect(panel));
            assert_eq!(panel.max, canvas.max - Vec2::splat(MARGIN));
        }
        let narrow = ERect::from_min_size(canvas.min, egui::vec2(60., 200.));
        assert!(overlay_rect(narrow, false).is_none());
        assert!(overlay_rect(narrow, true).is_none());
        let exact = area().expand(MARGIN);
        assert!(overlay_rect(exact, true).is_some());
        assert_eq!(overlay_rect(exact, false), Some(area()));
        let covered = ERect::from_min_size(canvas.min, egui::vec2(10., 200.));
        assert!(overlay_rect(covered, true).is_none());
    }

    /// The scene maps into the little rectangle keeping its proportions:
    /// a wide scene fills the width, a tall one the height, corners map
    /// onto corners (page Y is up) and the mapping is its own inverse.
    #[test]
    fn the_scene_maps_into_the_mini_rect_and_back() {
        let area = area();
        let wide = Rect::new(0.0, 0.0, 300.0, 100.0);
        let mini = mini_rect_of(wide, area);
        assert!((mini.width() - SIZE.x).abs() < 0.01, "{}", mini.width());
        assert!(
            (mini.height() - SIZE.x / 3.0).abs() < 0.01,
            "{}",
            mini.height()
        );
        assert!(area.contains_rect(mini), "{mini:?} in {area:?}");
        let top_left = page_to_mini(wide, mini, Point::new(0.0, 100.0));
        assert!((top_left - mini.min).length() < 0.01, "{top_left:?}");
        let bottom_right = page_to_mini(wide, mini, Point::new(300.0, 0.0));
        assert!(
            (bottom_right - mini.max).length() < 0.01,
            "{bottom_right:?}"
        );
        let p = Point::new(210.0, 33.0);
        let back = mini_to_page(wide, mini, page_to_mini(wide, mini, p));
        assert!(
            (back.x - p.x).abs() < 1e-6 && (back.y - p.y).abs() < 1e-6,
            "{back:?}"
        );
        let tall = Rect::new(0.0, 0.0, 50.0, 200.0);
        let mini_tall = mini_rect_of(tall, area);
        assert!(
            (mini_tall.height() - SIZE.y).abs() < 0.01,
            "{}",
            mini_tall.height()
        );
        assert!(area.contains_rect(mini_tall), "{mini_tall:?} in {area:?}");
    }

    /// A degenerate scene (a drawing of one point) still maps without
    /// dividing by zero: a little box in the middle of the area.
    #[test]
    fn a_degenerate_scene_maps_without_dividing_by_zero() {
        let area = area();
        let point = Rect::new(5.0, 5.0, 5.0, 5.0);
        let mini = mini_rect_of(point, area);
        assert!(area.contains_rect(mini), "{mini:?} in {area:?}");
        let at = page_to_mini(point, mini, Point::new(5.0, 5.0));
        assert!(mini.contains(at), "{at:?} in {mini:?}");
        let back = mini_to_page(point, mini, at);
        assert!(back.x.is_finite() && back.y.is_finite(), "{back:?}");
    }

    /// Dragging or clicking the map recentres the view: the canvas's
    /// centre reads the page point under the pointer afterwards.
    #[test]
    fn a_pointer_in_the_map_recentres_the_view_on_that_page_point() {
        let mut app = App::headless();
        let canvas = ERect::from_min_size(Pos2::new(0.0, 0.0), egui::vec2(800.0, 600.0));
        let scene = Rect::new(0.0, 0.0, 210.0, 297.0);
        let mini = mini_rect_of(scene, area());
        // The pointer at the map's centre: the scene's centre goes to the
        // canvas's centre.
        centre_view_on(&mut app, canvas, mini_to_page(scene, mini, mini.center()));
        let now = app.view.to_page(canvas.center());
        assert!(
            (now.x - 105.0).abs() < 1e-6 && (now.y - 148.5).abs() < 1e-6,
            "{now:?}"
        );
        // Another point, at a corner of the picture.
        let at = Pos2::new(mini.min.x + 1.0, mini.min.y + 1.0);
        centre_view_on(&mut app, canvas, mini_to_page(scene, mini, at));
        let now = app.view.to_page(canvas.center());
        let want = mini_to_page(scene, mini, at);
        // The view stores its origin and converts back to mm in f32.
        // Account for rounding the origin in pixels and the result in mm.
        let origin = app.view.origin;
        let tolerance = |px: f32, mm: f64| {
            f32::EPSILON as f64 * (px.abs() as f64 / app.view.zoom as f64 + mm.abs())
        };
        assert!(
            (now.x - want.x).abs() <= tolerance(origin.x, want.x)
                && (now.y - want.y).abs() <= tolerance(origin.y, want.y),
            "{now:?} vs {want:?}"
        );
        // The same click must give exactly the same view even from far away.
        app.view.origin = Pos2::new(-1_000_000.0, 1_000_000.0);
        centre_view_on(&mut app, canvas, want);
        assert_eq!(app.view.origin, origin);
    }

    /// The view box covers what the canvas shows: a page fitted into the
    /// canvas covers the page's whole little rectangle on the map.
    #[test]
    fn the_view_box_covers_what_the_canvas_shows() {
        let mut app = App::headless();
        let canvas = ERect::from_min_size(Pos2::new(0.0, 0.0), egui::vec2(800.0, 600.0));
        app.view.fit(Rect::new(0.0, 0.0, 210.0, 297.0), canvas);
        let scene = Rect::new(0.0, 0.0, 210.0, 297.0);
        let mini = mini_rect_of(scene, area());
        let visible = app.view.visible_page_rect(canvas);
        let a = page_to_mini(scene, mini, Point::new(visible.x0, visible.y1));
        let b = page_to_mini(scene, mini, Point::new(visible.x1, visible.y0));
        let view_box = ERect::from_two_pos(a, b);
        for (x, y) in [(0.0, 297.0), (210.0, 0.0), (210.0, 297.0), (0.0, 0.0)] {
            let at = page_to_mini(scene, mini, Point::new(x, y));
            assert!(view_box.contains(at), "{at:?} not in {view_box:?}");
        }
    }
}
