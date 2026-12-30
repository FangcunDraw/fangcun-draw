//! The selection summary bar (E153, issue #469).
//!
//! With objects selected, a small bar floats over the bottom left of the
//! drawing: how many objects are selected and the common actions (group,
//! align, delete). The actions only open the existing commands
//! (`App::group_selection`, `App::align_with` with the align docker's own
//! reference setting, `App::delete_command`, the toolbar's Delete);
//! delete follows the object menu's behaviour and comes back with one
//! undo. The count shows or hides the object information painted above
//! the bar. A narrow drawing drops the actions, and an empty selection
//! hides the whole bar.

use crate::app::App;
use crate::i18n::{tr, trf};
use crate::ops::Align;
use crate::ui::btn_icons::Ib;
use crate::ui::tips::RichTip;
use egui::collapsing_header::{paint_default_icon, CollapsingState};
use egui::{Align2, Id, Order, Pos2, Ui};

/// The bar keeps its group, align and delete buttons from this width up.
const BUTTONS_FROM_WIDTH: f32 = 360.0;

/// The align entries of the bar, with the object menu's own names.
const ALIGNMENTS: [(&str, Align); 6] = [
    ("menu.object.align_left", Align::Left),
    ("menu.object.align_centers_v", Align::CenterV),
    ("menu.object.align_right", Align::Right),
    ("menu.object.align_top", Align::Top),
    ("menu.object.align_centers_h", Align::CenterH),
    ("menu.object.align_bottom", Align::Bottom),
];

/// The selection overlay belongs to the drawing, even on its own layer.
pub(super) fn area_id() -> Id {
    Id::new("selection_summary_bar")
}

/// Show the bar over the bottom left of the drawing while the selection
/// is not empty.
pub fn show(app: &mut App, ui: &mut Ui, canvas: egui::Rect) {
    let n = app.selection.len();
    if n == 0 {
        return;
    }
    let ctx = ui.ctx().clone();
    let state = area_id().with((app.engine.instance(), "details"));
    let mut hidden = ctx
        .data(|data| data.get_temp::<bool>(state))
        .unwrap_or(false);
    let count = trf("ui.selection_objects", &[("n", &n.to_string())]);
    let room = canvas.height() >= 200.0 && canvas.width() >= 180.0;
    let mut expanded = false;
    let bar = egui::Area::new(area_id())
        .order(Order::Middle)
        .sense(egui::Sense::hover())
        .pivot(Align2::LEFT_BOTTOM)
        .fixed_pos(Pos2::new(canvas.left() + 8.0, canvas.bottom() - 8.0))
        .constrain_to(canvas)
        .show(&ctx, |ui| {
            egui::Frame::new()
                .fill(crate::theme::Tokens::panel())
                .stroke(egui::Stroke::new(
                    1.0,
                    crate::theme::Tokens::control_border(),
                ))
                .corner_radius(4.0)
                .inner_margin(egui::Margin::symmetric(6, 3))
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    ui.horizontal(|ui| {
                        let label = egui::RichText::new(count)
                            .size(12.0)
                            .color(crate::theme::Tokens::text());
                        if room {
                            if ui
                                .add(egui::Label::new(label).sense(egui::Sense::click()))
                                .rich_tip_with(|| {
                                    format!(
                                        "{}\n{}",
                                        tr("status.object_information"),
                                        super::status::selection_info(app)
                                    )
                                })
                                .clicked()
                            {
                                hidden = !hidden;
                            }
                        } else {
                            ui.label(label);
                        }
                        if room && !hidden {
                            let mut fold = CollapsingState::load_with_default_open(
                                &ctx,
                                state.with("expanded"),
                                canvas.width() >= BUTTONS_FROM_WIDTH,
                            );
                            fold.show_toggle_button(ui, paint_default_icon)
                                .rich_tip(tr("status.object_information"));
                            expanded = fold.is_open();
                            fold.store(&ctx);
                            if ui
                                .small_button("\u{00D7}")
                                .rich_tip(tr("dialog.close"))
                                .clicked()
                            {
                                hidden = true;
                            }
                        }
                        if canvas.width() >= BUTTONS_FROM_WIDTH {
                            ui.separator();
                            actions(app, ui);
                        }
                    });
                });
        });
    ctx.data_mut(|data| data.insert_temp(state, hidden));
    if expanded && !hidden && !app.selection.is_empty() {
        paint_details(app, ui, canvas, bar.response.rect.top());
    }
}

