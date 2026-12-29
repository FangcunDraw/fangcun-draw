use super::{rgb, theme, Palette, Theme, Tokens};
use crate::i18n::tr;
use egui::Color32;
use std::cell::Cell;

// Stable settings order. Each solid swatch supports white button text.
const PRESETS: [(&str, Color32); 8] = [
    ("options.accent_indigo", Tokens::ACCENT),
    ("options.accent_blue", rgb(0x1459B8)),
    ("options.accent_teal", rgb(0x006B70)),
    ("options.accent_green", rgb(0x197039)),
    ("options.accent_amber", rgb(0x895800)),
    ("options.accent_orange", rgb(0xB64108)),
    ("options.accent_rose", rgb(0xB51D50)),
    ("options.accent_purple", rgb(0x7933B6)),
];

thread_local! {
    static ACTIVE: Cell<u8> = const { Cell::new(0) };
}

fn valid(id: u8) -> u8 {
    if usize::from(id) < PRESETS.len() {
        id
    } else {
        0
    }
}

fn solid() -> Color32 {
    PRESETS[usize::from(ACTIVE.get())].1
}

impl Tokens {
    pub fn accent() -> Color32 {
        if theme() == Theme::HighContrast {
            Self::ACCENT
        } else {
            solid()
        }
    }
}

pub(super) fn line(t: Theme) -> Color32 {
    if !t.is_dark() {
        solid()
    } else if ACTIVE.get() == 0 {
        rgb(0x8C8AF8)
    } else {
        solid().lerp_to_gamma(Color32::WHITE, 0.55)
    }
}

pub(super) fn tint(t: Theme, base: &'static Palette) -> &'static Palette {
    use std::sync::OnceLock;
    // Token reads are frequent. Compute each theme/preset combination only once.
    static CACHE: [[OnceLock<Palette>; PRESETS.len()]; Theme::ALL.len()] =
        [const { [const { OnceLock::new() }; PRESETS.len()] }; Theme::ALL.len()];
    let id = usize::from(ACTIVE.get());
    if id == 0 {
        return base;
    }
    CACHE[t as usize][id].get_or_init(|| {
        let mut p = *base;
        let dark = t.is_dark();
        p.tool_active = p
            .panel
            .lerp_to_gamma(solid(), if dark { 0.65 } else { 0.17 });
        p.tool_hover = p.panel.lerp_to_gamma(solid(), if dark { 0.4 } else { 0.1 });
        p.selected_row = p.tool_active;
        p.selected_row_line = p.panel.lerp_to_gamma(line(t), 0.65);
        p.tab_active = p.tool_active;
        p.menu_hover = if dark { p.tool_active } else { p.tool_hover };
        p.menu_hover_line = line(t);
        p
    })
}

pub(crate) fn apply(ctx: &egui::Context, id: u8) {
    let id = valid(id);
    if ACTIVE.replace(id) != id {
        ctx.set_visuals_of(egui::Theme::Dark, super::visuals());
        ctx.set_visuals(super::visuals());
        ctx.request_repaint();
    }
}

pub(crate) fn picker(ui: &mut egui::Ui, value: &mut u8, effective: Theme) {
    ui.label(tr("options.accent_title"));
    if effective == Theme::HighContrast {
        ui.add(egui::Label::new(tr("options.accent_locked")).wrap());
        return;
    }
    ui.horizontal_wrapped(|ui| {
        for (index, &(key, color)) in PRESETS.iter().enumerate() {
            let selected = usize::from(valid(*value)) == index;
            let name = tr(key);
            let response = ui.add_sized([28., 28.], egui::Button::new("").fill(color));
            if selected {
                let center = response.rect.center();
                ui.painter().add(egui::Shape::line(
                    vec![
                        center + egui::vec2(-6., 0.),
                        center + egui::vec2(-2., 4.),
                        center + egui::vec2(6., -5.),
                    ],
                    egui::Stroke::new(2., Color32::WHITE),
                ));
            }
            response.widget_info(|| {
                egui::WidgetInfo::selected(egui::WidgetType::Button, true, selected, &name)
            });
            if response.on_hover_text(name).clicked() {
                *value = index as u8;
                apply(ui.ctx(), *value);
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn presets_update_selection_and_button_frames_but_preserve_system_highlights() {
        let ctx = crate::theme::ui_context();
        let system = Theme::HighContrast.palette().selected_row;
        for (id, &(_, color)) in PRESETS.iter().enumerate() {
            apply(&ctx, id as u8);
            assert_eq!(solid(), color);
            for t in [Theme::Light, Theme::Dark] {
                let p = t.palette();
                assert_eq!(p.selected_row, p.tool_active);
                assert_eq!(
                    super::super::icon_button_in(t, false, true)
                        .unwrap()
                        .1
                        .color,
                    line(t)
                );
                if id != 0 {
                    assert_ne!(p.selected_row, super::super::LIGHT.selected_row);
                }
            }
            assert_eq!(Theme::HighContrast.palette().selected_row, system);
        }
        apply(&ctx, u8::MAX);
        assert_eq!(solid(), Tokens::ACCENT);
    }

    #[test]
    fn active_tabs_and_menu_highlights_follow_accent_changes_except_in_high_contrast() {
        let ctx = crate::theme::ui_context();
        let previous = (theme(), ACTIVE.get());
        let colors = || (Tokens::tab_active(), Tokens::menu_hover(), Tokens::menu_hover_line());
        for mode in Theme::ALL {
            crate::theme::set_theme(mode);
            apply(&ctx, 0);
            let default = colors();
            for id in 1..PRESETS.len() {
                apply(&ctx, id as u8);
                if mode == Theme::HighContrast {
                    assert_eq!(colors(), default);
                } else {
                    assert_eq!(Tokens::tab_active(), Tokens::tool_active());
                    assert_ne!(Tokens::menu_hover(), default.1);
                    assert_eq!(Tokens::menu_hover_line(), line(mode));
                }
            }
            apply(&ctx, 0);
            assert_eq!(colors(), default);
        }
        crate::theme::set_theme(previous.0);
        apply(&ctx, previous.1);
    }

    #[test]
    fn saved_accent_fits_narrow_options_and_survives_high_contrast() {
        use crate::settings::Settings;
        let saved = Settings {
            accent: 6,
            ..Settings::default()
        };
        let mut restored: Settings =
            serde_json::from_str(&serde_json::to_string(&saved).unwrap()).unwrap();
        let ctx = crate::theme::ui_context();
        for width in [180., 340.] {
            for t in [Theme::Light, Theme::HighContrast] {
                let input = egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(width, 400.),
                    )),
                    ..Default::default()
                };
                let mut frame = ctx.run_ui(input, |ui| {
                    picker(ui, &mut restored.accent, t);
                    assert!(ui.min_rect().width() <= width + 1.);
                });
                frame.textures_delta.clear();
                assert!(!frame.shapes.is_empty());
                assert_eq!(restored.accent, 6);
            }
        }
    }
}
