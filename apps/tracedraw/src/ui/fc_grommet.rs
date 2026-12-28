//! Printable eyelets tied to the selected banner, independent of page setup.
use crate::{app::App, i18n::tr, ui::btn_icons::Ib};
use tracedraw_core::{
    geometry::{BezPath, Point, Rect},
    Color, Command, Fill, Shape, ShapeKind, Stroke,
};
use tracedraw_tracecut::eyelets::{self, EyeletSpec};

const SOURCE: &str = "fc.grommet.source";

fn centres(r: Rect, inset: f64, spacing: f64) -> Vec<Point> {
    let short = r.width().min(r.height());
    if !r.is_finite()
        || !inset.is_finite()
        || inset < 0.0
        || inset * 2.0 >= short
        || !(1.0..=10000.0).contains(&spacing)
        || inset > 1000.0
        || (r.width() + r.height()) / spacing > 2000.0
    {
        return Vec::new();
    }
    eyelets::along_box(
        r,
        &EyeletSpec {
            inset,
            spacing,
            ..Default::default()
        },
    )
}

fn update(app: &mut App, inset: f64, spacing: f64, clear: bool) {
    let selected = app.selected_rc();
    let [source] = selected.as_slice() else {
        app.status = tr("f.grommet.select");
        return;
    };
    let ShapeKind::Rect { rect, .. } = &source.kind else {
        app.status = tr("f.grommet.select");
        return;
    };
    let tag = (SOURCE.to_owned(), source.id.raw().to_string());
    let name = tr("f.grommet.title");
    let Ok(page) = app.doc().page(app.page) else {
        return;
    };
    let existing = page
        .layers
        .iter()
        .find(|l| l.shapes.iter().any(|s| s.data.contains(&tag)))
        .or_else(|| page.layers.iter().find(|l| l.name == name));
    let mut cmds = Vec::new();
    let layer = if let Some(l) = existing {
        if l.locked {
            app.status = tr("f.grommet.locked");
            return;
        }
        let shapes: Vec<_> = l
            .shapes
            .iter()
            .filter(|s| s.data.contains(&tag))
            .map(|s| s.id)
            .collect();
        if !shapes.is_empty() {
            cmds.push(Command::DeleteShapes { shapes });
        }
        Some(l.id)
    } else {
        None
    };
    if !clear {
        // Work in physical millimetres along the transformed rectangle axes.
        let t = source.transform;
        let p = t * rect.origin();
        let x = t * Point::new(rect.x1, rect.y0) - p;
        let y = t * Point::new(rect.x0, rect.y1) - p;
        let (w, h) = (x.hypot(), y.hypot());
        let mut points = centres(Rect::new(0.0, 0.0, w, h), inset, spacing);
        if points.is_empty() {
            app.status = tr("f.grommet.invalid");
            return;
        }
        for q in &mut points {
            *q = p + x * (q.x / w) + y * (q.y / h);
        }
        let mut path = BezPath::new();
        for ring in eyelets::marks(&points, 4.0) {
            path.extend(ring.elements().iter().copied());
        }
        let layer = match layer {
            Some(id) => id,
            None => {
                if let Err(e) = app.engine.run(&Command::AddLayer {
                    page: app.page,
                    name: name.clone(),
                }) {
                    app.status = e.to_string();
                    return;
                }
                let Some(l) = app.doc().page(app.page).ok().and_then(|p| p.layers.last()) else {
                    return;
                };
                l.id
            }
        };
        let mut shape = Shape::new(
            app.engine.new_shape_id(),
            ShapeKind::Path { path, closed: true },
        );
        shape.name = Some(name);
        shape.data.push(tag);
        shape.fill = Fill::None;
        shape.stroke = Some(Stroke::new(Color::BLACK, 0.25));
        cmds.push(Command::AddShape { layer, shape });
    }
    if !cmds.is_empty() {
        if let Err(e) = app.engine.run_batch("Banner eyelets", &cmds) {
            app.status = e.to_string();
        }
    }
}

pub(super) fn show(ui: &mut egui::Ui, app: &mut App) {
    ui.collapsing(tr("f.grommet.title"), |ui| {
        let key = ui.id().with("banner");
        let mut setup = ui
            .data(|d| d.get_temp::<(f64, f64)>(key))
            .unwrap_or((15.0, 300.0));
        ui.small(tr("f.grommet.select"));
        ui.horizontal_wrapped(|ui| {
            let margin = ui.label(tr("f.grommet.margin"));
            ui.add(egui::DragValue::new(&mut setup.0).range(0.0..=1000.0))
                .labelled_by(margin.id);
            let spacing = ui.label(tr("f.grommet.spacing"));
            ui.add(egui::DragValue::new(&mut setup.1).range(1.0..=10000.0))
                .labelled_by(spacing.id);
        });
        ui.horizontal_wrapped(|ui| {
            for (clear, icon, label) in [
                (false, "menu.object.add_common_shape", "f.grommet.make"),
                (true, "menu.edit.delete", "f.grommet.clear"),
            ] {
                if ui.add(Ib::with_text(icon, tr(label))).clicked() {
                    update(app, setup.0, setup.1, clear);
                }
            }
        });
        ui.data_mut(|d| d.insert_temp(key, setup));
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn clear_only_removes_the_selected_banners_marks() {
        let mut app = App::headless();
        let mut ids = Vec::new();
        for x in [0.0, 200.0] {
            let id = app
                .new_shape(ShapeKind::Rect {
                    rect: Rect::new(x, 0.0, x + 150.0, 100.0),
                    radius: 0.0,
                    corners: None,
                })
                .unwrap();
            ids.push(id);
            app.select(vec![id]);
            update(&mut app, 10.0, 80.0, false);
        }
        app.select(vec![ids[0]]);
        update(&mut app, 10.0, 80.0, true);
        let remaining: Vec<_> = app
            .doc()
            .page(app.page)
            .unwrap()
            .layers
            .iter()
            .flat_map(|l| &l.shapes)
            .flat_map(|s| &s.data)
            .filter(|(k, _)| k == SOURCE)
            .collect();
        assert_eq!(remaining.len(), 1);
        assert_eq!(remaining[0].1, ids[1].raw().to_string());
    }

    #[test]
    fn corners_and_even_steps() {
        let r = Rect::new(0.0, 0.0, 90.0, 60.0);
        let small = centres(r, 0.0, 300.0);
        assert_eq!(small.len(), 4);
        assert!(small.contains(&Point::ZERO));
        assert!(centres(r, 30.0, 50.0).is_empty());
        let large = centres(Rect::new(0.0, 0.0, 1020.0, 520.0), 10.0, 300.0);
        assert_eq!(large.len(), 12);
        assert!(large.contains(&Point::new(260.0, 10.0)));
    }
}
