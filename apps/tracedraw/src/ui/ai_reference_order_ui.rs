//! The order of the reference pictures of Create image, in the panel
//! (#174).
//!
//! The reference pictures stand in a row, and the user can change that
//! order: a picture can be dragged to another place, or moved one
//! place earlier or later with the two small buttons under it.
//!
//! The rules of the order are in `ai_reference_order.rs`; the state is
//! in `ai_image.rs`. This file only draws the row of pictures and tells
//! the app what the user did. It is a separate file, so that the
//! docker (`ui/ai_generate_docker.rs`) need not be touched for it.
//!
//! How the panel uses it:
//!
//! ```ignore
//! // Inside `reference_materials`, where the thumbnails are drawn:
//! let refs = app.ai_image.references.clone();
//! let textures: Vec<Option<egui::TextureHandle>> =
//!     refs.iter().map(|r| texture(ui.ctx(), &r.png)).collect();
//! crate::ui::ai_reference_order_ui::reference_row(app, ui, &refs, &textures);
//! ```
//!
//! What the panel has to do:
//!
//! 1. Draw the row with [`reference_row`] in place of the plain
//!    `horizontal_wrapped` loop of the thumbnails. The row takes the
//!    pictures and their textures (the `texture` helper of the docker
//!    makes them); a picture without a texture is left out, as it is
//!    today.
//! 2. Nothing else: the order is changed by the app, never by the
//!    panel.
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
use crate::ui::btn_icons::Ib;
use crate::ui::tips::RichTip;
use egui::{Pos2, Sense, Ui, Vec2};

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

/// The row of reference pictures, with the buttons that change their
/// order and take one away.
///
/// The pictures are drawn in the order they are given; the panel draws
/// them today in a row of thumbnails, and this draws the same row with
/// the remove cross and the two order buttons under each picture, and a
/// drag on each picture.
///
/// `textures` holds the texture of every picture, in the same order; a
/// picture whose texture is missing is left out, as the panel leaves it
/// out today.
///
/// A picture that is dragged onto another one moves there: the app is
/// told through [`App::ai_move_reference`], so the picture the service
/// takes as the example stays in step with the row.
#[allow(dead_code)]
pub fn reference_row(
    app: &mut App,
    ui: &mut Ui,
    pictures: &[crate::ai_image::SourceImage],
    textures: &[Option<egui::TextureHandle>],
) {
    let count = pictures.len();
    let (latest, down, released) = ui.input(|i| {
        (
            i.pointer.latest_pos(),
            i.pointer.primary_down(),
            i.pointer.primary_released(),
        )
    });
    let cancelled = ui.input(|i| i.key_pressed(egui::Key::Escape));
    let dragging = ui.ctx().data(|d| d.get_temp::<Drag>(egui::Id::new(DRAG)));
    // The place the pointer was last seen, for the frame it is gone.
    let last_pos = ui
        .ctx()
        .data(|d| d.get_temp::<Pos2>(egui::Id::new(DRAG_POS)));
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
        for (i, _) in pictures.iter().enumerate() {
            let Some(Some(tex)) = textures.get(i) else {
                continue;
            };
            let sz = tex.size_vec2();
            let scale = 46.0 / sz.x.max(sz.y).max(1.0);
            ui.vertical(|ui| {
                let response = ui.add(
                    egui::Image::new((tex.id(), sz * scale)).sense(Sense::click_and_drag()),
                );
                // A picture the user takes hold of.
                if response.drag_started() {
                    ui.ctx()
                        .data_mut(|d| d.insert_temp(egui::Id::new(DRAG), Drag { from: i }));
                }
                // The picture the pointer is over.
                let over = pointer.is_some_and(|p| response.rect.contains(p));
                if over && dragging.is_some() {
                    // The picture under the pointer is told from the
                    // others while a picture is dragged.
                    target = Some(i);
                    ui.painter().rect_stroke(
                        response.rect.shrink(1.0),
                        2.0,
                        egui::Stroke::new(2.0, Tokens::accent()),
                        egui::epaint::StrokeKind::Inside,
                    );
                }
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing = Vec2::new(2.0, 0.0);
                    let cross = ui
                        .add(crate::ui::btn_icons::Ib::with_text("aigen.remove_reference", "").small())
                        .rich_tip(tr("aigen.remove_reference"));
                    if cross.clicked() {
                        remove = Some(i);
                    }
                    if let Some(earlier) = order_buttons(ui, i, count) {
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
            ui.ctx()
                .data_mut(|d| d.insert_temp(egui::Id::new(DRAG_POS), p));
        }
        if !down || released || cancelled {
            ui.ctx().data_mut(|d| {
                d.remove::<Drag>(egui::Id::new(DRAG));
                d.remove::<Pos2>(egui::Id::new(DRAG_POS));
            });
            if released && !cancelled {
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
            Ib::with_text("aigen.ref_up", "").small(),
        )
        .rich_tip_always(tr("docker.move_up"));
    if earlier.clicked() {
        pressed = Some(true);
    }
    let later = ui
        .add_enabled(
            index + 1 < count,
            Ib::with_text("aigen.ref_down", "").small(),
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
