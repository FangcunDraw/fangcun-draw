//! View preferences stay separate from undoable document grid geometry.
use super::{pair, tr, App, RichTip, Ui};
use crate::ui::{panel_style, tips::tip_over, Slider};

fn radius(px: f64) -> f64 {
    if px.is_finite() {
        px.clamp(1.0, 100.0)
    } else {
        10.0
    }
}

pub(super) fn show(app: &mut App, ui: &mut Ui) {
    panel_style::panel_card().show(ui, |ui| {
        ui.set_max_width(ui.available_width());
        panel_style::section_title(ui, &tr("grid.snap_card"));
        let visible = ui
            .checkbox(&mut app.show_grid, tr("grid.show"))
            .rich_tip(pair("grid.show", "grid.show_tip"));
        let snap = ui
            .checkbox(&mut app.snap.grid, tr("grid.snap"))
            .rich_tip(pair("grid.snap", "grid.snap_tip"));
        let axes = ui
            .checkbox(&mut app.grid_axis_controls, tr("grid.axis_controls"))
            .rich_tip(pair("grid.axis_controls", "grid.axis_controls_tip"));
        if axes.changed() && app.grid_axis_controls {
            app.show_grid = true;
        }
        let saved = &mut app.settings.snap.threshold_px;
        let mut px = radius(*saved);
        let tip = pair("options.snapping_radius", "options.snapping_radius_tip");
        ui.add(
            egui::Label::new(format!(
                "{} {} px",
                tr("options.snapping_radius"),
                super::trim_number(px)
            ))
            .wrap(),
        )
        .rich_tip(&tip);
        let width = ui.available_width().min(220.0);
        tip_over(ui, &tip, |ui| {
            ui.add(
                Slider::new(&mut px, 1.0..=100.0)
                    .step_by(0.5)
                    .width(width)
                    .show_value(false)
                    .trailing_fill(true),
            );
        });
        if visible.changed() || snap.changed() || axes.changed() || px != *saved {
            *saved = radius(px);
            ui.ctx().request_repaint();
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grid_card_clamps_and_persists_the_live_screen_radius() {
        let mut app = App::headless();
        app.show_grid = true;
        app.snap.grid = true;
        app.view.zoom = 2.0;
        let ctx = crate::theme::ui_context();
        for (input, expected) in [(0., 1.), (137., 100.), (f64::NAN, 10.), (12.5, 12.5)] {
            app.settings.snap.threshold_px = input;
            for width in [180., 340.] {
                let raw = egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(width, 600.),
                    )),
                    ..Default::default()
                };
                let mut out = ctx.run_ui(raw, |ui| {
                    show(&mut app, ui);
                    assert!(ui.min_rect().width() <= width + 1.);
                });
                out.textures_delta.clear();
                assert!(!out.shapes.is_empty());
                assert_eq!(app.snap_tolerance(), expected / 2.);
            }
        }
        app.sync_settings();
        let json = serde_json::to_string(&app.settings).unwrap();
        let restored: crate::settings::Settings = serde_json::from_str(&json).unwrap();
        assert!(restored.view.grid && restored.snap.grid);
        assert_eq!(restored.snap.threshold_px, 12.5);
    }
}
