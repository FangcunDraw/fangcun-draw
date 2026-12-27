//! Optional software-rendered UI evidence for panel regression tests.
use crate::soft_canvas::{Canvas, Textures};
use egui::{epaint::Primitive, Pos2, Rect};

pub(crate) fn render(id: &str, w: f32, h: f32, mut draw: impl FnMut(&mut egui::Ui)) {
    let Some(dir) = std::env::var_os("FANGCUN_SHOTS").map(std::path::PathBuf::from) else {
        return;
    };
    std::fs::create_dir_all(&dir).expect("create test output");
    let language = crate::i18n::language();
    crate::i18n::set_language("zh-CN");
    for (percent, scale) in [(100, 1.0), (150, 1.5)] {
        let ctx = crate::theme::ui_context();
        crate::app::App::setup_context(&ctx);
        ctx.set_pixels_per_point(scale);
        let mut textures = Textures::default();
        for frame in 0..4 {
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(w, h))),
                time: Some(f64::from(frame) * 0.2),
                ..Default::default()
            };
            let mut output = ctx.run_ui(input, |ui| {
                crate::ui::apply_theme(ui.ctx(), "light");
                ui.painter().rect_filled(
                    ui.available_rect_before_wrap(),
                    0.0,
                    crate::theme::Tokens::panel(),
                );
                draw(ui);
            });
            textures.apply(&output.textures_delta);
            if frame == 3 {
                assert!((output.pixels_per_point - scale).abs() < 0.001);
                let mut meshes = ctx.tessellate(std::mem::take(&mut output.shapes), scale);
                for p in &mut meshes {
                    p.clip_rect = Rect::from_min_max(
                        (p.clip_rect.min.to_vec2() * scale).to_pos2(),
                        (p.clip_rect.max.to_vec2() * scale).to_pos2(),
                    );
                    if let Primitive::Mesh(m) = &mut p.primitive {
                        for vertex in &mut m.vertices {
                            vertex.pos = (vertex.pos.to_vec2() * scale).to_pos2();
                        }
                    }
                }
                let (width, height) = ((w * scale).round() as usize, (h * scale).round() as usize);
                let mut canvas = Canvas::new(width, height);
                canvas.paint(&textures, &meshes);
                canvas.save(
                    &dir.join(format!("{id}-{percent}.png")),
                    (0, 0, width, height),
                );
            }
            for key in &output.textures_delta.free {
                textures.0.remove(key);
            }
            output.textures_delta.clear();
        }
    }
    crate::i18n::set_language(&language);
}
