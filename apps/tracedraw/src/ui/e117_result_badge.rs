//! Result facts stay attached to the picture, even across comparison and sorting.
use crate::ai_image::GenImage;
use crate::design_tokens::{DesignTokens, FontRole};
use crate::i18n::{tr, trf};
use crate::theme::Tokens;
use crate::ui::btn_icons;
use egui::{vec2, FontId, Rect, Ui};
use std::sync::Arc;

pub(super) struct Badge {
    pub(super) rect: Rect,
    pub(super) tip: String,
    lines: Vec<Arc<egui::Galley>>,
}

impl Badge {
    pub(super) fn new(ui: &Ui, card: Rect, picture: &GenImage) -> Self {
        let mut tip = vec![tr("e117.tip_title")];
        let mut title = Vec::new();
        let mut details = Vec::new();
        if let Some(model) = picture
            .meta
            .model
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            let short = model.rsplit('/').find(|s| !s.is_empty()).unwrap_or(model);
            title.push(
                short.chars().take(20).collect::<String>()
                    + if short.chars().count() > 20 {
                        "…"
                    } else {
                        ""
                    },
            );
            tip.push(trf("e117.tip_model", &[("m", model)]));
        }
        if picture.width > 0 && picture.height > 0 {
            let size = trf(
                "e117.size",
                &[
                    ("w", &picture.width.to_string()),
                    ("h", &picture.height.to_string()),
                ],
            );
            tip.push(trf("e117.tip_size", &[("s", &size)]));
            title.push(size);
        }
        for (value, label, full) in [
            (picture.meta.seed, "e117.seed", "e117.tip_seed"),
            (picture.meta.elapsed_ms, "e117.elapsed", "e117.time"),
        ] {
            if let Some(value) = value {
                let value = value.to_string();
                details.push(trf(label, &[("v", &value)]));
                tip.push(trf(full, &[("v", &value)]));
            }
        }
        let font = FontId::proportional(DesignTokens::canonical().font_size(FontRole::Caption));
        let mut lines: Vec<_> = [title, details]
            .into_iter()
            .filter(|row| !row.is_empty())
            .map(|row| {
                ui.painter()
                    .layout_no_wrap(row.join(" · "), font.clone(), Tokens::text())
            })
            .collect();
        let width = lines.iter().map(|line| line.size().x).fold(0., f32::max) + 8.;
        let height = lines.iter().map(|line| line.size().y).sum::<f32>() + 4.;
        // Leave room for the discard button and the action bar.
        let size = if width + 36. > card.width() || height + 8. > card.height() || lines.is_empty()
        {
            lines.clear();
            let side = (card.width().min(card.height()) - 10.).clamp(0., 20.);
            vec2(side, side)
        } else {
            vec2(width, height)
        };
        Self {
            rect: Rect::from_min_size(card.min + vec2(5., 5.), size),
            tip: tip.join(
                "
",
            ),
            lines,
        }
    }

    pub(super) fn paint(&self, ui: &Ui) {
        if self.rect.width() < 12. {
            return;
        }
        let painter = ui.painter();
        painter.rect_filled(self.rect, 4., Tokens::panel());
        if self.lines.is_empty() {
            btn_icons::draw(
                painter,
                self.rect.shrink(2.),
                "font_manager.show_details",
                Tokens::text(),
            );
        }
        let mut pos = self.rect.min + vec2(4., 2.);
        for line in &self.lines {
            painter.galley(pos, line.clone(), Tokens::text());
            pos.y += line.size().y;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ai_image::ResultMeta;

    #[test]
    fn narrow_cards_keep_complete_facts_and_wide_cards_show_both_rows() {
        let ctx = crate::theme::ui_context();
        let mut output = ctx.run_ui(Default::default(), |ui| {
            let mut picture = GenImage {
                png: vec![],
                width: 512,
                height: 384,
                meta: ResultMeta {
                    model: Some("maker/ink".into()),
                    seed: Some(42),
                    elapsed_ms: Some(731),
                },
            };
            for width in [80., 136., 240.] {
                let card = Rect::from_min_size(ui.min_rect().min, vec2(width, width));
                let badge = Badge::new(ui, card, &picture);
                badge.paint(ui);
                assert!(card.contains_rect(badge.rect));
                assert!(badge.rect.right() <= card.right() - 27.);
                assert!(
                    badge.tip.contains("maker/ink")
                        && badge.tip.contains("731")
                        && badge.tip.contains("42")
                );
                if width == 80. {
                    assert!(badge.lines.is_empty());
                }
                if width == 240. {
                    assert_eq!(badge.lines.len(), 2);
                }
            }
            picture.meta = ResultMeta::default();
            let unknown = Badge::new(ui, ui.min_rect(), &picture);
            assert!(!unknown.tip.contains("maker/ink"));
            assert_eq!(unknown.tip.lines().count(), 2);
        });
        assert!(!output.shapes.is_empty());
        output.textures_delta.clear();
    }
}
