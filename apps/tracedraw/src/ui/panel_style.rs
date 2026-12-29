//! Shared panel styles. Geometry comes from the bounded design scale. Colours
//! are resolved on every use so switching themes updates already open panels.

use crate::design_tokens::{BorderRole, ColourRole, DesignTokens, FontRole, RadiusRole, SpacingRole};
use crate::theme::{self, Theme, Tokens};
use egui::{Color32, Frame, Label, Margin, Response, RichText, Stroke, Ui};

fn colour(role: ColourRole) -> Color32 {
    match role {
        ColourRole::Text => Tokens::text(),
        ColourRole::Panel => Tokens::panel(),
        ColourRole::Surface => Tokens::field(),
        ColourRole::Border if theme::theme() == Theme::HighContrast => Tokens::text(),
        ColourRole::Border => Tokens::border(),
        ColourRole::Accent => theme::link_color(),
        ColourRole::Muted if theme::theme() == Theme::HighContrast => Tokens::text(),
        ColourRole::Muted => Tokens::text_dim(),
        ColourRole::Danger => theme::visuals().error_fg_color,
    }
}

/// Extra separation within a group, in interface points.
pub(super) fn row_gap() -> f32 {
    DesignTokens::canonical().spacing(SpacingRole::Xs)
}

/// Separation between groups, also used as a card inset.
pub(super) fn section_gap() -> f32 {
    DesignTokens::canonical().spacing(SpacingRole::Sm)
}

pub(super) fn compact_inset() -> Margin {
    Margin::same(row_gap() as i8)
}

pub(super) fn row_inset() -> Margin {
    Margin::symmetric(section_gap() as i8, row_gap() as i8)
}

pub(super) fn card_inset() -> Margin {
    Margin::same(section_gap() as i8)
}

pub(super) fn hero_inset() -> Margin {
    Margin::same(DesignTokens::canonical().spacing(SpacingRole::Md) as i8)
}

/// A card inside an existing scroll surface needs no extra shadow.
pub fn panel_card() -> Frame {
    let scale = DesignTokens::canonical();
    Frame::new()
        .inner_margin(card_inset())
        .corner_radius(scale.radius(RadiusRole::Md))
        .fill(colour(ColourRole::Surface))
        .stroke(Stroke::new(scale.border(BorderRole::Thin), colour(ColourRole::Border)))
}

pub fn section_title(ui: &mut Ui, text: &str) -> Response {
    let size = DesignTokens::canonical().font_size(FontRole::Title);
    ui.add(Label::new(RichText::new(text).font(theme::bold(size))
        .color(colour(ColourRole::Text))).wrap())
}

pub fn muted_hint(ui: &mut Ui, text: &str) -> Response {
    let size = DesignTokens::canonical().font_size(FontRole::Body);
    ui.add(Label::new(RichText::new(text).size(size).color(colour(ColourRole::Muted))).wrap())
}

pub fn badge(ui: &mut Ui, count: usize) -> Response {
    let scale = DesignTokens::canonical();
    let x = scale.spacing(SpacingRole::Sm) as i8;
    let y = scale.spacing(SpacingRole::Xs) as i8;
    Frame::new()
        .corner_radius(scale.radius(RadiusRole::Pill))
        .inner_margin(Margin::symmetric(x, y))
        .fill(colour(ColourRole::Panel))
        .stroke(Stroke::new(scale.border(BorderRole::Thin), colour(ColourRole::Border)))
        .show(ui, |ui| {
            ui.label(RichText::new(count.to_string())
                .font(theme::bold(scale.font_size(FontRole::Body)))
                .color(colour(ColourRole::Accent)));
        })
        .response
}

/// A link with a full row hit target. A long topic wraps inside the row.
pub fn chip(ui: &mut Ui, text: &str) -> Response {
    let scale = DesignTokens::canonical();
    let width = ui.available_width();
    let padding = scale.spacing(SpacingRole::Xs);
    let side = scale.font_size(FontRole::Title);
    let job = ui.painter().layout(
        text.to_string(),
        egui::FontId::proportional(scale.font_size(FontRole::Body)),
        colour(ColourRole::Accent),
        (width - side - padding * 3.).max(1.),
    );
    let height = job.size().y.max(side) + padding * 2.;
    let (row, response) = ui.allocate_exact_size(egui::vec2(width, height), egui::Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(
        egui::WidgetType::Link, response.enabled(), text,
    ));
    if ui.is_rect_visible(row) {
        let painter = ui.painter().with_clip_rect(row);
        if response.hovered() || response.has_focus() {
            painter.rect_filled(row, scale.radius(RadiusRole::Sm), Tokens::tool_hover());
        }
        let icon = egui::Rect::from_center_size(
            egui::pos2(row.right() - padding - side * 0.5, row.center().y),
            egui::Vec2::splat(side),
        );
        crate::ui::btn_icons::draw_b(
            &painter, icon, crate::ui::btn_icons::B::ArrowRight, Tokens::icon(),
        );
        let at = egui::pos2(row.left() + padding, row.center().y - job.size().y * 0.5);
        painter.galley(at, job, colour(ColourRole::Accent));
    }
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn panel_spacing_uses_the_same_scale_at_narrow_and_regular_widths() {
        let scale = DesignTokens::canonical();
        assert_eq!(row_gap(), scale.spacing(SpacingRole::Xs));
        assert_eq!(section_gap(), scale.spacing(SpacingRole::Sm));
        let ctx = theme::ui_context();
        for width in [180., 240., 340.] {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(width, 320.),
                )),
                ..Default::default()
            };
            let mut out = ctx.run_ui(input, |ui| {
                let right = ui.max_rect().right();
                for gap in [row_gap(), section_gap()] {
                    let card = panel_card();
                    assert_eq!(card.inner_margin.left, section_gap() as i8);
                    let frame = card.show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.label("Panel");
                    });
                    assert!(frame.response.rect.right() <= right + 1.);
                    let before = ui.cursor().top();
                    ui.add_space(gap);
                    assert!((ui.cursor().top() - before - gap).abs() < 0.1);
                }
            });
            out.textures_delta.clear();
        }
    }

    #[test]
    fn inset_roles_follow_the_same_scale_as_panel_gaps() {
        assert_eq!(compact_inset(), Margin::same(row_gap() as i8));
        assert_eq!(row_inset().top, row_gap() as i8);
        assert_eq!(row_inset().left, section_gap() as i8);
        assert_eq!(card_inset(), panel_card().inner_margin);
        assert!(hero_inset().left > card_inset().left);
    }

    #[test]
    fn panel_style_follows_the_current_theme() {
        let saved = theme::theme();
        let scale = DesignTokens::canonical();
        for mode in [Theme::Light, Theme::HighContrast] {
            theme::set_theme(mode);
            let frame = panel_card();
            assert_eq!(frame.fill, Tokens::field());
            assert_eq!(frame.stroke.width, scale.border(BorderRole::Thin));
            assert_eq!(frame.inner_margin.left, scale.spacing(SpacingRole::Sm) as i8);
            assert_eq!(frame.corner_radius.nw, scale.radius(RadiusRole::Md) as u8);
            assert_eq!(frame.shadow, egui::epaint::Shadow::NONE);
            assert_ne!(colour(ColourRole::Text), frame.fill);
            assert_eq!(colour(ColourRole::Accent), theme::link_color());
            if mode == Theme::HighContrast {
                assert_eq!(frame.stroke.color, Tokens::text());
                assert_eq!(colour(ColourRole::Muted), Tokens::text());
            }
        }
        theme::set_theme(saved);
    }
}
