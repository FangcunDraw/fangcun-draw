//! The order of the reference pictures of Create image, in the panel
//! (#174).
//!
//! The reference pictures stand in a row, and the user can change that
//! order: a picture can be dragged to another place, or moved one
//! place earlier or later with the two small buttons under it.
//!
//! The rules of the order are in `ai_reference_order.rs`; the state is
//! in `ai_image.rs`. This file only draws the row of pictures and tells
//! the app what the user did. The docker passes texture handles so the
//! full pictures need not be copied each frame.
//!
//! How the order is changed:
//!
//! - a picture is dragged onto another one: `app.ai_move_reference(from, to)`;
//! - the earlier button: `app.ai_move_reference_up(index)`;
//! - the later button: `app.ai_move_reference_down(index)`.
//!
//! See docs/fangcun/e04-reference-order.md.

use crate::app::App;
use crate::i18n::tr;
use crate::theme::Tokens;
use crate::ui::btn_icons::{with_icons_only, Ib};
use crate::ui::tips::RichTip;
use egui::{Pos2, Rect, Sense, Ui, Vec2};

/// The picture being dragged, and the place it came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Drag {
    /// The place the picture was taken from.
    from: usize,
}

/// The name the drag is kept under, so it is found again in the next
/// frame.
const DRAG: &str = "aigen_reference_drag";
/// The name the last place of the pointer is kept under: on a touch
/// screen the pointer is gone in the frame it is let go, and the place
/// it was last seen is then the place it was dropped on.
const DRAG_POS: &str = "aigen_reference_drag_pos";

/// Only adjacent thumbnails with a shared vertical span have a gap.
/// A wrapped row must not create a target across the previous row.
fn insertion_gap(a: Rect, b: Rect) -> Option<Rect> {
    let (left, right) = if a.left() < b.left() { (a, b) } else { (b, a) };
    let gap = Rect::from_min_max(
        Pos2::new(left.right(), left.top().max(right.top())),
        Pos2::new(right.left(), left.bottom().min(right.bottom())),
    );
    gap.is_positive().then_some(gap)
}

/// The row of reference pictures, with the buttons that change their
/// order and take one away.
///
/// A missing texture keeps its place and its remove button.
///
/// A picture that is dragged onto another one moves there: the app is
/// told through [`App::ai_move_reference`], so the picture the service
/// takes as the example stays in step with the row.
pub fn reference_row(
    app: &mut App,
    ui: &mut Ui,
    textures: &[Option<egui::TextureHandle>],
) {
    let count = textures.len();
    let drag_id = ui.make_persistent_id((DRAG, app.engine.instance()));
    let pos_id = drag_id.with(DRAG_POS);
    let (latest, down, released) = ui.input(|i| {
        (
            i.pointer.interact_pos(),
            i.pointer.primary_down(),
            i.pointer.primary_released(),
        )
    });
    let cancelled = !ui.is_enabled() || ui.input(|i| i.key_pressed(egui::Key::Escape));
    let mut dragging = ui.ctx().data(|d| d.get_temp::<Drag>(drag_id));
    let mut source_released = false;
    // The place the pointer was last seen, for the frame it is gone.
    let last_pos = ui.ctx().data(|d| d.get_temp::<Pos2>(pos_id));
    let pointer = latest.or(last_pos);
    // The place a dragged picture would land on.
    let mut target: Option<usize> = None;
    // The picture that is taken out of the row.
    let mut remove: Option<usize> = None;
    // The place the earlier or the later button was pressed: true is
    // one place earlier, false one place later.
    let mut step: Option<(usize, bool)> = None;

    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = Vec2::new(6.0, 4.0);
        // Reserve the button row before placing each thumbnail so the
        // whole group wraps together in a narrow panel.
        let width = 3.0 * (14.0 + 2.0 * ui.spacing().button_padding.x) + 4.0;
        let height = 46.0 + ui.spacing().item_spacing.y + ui.spacing().interact_size.y;
        let mut previous = None;
        for (i, tex) in textures.iter().enumerate() {
            let layout = egui::Layout::top_down(egui::Align::Min);
            ui.allocate_ui_with_layout(Vec2::new(width, height), layout, |ui| {
                let response = if let Some(tex) = tex {
                    let sz = tex.size_vec2();
                    let scale = 46.0 / sz.x.max(sz.y).max(1.0);
                    ui.add(egui::Image::new((tex.id(), sz * scale)).sense(Sense::click_and_drag()))
                } else {
                    let (rect, response) = ui.allocate_exact_size(Vec2::splat(46.0), Sense::hover());
                    ui.painter().rect_stroke(
                        rect, 2.0, egui::Stroke::new(1.0, Tokens::border()),
                        egui::epaint::StrokeKind::Inside,
                    );
                    response.on_hover_text(tr("aiimg.unreadable_image"))
                };
                // A picture the user takes hold of.
                if response.drag_started_by(egui::PointerButton::Primary) {
                    let drag = Drag { from: i };
                    dragging = Some(drag);
                    ui.ctx().data_mut(|d| d.insert_temp(drag_id, drag));
                    // A backwards drag can start over a gap already drawn this frame.
                    ui.ctx().request_repaint();
                }
                if response.drag_stopped_by(egui::PointerButton::Primary) {
                    source_released = dragging == Some(Drag { from: i });
                }
                let inside = pointer.filter(|p| !cancelled && ui.clip_rect().contains(*p));
                if let (Some(drag), Some(p)) = (dragging, inside) {
                    let marker = egui::Stroke::new(2.0, Tokens::accent());
                    if response.rect.contains(p) {
                        target = Some(i);
                        ui.painter().rect_stroke(
                            response.rect.shrink(1.0), 2.0, marker, egui::epaint::StrokeKind::Inside,
                        );
                    } else if let Some(gap) = previous
                        .and_then(|rect| insertion_gap(rect, response.rect))
                        .filter(|gap| target.is_none() && gap.contains(p))
                    {
                        // Removing an earlier picture shifts this gap one place left.
                        target = Some(if drag.from < i { i - 1 } else { i });
                        ui.painter().line_segment([gap.center_top(), gap.center_bottom()], marker);
                    }
                }
                previous = Some(response.rect);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing = Vec2::new(2.0, 0.0);
                    let cross = ui
                        .add(Ib::with_text("aigen.remove_reference", "").small())
                        .rich_tip(tr("aigen.remove_reference"));
                    if cross.clicked() {
                        remove = Some(i);
                    }
                    if let Some(earlier) = with_icons_only(true, || order_buttons(ui, i, count)) {
                        step = Some((i, earlier));
                    }
                });
            });
        }
    });

    // The drag ends here: the picture goes to the place it was let go
    // on.
    if dragging.is_some() {
        if let Some(p) = latest {
            ui.ctx().data_mut(|d| d.insert_temp(pos_id, p));
        }
        if !down || released || cancelled {
            ui.ctx().data_mut(|d| {
                d.remove::<Drag>(drag_id);
                d.remove::<Pos2>(pos_id);
            });
            if released && source_released && !cancelled {
                if let (Some(drag), Some(target)) = (dragging, target) {
                    if drag.from != target {
                        app.ai_move_reference(drag.from, target);
                    }
                }
            }
        }
    }
    // The earlier or the later button: the picture goes one place that
    // way. A picture that is taken out of the row does not move.
    if let Some(index) = remove {
        app.ai_remove_reference(index);
    } else if let Some((index, earlier)) = step {
        if earlier {
            app.ai_move_reference_up(index);
        } else {
            app.ai_move_reference_down(index);
        }
    }
}

