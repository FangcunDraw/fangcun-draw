//! Drag a result thumbnail onto an editable drawing (#424). Only the
//! release runs a command. The payload belongs to egui's drag lifetime.
use crate::ai_image::GenImage;
use crate::ai_result_drop::{
    fallback_action, CanvasPoint, CanvasRect, CanvasSize, DragSupport, DropMachine,
};
use crate::app::App;
use egui::{Color32, Context, DragAndDrop, Painter, Response, Stroke, StrokeKind, TextureId, Ui};
use tracedraw_core::document::GuideLine;
use tracedraw_core::{Affine, PageId, Point, Rect};

struct ResultDrag {
    document: u64,
    machine: DropMachine,
    image: GenImage,
    texture: TextureId,
}

/// A phone sheet covers the drawing. Touch scrolling and the existing
/// Insert button remain available there and on touch-only devices.
pub(super) fn supported(ui: &Ui) -> bool {
    let support = if super::phone::phone() || ui.input(|i| i.any_touches()) {
        DragSupport::Unsupported
    } else {
        DragSupport::Supported
    };
    fallback_action(support).is_none()
}

pub(super) fn start(app: &App, index: usize, texture: TextureId, response: &Response) {
    let Some(image) = app.ai_image.results.get(index) else {
        return;
    };
    if image.width == 0 || image.height == 0 || image.png.is_empty() || app.ai_image.busy() {
        return;
    }
    let size = image.placement_size(app.page_size());
    let Ok(size) = CanvasSize::new(size.width, size.height) else {
        return;
    };
    let mut machine = DropMachine::new();
    // The source is in the panel. The first canvas frame supplies the
    // document position, even when the panel floats above the canvas.
    let Ok(origin) = CanvasPoint::new(0.0, 0.0) else {
        return;
    };
    if machine.begin(index as u64, size, origin).is_err() {
        return;
    }
    response.dnd_set_drag_payload(ResultDrag {
        document: app.engine.instance(),
        machine,
        image: image.clone(),
        texture,
    });
}

/// Let Escape finish a drag before drawing shortcuts can clear a selection.
pub(super) fn cancel_on_escape(ctx: &Context) {
    if ctx.input(|i| i.key_pressed(egui::Key::Escape))
        && DragAndDrop::payload::<ResultDrag>(ctx).is_some()
    {
        ctx.input_mut(|i| i.consume_key(i.modifiers, egui::Key::Escape));
        DragAndDrop::clear_payload(ctx);
    }
}

/// Snap in the target page's native, upward Y coordinates. Reading the
/// grid and visible guides directly avoids changing the drawing tool's
/// snap markers, dynamic guide anchors or active page on hover.
fn snapped(app: &App, page: PageId, height: f64, p: Point) -> Point {
    if app.snaps_off() {
        return p;
    }
    let (mut x, mut y) = (None, None);
    let mut angled = None;
    if app.snap.grid {
        let mut origin = app.grid_origin();
        if app.doc().metadata.rulers.origin_y == 0.0 {
            origin.y = height;
        }
        let grid = crate::grid_geom::GridGeom::of(
            &app.grid_settings(),
            origin,
            f64::from(app.view.zoom),
            app.units.world_mm(),
        );
        let tol = app.snap_tolerance();
        if grid.rectilinear() {
            x = grid.snap_axis_value(p.x, true, tol);
            y = grid.snap_axis_value(p.y, false, tol);
        } else {
            angled = grid.snap_node(p, tol).or_else(|| grid.snap_line(p, tol));
        }
    }
    if app.snap.guides {
        let tol = app.guide_snap_tolerance();
        for guide in app.doc().guides_on_page(page).unwrap_or_default() {
            let distance = guide.distance(p).abs();
            if !distance.is_finite() || distance > tol {
                continue;
            }
            match guide.line {
                GuideLine::Vertical { x: v } if x.is_none_or(|a| distance < (a - p.x).abs()) => {
                    x = Some(v);
                }
                GuideLine::Horizontal { y: v } if y.is_none_or(|a| distance < (a - p.y).abs()) => {
                    y = Some(v);
                }
                GuideLine::Angled { .. } if angled.is_none_or(|a| distance < a.distance(p)) => {
                    let (o, dir) = guide.line.point_and_direction();
                    angled = Some(o + dir * (p - o).dot(dir));
                }
                _ => {}
            }
        }
    }
    if x.is_none() && y.is_none() {
        return angled.unwrap_or(p);
    }
    Point::new(x.unwrap_or(p.x), y.unwrap_or(p.y))
}

