//! Render the actual start page, including its keyboard and pointer targets.

use super::*;
use crate::i18n::with_thread_language;
use egui::{vec2, Context, Event, FullOutput, Pos2, RawInput, Rect, Vec2};
use std::path::{Path, PathBuf};

fn setup() -> (Context, App) {
    let ctx = crate::theme::ui_context();
    App::setup_context(&ctx);
    let mut app = App::headless();
    app.show_welcome = true;
    app.welcome_tab = WelcomeTab::GetStarted;
    app.settings.welcome_entry = Some(WelcomeTab::GetStarted);
    app.settings.thanks_card_seen = true;
    app.settings.recent_files.clear();
    app.settings.recent_pinned.clear();
    (ctx, app)
}

fn frame(ctx: &Context, app: &mut App, size: Vec2, scale: f32, events: Vec<Event>) -> FullOutput {
    let screen = Rect::from_min_size(Pos2::ZERO, size);
    let mut input = RawInput {
        screen_rect: Some(screen),
        events,
        ..Default::default()
    };
    input
        .viewports
        .entry(egui::ViewportId::ROOT)
        .or_default()
        .native_pixels_per_point = Some(scale);
    let mut out = ctx.run_ui(input, |ui| {
        welcome_screen(app, ui);
        assert!(ui.min_rect().right() <= screen.right() + 1.0, "{:?}", ui.min_rect());
    });
    assert_eq!(out.pixels_per_point, scale);
    out.textures_delta.clear();
    out
}

fn label(out: &FullOutput, text: &str) -> Rect {
    fn find(shape: &egui::Shape, text: &str) -> Option<Rect> {
        match shape {
            egui::Shape::Text(t) if t.galley.text() == text => {
                Some(t.galley.rect.translate(t.pos.to_vec2()))
            }
            egui::Shape::Vec(v) => v.iter().find_map(|s| find(s, text)),
            _ => None,
        }
    }
    out.shapes
        .iter()
        .find_map(|shape| find(&shape.shape, text))
        .unwrap_or_else(|| panic!("missing {text:?}"))
}

#[test]
fn narrow_start_page_stacks_cards_at_each_scale() {
    for language in ["en", "zh-CN"] {
        with_thread_language(language, || {
            for scale in [1.0, 1.5, 2.0] {
                let (ctx, mut app) = setup();
                app.settings.welcome_entry = None;
                let files = [
                    PathBuf::from("missing/long/path/to/a/recent/drawing/first.tdraw"),
                    PathBuf::from("missing/second.tdraw"),
                ];
                app.settings.recent_files = files.to_vec();
                let width = 360.0 / scale;
                // Include a short viewport where even the guide must scroll.
                frame(&ctx, &mut app, vec2(width, 480.0 / scale), scale, vec![]);
                let size = vec2(width, 1600.0);
                for tiles in [false, true] {
                    app.settings.recent_as_tiles = tiles;
                    frame(&ctx, &mut app, size, scale, vec![]);
                    let out = frame(&ctx, &mut app, size, scale, vec![]);
                    let cards = [
                        "welcome.new_document",
                        "welcome.new_from_template",
                        "tpl.card_band",
                        "tpl.poster_dots",
                    ]
                    .map(|key| label(&out, &tr(key)));
                    assert!(cards.windows(2).all(|p| p[1].top() > p[0].bottom()));
                    assert!(cards.iter().all(|r| r.left() >= 0.0 && r.right() <= width + 1.0));
                    ctx.viewport(|v| {
                        for (_, widgets) in v.prev_pass.widgets.layers() {
                            for w in widgets {
                                if w.sense.senses_click() && w.interact_rect.is_positive() {
                                    assert!(
                                        w.rect.left() >= -1.0 && w.rect.right() <= width + 1.0,
                                        "{language} at {scale}: {:?}",
                                        w.rect
                                    );
                                }
                            }
                        }
                    });
                    if !crate::files::WEB {
                        let [first, second] = files.each_ref().map(|path| {
                            ctx.read_response(recent_row_id(path)).expect("card").rect
                        });
                        assert!(first.bottom() <= second.top() && first.left() == second.left());
                        assert!(second.right() <= width + 1.0);
                        assert!(first.contains_rect(
                            ctx.read_response(pin_recent_id(&files[0])).expect("pin").rect
                        ));
                    }
                }
            }
        });
    }
}

#[test]
fn empty_start_page_tracks_language_without_saving_an_implicit_choice() {
    let (ctx, mut app) = setup();
    app.settings.language.clear();
    for (code, name) in [("en", "English"), ("zh-CN", "中文（简体）"), ("en", "English")] {
        with_thread_language(code, || {
            let size = vec2(1024.0, 680.0);
            let out = frame(&ctx, &mut app, size, 1.0, vec![]);
            let screen = Rect::from_min_size(Pos2::ZERO, size);
            assert!(screen.contains_rect(label(&out, name)));
            assert!(screen.contains_rect(label(&out, &tr("welcome.drag_here"))));
            if !crate::files::WEB {
                for key in ["welcome.no_recent", "welcome.recent_hint"] {
                    assert!(screen.contains_rect(label(&out, &tr(key))));
                }
            }
            assert!(app.settings.language.is_empty());
        });
    }
}

const DESKTOP: Vec2 = vec2(1200.0, 800.0);

fn click(ctx: &Context, app: &mut App, at: Pos2) {
    frame(ctx, app, DESKTOP, 1.0, vec![Event::PointerMoved(at)]);
    for pressed in [true, false] {
        let event = Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        frame(ctx, app, DESKTOP, 1.0, vec![event]);
    }
}

