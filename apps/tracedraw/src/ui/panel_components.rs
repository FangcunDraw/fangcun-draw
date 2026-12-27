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

/// A message over a preview needs a known background, independent of the artwork.
pub(super) fn preview_message(
    painter: &egui::Painter, area: egui::Rect, align: egui::Align2,
    text: String, size: f32, ink: Color32,
) {
    let inner = area.shrink(3.);
    if !inner.is_positive() {
        return;
    }
    let painter = painter.with_clip_rect(area);
    let galley = painter.layout(text, egui::FontId::proportional(size), ink, inner.width());
    let rect = align.align_size_within_rect(galley.size(), inner);
    painter.rect_filled(rect.expand(3.), 3., Tokens::panel());
    painter.galley(rect.min, galley, ink);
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
        let direction = if crate::i18n::is_rtl() {
            egui::Layout::right_to_left(egui::Align::Center)
        } else {
            egui::Layout::left_to_right(egui::Align::Center)
        };
        let row = ui.allocate_ui_with_layout(egui::vec2(width, ui.spacing().interact_size.y), direction, |ui| {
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
        } else if crate::i18n::is_rtl() {
            [(2., -4.), (-2.5, 0.), (2., 4.)]
        } else {
            [(-2., -4.), (2.5, 0.), (-2., 4.)]
        };
        painter.add(egui::Shape::line(
            points.into_iter().map(|(x, y)| c + egui::vec2(x, y)).collect(),
            stroke,
        ));
    }
}

impl PillStatus {
    pub(super) fn status_ink(self) -> Color32 {
        match self {
            Self::Ok => Tokens::success(),
            Self::Busy => Tokens::info(),
            Self::Warn => Tokens::warning(),
            Self::Error => Tokens::error(),
            Self::Off => Tokens::text_dim(),
        }
    }

    /// A narrow strip may only have room for the symbol. System inks can coincide.
    pub(super) fn paint_marker(self, painter: &egui::Painter, c: egui::Pos2, r: f32, ink: Color32) {
        if theme::theme() == Theme::HighContrast {
            match self {
                Self::Warn => {
                    painter.add(egui::Shape::convex_polygon(
                        vec![c + egui::vec2(0., -r), c + egui::vec2(r, r), c + egui::vec2(-r, r)],
                        ink,
                        Stroke::NONE,
                    ));
                    return;
                }
                Self::Error => {
                    let a = r * 0.78;
                    for d in [egui::vec2(a, a), egui::vec2(a, -a)] {
                        painter.line_segment([c - d, c + d], Stroke::new(1.8, ink));
                    }
                    return;
                }
                _ => {}
            }
        }
        painter.circle_filled(c, r, ink);
    }
}