/// The page and its position on the desktop, and the local picture box.
/// A gap between visible sheets cannot silently send a picture to another
/// page. With one sheet the pasteboard clamps to the nearest page edge.
fn target(
    app: &App,
    mut machine: DropMachine,
    pointer: egui::Pos2,
    release: bool,
) -> Option<(PageId, Rect, Rect)> {
    let point = app.view.to_page(pointer);
    let shown = if !app.multipage && app.settings.page_view == crate::settings::PageView::Grid {
        app.grid_boxes()
    } else {
        app.shown_pages()
    };
    let id = match shown.as_slice() {
        [(id, _)] => *id,
        _ => crate::multipage::page_at(&shown, point)?,
    };
    let (_, sheet) = shown.into_iter().find(|(page, _)| *page == id)?;
    let index = app.doc().pages.iter().position(|p| p.id == id)?;
    app.page_drop_layer(index)?;
    let page = CanvasRect::new(0.0, 0.0, sheet.width(), sheet.height()).ok()?;
    let local = Point::new(point.x - sheet.x0, point.y - sheet.y0);
    CanvasPoint::new(local.x, local.y).ok()?;
    let corner = snapped(app, id, sheet.height(), local);
    // DropMachine measures down from the top of the sheet. The document
    // measures up from the bottom. The top left corner is the grab point.
    let at = CanvasPoint::new(corner.x, sheet.height() - corner.y).ok()?;
    machine.enter_target(page).ok()?;
    let placement = if release {
        machine.place(at, page, None).ok()?.placement()?
    } else {
        machine.preview_on_page(at, page, None).ok()?
    };
    let r = placement.rect();
    let rect = Rect::new(
        r.x(),
        sheet.height() - r.bottom(),
        r.right(),
        sheet.height() - r.y(),
    );
    Some((id, sheet, rect))
}

pub(super) fn canvas(app: &mut App, response: &Response, painter: &Painter) {
    let ctx = &response.ctx;
    let Some(drag) = DragAndDrop::payload::<ResultDrag>(ctx) else {
        return;
    };
    let (pointer, down, released, cancel) = ctx.input(|i| {
        (
            i.pointer.interact_pos(),
            i.pointer.primary_down(),
            i.pointer.primary_released(),
            !i.focused || i.key_pressed(egui::Key::Escape),
        )
    });
    if released || !down || cancel {
        DragAndDrop::clear_payload(ctx);
    }
    if cancel || (!down && !released) {
        return;
    }
    if drag.document != app.engine.instance()
        || !app.has_document()
        || app.show_welcome
        || app.ai_image.busy()
        || app.engine.in_preview()
        || app.pixel_edit.is_some()
        || app.drawing_under_way()
        || !matches!(app.dialog, super::dialogs::Dialog::None)
    {
        DragAndDrop::clear_payload(ctx);
        return;
    }
    let Some(pointer) = pointer else {
        return;
    };
    let uv = egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0));
    let tint = Color32::from_white_alpha(165);
    if !response.contains_pointer() || !response.rect.contains(pointer) {
        // Keep a small copy with the pointer on its way out of the panel.
        if !released {
            let layer = egui::LayerId::new(egui::Order::Tooltip, egui::Id::new("ai_result_drag"));
            let px = egui::vec2(drag.image.width as f32, drag.image.height as f32);
            let size = px * (64.0 / px.x.max(px.y));
            let ghost = egui::Rect::from_min_size(pointer + egui::vec2(8.0, 8.0), size);
            ctx.layer_painter(layer).image(drag.texture, ghost, uv, tint);
            ctx.set_cursor_icon(egui::CursorIcon::Grabbing);
        }
        return;
    }
    let Some((page, sheet, rect)) = target(app, drag.machine, pointer, released) else {
        ctx.set_cursor_icon(egui::CursorIcon::NotAllowed);
        return;
    };
    if released {
        // A replaced or discarded result must never insert a different
        // picture that has since taken the same gallery index.
        let index = drag
            .machine
            .carried_id()
            .and_then(|id| usize::try_from(id).ok());
        if index.and_then(|i| app.ai_image.results.get(i)) != Some(&drag.image) {
            return;
        }
        if page != app.page {
            if !app.multipage && app.settings.page_view == crate::settings::PageView::Grid {
                app.grid_view_press(pointer);
            } else {
                app.multipage_activate(page);
            }
        }
        if app.page == page {
            app.ai_place_image_at(&drag.image, rect, Affine::IDENTITY, false);
            ctx.request_repaint();
        }
        return;
    }
    let screen = app.view.rect_to_screen(rect + sheet.origin().to_vec2());
    painter.image(drag.texture, screen, uv, tint);
    painter.rect_stroke(
        screen,
        0.0,
        Stroke::new(1.5, crate::theme::link_color()),
        StrokeKind::Inside,
    );
    ctx.set_cursor_icon(egui::CursorIcon::Copy);
}

