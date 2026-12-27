//! Fixed, offline editor views. Normal tests check both scales. Set
//! FANGCUN_PANEL_SHOTS to also keep the full-resolution PNGs.
use crate::ai_image::{Mode, SourceImage, VectorEngine};
use crate::app::{App, DockerPlace, DockerTab, WelcomeTab};
use crate::i18n::{tr, with_thread_language};
use crate::soft_canvas::{Canvas, Textures};
use crate::theme::Tokens;
use egui::{epaint::Primitive, Id, Pos2, Rect, Shape, Ui};
use tracedraw_core::{geometry::Rect as MmRect, Color, Fill, ShapeKind};

const PANEL: [usize; 2] = [340, 680];

fn sample() -> App {
    let mut app = App::headless();
    app.settings.ai_enabled = true;
    app.settings.ai.mock = true;
    app.settings.assistant_panel = true;
    app.settings.connections.text.key_ref.clear();
    app.settings.connections.image.key_ref.clear();
    app.settings.recent_files.clear();
    let sign = app
        .new_shape(ShapeKind::Rect {
            rect: MmRect::new(20., 25., 110., 65.),
            radius: 4.,
            corners: None,
        })
        .expect("sign");
    app.select(vec![sign]);
    app.apply_fill(Fill::Solid(Color::rgb8(36, 85, 165)));
    let sun = app
        .new_shape(ShapeKind::Ellipse {
            rect: MmRect::new(28., 32., 54., 58.),
            arc: None,
        })
        .expect("sun");
    app.select(vec![sun]);
    app.apply_fill(Fill::Solid(Color::rgb8(255, 178, 74)));
    app.select(vec![sign]);
    app
}

// The translated label has to be visible, including inside a scroll area.
fn shows(shape: &Shape, clip: Rect, label: &str) -> bool {
    match shape {
        Shape::Text(t) => {
            let rect = t.galley.rect.translate(t.pos.to_vec2());
            t.galley.text().contains(label) && clip.contains(rect.center())
        }
        Shape::Vec(v) => v.iter().any(|s| shows(s, clip, label)),
        _ => false,
    }
}

fn check_layout(ctx: &egui::Context, screen: Rect, used: Rect, case: &str) {
    let room = screen.expand(1.);
    assert!(room.contains_rect(used), "{case}: overflow {used:?}");
    if let Some(extra) = ctx.data(|d| d.get_temp::<f32>(Id::new("docker_overflow"))) {
        assert!(extra <= 1., "{case}: docker too wide by {extra} pt");
    }
    if let Some(window) = ctx.memory(|m| m.area_rect(Id::new("options_dialog"))) {
        assert!(
            room.contains_rect(window),
            "{case}: clipped dialog {window:?}"
        );
    }
    // Vertical overflow inside a scroll area is intentional. A visible
    // button or field cut at the left or right screen edge is unreachable.
    ctx.viewport(|v| {
        for (_, widgets) in v.prev_pass.widgets.layers() {
            for w in widgets {
                let hit = w.interact_rect.intersect(screen);
                if !w.sense.senses_click() || hit.width() < 1. || hit.height() < 1. {
                    continue;
                }
                assert!(
                    (w.rect.left() >= room.left() || hit.left() > screen.left() + 1.)
                        && (w.rect.right() <= room.right() || hit.right() < screen.right() - 1.),
                    "{case}: clipped control {:?} at {:?}",
                    w.id,
                    w.rect
                );
            }
        }
    });
}

