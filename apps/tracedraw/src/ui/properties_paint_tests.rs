use super::*;
use egui::{Event, Modifiers};
use tracedraw_core::{geometry::BezPath, Arrowhead, Color, LineCap, ShapeId};

fn line(app: &mut App, color: Color, y: f64) -> ShapeId {
    let mut path = BezPath::new();
    path.move_to((10., y));
    path.line_to((78., y));
    let id = app.new_shape(ShapeKind::Path { path, closed: false }).expect("line");
    app.select(vec![id]);
    app.run(Command::SetStroke {
        shapes: vec![id],
        stroke: Some(Stroke::new(color, 1.8)),
    });
    app.run(Command::SetFill { shapes: vec![id], fill: Fill::Solid(color) });
    id
}

fn canvas(app: &App) -> Vec<u8> {
    let options = tracedraw_render::RenderOptions {
        width: 270,
        height: 120,
        view: tracedraw_render::ViewTransform {
            zoom: 3., origin_x: 0., origin_y: 110., stretch_y: 1.,
        },
        ..Default::default()
    };
    tracedraw_render::render_page(app.doc(), app.page, &options)
        .expect("render page").data().to_vec()
}

#[test]
fn paint_line_choices_change_canvas_pixels_and_undo_one_at_a_time() {
    let mut app = App::headless();
    let id = line(&mut app, Color::BLACK, 20.);
    let mut old = app.doc().find_shape(id).unwrap().stroke.clone().unwrap();
    for field in [StrokeField::Dash, StrokeField::Cap, StrokeField::EndArrow] {
        let mut new = old.clone();
        match field {
            StrokeField::Dash => { new.set_dash(&[4., 2.]); }
            StrokeField::Cap => new.cap = LineCap::Round,
            _ => new.end_arrow = Arrowhead::Diamond,
        }
        let before = canvas(&app);
        let preview = Sample::Line(&old).image().expect("line preview");
        assert_ne!(preview.pixels, Sample::Line(&new).image().unwrap().pixels);
        let steps = app.engine.undo_len();
        app.select(vec![id]);
        app.patch_selection_stroke(&Some(old.clone()), &Some(new.clone()), &[field]);
        assert_eq!(app.engine.undo_len(), steps + 1);
        let after = canvas(&app);
        assert_ne!(before, after);
        app.undo();
        assert_eq!(canvas(&app), before);
        app.redo();
        assert_eq!(canvas(&app), after);
        old = new;
    }
}

#[test]
fn paint_order_preserves_each_objects_other_stack_and_moves_looks() {
    let mut app = App::headless();
    let a = line(&mut app, Color::BLACK, 10.);
    let b = line(&mut app, Color::rgb8(70, 110, 180), 25.);
    app.select(vec![a, b]);
    apply(&mut app, Kind::Outline, Edit::Add);
    apply(&mut app, Kind::Fill, Edit::Add);
    apply(&mut app, Kind::Fill, Edit::Add);
    let white = Fill::Solid(Color::WHITE);
    let look = FillLook { grow: 2., ..Default::default() };
    apply(&mut app, Kind::Fill, Edit::Fill(1, &white, &[FillField::All], Some((FillLook::default(), look))));
    let before = app.selected_rc();
    let steps = app.engine.undo_len();
    apply(&mut app, Kind::Fill, Edit::Earlier(1));
    assert_eq!(app.engine.undo_len(), steps + 1);
    for old in before.iter() {
        let now = app.doc().find_shape(old.id).unwrap();
        assert_eq!(now.extra_fills, [white.clone(), old.fill.clone()]);
        assert_eq!(now.fill_look(0), look);
        assert_eq!(now.extra_strokes, old.extra_strokes);
        assert_eq!(now.extra_strokes.first(), old.stroke.as_ref());
    }
    apply(&mut app, Kind::Fill, Edit::Earlier(0));
    assert_eq!(app.engine.undo_len(), steps + 2);
    for old in before.iter() {
        let now = app.doc().find_shape(old.id).unwrap();
        assert_eq!(now.fill, white);
        assert_eq!(now.extra_fills.first(), Some(&old.fill));
        assert_eq!(now.fill_look(0), look);
    }
    app.undo();
    app.undo();
    for original in before.iter() {
        assert_eq!(app.doc().find_shape(original.id), Some(original));
    }
}