#[cfg(test)]
mod tests {
    use super::*;
    use tracedraw_core::document::Guide;
    use tracedraw_core::Command;

    fn carried() -> DropMachine {
        let mut machine = DropMachine::new();
        machine
            .begin(
                7,
                CanvasSize::new(30.0, 20.0).unwrap(),
                CanvasPoint::new(0.0, 0.0).unwrap(),
            )
            .unwrap();
        machine
    }

    #[test]
    fn the_grid_uses_the_page_top_and_the_nearer_guide_wins_on_its_axis() {
        let mut app = App::headless();
        let page = app.page;
        let height = app.page_size().height;
        app.view.zoom = 1.0;
        app.snap.off = false;
        app.snap.grid = true;
        app.snap.guides = true;
        app.settings.snap.threshold_px = 3.0;
        let point = Point::new(30.4, height - 19.6);
        let grid = snapped(&app, page, height, point);
        assert!(grid.distance(Point::new(30.0, height - 20.0)) < 1e-6);
        app.run(Command::AddGuide {
            page,
            guide: Guide::vertical(30.5),
        });
        let aligned = snapped(&app, page, height, point);
        assert!(aligned.distance(Point::new(30.5, height - 20.0)) < 1e-6);
        app.snap.off = true;
        assert_eq!(snapped(&app, page, height, point), point);
    }

    #[test]
    fn another_sheet_has_its_own_origin_and_guides_without_becoming_active_on_hover() {
        let mut app = App::headless();
        let first = app.page;
        app.add_page();
        let active = app.page;
        assert_ne!(first, active);
        app.multipage = true;
        app.snap.off = false;
        app.snap.grid = false;
        app.snap.guides = true;
        app.view.origin = egui::pos2(642.0, 510.0);
        app.view.zoom = 1.5;
        app.settings.snap.threshold_px = 4.0;
        app.run(Command::AddGuide {
            page: first,
            guide: Guide::horizontal(80.0),
        });
        let sheet = app
            .shown_pages()
            .into_iter()
            .find(|(id, _)| *id == first)
            .unwrap()
            .1;
        let pointer = app.view.to_screen(Point::new(sheet.x0 + 12.0, sheet.y0 + 79.0));
        let undo = app.engine.undo_len();
        let preview = target(&app, carried(), pointer, false).unwrap();
        let release = target(&app, carried(), pointer, true).unwrap();
        assert_eq!(preview, release);
        assert_eq!(preview.0, first);
        assert_eq!(preview.1, sheet);
        assert!(preview.2.origin().distance(Point::new(12.0, 60.0)) < 1e-4);
        assert_eq!(app.page, active);
        assert_eq!(app.engine.undo_len(), undo);
        let edge = app.view.to_screen(Point::new(sheet.x1 - 1.0, sheet.y0 + 2.0));
        let (_, _, fitted) = target(&app, carried(), edge, false).unwrap();
        assert!((fitted.x1 - sheet.width()).abs() < 1e-6);
        assert!(fitted.y0.abs() < 1e-6);
        assert_eq!(fitted.size(), tracedraw_core::Size::new(30.0, 20.0));
    }
}
