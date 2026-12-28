//! Consistent overflow cues for vertical panel lists.
use crate::theme::Tokens;
use egui::{ScrollArea, Ui, scroll_area::ScrollAreaOutput};

pub(super) trait PanelScroll {
    fn show_panel<R>(self, ui: &mut Ui, body: impl FnOnce(&mut Ui) -> R) -> ScrollAreaOutput<R>;
}

impl PanelScroll for ScrollArea {
    fn show_panel<R>(self, ui: &mut Ui, body: impl FnOnce(&mut Ui) -> R) -> ScrollAreaOutput<R> {
        let saved = ui.spacing().scroll;
        let style = &mut ui.spacing_mut().scroll;
        style.floating_width = 3.;
        style.handle_min_length = 18.;
        let output = self.show(ui, body);
        ui.spacing_mut().scroll = saved;
        let rect = output.inner_rect;
        if rect.is_positive() && ui.is_rect_visible(rect) {
            let y = output.state.offset.y;
            let rest = output.content_size.y - rect.height() - y;
            let painter = ui.painter().with_clip_rect(rect);
            for (hidden, edge, sign) in [(y, rect.top(), 1.), (rest, rect.bottom(), -1.)] {
                if hidden > 0.5 {
                    let ink = Tokens::text();
                    for (i, alpha) in [0.18, 0.1, 0.05].into_iter().enumerate() {
                        let at = edge + sign * (i as f32 + 0.5);
                        painter.hline(rect.x_range(), at, (1., ink.gamma_multiply(alpha)));
                    }
                }
            }
        }
        output
    }
}

#[test]
fn scroll_edges_track_visible_content_and_restore_style() {
    for (height, offset, edges) in [(30., 0., 0), (300., 0., 1), (300., 90., 2), (300., 220., 1)] {
        let ctx = crate::theme::ui_context();
        let mut out = ctx.run_ui(Default::default(), |ui| {
            ui.set_width(180.);
            let before = ui.spacing().scroll;
            ScrollArea::vertical()
                .max_height(80.)
                .vertical_scroll_offset(offset)
                .show_panel(ui, |ui| {
                    ui.allocate_space(egui::vec2(120., height));
                });
            assert_eq!(ui.spacing().scroll, before);
        });
        out.textures_delta.clear();
        let lines = out
            .shapes
            .iter()
            .filter(|s| matches!(&s.shape, egui::Shape::LineSegment { .. }))
            .count();
        assert_eq!(lines, 3 * edges, "height {height}, offset {offset}");
    }
}
