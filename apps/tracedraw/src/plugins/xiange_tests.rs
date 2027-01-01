//! Exercise the offline catalog and the same script runner as the Plugins menu.

use super::{catalog::xiange_entry, install_catalog_example};
use crate::app::{drawing_scale, set_drawing_scale, App, Units};
use crate::dimensions::{Dimension, DimensionStyle, Measure};
use crate::scripting;
use tracedraw_core::{geometry::PathEl, Color, Command, Fill, Point, Rect, Shape, ShapeKind};

const NAME: &str = "弦格 Xiange";
// Gap, length and stroke width in page millimetres.
const SINGLE: (f64, f64, f64) = (1., 1.5, 0.1);
const DOUBLE: (f64, f64, f64) = (3., 5., 0.12);

fn installed() -> App {
    let mut app = App::headless();
    app.settings.plugins.clear();
    assert!(
        install_catalog_example(&mut app, xiange_entry()),
        "{}",
        app.status
    );
    app
}

#[test]
fn catalog_installs_once_and_keeps_disabled_edits() {
    let mut app = installed();
    let entry = xiange_entry();
    let plugin = &app.settings.plugins[0];
    assert_eq!(plugin.name, NAME);
    assert_eq!(plugin.version, "1.0");
    assert_eq!(plugin.source, entry.source);
    assert!(plugin.enabled && plugin.source_path.is_none());
    assert_eq!(plugin.commands.len(), 4);
    let keys: std::collections::HashSet<_> = plugin
        .commands
        .iter()
        .map(|command| {
            let key = super::command_key(NAME, command);
            assert_eq!(super::command_name(&key), Some((command.clone(), NAME.into())));
            key
        })
        .collect();
    assert_eq!(keys.len(), 4);
    assert!(!install_catalog_example(&mut app, entry));

    assert!(app.install_plugin(&format!("{}\n// Local edit", entry.source)));
    assert!(app.set_plugin_enabled(NAME, false));
    let saved = app.settings.plugins.clone();
    assert_eq!(saved.len(), 1);
    assert!(!saved[0].enabled && saved[0].source.ends_with("// Local edit"));
    assert!(!install_catalog_example(&mut app, entry));
    assert_eq!(app.settings.plugins, saved);
    scripting::run(&mut app, "ActiveLayer.CreateRectangle(0, 0, 10, 20);").unwrap();
    assert_no_change(&mut app, 2);
}

#[test]
fn standalone_file_runs_the_same_commands_as_the_catalog() {
    let mut app = App::headless();
    app.settings.plugins.clear();
    let text = include_str!("../../../../examples/plugins/xiange.js");
    assert!(app.install_plugin(text), "{}", app.status);
    assert!(!install_catalog_example(&mut app, xiange_entry()));
    scripting::run(&mut app, "ActiveLayer.CreateRectangle(6, 9, 50, 20);").unwrap();
    let shapes = run_and_undo(&mut app, 2, 10);
    let bounds = Rect::new(6., 9., 56., 29.);
    check_marks(&shapes, &[bounds], SINGLE);
    check_dimensions(&shapes, bounds);
}

fn run_command(app: &mut App, index: usize) {
    let style = app.dimension_style.clone();
    let units = app.units;
    app.scripts_output.clear();
    app.run_plugin_command(NAME, index);
    assert_eq!(app.dimension_style, style);
    assert_eq!(app.units, units);
    assert!(
        !app.scripts_output.iter().any(|s| s.starts_with("Error: ")),
        "{:?}",
        app.scripts_output
    );
}

fn run_and_undo(app: &mut App, index: usize, expected: usize) -> Vec<Shape> {
    let before = app.engine.shared_document();
    let selected = app.selection.clone();
    let steps = app.engine.undo_len();
    run_command(app, index);
    assert_eq!(app.engine.undo_len(), steps + 1, "{:?}", app.scripts_output);
    assert_eq!(app.engine.undo_label(), Some("Plugin"));
    assert_eq!(app.selection, selected);
    let originals = &before.pages[0].layers[0].shapes;
    let shapes = &app.doc().pages[0].layers[0].shapes;
    assert_eq!(shapes.len(), originals.len() + expected, "{}", app.status);
    assert!(shapes.starts_with(originals));
    let added = shapes[originals.len()..].to_vec();
    // The same selection is still active: a second click must not stack copies.
    assert_no_change(app, index);
    app.undo();
    assert_eq!(app.engine.undo_len(), steps);
    assert_eq!(app.doc().pages, before.pages);
    assert_eq!(app.selection, selected);
    added
}