#[test]
fn removing_paint_is_undoable_and_invalid_slots_do_nothing() {
    let mut app = fixture();
    let selected = app.selected_rc();
    let old = selected.first().unwrap();
    for kind in [Kind::Outline, Kind::Fill] {
        let steps = app.engine.undo_len();
        apply(&mut app, kind, Edit::Earlier(usize::MAX));
        apply(&mut app, kind, Edit::Remove(usize::MAX));
        assert_eq!(app.engine.undo_len(), steps);
        apply(&mut app, kind, Edit::Remove(1));
        assert_eq!(kind.count(app.doc().find_shape(old.id).unwrap()), 0);
        assert_eq!(app.engine.undo_len(), steps + 1);
        app.undo();
        app.select(vec![old.id]);
        assert_eq!(app.doc().find_shape(old.id), Some(old));
    }
}

#[test]
fn extra_arrowhead_dialog_never_edits_the_primary_or_a_later_selection() {
    use crate::ui::dialogs::Dialog;
    let mut app = App::headless();
    let id = line(&mut app, Color::BLACK, 20.);
    apply(&mut app, Kind::Outline, Edit::Add);
    let old = app.doc().find_shape(id).unwrap().clone();
    let scope = head_scope(&app);
    app.show_arrowhead_editor(
        true, old.extra_strokes.first().cloned(), arrowhead_editor::Target::Extra(scope, 0),
        (false, false),
    );
    let Dialog::ArrowheadEditor(mut state) = std::mem::replace(&mut app.dialog, Dialog::None)
    else { panic!("arrowhead editor") };
    state.head = Arrowhead::Arrow;
    state.head_set = true;
    let steps = app.engine.undo_len();
    app.apply_arrowhead_editor(&state);
    assert_eq!(app.engine.undo_len(), steps + 1);
    let now = app.doc().find_shape(id).unwrap();
    assert_eq!(now.stroke, old.stroke);
    assert_eq!(now.extra_strokes[0].end_arrow, Arrowhead::Arrow);
    let pixels = canvas(&app);
    app.undo();
    assert_eq!(app.doc().find_shape(id), Some(&old));
    assert_ne!(canvas(&app), pixels);
    let other = line(&mut app, Color::BLACK, 30.);
    apply(&mut app, Kind::Outline, Edit::Add);
    app.apply_arrowhead_editor(&state);
    assert_eq!(app.doc().find_shape(other).unwrap().extra_strokes[0].end_arrow, Arrowhead::None);
}

#[test]
fn paint_swatch_follows_the_gradient_direction() {
    let sample = |angle| {
        Sample::Paint(&Fill::linear(Color::BLACK, Color::WHITE, angle)).image().unwrap()
    };
    let horizontal = sample(0.);
    let vertical = sample(90.);
    let [w, h] = horizontal.size;
    let middle = (h / 2) * w + w / 2;
    assert!(horizontal.pixels[middle - w / 4].r() < horizontal.pixels[middle + w / 4].r());
    assert!(vertical.pixels[middle - w * (h / 4)].r() > vertical.pixels[middle + w * (h / 4)].r());
}

fn fixture() -> App {
    let mut app = App::headless();
    let id = line(&mut app, Color::rgb8(35, 86, 170), 20.);
    let mut pen = Stroke::new(Color::rgb8(180, 78, 16), 1.7);
    pen.set_dash(&[4., 2.]);
    pen.cap = LineCap::Round;
    pen.start_arrow = Arrowhead::Circle;
    pen.end_arrow = Arrowhead::Arrow;
    app.run(Command::SetExtraPaint {
        shapes: vec![id],
        fills: vec![Fill::linear(Color::BLACK, Color::WHITE, 45.)],
        strokes: vec![pen],
        looks: None,
    });
    app
}