fn marker(ui: &mut Ui, status: PillStatus, ink: Color32) {
    let (rect, _) = ui.allocate_exact_size(egui::Vec2::splat(9.), egui::Sense::hover());
    status.paint_marker(ui.painter(), rect.center(), 3.5, ink);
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
                    let status = match variant {
                        BannerVariant::Warning => PillStatus::Warn,
                        BannerVariant::Error => PillStatus::Error,
                        BannerVariant::Info | BannerVariant::Note => PillStatus::Busy,
                    };
                    marker(ui, status, ink);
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
                    marker(ui, status, ink);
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

#[cfg(test)]
mod semantic_status {
    use super::*;
    use crate::soft_canvas::{Canvas, Textures};
    use egui::{epaint::Primitive, Pos2, Rect, Shape};

    #[test]
    fn preview_warnings_wrap_on_a_panel_over_the_artwork() {
        let ctx = theme::ui_context();
        let area = Rect::from_min_size(Pos2::ZERO, egui::vec2(180., 128.));
        let text = "Artwork reaches into the edge this printer cannot print (shaded): it will be cut off.";
        let before = theme::theme();
        for palette in Theme::ALL {
            theme::set_theme(palette);
            let mut out = ctx.run_ui(Default::default(), |ui| {
                preview_message(ui.painter(), area, egui::Align2::LEFT_TOP,
                    text.to_owned(), 12., Tokens::warning());
            });
            out.textures_delta.clear();
            let mut backing = None;
            let mut found = false;
            for s in out.shapes {
                match s.shape {
                    Shape::Rect(r) if r.fill == Tokens::panel() => backing = Some(r.rect),
                    Shape::Text(t) if t.galley.text() == text => {
                        let rect = t.galley.rect.translate(t.pos.to_vec2());
                        assert!(backing.expect("message backing").contains_rect(rect));
                        assert!(area.intersect(s.clip_rect).expand(1.).contains_rect(rect));
                        assert!(!t.galley.elided && t.galley.rows.len() > 1);
                        found = true;
                    }
                    _ => {}
                }
            }
            assert!(found, "{palette:?}");
        }
        theme::set_theme(before);
    }

    #[test]
    fn pills_and_banners_fit_each_theme() {
        let dir = std::env::var_os("FANGCUN_STATUS_SHOTS")
            .filter(|s| !s.is_empty())
            .map(std::path::PathBuf::from);
        if let Some(path) = &dir {
            std::fs::create_dir_all(path).expect("status screenshot directory");
        }
        let before = theme::theme();
        for palette in [Theme::Light, Theme::MediumLight, Theme::MediumDark, Theme::Dark] {
            theme::set_theme(palette);
            for width in [180, 320] {
                for percent in [100, 150] {
                    let case = format!("status-{}-{width}-{percent}", palette.id());
                    check(&case, width, percent, dir.as_deref());
                }
            }
        }
        theme::set_theme(before);
    }

    fn check(case: &str, width: usize, percent: usize, dir: Option<&std::path::Path>) {
        let rows = [
            (PillStatus::Ok, BannerVariant::Info, "Saved", "Document saved.", Tokens::success()),
            (PillStatus::Busy, BannerVariant::Info, "Syncing", "Checking for updates.", Tokens::info()),
            (PillStatus::Warn, BannerVariant::Warning, "Warning", "Low disk space.", Tokens::warning()),
            (PillStatus::Error, BannerVariant::Error, "Failed", "Cannot open file.", Tokens::error()),
        ];
        let ctx = theme::ui_context();
        crate::app::App::setup_context(&ctx);
        let scale = percent as f32 / 100.;
        let screen = Rect::from_min_size(Pos2::ZERO, egui::vec2(width as f32, 288.));
        let mut input = egui::RawInput { screen_rect: Some(screen), ..Default::default() };
        input.viewports.entry(egui::ViewportId::ROOT).or_default().native_pixels_per_point = Some(scale);
        let mut out = ctx.run_ui(input, |ui| {
            ui.painter().rect_filled(screen, 0., Tokens::panel());
            Frame::new().inner_margin(Margin::same(8)).show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 5.;
                for (status, variant, title, message, ink) in rows {
                    assert_eq!(ink, status.status_ink());
                    ui.horizontal(|ui| StatusPill::show(ui, status, title, ink, true));
                    HintBanner::plain(ui, variant, ink, message);
                }
            });
            assert!(screen.expand(1.).contains_rect(ui.min_rect()), "{case}: overflow");
        });
        let mut textures = Textures::default();
        if dir.is_some() {
            textures.apply(&out.textures_delta);
        }
        out.textures_delta.clear();
        assert!((out.pixels_per_point - scale).abs() < 0.001, "{case}");
        for (_, _, title, message, ink) in rows {
            for label in [title, message] {
                assert!(out.shapes.iter().any(|s| {
                    let Shape::Text(t) = &s.shape else { return false };
                    let rect = t.galley.rect.translate(t.pos.to_vec2());
                    t.galley.text() == label && !t.galley.elided && rect.is_positive()
                        && screen.intersect(s.clip_rect).expand(1.).contains_rect(rect)
                }), "{case}: missing or clipped {label}");
            }
            let dots = out.shapes.iter()
                .filter(|s| matches!(&s.shape, Shape::Circle(dot) if dot.fill == ink))
                .count();
            assert_eq!(dots, 2, "{case}: status markers for {title}");
        }

        let Some(dir) = dir else { return };
        let mut meshes = ctx.tessellate(std::mem::take(&mut out.shapes), scale);
        for item in &mut meshes {
            item.clip_rect = Rect::from_min_max(
                (item.clip_rect.min.to_vec2() * scale).to_pos2(),
                (item.clip_rect.max.to_vec2() * scale).to_pos2(),
            );
            if let Primitive::Mesh(mesh) = &mut item.primitive {
                for vertex in &mut mesh.vertices {
                    vertex.pos = (vertex.pos.to_vec2() * scale).to_pos2();
                }
            }
        }
        let mut canvas = Canvas::new(width * percent / 100, 288 * percent / 100);
        canvas.paint(&textures, &meshes);
        canvas.save(&dir.join(format!("{case}.png")), (0, 0, canvas.w, canvas.h));
    }
}
