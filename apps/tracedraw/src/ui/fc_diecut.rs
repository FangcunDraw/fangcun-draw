//! Die lines: a rounded cut outline round the selection, on a layer of its
//! own. The layer is locked once the line is on it, so the artwork is
//! worked on without moving the die.
use crate::{app::App, i18n::tr, ui::btn_icons::Ib};
use tracedraw_core::{
    document::{Shape, ShapeKind},
    geometry::{BezPath, Rect, Shape as _},
    Command, Fill, LayerId, Stroke,
};

/// Every die line layer's name starts with this, whatever the language.
const MARK: &str = "FC ";
/// The dash of a die line shown dashed: on and off, in line widths.
const DASH: [f64; 2] = [8.0, 6.0];
/// The width of a dashed die line, mm (a solid one is a hairline).
const DASHED_WIDTH: f64 = 0.35;

/// What the user typed for the die line.
#[derive(Clone, Default)]
struct Setup {
    bleed: String,
    radius: String,
    whole: bool,
    dashed: bool,
}

/// The die line section. `has_selection` tells whether anything can get a
/// die line.
pub(super) fn show(ui: &mut egui::Ui, app: &mut App, has_selection: bool) {
    let key = ui.id().with("fc_diecut");
    let mut setup = ui
        .data(|d| d.get_temp::<Setup>(key))
        .unwrap_or_else(|| Setup {
            bleed: "2".into(),
            radius: "5".into(),
            dashed: true,
            ..Default::default()
        });
    let bleed = setup
        .bleed
        .trim()
        .parse::<f64>()
        .ok()
        .filter(|v| v.is_finite() && *v <= crate::fc_diecut::MAX_BLEED);
    let radius = number(&setup.radius);
    let mut make = false;
    let mut toggle_lock = false;
    ui.collapsing(tr("fc_die.title"), |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.radio_value(&mut setup.whole, false, tr("fc_die.each"));
            ui.radio_value(&mut setup.whole, true, tr("fc_die.whole"));
        });
        for (key, value) in [
            ("fc_die.bleed", &mut setup.bleed),
            ("fc_die.radius", &mut setup.radius),
        ] {
            ui.horizontal(|ui| {
                ui.label(tr(key));
                ui.add(
                    egui::TextEdit::singleline(value)
                        .desired_width(70.0)
                        .char_limit(8),
                );
            });
        }
        ui.checkbox(&mut setup.dashed, tr("fc_die.dashed"));
        ui.small(tr("fc_die.hint"));
        ui.small(tr("f.diecut.offset"));
        make = ui
            .add_enabled(
                has_selection && bleed.is_some() && radius.is_some(),
                Ib::with_text("menu.object.add_common_shape", tr("fc_die.make")),
            )
            .clicked();
        if let Some(layer) = die_layer(app) {
            let locked = locked(app, layer);
            ui.horizontal_wrapped(|ui| {
                ui.label(tr(if locked {
                    "fc_die.locked"
                } else {
                    "fc_die.unlocked"
                }));
                toggle_lock = ui
                    .add(Ib::with_text(
                        "menu.object.lock_object",
                        tr(if locked {
                            "fc_die.unlock"
                        } else {
                            "fc_die.lock"
                        }),
                    ))
                    .clicked();
            });
        }
    });
    if make {
        make_die_line(
            app,
            bleed.unwrap_or_default(),
            radius.unwrap_or_default(),
            setup.whole,
            setup.dashed,
        );
    }
    if toggle_lock {
        if let Some(layer) = die_layer(app) {
            let was = locked(app, layer);
            app.run(Command::SetLayerLocked {
                layer,
                locked: !was,
            });
        }
    }
    ui.data_mut(|d| d.insert_temp(key, setup));
}

/// A typed length, mm: a finite number from 0 to just under 10,000.
fn number(text: &str) -> Option<f64> {
    let v = text.trim().parse::<f64>().ok()?;
    (v.is_finite() && (0.0..10_000.0).contains(&v)).then_some(v)
}