fn check_marks(added: &[Shape], frames: &[Rect], (gap, length, width): (f64, f64, f64)) {
    let mut marks = Vec::new();
    for shape in added {
        if let ShapeKind::Path {
            path,
            closed: false,
        } = &shape.kind
        {
            let [PathEl::MoveTo(a), PathEl::LineTo(b)] = path.elements() else {
                panic!("expected a single straight segment")
            };
            assert!(shape.visible);
            assert_eq!(shape.fill, Fill::None);
            let stroke = shape.stroke.as_ref().expect("visible crop mark");
            assert!((stroke.width - width).abs() < 1e-9);
            assert_eq!(stroke.color, Color::cmyk_pct(0., 0., 0., 100.));
            marks.push(Rect::from_points(shape.transform * *a, shape.transform * *b));
        }
    }
    assert_eq!(marks.len(), 8 * frames.len());
    let end = gap + length;
    for &Rect { x0, y0, x1, y1 } in frames {
        for y in [y0, y1] {
            assert!(marks.contains(&Rect::new(x0 - end, y, x0 - gap, y)));
            assert!(marks.contains(&Rect::new(x1 + gap, y, x1 + end, y)));
        }
        for x in [x0, x1] {
            assert!(marks.contains(&Rect::new(x, y0 - end, x, y0 - gap)));
            assert!(marks.contains(&Rect::new(x, y1 + gap, x, y1 + end)));
        }
    }
}

fn check_dimensions(added: &[Shape], Rect { x0, y0, x1, y1 }: Rect) {
    let mut spans = Vec::new();
    for shape in added {
        let Some(d) = Dimension::of(shape) else {
            continue;
        };
        let d = d.transformed(shape.transform);
        assert_eq!(d.style.units, "mm");
        assert_eq!(d.style.precision, 2);
        assert_eq!(d.style.extension_gap, 3.5);
        assert!(!d.style.feet_inches && !d.style.fractional);
        let expected = format!("{:.2} mm", d.value());
        assert_eq!(d.label(Units::Inches), expected);
        let ShapeKind::Group { children } = &shape.kind else {
            panic!("expected an editable dimension group")
        };
        assert!(children.iter().any(|child| matches!(
            &child.kind,
            ShapeKind::Text { spans, .. } if spans.len() == 1 && spans[0].text == expected
        )));
        spans.push(d.measure);
    }
    assert_eq!(spans.len(), 2);
    assert!(spans.contains(&Measure::Linear {
        a: Point::new(x0, y1),
        b: Point::new(x1, y1),
        at: Point::new((x0 + x1) / 2., y1 + 12.),
    }));
    assert!(spans.contains(&Measure::Linear {
        a: Point::new(x0, y0),
        b: Point::new(x0, y1),
        at: Point::new(x0 - 12., (y0 + y1) / 2.),
    }));
}

#[test]
fn marks_follow_the_landscape_selection_in_fractional_mm() {
    let mut app = installed();
    app.units = Units::Inches;
    scripting::run(&mut app, "ActiveLayer.CreateRectangle(-3.5, 25.25, 116, 40);").unwrap();
    let marks = run_and_undo(&mut app, 0, 8);
    check_marks(&marks, &[Rect::new(-3.5, 25.25, 112.5, 65.25)], SINGLE);
}

#[test]
fn proof_after_marks_only_adds_metric_labels_and_preserves_custom_defaults() {
    let mut app = installed();
    app.units = Units::Inches;
    app.dimension_style = DimensionStyle {
        units: Units::Inches.id().into(),
        precision: 5,
        show_units: false,
        fractional: true,
        feet_inches: true,
        prefix: "Size: ".into(),
        suffix: " (custom)".into(),
        ..Default::default()
    };
    scripting::run(&mut app, "ActiveLayer.CreateRectangle(10, 12, 30.5, 82.25);").unwrap();
    let bounds = Rect::new(10., 12., 40.5, 94.25);
    let original = app.engine.shared_document();
    run_command(&mut app, 1);
    check_marks(&app.doc().pages[0].layers[0].shapes[1..], &[bounds], SINGLE);
    // Individual and whole-selection marks coincide for a single item.
    assert_no_change(&mut app, 0);
    let dimensions = run_and_undo(&mut app, 2, 2);
    check_dimensions(&dimensions, bounds);
    app.undo();
    assert_eq!(app.doc().pages, original.pages);
}

fn selected_pair() -> App {
    let mut app = installed();
    scripting::run(
        &mut app,
        "ActiveLayer.CreateRectangle(0, 0, 200, 200);
         const first = ActiveLayer.CreateRectangle(20, 30, 25, 40);
         first.Move(-5, 2);
         ActiveLayer.CreateEllipse(90, 20, 15, 10);
         first.AddToSelection();",
    )
    .unwrap();
    assert_eq!(app.selection.len(), 2);
    app
}