#[test]
fn paint_rows_fit_and_are_keyboard_reachable() {
    for lang in ["en", "zh-CN"] {
        crate::i18n::with_thread_language(lang, || {
            for width in [180, 240, 340] {
                let ctx = crate::theme::ui_context();
                App::setup_context(&ctx);
                let mut app = fixture();
                app.run(Command::SetEffects {
                    shape: app.selection[0],
                    effects: vec![tracedraw_core::live::Effect::GaussianBlur {
                        radius: 1.5, pins: Vec::new(),
                    }],
                });
                let screen = Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(width as f32, 440.));
                let draw = |app: &mut App, events: Vec<Event>| {
                    let input = egui::RawInput { screen_rect: Some(screen), events, ..Default::default() };
                    let mut keys = Vec::new();
                    let out = ctx.run_ui(input, |ui| {
                        keys.clear();
                        ui.painter().rect_filled(screen, 0., Tokens::panel());
                        egui::Frame::new().inner_margin(egui::Margin::same(8)).show(ui, |ui| {
                            let objects = app.selected_rc();
                            let first = objects.first().unwrap();
                            for kind in [Kind::Fill, Kind::Outline] {
                                keys.push(stack_id(app, ui, kind));
                                let _ = stack(app, ui, first, first, kind, false);
                            }
                            crate::ui::effects_docker::stack_with_shadow(app, ui, first, false);
                        });
                        assert!(screen.expand(1.).contains_rect(ui.min_rect()), "{lang} {width}");
                    });
                    (keys, out)
                };
                let (ids, mut out) = draw(&mut app, vec![]);
                for id in &ids {
                    let rect = |key| ctx.read_response(id.with(1usize).with(key)).unwrap().rect;
                    let left = rect("edit");
                    let up = rect("up");
                    let down = rect("down");
                    let remove = rect("remove");
                    assert!(left.right() <= up.left() && up.right() <= down.left());
                    assert!(down.right() <= remove.left() && screen.contains_rect(remove));
                }
                if let Some(dir) = std::env::var_os("FANGCUN_PANEL_SHOTS").filter(|d| !d.is_empty()) {
                    use crate::soft_canvas::{Canvas, Textures};
                    let dir = std::path::PathBuf::from(dir).join("paint");
                    std::fs::create_dir_all(&dir).unwrap();
                    let mut textures = Textures::default();
                    textures.apply(&out.textures_delta);
                    let mesh = ctx.tessellate(std::mem::take(&mut out.shapes), out.pixels_per_point);
                    let mut canvas = Canvas::new(width, 440);
                    canvas.paint(&textures, &mesh);
                    canvas.save(&dir.join(format!("{lang}-{width}.png")), (0, 0, width, 440));
                }
                out.textures_delta.clear();
                let first = app.selected_rc();
                let original = first.first().unwrap();
                let steps = app.engine.undo_len();
                ctx.memory_mut(|m| m.request_focus(ids[1].with(1usize).with("up")));
                let (_, mut out) = draw(&mut app, vec![Event::Key {
                    key: egui::Key::Enter, pressed: true, physical_key: None,
                    repeat: false, modifiers: Modifiers::NONE,
                }]);
                out.textures_delta.clear();
                assert_eq!(app.engine.undo_len(), steps + 1);
                assert_eq!(app.doc().find_shape(original.id).unwrap().stroke.as_ref(),
                    original.extra_strokes.first());
                app.undo();
                assert_eq!(app.doc().find_shape(original.id), Some(original));
            }
        });
    }
}

#[test]
fn unequal_stacks_or_missing_primary_cannot_retarget_an_existing_row() {
    for kind in [Kind::Fill, Kind::Outline] {
        let mut app = App::headless();
        let a = line(&mut app, Color::BLACK, 10.);
        let b = line(&mut app, Color::WHITE, 25.);
        apply(&mut app, kind, Edit::Add);
        for ids in [vec![a, b], vec![b, a]] {
            app.select(ids);
            let before = app.selected_rc();
            let steps = app.engine.undo_len();
            assert_eq!(kind.aligned(&app), None);
            apply(&mut app, kind, Edit::Add);
            apply(&mut app, kind, Edit::Earlier(0));
            apply(&mut app, kind, Edit::Remove(1));
            let white = Fill::Solid(Color::WHITE);
            let black = Stroke::new(Color::BLACK, 3.);
            let edit = match kind {
                Kind::Fill => Edit::Fill(0, &white, &[FillField::All], None),
                Kind::Outline => Edit::Stroke(0, &black, &[StrokeField::Width]),
            };
            apply(&mut app, kind, edit);
            assert_eq!(app.engine.undo_len(), steps);
            for s in before.iter() {
                assert_eq!(app.doc().find_shape(s.id), Some(s));
            }
        }
        app.select(vec![a]);
        apply(&mut app, kind, Edit::Add);
        apply(&mut app, kind, Edit::Remove(0));
        app.select(vec![a, b]);
        assert_eq!(kind.aligned(&app), None);
        let steps = app.engine.undo_len();
        apply(&mut app, kind, Edit::Add);
        apply(&mut app, kind, Edit::Earlier(0));
        assert_eq!(app.engine.undo_len(), steps);
    }
}

