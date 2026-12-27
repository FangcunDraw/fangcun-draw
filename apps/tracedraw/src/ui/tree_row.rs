//! Bound only the painting of a row. The document depth and drop target
//! stay intact, including for trees deeper than the overview model.
use super::{INDENT, Tokens};
use crate::layer_tree::RowKind;
use egui::{Rect, Stroke, StrokeKind, Ui, vec2};

pub(super) struct Layout {
    pub indent: f32,
    pub size: f32,
}

pub(super) fn layout(width: f32, end: f32, depth: usize, thumb: f32) -> Layout {
    let room = (width - end - 16. - 7. - 34.).max(0.);
    let size = thumb.min((room - 9.).max(8.));
    let indent = (3. + depth as f32 * INDENT).min((room - size).max(2.));
    Layout { indent, size }
}

/// Containers keep the interactive disclosure triangle. A leaf gets its
/// own glyph even if the thumbnail is a nearly empty or white object.
pub(super) fn kind_mark(ui: &Ui, kind: RowKind, rect: Rect, opens: bool) {
    if opens {
        return;
    }
    let p = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
    let ink = Tokens::text_dim();
    let r = rect.shrink(2.);
    let pen = Stroke::new(1.2, ink);
    match kind {
        RowKind::Text => {
            p.line_segment([r.left_top(), r.right_top()], pen);
            p.line_segment([r.center_top(), r.center_bottom()], pen);
            p.line_segment(
                [
                    r.center_bottom() - vec2(2., 0.),
                    r.center_bottom() + vec2(2., 0.),
                ],
                pen,
            );
        }
        RowKind::Image => {
            p.rect_stroke(r, 1., pen, StrokeKind::Inside);
            p.circle_filled(r.left_top() + vec2(3., 3.), 1., ink);
            p.line_segment([r.left_bottom() + vec2(1., -1.), r.center()], pen);
            p.line_segment([r.center(), r.right_bottom() - vec2(1., 1.)], pen);
        }
        RowKind::ClipFrame | RowKind::Group | RowKind::Layer => {
            p.rect_stroke(r, 2., pen, StrokeKind::Inside);
            p.rect_stroke(r.shrink(3.), 0., pen, StrokeKind::Inside);
        }
        RowKind::Shape => {
            p.rect_stroke(r, 1., pen, StrokeKind::Inside);
        }
    }
}

#[test]
fn deep_rows_leave_names_and_toggle_buttons_room() {
    for w in [156., 180., 220., 340., 560.] {
        for end in [48., 70.] {
            for depth in [2, 3, 32, 1000] {
                let row = layout(w, end, depth, 64.);
                assert!(row.indent + 16. + row.size + 7. + 34. <= w - end);
            }
        }
    }
}
