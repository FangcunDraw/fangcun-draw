//! Quick sizes share the existing UI zoom and settings persistence.
use super::{shown_ui_size, Ui};
use crate::ui::tips::RichTip;

pub(super) fn show(ui: &mut Ui, size: &mut f32, sharp: &mut bool) -> bool {
    let native = ui.ctx().native_pixels_per_point();
    let current = shown_ui_size(*size, *sharp, native);
    let mut changed = false;
    // Zoom can briefly widen the panel in points. Keep the two larger
    // sizes together until there is room for five regular controls.
    let spacing = ui.spacing();
    let row_width = 5.0 * spacing.interact_size.x + 4.0 * spacing.item_spacing.x;
    let narrow = ui.available_width() < row_width;
    ui.horizontal_wrapped(|ui| {
        for percent in [80, 90, 100, 110, 120] {
            if narrow && percent == 110 {
                ui.end_row();
            }
            let scale = percent as f32 / 100.0;
            let response = ui
                .selectable_label(current == percent as f32, format!("{percent}%"))
                .rich_tip(crate::ui::tips::pair(
                    "options.interface_size",
                    "options.ui_size_tip",
                ));
            #[cfg(test)]
            super::remember_dialog_control(ui, &format!("scale{percent}"), &response);
            if response.clicked() {
                *size = scale;
                // Pixel snapping can otherwise collapse all five choices to 100%.
                if shown_ui_size(scale, *sharp, native) != percent as f32 {
                    *sharp = false;
                }
                changed = true;
                ui.ctx().request_repaint();
            }
        }
    });
    changed
}

#[test]
fn narrow_scale_presets_apply_and_roundtrip() {
    use egui::{Event, PointerButton, RawInput, Rect};
    let ctx = crate::theme::ui_context();
    let mut settings = crate::settings::Settings::default();
    for percent in [80, 120] {
        let mut draw = |events| {
            let input = RawInput {
                screen_rect: Some(Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(160., 320.),
                )),
                events,
                ..Default::default()
            };
            let mut out = ctx.run_ui(input, |ui| {
                show(ui, &mut settings.ui_size, &mut settings.sharp_ui);
                assert!(ui.min_rect().width() <= 161.);
            });
            out.textures_delta.clear();
        };
        draw(vec![]);
        let key = egui::Id::new(("options_dialog_test_control", format!("scale{percent}")));
        let (rect, clip): (Rect, Rect) = ctx.data(|d| d.get_temp(key)).unwrap();
        assert!(clip.contains_rect(rect));
        let pos = rect.center();
        for pressed in [true, false] {
            draw(vec![
                Event::PointerMoved(pos),
                Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed,
                    modifiers: Default::default(),
                },
            ]);
        }
        let json = serde_json::to_string(&settings).unwrap();
        let saved: crate::settings::Settings = serde_json::from_str(&json).unwrap();
        assert_eq!(saved.ui_size, percent as f32 / 100.0);
        ctx.set_zoom_factor(saved.ui_size);
    }
}
