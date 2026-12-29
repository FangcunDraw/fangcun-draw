//! Quick sizes share the existing UI zoom and settings persistence.
use super::{shown_ui_size, Ui};
use crate::settings::{effective_ui_size_with, Settings};
use crate::system_prefs::SystemPrefs;
use crate::ui::tips::RichTip;

fn select_size(settings: &mut Settings, scale: f32, native: Option<f32>, sys: SystemPrefs) {
    settings.ui_size = scale;
    if settings.sharp_ui {
        // Pixel snapping runs after desktop text and touch scaling. A preset can
        // fit whole pixels on its own but lose the accessibility enlargement.
        let effective = effective_ui_size_with(settings, sys);
        if [scale, effective].into_iter().any(|size| {
            shown_ui_size(size, true, native) != shown_ui_size(size, false, native)
        }) {
            settings.sharp_ui = false;
        }
    }
}

pub(super) fn show(ui: &mut Ui, settings: &mut Settings) -> bool {
    let native = ui.ctx().native_pixels_per_point();
    let current = shown_ui_size(settings.ui_size, settings.sharp_ui, native);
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
            let response = ui
                .selectable_label(current == percent as f32, format!("{percent}%"))
                .rich_tip(crate::ui::tips::pair(
                    "options.interface_size",
                    "options.ui_size_tip",
                ));
            #[cfg(test)]
            super::remember_dialog_control(ui, &format!("scale{percent}"), &response);
            if response.clicked() {
                select_size(settings, percent as f32 / 100.0, native, crate::system_prefs::get());
                changed = true;
                ui.ctx().request_repaint();
            }
        }
    });
    changed
}

#[test]
fn quick_sizes_keep_desktop_text_scaling_when_snapping_would_erase_it() {
    let sys = SystemPrefs {
        text_scale: 1.5,
        text_scale_known: true,
        ..Default::default()
    };
    let native = Some(1.25);
    for (follow, expected, sharp) in [(true, 120., false), (false, 80., true)] {
        let mut settings = Settings {
            follow_text_size: follow,
            sharp_ui: true,
            ..Default::default()
        };
        select_size(&mut settings, 0.8, native, sys);
        assert_eq!(settings.ui_size, 0.8);
        assert_eq!(settings.follow_text_size, follow);
        assert_eq!(settings.sharp_ui, sharp);
        let effective = effective_ui_size_with(&settings, sys);
        assert_eq!(shown_ui_size(effective, settings.sharp_ui, native), expected);
    }
}

#[test]
fn quick_sizes_stay_reachable_after_zoom() {
    // The same 192 px window offers 240 points at 80% and 160 at 120%.
    crate::ui::panel_regression::check_interface_sizes(
        &mut crate::app::App::headless(),
        egui::vec2(192., 384.),
        &["80%", "90%", "100%", "110%", "120%"],
        |app, ui| {
            show(ui, &mut app.settings);
        },
    );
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
                show(ui, &mut settings);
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
