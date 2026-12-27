//! Shared panel controls. A panel keeps its own fold and selection state.
//! These widgets never store a copy of the user's data.
use crate::panel_components::{CollapsibleSection, SectionCardSpec};
pub(super) use crate::panel_components::{BannerVariant, HintBanner, PillStatus, StatusPill, TagChip};
use crate::theme::{self, Theme, Tokens};
use crate::ui::btn_icons::Ib;
use crate::ui::tips::RichTip;
use egui::{Color32, Frame, Id, Label, Margin, Response, RichText, Stroke, Ui, WidgetText};

fn tint(ink: Color32, alpha: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(ink.r(), ink.g(), ink.b(), alpha)
}

fn readable(ink: Color32) -> Color32 {
    if theme::theme() == Theme::HighContrast { Tokens::text() } else { ink }
}

pub(super) struct SectionCard;

impl SectionCard {
    pub fn frame() -> Frame {
        let spec = SectionCardSpec::default();
        Frame::new()
            .inner_margin(Margin::same(spec.padding as i8))
            .corner_radius(spec.radius as u8)
            .stroke(Stroke::new(spec.border as f32, readable(Tokens::border())))
            .fill(Tokens::panel())
    }

    pub fn title_bar(ui: &mut Ui) {
        let (bar, _) = ui.allocate_exact_size(egui::vec2(4., 15.), egui::Sense::hover());
        ui.painter().rect_filled(bar, 2., theme::link_color());
    }

    /// Use one target for the complete heading. The caller owns the state,
    /// including whether opening the section animates its body.
    pub fn disclosure(
        ui: &mut Ui, id: Id, title: &str, open: bool, add: impl FnOnce(&mut Ui, bool),
    ) -> Response {
        let mut section = CollapsibleSection::new();
        section.set_collapsed(!open);
        let width = ui.available_width();
        let row = ui.horizontal(|ui| {
            ui.set_width(width);
            add(ui, section.is_expanded());
        });
        let response = ui.interact(row.response.rect, id, egui::Sense::click());
        response.widget_info(|| egui::WidgetInfo::labeled(
            egui::WidgetType::Button, response.enabled(), title,
        ));
        if response.has_focus() || response.hovered() {
            ui.painter().rect_stroke(
                response.rect.expand(2.), 3., Stroke::new(1., theme::link_color()),
                egui::StrokeKind::Inside,
            );
        }
        response.on_hover_cursor(egui::CursorIcon::PointingHand).rich_tip(title)
    }

    pub fn chevron(ui: &mut Ui, open: bool, ink: Color32) {
        let (rect, _) = ui.allocate_exact_size(egui::Vec2::splat(14.), egui::Sense::hover());
        Self::paint_chevron(ui.painter(), rect, open, ink);
    }

    pub fn paint_chevron(painter: &egui::Painter, rect: egui::Rect, open: bool, ink: Color32) {
        let c = rect.center();
        let stroke = Stroke::new(1.6, readable(ink));
        let points = if open {
            [(-4., -2.), (0., 2.5), (4., -2.)]
        } else {
            [(-2., -4.), (2.5, 0.), (-2., 4.)]
        };
        painter.add(egui::Shape::line(
            points.into_iter().map(|(x, y)| c + egui::vec2(x, y)).collect(),
            stroke,
        ));
    }
}

fn marker(ui: &mut Ui, ink: Color32) {
    let (rect, _) = ui.allocate_exact_size(egui::Vec2::splat(9.), egui::Sense::hover());
    ui.painter().circle_filled(rect.center(), 3.5, ink);
}

impl HintBanner {
    /// Keep rich, multi-line diagnostics intact if they need more than a
    /// single short banner. Only plain short text uses the bounded label.
    pub(super) fn show(
        ui: &mut Ui, variant: BannerVariant, ink: Color32, text: impl Into<WidgetText>,
    ) {
        let text = text.into();
        let ink = readable(ink);
        let alpha = if matches!(variant, BannerVariant::Warning | BannerVariant::Error) {
            96
        } else {
            64
        };
        Frame::new()
            .fill(tint(ink, 20))
            .stroke(Stroke::new(1., tint(ink, alpha)))
            .corner_radius(SectionCardSpec::default().radius as u8)
            .inner_margin(Margin::symmetric(8, 5))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.;
                    marker(ui, ink);
                    ui.add(Label::new(text).wrap());
                });
            });
    }

    pub(super) fn plain(ui: &mut Ui, variant: BannerVariant, ink: Color32, text: &str) {
        let model = Self::new(variant, text).ok();
        let label = model.as_ref().map(Self::text)
            .filter(|s| s.len() == text.len()).unwrap_or(text);
        Self::show(ui, variant, ink, RichText::new(label).size(11.).color(readable(ink)));
    }
}

impl StatusPill {
    pub(super) fn show(
        ui: &mut Ui, status: PillStatus, text: &str, ink: Color32, dot: bool,
    ) -> Response {
        let ink = readable(ink);
        let model = Self::new(status, text).ok();
        let label = model.as_ref().map(Self::label).unwrap_or_default();
        Frame::new()
            .fill(tint(ink, 24))
            .stroke(Stroke::new(1., tint(ink, 90)))
            .corner_radius(9.)
            .inner_margin(Margin::symmetric(7, 2))
            .show(ui, |ui| {
                if dot {
                    ui.spacing_mut().item_spacing.x = 5.;
                    marker(ui, ink);
                }
                ui.add(Label::new(RichText::new(label).color(ink).size(11.5).strong()).truncate());
            })
            .response
    }
}

impl TagChip {
    /// A preset category selects a filter. It has no delete action.
    pub(super) fn filter(ui: &mut Ui, key: &str, label: &str, selected: bool) -> Response {
        let Ok(chip) = Self::new(label, selected, false) else {
            return ui.add_enabled(false, Ib::selectable_text(false, key, label)).rich_disabled_tip(label);
        };
        ui.add(Ib::selectable_text(chip.is_selected(), key, chip.label()))
            .rich_tip(chip.label())
    }
}