#[test]
fn container_rows_cannot_repaint_group_members() {
    let mut app = App::headless();
    let a = line(&mut app, Color::BLACK, 10.);
    let b = line(&mut app, Color::WHITE, 20.);
    app.select(vec![a, b]);
    app.group_selection();
    let group = app.selection[0];
    // Even if an older file contains extra paint on a container,
    // reordering it must not push one leaf's paint onto every member.
    app.run(Command::SetExtraPaint {
        shapes: vec![group],
        fills: vec![Fill::Solid(Color::BLACK)],
        strokes: vec![Stroke::new(Color::BLACK, 1.)],
        looks: None,
    });
    let original = app.doc().find_shape(group).unwrap().clone();
    assert!(matches!(original.kind, ShapeKind::Group { .. }));
    let steps = app.engine.undo_len();
    for kind in [Kind::Fill, Kind::Outline] {
        assert_eq!(kind.aligned(&app), None);
        apply(&mut app, kind, Edit::Add);
        apply(&mut app, kind, Edit::Earlier(0));
        apply(&mut app, kind, Edit::Remove(1));
    }
    assert_eq!(app.engine.undo_len(), steps);
    assert_eq!(app.doc().find_shape(group), Some(&original));
}

#[test]
fn a_shared_grow_edit_preserves_individual_move_and_blur_values() {
    let mut app = App::headless();
    let a = line(&mut app, Color::BLACK, 10.);
    let b = line(&mut app, Color::WHITE, 20.);
    let left = FillLook { grow: 1., move_x: 2., move_y: 0., blur: 1. };
    let right = FillLook { grow: 3., move_x: 0., move_y: 4., blur: 2. };
    let paint = Fill::Solid(Color::BLACK);
    for (id, look) in [(a, left), (b, right)] {
        app.run(Command::SetExtraPaint {
            shapes: vec![id], fills: vec![paint.clone()], strokes: Vec::new(),
            looks: Some(vec![look]),
        });
    }
    app.select(vec![a, b]);
    let steps = app.engine.undo_len();
    let edited = FillLook { grow: 5., ..left };
    apply(&mut app, Kind::Fill, Edit::Fill(0, &paint, &[], Some((left, edited))));
    assert_eq!(app.engine.undo_len(), steps + 1);
    assert_eq!(app.doc().find_shape(a).unwrap().fill_look(0), edited);
    assert_eq!(app.doc().find_shape(b).unwrap().fill_look(0), FillLook { grow: 5., ..right });
    app.undo();
    assert_eq!(app.doc().find_shape(a).unwrap().fill_look(0), left);
    assert_eq!(app.doc().find_shape(b).unwrap().fill_look(0), right);
}

#[test]
fn line_style_editor_starts_from_the_extra_dash_without_changing_the_drawing() {
    use crate::ui::dialogs::Dialog;
    let mut app = fixture();
    let ctx = crate::theme::ui_context();
    let selected = app.selected_rc();
    let first = selected.first().unwrap();
    let extra = first.extra_strokes.first().unwrap();
    assert_ne!(first.stroke.as_ref().unwrap().dash, extra.dash);
    app.settings.custom_dashes = vec![extra.dash.clone()];
    let steps = app.engine.undo_len();
    let mut output = ctx.run_ui(Default::default(), |ui| {
        line_style::request(ui);
        extra_dialog(&mut app, ui, 0, Some(extra.clone()));
    });
    output.textures_delta.clear();
    let Dialog::LineStyle(state) = &app.dialog else { panic!("line style editor") };
    assert_eq!(state.editing, Some(0));
    assert_eq!(line_style::dash_from_cells(&state.cells), extra.dash);
    assert_eq!(app.engine.undo_len(), steps);
    assert_eq!(app.doc().find_shape(first.id), Some(first));
}