/// The page's die line layer, if the drawing has one.
fn die_layer(app: &App) -> Option<LayerId> {
    app.doc()
        .page(app.page)
        .ok()?
        .layers
        .iter()
        .find(|l| matches!(l.name.as_str(), "FC Die line" | "FC 刀线" | "FC 刀線"))
        .map(|l| l.id)
}

fn locked(app: &App, layer: LayerId) -> bool {
    app.doc()
        .page(app.page)
        .map(|p| p.layers.iter().any(|l| l.id == layer && l.locked))
        .unwrap_or(false)
}

/// Draw the die line of the selection: one frame round every object, or
/// round them all (`whole`), `bleed` outside them, the corners turned
/// with `radius`.
fn make_die_line(app: &mut App, bleed: f64, radius: f64, whole: bool, dashed: bool) {
    let page = app.page;
    // The selected objects' boxes, in page space (mm).
    let mut boxes: Vec<Rect> = Vec::new();
    for s in app.selected_shapes() {
        let base = s.transform * s.local_path();
        if base.elements().is_empty() {
            continue;
        }
        boxes.push(base.bounding_box());
    }
    let frame = if bleed < 0.0 {
        crate::fc_diecut::offset_frame
    } else {
        crate::fc_diecut::frame
    };
    let paths: Vec<BezPath> = if whole {
        frame(&boxes, bleed, radius).into_iter().collect()
    } else {
        boxes
            .iter()
            .filter_map(|b| frame(std::slice::from_ref(b), bleed, radius))
            .collect()
    };
    if bleed < 0.0 && (paths.is_empty() || (!whole && paths.len() != boxes.len())) {
        app.status = tr("f.diecut.collapsed");
        return;
    }
    if paths.is_empty() {
        app.status = tr("fc_die.empty");
        return;
    }
    // The CutContour ink, so a plotter or a printer takes the line for a
    // cut line; added to the drawing when it has none.
    let (ink, ink_cmd) = app.tracecut_contour_ink();
    let layer = match die_layer(app) {
        Some(layer) => {
            let mut cmds: Vec<Command> = ink_cmd.into_iter().collect();
            // Lines join a locked layer only once it is open.
            if locked(app, layer) {
                cmds.push(Command::SetLayerLocked {
                    layer,
                    locked: false,
                });
            }
            if !cmds.is_empty() {
                if let Err(e) = app.engine.run_batch("Die Line", &cmds) {
                    app.status = format!("Die Line: {e}");
                    return;
                }
            }
            layer
        }
        None => {
            // A layer of its own first: its id is known only once it is
            // in the drawing.
            let mut cmds: Vec<Command> = ink_cmd.into_iter().collect();
            cmds.push(Command::AddLayer {
                page,
                name: format!("{MARK}{}", tr("fc_die.layer")),
            });
            if let Err(e) = app.engine.run_batch("Die Line", &cmds) {
                app.status = format!("Die Line: {e}");
                return;
            }
            let Some(layer) = die_layer(app) else {
                app.status = tr("fc_die.empty");
                return;
            };
            layer
        }
    };
    let mut cmds: Vec<Command> = Vec::new();
    for path in paths {
        let id = app.engine.new_shape_id();
        let mut line = Shape::new(id, ShapeKind::Path { path, closed: true });
        line.fill = Fill::None;
        line.stroke = Some(if dashed {
            let mut stroke = Stroke::new(ink, DASHED_WIDTH);
            stroke.dash = DASH.to_vec();
            stroke
        } else {
            Stroke::new(ink, Stroke::HAIRLINE)
        });
        line.name = Some(tr("fc_die.name"));
        cmds.push(Command::AddShape { layer, shape: line });
    }
    // The die stays put while the artwork is worked on.
    cmds.push(Command::SetLayerLocked {
        layer,
        locked: true,
    });
    if let Err(e) = app.engine.run_batch("Die Line", &cmds) {
        app.status = format!("Die Line: {e}");
        return;
    }
    app.status = tr("fc_die.made");
}