fn check(
    name: &str,
    key: &str,
    [w, h]: [usize; 2],
    init: impl Fn(&mut App),
    draw: impl Fn(&mut App, &mut Ui),
) {
    let dir = std::env::var_os("FANGCUN_PANEL_SHOTS").map(std::path::PathBuf::from);
    if let Some(dir) = &dir {
        std::fs::create_dir_all(dir).expect("panel screenshot directory");
    }
    with_thread_language("en", || {
        let label = tr(key);
        let screen = Rect::from_min_size(Pos2::ZERO, egui::vec2(w as f32, h as f32));
        for percent in [100, 150] {
            let case = format!("{name}-{percent}");
            let scale = percent as f32 / 100.;
            let mut app = sample();
            init(&mut app);
            let ctx = crate::theme::ui_context();
            App::setup_context(&ctx);
            let mut textures = Textures::default();
            // Let scroll bars, text and dialog geometry settle on a fixed clock.
            for frame in 0..4 {
                let mut input = egui::RawInput {
                    screen_rect: Some(screen),
                    time: Some(f64::from(frame) * 0.2),
                    ..Default::default()
                };
                input
                    .viewports
                    .entry(egui::ViewportId::ROOT)
                    .or_default()
                    .native_pixels_per_point = Some(scale);
                let mut used = Rect::NOTHING;
                let mut out = ctx.run_ui(input, |ui| {
                    super::apply_theme(ui.ctx(), "light");
                    ui.painter().rect_filled(screen, 0., Tokens::panel());
                    draw(&mut app, ui);
                    used = ui.min_rect();
                });
                textures.apply(&out.textures_delta);
                if frame == 3 {
                    let ppp = out.pixels_per_point;
                    let size = ctx.content_rect().size() * ppp;
                    let pixels = [w * percent / 100, h * percent / 100];
                    assert_eq!(
                        [size.x.round() as usize, size.y.round() as usize],
                        pixels,
                        "{case}"
                    );
                    check_layout(&ctx, screen, used, &case);
                    let visible = |text: &str| {
                        out.shapes
                            .iter()
                            .any(|s| shows(&s.shape, screen.intersect(s.clip_rect), text))
                    };
                    assert!(visible(&label), "{case}: missing or clipped {key}");
                    // The source, reference and engine rows are below the fold
                    // on a short panel. The prompt card and action stay in view.
                    if key == "aigen.prompt" {
                        let (prompt, action) = match app.ai_image.mode {
                            Mode::Create => (&app.ai_image.prompt, "aigen.start_generate"),
                            Mode::Remix => (&app.ai_image.remix_prompt, "aigen.generate"),
                            Mode::Vector => (&app.ai_image.prompt, "aigen.generate"),
                            Mode::Draw => unreachable!("Draw has a separate request editor"),
                        };
                        assert!(
                            !prompt.is_empty() && visible(prompt),
                            "{case}: prompt not visible"
                        );
                        assert!(
                            visible(&format!("✨ {}", tr(action))),
                            "{case}: missing {action}"
                        );
                    }
                    let mut meshes = ctx.tessellate(std::mem::take(&mut out.shapes), ppp);
                    // Keep the full layout at each DPI. Sample a smaller image in
                    // the regular suite to bound the cost of software painting.
                    let step = if dir.is_some() { 1 } else { 4 };
                    let ratio = ppp / step as f32;
                    for item in &mut meshes {
                        item.clip_rect = Rect::from_min_max(
                            (item.clip_rect.min.to_vec2() * ratio).to_pos2(),
                            (item.clip_rect.max.to_vec2() * ratio).to_pos2(),
                        );
                        if let Primitive::Mesh(m) = &mut item.primitive {
                            for v in &mut m.vertices {
                                v.pos = (v.pos.to_vec2() * ratio).to_pos2();
                            }
                        }
                    }
                    let mut canvas = Canvas::new(pixels[0] / step, pixels[1] / step);
                    canvas.paint(&textures, &meshes);
                    check_colors(&case, &canvas);
                    if let Some(dir) = &dir {
                        canvas.save(&dir.join(format!("{case}.png")), (0, 0, canvas.w, canvas.h));
                    }
                }
                for id in &out.textures_delta.free {
                    textures.0.remove(id);
                }
                out.textures_delta.clear();
            }
        }
    });
}