#[test]
fn start_cards_open_the_template_browser_or_one_unsaved_drawing() {
    for key in ["welcome.new_from_template", "welcome.new_document", "tpl.card_band"] {
        let (ctx, mut app) = setup();
        app.settings.show_new_document_dialog = false;
        let before = app.docs.len();
        frame(&ctx, &mut app, DESKTOP, 1.0, vec![]);
        let out = frame(&ctx, &mut app, DESKTOP, 1.0, vec![]);
        click(&ctx, &mut app, label(&out, &tr(key)).center());
        if key == "welcome.new_from_template" {
            assert!(matches!(app.dialog, crate::ui::dialogs::Dialog::NewFromTemplate(_)));
            assert_eq!(app.docs.len(), before);
        } else {
            assert!(!app.show_welcome && app.file.is_none());
            assert_eq!(app.docs.len(), before + 1);
            if key == "tpl.card_band" {
                let page = app.page_rect();
                assert_eq!((page.width(), page.height()), (90.0, 50.0));
                assert!(app.doc().all_layers().any(|l| !l.shapes.is_empty()));
            }
        }
    }
}

#[test]
fn recent_row_opens_the_chosen_file_once_and_reuses_its_tab() {
    if crate::files::WEB {
        return;
    }
    let (ctx, mut app) = setup();
    let dir = std::env::temp_dir().join(format!("td-welcome-recent-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("folder");
    let path = dir.join("design.tdraw");
    tracedraw_io::save_native(app.doc(), &path).expect("drawing");
    app.settings.recent_files = vec![path.clone()];
    let before = app.docs.len();
    for keyboard in [false, true] {
        app.show_welcome = true;
        frame(&ctx, &mut app, DESKTOP, 1.0, vec![]);
        let id = recent_row_id(&path);
        let row = ctx.read_response(id).expect("recent row").rect;
        if keyboard {
            ctx.memory_mut(|m| m.request_focus(id));
            frame(&ctx, &mut app, DESKTOP, 1.0, vec![]);
            let events = [true, false]
                .into_iter()
                .map(|pressed| Event::Key {
                    key: egui::Key::Enter,
                    physical_key: None,
                    pressed,
                    repeat: false,
                    modifiers: egui::Modifiers::NONE,
                })
                .collect();
            frame(&ctx, &mut app, DESKTOP, 1.0, events);
        } else {
            click(&ctx, &mut app, row.center());
        }
        assert!(!app.show_welcome);
        assert_eq!(app.file.as_deref(), Some(path.as_path()));
        assert_eq!(app.docs.len(), before + 1);
    }
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn recent_folders_shorten_with_the_available_width_and_hide_picker_uris() {
    let path = Path::new("/design/long/project/folder/my-customer/print/shop/design.tdraw");
    let narrow = recent_folder(path, 72.0);
    let wide = recent_folder(path, 280.0);
    assert!(narrow.contains('…') && narrow.ends_with("shop"));
    assert!(narrow.chars().count() < wide.chars().count());
    // The picker supplies Android paths even when this test runs on Windows.
    let picked = Path::new("/content/content:%2F%2Fprivate%2Fid/drawing.tdraw");
    assert_eq!(recent_folder(picked, 180.0), "");
}

#[test]
fn wide_start_keeps_tools_beside_quick_actions_above_recent_files() {
    let (ctx, mut app) = setup();
    app.settings.welcome_entry = None;
    let size = vec2(1200.0, 600.0);
    frame(&ctx, &mut app, size, 1.0, vec![]);
    let out = frame(&ctx, &mut app, size, 1.0, vec![]);
    let quick = label(&out, &tr("welcome.quick"));
    let heading = format!("{} · {}", tr("menu.fangcun"), tr("welcome.quick_tools"));
    let tools = label(&out, &heading);
    assert!(quick.right() < tools.left());
    assert!(quick.top() < tools.bottom() && tools.top() < quick.bottom());
    if !crate::files::WEB {
        let recent = label(&out, &tr("welcome.recent_documents"));
        assert!(label(&out, &tr("p07.title")).bottom() < recent.top());
    }
}

#[test]
fn start_tools_open_settings_and_the_chosen_image_mode() {
    use crate::ui::dialogs::Dialog;
    use crate::ui::menus::fangcun::Tool;
    for tool in [Tool::Settings, Tool::Remix, Tool::Vector] {
        let (ctx, mut app) = setup();
        app.settings.ai_enabled = true;
        let before = app.docs.len();
        frame(&ctx, &mut app, DESKTOP, 1.0, vec![]);
        let out = frame(&ctx, &mut app, DESKTOP, 1.0, vec![]);
        click(&ctx, &mut app, label(&out, &tr(tool.key())).center());
        if tool == Tool::Settings {
            assert!(matches!(app.dialog, Dialog::Options));
            assert_eq!(app.docs.len(), before);
        } else {
            assert!(!app.show_welcome);
            assert_eq!(app.docs.len(), before.max(1));
            let mode = if tool == Tool::Remix {
                crate::ai_image::Mode::Remix
            } else {
                crate::ai_image::Mode::Vector
            };
            assert!(app.ai_image.mode == mode && !app.ai_image.info);
        }
    }
}

#[test]
fn narrow_start_tools_fit_and_keep_their_order() {
    with_thread_language("zh-CN", || {
        for width in [180.0, 360.0] {
            let (ctx, mut app) = setup();
            let size = vec2(width, 1600.0);
            frame(&ctx, &mut app, size, 1.0, vec![]);
            let out = frame(&ctx, &mut app, size, 1.0, vec![]);
            let tools = crate::ui::menus::fangcun::START.map(|t| label(&out, &tr(t.key())));
            assert!(tools.iter().all(|r| r.left() >= 0.0 && r.right() <= width + 1.0));
            assert!(tools.windows(2).all(|p| p[1].top() >= p[0].top()));
        }
    });
}