#[test]
fn individual_and_whole_selection_marks_use_different_boxes() {
    let mut app = selected_pair();
    let individual = run_and_undo(&mut app, 0, 16);
    let first = Rect::new(15., 32., 40., 72.);
    let second = Rect::new(90., 20., 105., 30.);
    check_marks(&individual, &[first, second], SINGLE);
    let whole = run_and_undo(&mut app, 1, 8);
    check_marks(&whole, &[Rect::new(15., 20., 105., 72.)], SINGLE);
}

#[test]
fn double_marks_frame_the_selection_and_three_mm_bleed() {
    let mut app = selected_pair();
    let added = run_and_undo(&mut app, 3, 16);
    let trim = Rect::new(15., 20., 105., 72.);
    let bleed = Rect::new(12., 17., 108., 75.);
    check_marks(&added, &[trim, bleed], DOUBLE);
}

#[test]
fn combined_command_frames_only_the_selected_objects_in_one_step() {
    let mut app = selected_pair();
    let added = run_and_undo(&mut app, 2, 10);
    let bounds = Rect::new(15., 20., 105., 72.);
    check_marks(&added, &[bounds], SINGLE);
    check_dimensions(&added, bounds);
}

#[test]
fn scaled_drawings_reject_the_entire_proof_before_writing_marks() {
    struct RestoreScale(f64);
    impl Drop for RestoreScale {
        fn drop(&mut self) {
            set_drawing_scale(self.0);
        }
    }
    let _restore = RestoreScale(drawing_scale());
    let mut app = selected_pair();
    let preset = crate::drawing_scale::PRESETS
        .iter()
        .find(|preset| preset.label == "1:25")
        .unwrap();
    app.set_drawing_scale_preset(preset);
    assert_eq!(app.selection.len(), 2);
    // A frame has not yet synced the UI to the new document scale.
    set_drawing_scale(1.);
    let output = scripting::run(&mut app, "print(ActiveDocument.DrawingScale);").unwrap();
    assert_eq!(output, ["25"]);
    assert_no_change(&mut app, 2);
}

#[test]
fn a_selected_group_member_uses_page_coordinates_without_its_sibling() {
    let mut app = installed();
    scripting::run(
        &mut app,
        "const item = ActiveLayer.CreateRectangle(10, 20, 30, 40);
         const other = ActiveLayer.CreateRectangle(80, 90, 10, 10);
         const group = new ShapeRange([item.id, other.id]).Group();
         group.Move(50, -7);
         item.CreateSelection();",
    )
    .unwrap();
    assert_eq!(app.selection.len(), 1);
    let id = app.selection[0];
    assert!(app.doc().is_nested(id));
    let local = app.doc().find_shape(id).unwrap().bounds();
    assert_eq!(local, Rect::new(10., 20., 40., 60.));
    let page = Rect::new(60., 13., 90., 53.);
    assert_eq!(app.doc().shape_on_page(id).unwrap().bounds(), page);
    let marks = run_and_undo(&mut app, 0, 8);
    check_marks(&marks, &[page], SINGLE);
}

fn assert_no_change(app: &mut App, index: usize) {
    let before = app.engine.shared_document();
    let selected = app.selection.clone();
    let steps = app.engine.undo_len();
    run_command(app, index);
    assert_eq!(app.doc(), before.as_ref());
    assert_eq!(app.selection, selected);
    assert_eq!(app.engine.undo_len(), steps);
}

#[test]
fn a_clip_frame_and_its_oversized_content_are_rejected_in_either_order() {
    let mut app = installed();
    scripting::run(
        &mut app,
        "const clip = ActiveLayer.CreateClipFrame(10, 20, 30, 40);
         const art = ActiveLayer.CreateRectangle(0, 0, 80, 90);
         art.PlaceInsideFrame(clip, false);
         clip.CreateSelection();
         art.AddToSelection();",
    )
    .unwrap();
    assert_eq!(app.selection.len(), 2);
    assert_eq!(app.doc().ancestors(app.selection[1]), [app.selection[0]]);
    assert_no_change(&mut app, 2);
    app.selection.reverse();
    assert_no_change(&mut app, 2);
}