/// The two small buttons under a reference picture: one place earlier
/// and one place later. A button that cannot go that way is out of
/// reach.
///
/// Some(true) when the earlier button was pressed, Some(false) when
/// the later one was, and None when neither was.
fn order_buttons(ui: &mut Ui, index: usize, count: usize) -> Option<bool> {
    let mut pressed = None;
    // The arrows are pictures of the project's own icons, not signs of
    // the text: the interface font has none of them.
    let earlier = ui
        .add_enabled(
            index > 0,
            Ib::with_text("aigen.ref_up", tr("docker.move_up")).small(),
        )
        .rich_tip_always(tr("docker.move_up"));
    if earlier.clicked() {
        pressed = Some(true);
    }
    let later = ui
        .add_enabled(
            index + 1 < count,
            Ib::with_text("aigen.ref_down", tr("docker.move_down")).small(),
        )
        .rich_tip_always(tr("docker.move_down"));
    if later.clicked() {
        pressed = Some(false);
    }
    pressed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reference_gap_stops_at_the_row_edges() {
        let a = Rect::from_min_size(Pos2::ZERO, Vec2::splat(46.0));
        let b = a.translate(Vec2::new(72., 0.));
        let gap = insertion_gap(a, b).expect("adjacent thumbnails");
        assert!(gap.contains(Pos2::new(60., 20.)));
        assert!(!gap.contains(Pos2::new(60., 53.)));
        assert!(!gap.contains(Pos2::new(120., 20.)));
        assert_eq!(insertion_gap(b, a), Some(gap));
        assert!(insertion_gap(b, a.translate(Vec2::new(0., 72.))).is_none());
    }

    #[test]
    fn a_drag_remembers_the_place_it_started_at() {
        let d = Drag { from: 2 };
        assert_eq!(d.from, 2);
        assert_ne!(d, Drag { from: 1 });
    }

    #[test]
    fn the_drag_is_kept_under_one_name() {
        // The name is what keeps the drag between the frames.
        assert_eq!(egui::Id::new(DRAG), egui::Id::new("aigen_reference_drag"));
        assert_ne!(egui::Id::new(DRAG), egui::Id::new(DRAG_POS));
    }
}