// Tolerate different font rasterisers but reject blank, inverted and
// low-contrast output. Count actual pixels after clipping and blending.
fn check_colors(case: &str, canvas: &Canvas) {
    let mut paper = 0usize;
    let mut ink = 0usize;
    for &[r, g, b, a] in &canvas.px {
        if a > 0.98 && r.min(g).min(b) > 0.85 {
            paper += 1;
        }
        if a > 0.98 && r.max(g).max(b) < 0.5 {
            ink += 1;
        }
    }
    let n = canvas.px.len();
    assert!(
        paper > n / 2 && ink > n / 2000,
        "{case}: {paper} light, {ink} dark of {n}"
    );
}

fn docker(app: &mut App, ui: &mut Ui) {
    super::dockers::dockers(app, ui, DockerPlace::Right);
}

fn image_mode(name: &str, key: &str, mode: Mode) {
    check(
        name,
        key,
        PANEL,
        |app| {
            app.open_docker(DockerTab::AiGenerate);
            app.ai_image.mode = mode;
            app.ai_image.prompt = if mode == Mode::Vector {
                "A blue ferry, flat vector icon".into()
            } else {
                "A blue ferry at sunset".into()
            };
            app.ai_image.remix_prompt = "Change the sky to evening light".into();
            app.ai.request = "Draw a circle above the sign".into();
            app.ai_image.vector_engine = VectorEngine::Svg;
            if mode == Mode::Remix {
                let sky = image::RgbaImage::from_fn(80, 48, |x, y| {
                    if (x as i32 - 52).pow(2) + (y as i32 - 18).pow(2) < 100 {
                        image::Rgba([255, 190, 68, 255])
                    } else if y < 32 {
                        image::Rgba([138, 212, 238, 255])
                    } else {
                        image::Rgba([29, 89, 154, 255])
                    }
                });
                app.ai_image.source = Some(SourceImage {
                    png: crate::bitmap_fx::encode(&sky).expect("sample PNG"),
                    width: sky.width(),
                    height: sky.height(),
                    shape: None,
                });
            }
        },
        |app, ui| {
            docker(app, ui);
            assert_eq!(app.ai_image.mode, mode, "{name}: mode changed");
        },
    );
}

#[test]
fn ai_create() {
    image_mode("ai-create", "aigen.prompt", Mode::Create);
}

#[test]
fn ai_remix() {
    image_mode("ai-remix", "aigen.prompt", Mode::Remix);
}

#[test]
fn ai_vector() {
    image_mode("ai-vector", "aigen.prompt", Mode::Vector);
}

#[test]
fn ai_draw() {
    image_mode("ai-draw", "aigen.draw_title", Mode::Draw);
}

#[test]
fn assistant() {
    check(
        "assistant",
        "assistant.tagline",
        PANEL,
        |app| {
            app.open_docker(DockerTab::Assistant);
            app.assistant_panel.input = "Move the sign 10 mm to the right".into();
        },
        docker,
    );
}

#[test]
fn connections() {
    check(
        "connections",
        "conn.overview",
        PANEL,
        |_| {},
        |app, ui| {
            egui::ScrollArea::vertical().show(ui, |ui| super::connections::section(app, ui));
            assert!(!app.assistant_capabilities.busy());
        },
    );
}

#[test]
fn layers() {
    check(
        "layers",
        "docker.search_layers",
        PANEL,
        |app| app.open_docker(DockerTab::Objects),
        docker,
    );
}

#[test]
fn properties() {
    check(
        "properties",
        "docker.find_properties",
        PANEL,
        |app| app.open_docker(DockerTab::Properties),
        docker,
    );
}

#[test]
fn settings() {
    check(
        "settings",
        "options.general",
        [1024, 780],
        |_| {},
        |app, ui| {
            let mut close = false;
            super::options::options_dialog(app, ui.ctx(), &mut close);
            assert!(!close);
        },
    );
}

#[test]
fn welcome() {
    check(
        "welcome",
        "welcome.get_started",
        [1024, 680],
        |app| {
            app.show_welcome = true;
            app.welcome_tab = WelcomeTab::GetStarted;
        },
        super::welcome::welcome_screen,
    );
}