#[test]
fn no_artwork_or_history_for_empty_selections_and_unavailable_layers() {
    let mut app = installed();
    scripting::run(&mut app, "ActiveLayer.CreateRectangle(10, 20, 30, 40);").unwrap();
    let selected = app.selection.clone();
    assert_eq!(selected.len(), 1);
    app.selection.clear();
    for index in 0..4 {
        assert_no_change(&mut app, index);
    }
    app.selection = selected;
    for guard in [
        "ActiveLayer.Locked = true;",
        "ActiveLayer.Locked = false; ActiveLayer.Visible = false;",
        // The host now has a writable target, but the source layer is still hidden.
        "ActivePage.CreateLayer('Other');",
    ] {
        scripting::run(&mut app, guard).unwrap();
        assert_eq!(app.selection.len(), 1);
        assert_no_change(&mut app, 2);
    }
}

#[test]
fn protected_objects_cancel_the_whole_selection_before_any_writes() {
    let mut app = installed();
    scripting::run(
        &mut app,
        "const first = ActiveLayer.CreateRectangle(10, 20, 30, 40);
         ActiveLayer.CreateRectangle(60, 20, 30, 40);
         first.AddToSelection();",
    )
    .unwrap();
    assert_eq!(app.selection.len(), 2);
    let id = app.selection[1];
    app.engine
        .run(&Command::SetLocked {
            shapes: vec![id],
            locked: true,
        })
        .unwrap();
    assert!(app.doc().find_shape(id).unwrap().locked);
    assert_no_change(&mut app, 2);
    app.undo();
    assert!(!app.doc().find_shape(id).unwrap().locked);
    assert_eq!(app.selection.len(), 2);
    app.engine
        .run(&Command::SetVisible {
            shapes: vec![id],
            visible: false,
        })
        .unwrap();
    assert_no_change(&mut app, 2);
}

#[test]
fn a_zero_height_selection_does_not_produce_partial_marks() {
    let mut app = installed();
    scripting::run(&mut app, "ActiveLayer.CreateLineSegment(10, 20, 50, 20);").unwrap();
    assert_eq!(app.selection.len(), 1);
    assert_no_change(&mut app, 2);
}

#[test]
fn switching_scope_reuses_shared_legs_and_restores_only_a_missing_one() {
    let mut app = installed();
    scripting::run(
        &mut app,
        "const a = ActiveLayer.CreateRectangle(0, 0, 30, 20);
         ActiveLayer.CreateRectangle(45, 0, 30, 20);
         a.AddToSelection();",
    )
    .unwrap();
    run_command(&mut app, 0);
    assert_eq!(app.doc().pages[0].layers[0].shapes.len(), 18);
    assert_no_change(&mut app, 1);
    assert_no_change(&mut app, 3);
    let dimensions = run_and_undo(&mut app, 2, 2);
    check_dimensions(&dimensions, Rect::new(0., 0., 75., 20.));
    let missing = app.doc().pages[0].layers[0].shapes[2].clone();
    app.run(Command::DeleteShapes { shapes: vec![missing.id] });
    assert_eq!(app.selection.len(), 2);
    let restored = run_and_undo(&mut app, 0, 1);
    assert_eq!(restored[0].bounds(), missing.bounds());
    assert_eq!(restored[0].name, missing.name);
}

#[test]
fn native_trim_effect_and_close_spacing_prevent_overprinting() {
    let mut app = installed();
    scripting::run(
        &mut app,
        "const a = ActiveLayer.CreateRectangle(0, 0, 30, 20);
         ActiveLayer.CreateRectangle(33, 0, 30, 20);
         a.AddToSelection();",
    )
    .unwrap();
    assert_eq!(app.selection.len(), 2);
    assert_no_change(&mut app, 0);
    run_and_undo(&mut app, 1, 8);
    let id = app.selection[0];
    app.run(Command::SetEffects {
        shape: id,
        effects: vec![tracedraw_core::live::Effect::TrimMarks {
            length: 5.,
            gap: 2.,
            width: 0.1,
        }],
    });
    assert_eq!(app.selection.len(), 2);
    assert_no_change(&mut app, 2);
}

#[test]
fn editing_clip_contents_or_a_symbol_never_inserts_marks_inside_it() {
    let mut app = installed();
    scripting::run(
        &mut app,
        "const clip = ActiveLayer.CreateClipFrame(10, 20, 30, 40);
         ActiveLayer.CreateRectangle(12, 25, 10, 10).PlaceInsideFrame(clip, false);
         clip.CreateSelection();",
    )
    .unwrap();
    app.edit_clip_frame();
    assert!(app.editing_clip_contents() && !app.selection.is_empty());
    assert_no_change(&mut app, 1);

    let mut app = installed();
    scripting::run(&mut app, "ActiveLayer.CreateRectangle(0, 0, 30, 20);").unwrap();
    app.create_symbol_from_selection();
    app.edit_symbol(0);
    assert!(app.symbol_edit.is_some() && !app.selection.is_empty());
    assert_no_change(&mut app, 3);
}
