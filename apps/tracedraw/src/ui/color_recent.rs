//! Recent process colours keep their original model across sessions.
use super::{swatch, take_pick, tr, App, Color, Sense, Ui, Vec2};

const LIMIT: usize = 12;

pub(super) fn remember(app: &mut App, color: Color) {
    // Spot ink IDs belong to one document and cannot safely be reused.
    if matches!(color, Color::Spot { .. }) {
        return;
    }
    let colors = &mut app.settings.recent_panel_colors;
    colors.retain(|c| *c != color);
    colors.truncate(LIMIT - 1);
    colors.insert(0, color);
}

pub(super) fn show(app: &mut App, ui: &mut Ui) {
    let colors = &app.settings.recent_panel_colors;
    if colors.is_empty() {
        return;
    }
    ui.add(egui::Label::new(tr("docker.recent_colors")).wrap());
    let mut pick = None;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = Vec2::splat(4.0);
        for &color in colors.iter().take(LIMIT) {
            let (rect, response) = ui.allocate_exact_size(Vec2::splat(20.0), Sense::click());
            swatch(ui.painter(), rect, Some(color), false);
            if response.clicked() || response.secondary_clicked() {
                pick = Some((color, response.secondary_clicked()));
            }
            response.on_hover_text(color.to_hex());
        }
    });
    if let Some((color, outline)) = pick {
        take_pick(app, color, Some(outline));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recent_colors_wrap_and_survive_settings_roundtrip() {
        let mut app = App::headless();
        for i in 0..=LIMIT {
            remember(
                &mut app,
                Color::Rgb {
                    r: i as f32 / 16.0,
                    g: 0.0,
                    b: 0.0,
                },
            );
        }
        remember(&mut app, Color::WHITE);
        remember(&mut app, Color::WHITE);
        let colors = &app.settings.recent_panel_colors;
        assert_eq!(colors.len(), LIMIT);
        assert_eq!(colors.first(), Some(&Color::WHITE));
        assert!(!colors.contains(&Color::BLACK));
        let json = serde_json::to_string(&app.settings).expect("serialize settings");
        let restored: crate::settings::Settings = serde_json::from_str(&json).expect("settings");
        assert_eq!(&restored.recent_panel_colors, colors);
        let ctx = egui::Context::default();
        let mut frame = ctx.run_ui(Default::default(), |ui| {
            ui.set_width(120.0);
            show(&mut app, ui);
            assert!(ui.min_rect().width() <= 120.5);
            assert!(ui.min_rect().height() > 40.0);
        });
        frame.textures_delta.clear();
    }
}
