//! The selection summary bar (E153, issue #469).
//!
//! With objects selected, a small bar floats over the bottom left of the
//! drawing: how many objects are selected and the common actions (group,
//! align, delete). The actions only open the existing commands
//! (`App::group_selection`, `App::align_with` with the align docker's own
//! reference setting, `App::delete_command`, the toolbar's Delete);
//! delete follows the object menu's behaviour and comes back with one
//! undo. With nothing selected the bar is not drawn at all, and on a
//! narrow drawing only the count stays.

use crate::app::App;
use crate::i18n::{tr, trf};
use crate::ops::Align;
use crate::ui::btn_icons::Ib;
use crate::ui::tips::RichTip;
use egui::{Align2, Id, Order, Pos2, Ui};

/// The bar keeps its buttons from this drawing width up; below it, only
/// the count stays.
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
    egui::Area::new(area_id())
        .order(Order::Middle)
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
                    if !hidden && canvas.height() >= 200.0 && canvas.width() >= 180.0 {
                        ui.vertical(|ui| {
                            ui.set_width((canvas.width() - 36.).min(280.));
                            ui.horizontal(|ui| {
                                if ui
                                    .add(Ib::new("dialog.close").small())
                                    .rich_tip(tr("dialog.close"))
                                    .clicked()
                                {
                                    hidden = true;
                                }
                                egui::CollapsingHeader::new(tr("status.object_information"))
                                    .id_salt(state.with("expanded"))
                                    .default_open(canvas.width() >= BUTTONS_FROM_WIDTH)
                                    .show(ui, |ui| {
                                        let info = super::status::object_info(app);
                                        ui.add(egui::Label::new(info.as_str()).truncate())
                                            .on_hover_text(info);
                                        ui.add(
                                            egui::Label::new(super::status::object_details(app))
                                                .wrap(),
                                        );
                                        if n == 1 {
                                            ui.add(
                                                egui::Label::new(format!(
                                                    "{} {:.2}°",
                                                    tr("toolbar.rotation_angle"),
                                                    super::propbar::selection_angle(app)
                                                ))
                                                .wrap(),
                                            );
                                        }
                                    });
                            });
                        });
                    }
                    let mut bar = |ui: &mut Ui, app: &mut App, canvas: egui::Rect| {
                        ui.horizontal(|ui| {
                            if ui
                                .add(
                                    egui::Label::new(
                                        egui::RichText::new(&count)
                                            .size(12.0)
                                            .color(crate::theme::Tokens::text()),
                                    )
                                    .sense(egui::Sense::click()),
                                )
                                .rich_tip(tr("status.object_information"))
                                .clicked()
                            {
                                hidden = !hidden;
                            }
                            if canvas.width() >= BUTTONS_FROM_WIDTH {
                                ui.separator();
                                actions(app, ui);
                            }
                        });
                    };
                    bar(ui, app, canvas);
                    ui.data_mut(|data| data.insert_temp(state, hidden));
                });
        });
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
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1200.0, 800.0))),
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

    /// The bar shows the count and the actions with a selection, and
    /// draws nothing at all without one.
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