/// Paint on the drawing itself. A separate area, even one containing
/// only labels, can intercept a press meant to drag an object below it.
fn paint_details(app: &App, ui: &Ui, canvas: egui::Rect, bar_top: f32) {
    use crate::theme::Tokens;
    let bottom = app
        .touch_keys_shown
        .iter()
        .fold(bar_top, |top, (_, key)| top.min(key.top()))
        - 8.0;
    let width = (canvas.width() - 36.0).min(280.0);
    let painter = ui.painter_at(canvas);
    let font = egui::TextStyle::Body.resolve(ui.style());
    let color = Tokens::text();
    // The property bar also previews newly drawn shapes. Follow only
    // transforms of the selection whose details we are painting.
    let details = if app.transforming() {
        super::propbar::shown_selection_bounds(app)
            .map(|bounds| super::status::object_details_at(app, bounds))
            .unwrap_or_default()
    } else {
        super::status::object_details(app)
    };
    let mut lines = vec![
        painter.layout(
            tr("status.object_information"),
            crate::theme::bold(font.size),
            color,
            width,
        ),
        egui::WidgetText::from(super::status::selection_info(app)).into_galley(
            ui,
            Some(egui::TextWrapMode::Truncate),
            width,
            font.clone(),
        ),
        painter.layout(details, font.clone(), color, width),
    ];
    if app.selection.len() == 1 {
        lines.push(painter.layout(
            format!(
                "{} {:.2}°",
                tr("toolbar.rotation_angle"),
                super::propbar::selection_angle(app)
            ),
            font,
            color,
            width,
        ));
    }
    let height = lines.iter().map(|line| line.size().y + 2.0).sum::<f32>() + 6.0;
    let rect = egui::Rect::from_min_size(
        Pos2::new(canvas.left() + 8.0, bottom - height),
        egui::vec2(width + 12.0, height),
    );
    painter.rect_filled(rect, 4.0, Tokens::panel().gamma_multiply(0.85));
    painter.rect_stroke(
        rect,
        4.0,
        egui::Stroke::new(1.0, Tokens::control_border()),
        egui::StrokeKind::Inside,
    );
    let mut pos = rect.min + egui::vec2(6.0, 4.0);
    for line in lines {
        let height = line.size().y;
        painter.galley(pos, line, color);
        pos.y += height + 2.0;
    }
}

