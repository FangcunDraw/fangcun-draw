//! Fixed, offline editor views. Normal tests check both scales. Set
//! FANGCUN_PANEL_SHOTS for stills or FANGCUN_LANGUAGE_SHOTS for switches.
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

fn render_frame(
    app: &mut App,
    ctx: &egui::Context,
    screen: Rect,
    scale: f32,
    frame: i32,
    draw: &impl Fn(&mut App, &mut Ui),
) -> (egui::FullOutput, Rect) {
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
    let out = ctx.run_ui(input, |ui| {
        super::apply_theme(ui.ctx(), "light");
        ui.painter().rect_filled(screen, 0., Tokens::panel());
        draw(app, ui);
        used = ui.min_rect();
    });
    (out, used)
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
                let (mut out, used) = render_frame(&mut app, &ctx, screen, scale, frame, &draw);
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
                    let step = if dir.is_some() { 1 } else { 4 };
                    let canvas = paint(&ctx, &mut out, &textures, pixels, step);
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

fn paint(
    ctx: &egui::Context,
    out: &mut egui::FullOutput,
    textures: &Textures,
    pixels: [usize; 2],
    step: usize,
) -> Canvas {
    let ppp = out.pixels_per_point;
    let mut meshes = ctx.tessellate(std::mem::take(&mut out.shapes), ppp);
    // Keep the full layout at each DPI. Sample a smaller image in
    // the regular suite to bound the cost of software painting.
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
    canvas.paint(textures, &meshes);
    canvas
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

// Match complete labels. Substrings such as "Objects" inside a different
// instruction cannot prove that a panel title has refreshed.
fn label_rect(shape: &Shape, clip: Rect, label: &str) -> Option<(Rect, Rect, bool)> {
    match shape {
        Shape::Text(t) if t.galley.text() == label => {
            let rect = t.galley.rect.translate(t.pos.to_vec2());
            // galley.text() retains the complete source even when truncated.
            // Old labels still count as stale if only part of one survived.
            clip.intersects(rect).then_some((rect, clip, t.galley.elided))
        }
        Shape::Vec(v) => v.iter().find_map(|s| label_rect(s, clip, label)),
        _ => None,
    }
}

// egui registers widgets before checking whether the scroll area clips them.
// A smaller offscreen control may occupy the same layout coordinates as the
// fixed footer. Keep partially visible controls for the full bounds check.
fn overlaps_label(control: Rect, hit: Rect, label: Rect) -> bool {
    control.contains(label.center()) && hit.intersect(label).is_positive()
}

#[test]
fn hidden_scroll_content_cannot_mask_a_footer_control() {
    let button = Rect::from_min_size(egui::pos2(8., 1008.), egui::vec2(434., 36.));
    let label = Rect::from_center_size(button.center(), egui::vec2(128., 16.));
    let row = Rect::from_center_size(button.center(), egui::vec2(160., 24.));
    let scroll = Rect::from_min_size(Pos2::ZERO, egui::vec2(450., 970.));
    assert!(row.contains(label.center()) && row.area() < button.area());
    assert!(!overlaps_label(row, row.intersect(scroll), label));
    assert!(overlaps_label(button, button, label));
    // A genuinely clipped control is still picked and must fail containment.
    let mut partial = button;
    partial.max.y = label.bottom();
    assert!(overlaps_label(button, partial, label));
    assert!(!partial.expand(1.).contains_rect(button));
}

/// Keep the window and monitor fixed in pixels. Only the interface size
/// changes, so the next frame has a different amount of room in points.
pub(super) fn check_interface_sizes(
    app: &mut App,
    pixels: egui::Vec2,
    labels: &[&str],
    draw: impl Fn(&mut App, &mut Ui),
) {
    let ctx = crate::theme::ui_context();
    App::setup_context(&ctx);
    app.settings.follow_text_size = false;
    app.settings.sharp_ui = false;
    let mut small = Vec::new();
    for (frame, percent) in [(0, 100), (1, 80), (2, 120)] {
        app.settings.ui_size = percent as f32 / 100.;
        super::apply_ui_scale(
            &ctx,
            crate::settings::effective_ui_size(&app.settings),
            app.settings.sharp_ui,
        );
        // egui applies pending zoom at the start of the pass.
        let input = Rect::from_min_size(Pos2::ZERO, pixels / ctx.zoom_factor());
        let (mut out, used) = render_frame(app, &ctx, input, 1., frame, &draw);
        out.textures_delta.clear();
        if frame == 0 {
            continue;
        }
        let screen = ctx.content_rect();
        let ppp = out.pixels_per_point;
        let case = format!("{} at {percent}%", labels[0]);
        assert!((ppp - percent as f32 / 100.).abs() < 0.001, "{case}");
        assert!((screen.size() * ppp - pixels).abs().max_elem() <= 1., "{case}");
        check_layout(&ctx, screen, used, &case);
        for (index, &label) in labels.iter().enumerate() {
            let (rect, clip, elided) = out
                .shapes
                .iter()
                .find_map(|s| label_rect(&s.shape, screen.intersect(s.clip_rect), label))
                .unwrap_or_else(|| panic!("{case}: missing {label:?}"));
            assert!(
                !elided && rect.is_positive() && clip.expand(1.).contains_rect(rect),
                "{case}: clipped {label:?}"
            );
            // Prefer the field or button over any enclosing clickable area.
            let (control, hit) = ctx
                .viewport(|v| {
                    v.prev_pass.widgets.layers()
                        .flat_map(|(_, widgets)| widgets)
                        .filter(|w| {
                            w.sense.senses_click() && w.sense.is_focusable()
                                && overlaps_label(w.rect, w.interact_rect, rect)
                        })
                        .min_by(|a, b| a.rect.area().total_cmp(&b.rect.area()))
                        .filter(|w| w.enabled)
                        .map(|w| (w.rect, w.interact_rect.intersect(screen)))
                })
                .unwrap_or_else(|| panic!("{case}: inactive {label:?}"));
            assert!(
                hit.contains(rect.center()) && hit.expand(1.).contains_rect(control),
                "{case}: clipped control for {label:?} at {rect:?}, control {control:?}, hit {hit:?}"
            );
            let heights = (rect.height() * ppp, control.height() * ppp);
            if percent == 80 {
                small.push(heights);
            } else {
                let (text, widget) = small[index];
                assert!(heights.0 > text && heights.1 > widget, "{case}: {label:?}");
            }
        }
    }
}

#[test]
fn narrow_panels_scale_text_and_controls_together() {
    with_thread_language("en", || {
        for (tab, label) in [
            (DockerTab::Objects, tr("docker.search_layers")),
            (DockerTab::Properties, tr("docker.find_properties")),
            (
                DockerTab::AiGenerate,
                format!("✨ {}", tr("aigen.start_generate")),
            ),
        ] {
            let mut app = sample();
            app.open_docker(tab);
            if tab == DockerTab::AiGenerate {
                app.ai_image.mode = Mode::Create;
                app.ai_image.prompt = "A blue ferry at sunset".into();
            }
            check_interface_sizes(&mut app, egui::vec2(360., 840.), &[&label], docker);
        }
    });
}

fn live_switch(
    name: &str,
    [w, h]: [usize; 2],
    keys: &[&str],
    init: impl Fn(&mut App),
    draw: impl Fn(&mut App, &mut Ui),
) {
    let dir = std::env::var_os("FANGCUN_LANGUAGE_SHOTS").map(std::path::PathBuf::from);
    if let Some(dir) = &dir {
        std::fs::create_dir_all(dir).expect("panel screenshot directory");
    }
    let screen = Rect::from_min_size(Pos2::ZERO, egui::vec2(w as f32, h as f32));
    for percent in [100, 150] {
        let scale = percent as f32 / 100.;
        let mut app = with_thread_language("en", sample);
        init(&mut app);
        let ctx = crate::theme::ui_context();
        App::setup_context(&ctx);
        let mut textures = Textures::default();
        let mut previous: Vec<String> = Vec::new();
        let mut original = Vec::new();
        let mut language_left = None;
        // Only the initial view warms up. Inspect the first frame of each
        // switch, with the same app, UI memory, open panels and user input.
        for (phase, language, frames) in [
            ("en", "en", 0..4),
            ("zh-CN", "zh-CN", 4..5),
            ("back", "en", 5..6),
        ] {
            let case = format!("live-{name}-{phase}-{percent}");
            with_thread_language(language, || {
                app.settings.language = language.into();
                for frame in frames {
                    let (mut out, used) =
                        render_frame(&mut app, &ctx, screen, scale, frame, &draw);
                    if dir.is_some() {
                        textures.apply(&out.textures_delta);
                    }
                    if frame >= 3 {
                        assert_eq!(out.pixels_per_point, scale, "{case}");
                        check_layout(&ctx, screen, used, &case);
                        let bounds = |label: &str| {
                            out.shapes.iter().find_map(|s| {
                                label_rect(&s.shape, screen.intersect(s.clip_rect), label)
                            })
                        };
                        for old in &previous {
                            assert!(bounds(old).is_none(), "{case}: stale {old:?}");
                        }
                        previous = keys.iter().map(|key| tr(key)).collect();
                        let widths: Vec<_> = previous
                            .iter()
                            .map(|label| {
                                let (rect, clip, elided) = bounds(label)
                                    .unwrap_or_else(|| panic!("{case}: missing {label:?}"));
                                assert!(
                                    !elided && rect.is_positive()
                                        && clip.expand(1.).contains_rect(rect),
                                    "{case}: clipped {label:?}"
                                );
                                (rect.width() * scale).round() as usize
                            })
                            .collect();
                        if name == "settings" && language == "en" {
                            let (rect, ..) = bounds(&tr("options.language")).expect("language label");
                            let x = (rect.left() * scale).round() as i32;
                            assert_eq!(x, *language_left.get_or_insert(x), "{case}: label shifted");
                        }
                        if original.is_empty() {
                            original = widths;
                        } else if language == "en" {
                            assert_eq!(widths, original, "{case}: original measurements lost");
                        } else {
                            assert_ne!(widths, original, "{case}: stale measurements");
                        }
                        if let Some(dir) = &dir {
                            let pixels = [w * percent / 100, h * percent / 100];
                            let canvas = paint(&ctx, &mut out, &textures, pixels, 1);
                            let path = dir.join(format!("{case}.png"));
                            canvas.save(&path, (0, 0, canvas.w, canvas.h));
                        }
                    }
                    for id in &out.textures_delta.free {
                        textures.0.remove(id);
                    }
                    out.textures_delta.clear();
                }
            });
        }
    }
}

#[test]
fn live_language_refreshes_open_panels() {
    const COLUMNS: [(DockerPlace, DockerTab); 4] = [
        (DockerPlace::Left, DockerTab::Objects),
        (DockerPlace::LeftInner, DockerTab::Assistant),
        (DockerPlace::RightInner, DockerTab::AiGenerate),
        (DockerPlace::Right, DockerTab::Properties),
    ];
    const PROMPT: &str = "A blue ferry at sunset";
    live_switch(
        "panels",
        [4 * PANEL[0], PANEL[1]],
        &[
            "docker.objects", "docker.search_layers",
            "docker.properties", "docker.find_properties",
            "docker.assistant", "assistant.tagline",
            "docker.ai_generate", "aigen.prompt", "aigen.mock",
        ],
        |app| {
            // An inner column moves to the edge if the outer one is empty.
            let mut layout = COLUMNS;
            layout.sort_by_key(|(place, _)| place.is_inner());
            for (place, tab) in layout {
                app.move_docker(tab, place, None);
            }
            app.ai_image.mode = Mode::Create;
            app.ai_image.prompt = PROMPT.into();
        },
        |app, ui| {
            for (i, (place, tab)) in COLUMNS.into_iter().enumerate() {
                assert!(app.docker_shown(tab));
                assert_eq!(app.docker_place(tab), Some(place));
                let rect = Rect::from_min_size(
                    egui::pos2((i * PANEL[0]) as f32, 0.),
                    egui::vec2(PANEL[0] as f32, PANEL[1] as f32),
                );
                let mut column = ui.new_child(egui::UiBuilder::new().id_salt(i).max_rect(rect));
                column.set_clip_rect(rect);
                super::dockers::dockers(app, &mut column, place);
                if ui.ctx().cumulative_frame_nr() >= 3 {
                    let extra = column
                        .data(|d| d.get_temp::<f32>(Id::new("docker_overflow")))
                        .expect("measured panel");
                    assert!(extra <= 1., "{tab:?} too wide by {extra} pt");
                }
            }
            assert_eq!(app.ai_image.prompt, PROMPT);
        },
    );
    live_switch(
        "connections",
        PANEL,
        &["conn.overview", "conn.overview_text", "conn.title"],
        |_| {},
        |app, ui| {
            egui::ScrollArea::vertical().show(ui, |ui| super::connections::section(app, ui));
            assert!(!app.assistant_capabilities.busy());
        },
    );
    live_switch(
        "settings",
        [1024, 780],
        &["options.general", "options.language", "options.search_settings"],
        |app| app.options_page = super::options::OptionsPage::GlobalGeneral,
        |app, ui| {
            let mut close = false;
            super::options::options_dialog(app, ui.ctx(), &mut close);
            assert!(!close);
        },
    );
    live_switch(
        "welcome",
        [1024, 680],
        &["welcome.get_started", "welcome.workspace", "welcome.new_document"],
        |app| {
            app.show_welcome = true;
            app.welcome_tab = WelcomeTab::GetStarted;
        },
        super::welcome::welcome_screen,
    );
    live_switch(
        "search",
        [760, 620],
        &["docker.assistant"],
        |app| {
            app.command_search.open();
            app.command_search.query = "Fangcu".into();
        },
        |app, ui| {
            super::command_search::show(app, ui.ctx());
            assert!(app.command_search.open);
            assert_eq!(app.command_search.query, "Fangcu");
            let row = app
                .command_search
                .entries
                .iter()
                .find(|f| f.target == super::command_search::Target::Panel(DockerTab::Assistant))
                .expect("assistant panel result");
            let expected = super::command_search::Found::panel(DockerTab::Assistant);
            assert_eq!(row.place, expected.place);
        },
    );
}