/// The bar's buttons: each one opens an existing command, none carries
/// new behaviour.
fn actions(app: &mut App, ui: &mut Ui) {
    let group = ui
        .add_enabled(
            app.can_group(),
            Ib::with_text("ui.selection_group", tr("ui.selection_group")).small(),
        )
        .rich_tip(tr("ui.selection_group"));
    if group.clicked() {
        app.group_selection();
    }

    let align = ui
        .add_enabled(
            app.selection.len() >= 2,
            Ib::with_text("ui.selection_align", tr("ui.selection_align")).small(),
        )
        .rich_tip(tr("ui.selection_align"));
    egui::Popup::menu(&align)
        .id(Id::new("selection_align_menu"))
        .show(|ui| {
            for (key, a) in ALIGNMENTS {
                if ui.button(tr(key)).clicked() {
                    let to = app.align_to;
                    app.align_with(a, to);
                    ui.close();
                }
            }
        });

    let delete = ui
        .add_enabled(
            app.can_delete(),
            Ib::with_text("ui.selection_delete", tr("ui.selection_delete")).small(),
        )
        .rich_tip(tr("ui.selection_delete"));
    if delete.clicked() {
        // As Object > Delete (the toolbar's own Delete button): one
        // command, one undo brings it back.
        app.delete_command();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Pos2, Rect, Vec2};
    use tracedraw_core::ShapeId;
    use tracedraw_core::{geometry::Rect as PRect, ShapeKind};

    /// Run one frame of the bar over `canvas` and collect the texts it
    /// drew with their centres (the render-test way).
    fn frame(app: &mut App, ctx: &egui::Context, canvas: Rect) -> Vec<(String, egui::Pos2)> {
        frame_with_events(app, ctx, canvas, Vec::new())
    }

    fn frame_with_events(
        app: &mut App,
        ctx: &egui::Context,
        canvas: Rect,
        events: Vec<egui::Event>,
    ) -> Vec<(String, egui::Pos2)> {
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1200.0, 800.0))),
                events,
                ..Default::default()
            },
            |ui| show(app, ui, canvas),
        );
        out.textures_delta.clear();
        out.shapes
            .into_iter()
            .filter_map(|s| match s.shape {
                egui::Shape::Text(text) => Some((
                    text.galley.text().to_owned(),
                    text.pos + text.galley.rect.center().to_vec2(),
                )),
                _ => None,
            })
            .collect()
    }

    /// Press and release the primary button on the control whose text is
    /// `text`.
    fn click(app: &mut App, ctx: &egui::Context, canvas: Rect, text: &str) {
        let _ = frame(app, ctx, canvas);
        let labels = frame(app, ctx, canvas);
        let at = labels
            .iter()
            .find(|(t, _)| t == text)
            .expect("the control's label")
            .1;
        click_at(app, ctx, canvas, at);
    }

    fn click_at(app: &mut App, ctx: &egui::Context, canvas: Rect, at: Pos2) {
        for pressed in [true, false] {
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1200.0, 800.0))),
                    events: vec![
                        egui::Event::PointerMoved(at),
                        egui::Event::PointerButton {
                            pos: at,
                            button: egui::PointerButton::Primary,
                            pressed,
                            modifiers: egui::Modifiers::NONE,
                        },
                    ],
                    ..Default::default()
                },
                |ui| show(app, ui, canvas),
            );
            out.textures_delta.clear();
        }
    }

    fn rect(app: &mut App, x: f32) -> ShapeId {
        app.new_shape(ShapeKind::Rect {
            rect: PRect::new(x as f64, 10.0, x as f64 + 20.0, 30.0),
            radius: 0.0,
            corners: None,
        })
        .expect("a rectangle")
    }

    /// The details follow the selection and can be hidden for this drawing.
    #[test]
    fn selection_details_follow_objects_and_can_be_hidden() {
        let mut app = App::headless();
        let ctx = crate::theme::ui_context();
        let canvas = Rect::from_min_size(Pos2::ZERO, Vec2::new(800., 600.));
        let a = rect(&mut app, 0.);
        let b = rect(&mut app, 60.);
        app.select(vec![a]);
        let _ = frame(&mut app, &ctx, canvas);
        let single = frame(&mut app, &ctx, canvas);
        assert!(single
            .iter()
            .any(|(s, _)| s.contains(&tr("toolbar.rotation_angle"))));
        app.select(vec![a, b]);
        let details = crate::ui::status::object_details(&app);
        let multi = frame(&mut app, &ctx, canvas);
        assert!(multi.iter().any(|(s, _)| s == &details));
        ctx.data_mut(|d| d.insert_temp(area_id().with((app.engine.instance(), "details")), true));
        assert!(!frame(&mut app, &ctx, canvas)
            .iter()
            .any(|(s, _)| s == &details));
    }

    #[test]
    fn the_overlay_and_tip_follow_a_docker_pick_while_text_editing_continues() {
        use crate::ui::{objects_docker, status, tips};
        use egui::Event;

        crate::i18n::with_thread_language("en", || {
            let mut app = App::headless();
            let shape = rect(&mut app, 0.);
            let layer = app.doc().shape(shape).unwrap().0.name.clone();
            let expected = trf(
                "status.object_on_layer",
                &[("k", &tr("kind.rectangle")), ("l", &layer)],
            );
            app.select(vec![shape]);
            app.settings.status_area = true;
            let with_area = status::object_info(&app);
            assert_ne!(with_area, expected);
            app.settings.status_area = false;
            app.set_tool(crate::tools::Tool::Text);
            app.start_text(tracedraw_core::geometry::Point::new(60., 40.), None);
            app.text_insert("Sample");
            let text = app.text_edit.as_ref().unwrap().shape;
            let editing = tr("status.editing_text");
            let ctx = crate::theme::ui_context();
            let canvas = Rect::from_min_size(Pos2::ZERO, Vec2::new(800., 600.));
            let _ = frame(&mut app, &ctx, canvas);
            assert!(frame(&mut app, &ctx, canvas)
                .iter()
                .any(|(s, _)| s == &editing));

            // Click the rectangle in the Objects docker without leaving the text tool.
            let dock = crate::theme::ui_context();
            let mut draw = |events| {
                let input = egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(400., 800.))),
                    events,
                    ..Default::default()
                };
                let mut out = dock.run_ui(input, |ui| objects_docker::objects_docker(&mut app, ui));
                out.textures_delta.clear();
            };
            draw(Vec::new());
            draw(Vec::new());
            let pos = dock
                .data(|d| d.get_temp::<Vec<(ShapeId, Rect)>>(Id::new("objects_rows_drawn")))
                .and_then(|rows| rows.into_iter().find(|(id, _)| *id == shape))
                .expect("rectangle row")
                .1
                .center();
            draw(vec![Event::PointerMoved(pos)]);
            for pressed in [true, false] {
                draw(vec![Event::PointerButton {
                    pos,
                    pressed,
                    button: egui::PointerButton::Primary,
                    modifiers: egui::Modifiers::NONE,
                }]);
            }
            assert_eq!(app.selection, vec![shape]);
            assert_eq!(app.text_edit.as_ref().unwrap().shape, text);
            assert_eq!(status::object_info(&app), editing);
            let labels = frame(&mut app, &ctx, canvas);
            assert!(labels.iter().any(|(s, _)| s == &expected));
            assert!(!labels.iter().any(|(s, _)| s == &editing));

            let count = trf("ui.selection_objects", &[("n", "1")]);
            let at = labels.iter().find(|(s, _)| s == &count).unwrap().1;
            ctx.all_styles_mut(|style| {
                style.interaction.tooltip_delay = 0.;
                style.interaction.show_tooltips_only_when_still = false;
            });
            tips::start_recording();
            let _ = frame_with_events(&mut app, &ctx, canvas, vec![Event::PointerMoved(at)]);
            let _ = frame(&mut app, &ctx, canvas);
            let tip = format!("{}\n{expected}", tr("status.object_information"));
            assert!(tips::recorded().contains(&tip));

            app.settings.status_area = true;
            assert_eq!(status::selection_info(&app), with_area);
            app.settings.status_area = false;
            app.select(vec![shape, text]);
            let both = trf("status.n_selected_on_layer", &[("n", "2"), ("l", &layer)]);
            assert_eq!(status::selection_info(&app), both);
            app.select(vec![text]);
            assert_eq!(status::selection_info(&app), editing);
            assert_eq!(app.edit_text(), "Sample");
        });
    }

    #[test]
    fn the_summary_distinguishes_layers_with_the_same_name() {
        use crate::ui::objects_docker;

        crate::i18n::with_thread_language("en", || {
            let mut app = App::headless();
            app.settings.status_area = false;
            let ctx = crate::theme::ui_context();
            let canvas = Rect::from_min_size(Pos2::ZERO, Vec2::new(800., 600.));
            let a = rect(&mut app, 0.);
            let b = rect(&mut app, 60.);
            let name = app.doc().shape(a).unwrap().0.name.clone();
            let one = trf("status.n_selected_on_layer", &[("n", "2"), ("l", &name)]);
            let multiple = trf("status.n_selected_on_layers", &[("n", "2")]);
            app.select(vec![a, b]);
            let _ = frame(&mut app, &ctx, canvas);
            assert!(frame(&mut app, &ctx, canvas)
                .iter()
                .any(|(s, _)| s == &one));

            objects_docker::new_layer(&mut app);
            let layer = app.picked_layer.unwrap();
            app.run(tracedraw_core::Command::RenameLayer { layer, name });
            objects_docker::move_to_layer(&mut app, &[b], layer);
            let first = app.doc().shape(a).unwrap().0;
            let second = app.doc().shape(b).unwrap().0;
            assert_ne!(first.id, second.id);
            assert_eq!(first.name, second.name);
            app.select(vec![a, b]);
            let labels = frame(&mut app, &ctx, canvas);
            assert!(labels.iter().any(|(s, _)| s == &multiple));
            assert!(!labels.iter().any(|(s, _)| s == &one));
        });
    }

    #[test]
    fn the_details_follow_a_move_until_release_and_a_resize_until_escape() {
        use crate::app::{Drag, Handle};
        use tracedraw_core::geometry::{Point, Vec2 as Delta};

        let mut app = App::headless();
        let ctx = crate::theme::ui_context();
        let canvas = Rect::from_min_size(Pos2::ZERO, Vec2::new(800., 600.));
        let a = rect(&mut app, 10.);
        let b = rect(&mut app, 60.);
        app.select(vec![a, b]);
        let shown = |app: &mut App, bounds| {
            let expected = crate::ui::status::object_details_at(app, bounds);
            assert!(frame(app, &ctx, canvas).iter().any(|(t, _)| t == &expected));
        };
        let _ = frame(&mut app, &ctx, canvas);
        let before = app.selection_bounds().unwrap();
        let delta = Delta::new(12., 7.);
        app.start_move(before.center());
        let Drag::Move { total, .. } = &mut app.drag else {
            panic!("expected a selection move");
        };
        *total = delta;
        shown(&mut app, before + delta);
        assert_eq!(app.selection_bounds(), Some(before));
        app.end_drag();
        assert!(!app.transforming());
        shown(&mut app, before + delta);

        app.select(vec![a]);
        let bounds = app.selection_bounds().unwrap();
        let anchor = Point::new(bounds.x0, bounds.y0);
        let corner = anchor + Delta::new(2. * bounds.width(), 2. * bounds.height());
        app.drag = Drag::Scale {
            handle: Handle::NE,
            anchor,
            start_bounds: bounds,
            current: corner,
            grab: Delta::ZERO,
            mods: Default::default(),
            snapped: (false, false),
            flat: (false, false),
            start_geometry: None,
            frame: None,
        };
        shown(&mut app, PRect::from_points(anchor, corner));
        assert_eq!(app.selection_bounds(), Some(bounds));
        let input = egui::RawInput {
            events: vec![egui::Event::Key {
                key: egui::Key::Escape,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
            ..Default::default()
        };
        let mut out = ctx.run_ui(input, |ui| app.keyboard(ui.ctx()));
        out.textures_delta.clear();
        assert!(!app.transforming());
        shown(&mut app, bounds);
        assert_eq!(app.selection, vec![a]);
    }

    #[test]
    fn the_bar_can_fold_close_and_reopen_the_information() {
        let mut app = App::headless();
        let ctx = crate::theme::ui_context();
        let canvas = Rect::from_min_size(Pos2::ZERO, Vec2::new(800.0, 600.0));
        let a = rect(&mut app, 0.0);
        app.select(vec![a]);
        let details = crate::ui::status::object_details(&app);
        let shown = |app: &mut App| frame(app, &ctx, canvas).iter().any(|(t, _)| t == &details);
        let _ = frame(&mut app, &ctx, canvas);
        assert!(shown(&mut app));
        let toggle = area_id()
            .with((app.engine.instance(), "details"))
            .with("expanded");
        for expanded in [false, true] {
            // Between frames read_response can still see the area's sizing
            // pass. Use the same finished layout as the next hit test.
            let at = ctx
                .viewport(|v| v.prev_pass.widgets.get(toggle).map(|w| w.rect.center()))
                .expect("the fold button");
            click_at(&mut app, &ctx, canvas, at);
            assert_eq!(shown(&mut app), expanded);
        }
        click(&mut app, &ctx, canvas, "\u{00D7}");
        assert!(!shown(&mut app));
        click(
            &mut app,
            &ctx,
            canvas,
            &trf("ui.selection_objects", &[("n", "1")]),
        );
        assert!(shown(&mut app));
        assert_eq!(app.selection, vec![a]);
    }

    #[test]
    fn the_drawing_receives_clicks_and_drags_through_the_details() {
        use egui::{Event, PointerButton};

        let mut app = App::headless();
        let ctx = crate::theme::ui_context();
        let canvas = Rect::from_min_size(Pos2::ZERO, Vec2::new(800.0, 600.0));
        let a = rect(&mut app, 0.0);
        app.select(vec![a]);
        let _ = frame(&mut app, &ctx, canvas);
        let details = crate::ui::status::object_details(&app);
        let at = frame(&mut app, &ctx, canvas)
            .into_iter()
            .find(|(text, _)| text == &details)
            .expect("the selection's measurements")
            .1;
        let mut draw = |events| {
            let mut hit = (false, false);
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(canvas),
                    events,
                    ..Default::default()
                },
                |ui| {
                    let response = ui.allocate_rect(canvas, egui::Sense::click_and_drag());
                    hit = (response.clicked(), response.dragged());
                    show(&mut app, ui, canvas);
                },
            );
            out.textures_delta.clear();
            hit
        };
        let button = |pos, pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        draw(vec![]);
        draw(vec![Event::PointerMoved(at), button(at, true)]);
        assert!(draw(vec![button(at, false)]).0, "click on the text");
        let margin = Pos2::new(canvas.left() + 10.0, at.y);
        draw(vec![Event::PointerMoved(margin), button(margin, true)]);
        assert!(draw(vec![Event::PointerMoved(at)]).1, "drag from the margin");
        draw(vec![button(at, false)]);
    }

    /// The bar shows the count and the actions with a selection, and
    /// draws nothing at all without one.
    #[test]
    fn the_bar_shows_with_a_selection_and_hides_without_one() {
        crate::i18n::set_language("en");
        let ctx = crate::theme::ui_context();
        let canvas = Rect::from_min_size(Pos2::ZERO, Vec2::new(800.0, 600.0));
        let mut app = App::headless();
        assert!(
            frame(&mut app, &ctx, canvas).is_empty(),
            "hidden without a selection"
        );
        let a = rect(&mut app, 0.0);
        let b = rect(&mut app, 40.0);
        app.select(vec![a, b]);
        // A new Area measures its contents before it paints them.
        let _ = frame(&mut app, &ctx, canvas);
        let labels = frame(&mut app, &ctx, canvas);
        assert!(labels
            .iter()
            .any(|(t, _)| t == &trf("ui.selection_objects", &[("n", "2")])));
        for key in [
            "ui.selection_group",
            "ui.selection_align",
            "ui.selection_delete",
        ] {
            assert!(labels.iter().any(|(t, _)| t == &tr(key)), "{key}");
        }
    }

    /// On a narrow drawing the bar keeps only the count, so the actions
    /// never squeeze it.
    #[test]
    fn a_narrow_canvas_keeps_only_the_count() {
        crate::i18n::set_language("en");
        let ctx = crate::theme::ui_context();
        let canvas = Rect::from_min_size(Pos2::ZERO, Vec2::new(200.0, 600.0));
        let mut app = App::headless();
        let a = rect(&mut app, 0.0);
        let b = rect(&mut app, 40.0);
        app.select(vec![a, b]);
        let _ = frame(&mut app, &ctx, canvas);
        let labels = frame(&mut app, &ctx, canvas);
        assert!(labels
            .iter()
            .any(|(t, _)| t == &trf("ui.selection_objects", &[("n", "2")])));
        for key in [
            "ui.selection_group",
            "ui.selection_align",
            "ui.selection_delete",
        ] {
            assert!(!labels.iter().any(|(t, _)| t == &tr(key)), "{key}");
        }
    }

    /// The bar's buttons open the existing commands: the align entry runs
    /// an align command, Group folds the selection into one group and
    /// Delete removes it, coming back with one undo.
    #[test]
    fn the_bar_buttons_run_the_existing_commands() {
        crate::i18n::set_language("en");
        let ctx = crate::theme::ui_context();
        let canvas = Rect::from_min_size(Pos2::ZERO, Vec2::new(800.0, 600.0));
        let mut app = App::headless();
        let a = rect(&mut app, 0.0);
        let b = rect(&mut app, 40.0);
        app.select(vec![a, b]);

        // The align button opens the object menu's alignment entries, and
        // one of them runs the align command.
        click(&mut app, &ctx, canvas, &tr("ui.selection_align"));
        let before = app.engine.revision();
        click(&mut app, &ctx, canvas, &tr("menu.object.align_left"));
        assert_ne!(app.engine.revision(), before, "the align entry ran");
        assert_eq!(app.selection.len(), 2, "aligning keeps the selection");

        // Group folds the two into one selected group.
        click(&mut app, &ctx, canvas, &tr("ui.selection_group"));
        assert_eq!(app.selection.len(), 1, "two objects became one group");
        let group = app.selection[0];

        // Delete removes it, the usual undoable way.
        click(&mut app, &ctx, canvas, &tr("ui.selection_delete"));
        assert!(app.selection.is_empty());
        assert!(app.doc().find_shape(group).is_none(), "the group is gone");
        app.undo();
        assert!(
            app.doc().find_shape(group).is_some(),
            "one undo brings the group back"
        );
    }
}
