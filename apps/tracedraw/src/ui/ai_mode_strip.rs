//! A fixed, keyboard-accessible mode selector for the image docker.
use crate::ui::panel_scroll::PanelScroll;
use super::{scrolls_together, tr, App, Mode, RichText, RichTip, Tokens, Ui};
use crate::ai_panel_chrome::ModeSwitch;
use crate::ui::{
    ai_docker,
    btn_icons::{self, B},
};
use egui::{pos2, vec2, Color32, Id, Key, Rect, Sense};

const MODES: [Mode; 4] = [Mode::Create, Mode::Remix, Mode::Vector, Mode::Draw];

fn tab_id(mode: Mode) -> Id {
    Id::new(("aigen_tab", mode as u8))
}

fn arrow(ui: &Ui, current: Mode) -> Option<Mode> {
    ui.input_mut(|i| {
        let key = i.events.iter().find_map(|e| match e {
            egui::Event::Key {
                key,
                pressed: true,
                modifiers,
                ..
            } if modifiers.is_none() && matches!(key, Key::ArrowLeft | Key::ArrowRight) => {
                Some(*key)
            }
            _ => None,
        })?;
        i.consume_key(egui::Modifiers::NONE, key)
            .then(|| ModeSwitch::adjacent(&MODES, current, key == Key::ArrowRight))
    })
}

fn segment(ui: &mut Ui, rect: Rect, mode: Option<Mode>, selected: bool) -> egui::Response {
    let (icon, short, tip) = match mode {
        Some(Mode::Create) => (B::Picture, "aigen.tab_create", "aigen.mode_create"),
        Some(Mode::Remix) => (B::Refresh, "aigen.tab_remix", "aigen.mode_remix"),
        Some(Mode::Vector) => (B::Smooth, "aigen.tab_vector", "aigen.mode_vector"),
        Some(Mode::Draw) => (B::Pencil, "aigen.tab_draw", "aigen.mode_draw"),
        None => (B::Book, "", "aigen.info"),
    };
    let id = mode.map(tab_id).unwrap_or_else(|| Id::new("aigen_about"));
    let name = tr(tip);
    let response = ui.interact(rect, id, Sense::click()).rich_tip(&name);
    response.widget_info(|| {
        egui::WidgetInfo::selected(
            egui::WidgetType::SelectableLabel,
            response.enabled(),
            selected,
            &name,
        )
    });
    let painter = ui.painter().with_clip_rect(ui.clip_rect().intersect(rect));
    let ink = if selected {
        Color32::WHITE
    } else {
        Tokens::text()
    };
    if selected || response.hovered() {
        painter.rect_filled(
            rect,
            5.,
            if selected {
                Tokens::accent()
            } else {
                Tokens::tab_active()
            },
        );
    }
    if response.has_focus() {
        painter.rect_stroke(
            rect.shrink(1.),
            4.,
            egui::Stroke::new(1.5, ink),
            egui::StrokeKind::Inside,
        );
    }
    if mode.is_none() {
        btn_icons::draw(
            &painter,
            Rect::from_center_size(rect.center(), vec2(16., 16.)),
            "font_manager.show_details",
            ink,
        );
    } else {
        let label = painter.layout_no_wrap(tr(short), egui::FontId::proportional(12.), ink);
        let fits = label.size().x + 21. <= rect.width();
        let center = if fits {
            rect.center() - vec2((label.size().x + 4.) / 2., 0.)
        } else {
            rect.center()
        };
        btn_icons::draw_b(
            &painter,
            Rect::from_center_size(center, vec2(15., 15.)),
            icon,
            // The picture glyph has a paper fill. Use the themed icon
            // palette to keep its mountains visible on a selected tab.
            if mode == Some(Mode::Create) { Tokens::icon() } else { ink },
        );
        if fits {
            painter.galley(
                pos2(center.x + 11., center.y - label.size().y / 2.),
                label,
                ink,
            );
        }
    }
    response
}

pub(super) fn show(app: &mut App, ui: &mut Ui) {
    let width = ui.available_width();
    // Two full rows on narrow dockers. The information control keeps its
    // own place, and the modes keep their IDs across line breaks.
    let cols = if width < 296. { 2 } else { 4 };
    let rows = MODES.len() / cols;
    let (_, strip) = ui.allocate_space(vec2(width, 2. + 28. * rows as f32));
    ui.painter().rect_filled(strip, 7., Tokens::tab_strip());
    let cell = (width - 30.) / cols as f32;
    let mut next = None;
    for (index, mode) in MODES.into_iter().enumerate() {
        let area = Rect::from_min_size(
            strip.min
                + vec2(
                    2. + cell * (index % cols) as f32,
                    2. + 28. * (index / cols) as f32,
                ),
            vec2((cell - 2.).max(1.), 26.),
        );
        let response = segment(
            ui,
            area,
            Some(mode),
            !app.ai_image.info && app.ai_image.mode == mode,
        );
        if response.clicked() {
            next = Some(mode);
        } else if response.has_focus() {
            ui.memory_mut(|m| {
                m.set_focus_lock_filter(
                    response.id,
                    egui::EventFilter {
                        horizontal_arrows: true,
                        ..Default::default()
                    },
                )
            });
            if let Some(mode) = arrow(ui, mode) {
                // A newly focused tab does not have its arrow lock yet.
                // Do not let egui also move focus at the end of this pass.
                ui.memory_mut(|m| m.move_focus(egui::FocusDirection::None));
                next = Some(mode);
            }
        }
    }
    let info = Rect::from_center_size(strip.right_center() - vec2(15., 0.), vec2(26., 26.));
    if segment(ui, info, None, app.ai_image.info).clicked() {
        app.ai_image.info = !app.ai_image.info;
    } else if let Some(mode) = next {
        app.ai_image.choose_mode(mode);
        app.ai_image.info = false;
        ui.memory_mut(|m| m.request_focus(tab_id(mode)));
    }
}

/// Draw uses its own request and cancel path. Keep those actions visible
/// just like Generate, leaving the potentially long response in the scroll.
pub(super) fn drawing_page(app: &mut App, ui: &mut Ui) {
    let key = Id::new("aigen_draw_actions_height");
    let height = ui.data(|d| d.get_temp::<f32>(key)).unwrap_or(76.);
    let room = ui.available_height();
    let together = scrolls_together(room, height);
    let scroll = egui::ScrollArea::vertical()
        .id_salt("aigen_draw")
        .auto_shrink([false, false]);
    let scroll = if together {
        scroll
    } else {
        scroll.max_height(room - height)
    };
    let shortcut = scroll
        .show_panel(ui, |ui| {
            ui.set_width(ui.available_width() - 10.);
            ui.label(RichText::new(tr("aigen.draw_title")).strong());
            ui.label(
                RichText::new(tr("aigen.draw_about"))
                    .color(Tokens::text_dim())
                    .size(11.),
            );
            if together {
                ai_docker::ai_drawing(app, ui);
                None
            } else {
                let ctrl_enter = ai_docker::request(app, ui);
                ai_docker::outcome(app, ui);
                Some(ctrl_enter)
            }
        })
        .inner;
    if let Some(ctrl_enter) = shortcut {
        let top = ui.cursor().top();
        ui.separator();
        ai_docker::draw_actions(app, ui, ctrl_enter);
        let measured = ui.cursor().top() - top;
        if (height - measured).abs() > 0.5 {
            ui.data_mut(|d| d.insert_temp(key, measured));
            ui.ctx().request_repaint();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::ai_generate;
    use super::*;
    use egui::{Event, Modifiers, Pos2, RawInput};

    fn example() -> App {
        let mut app = App::headless();
        app.settings.ai_enabled = true;
        app.settings.ai.mock = true;
        app.ai_image.prompt = "A blue poster".into();
        app.ai_image.remix_prompt = "A green border".into();
        app
    }

    #[test]
    fn ui_pr409_shots() {
        let ctx = crate::theme::ui_context();
        let mut app = example();
        let frame = |app: &mut App, width: f32, events| {
            let bounds = Rect::from_min_size(Pos2::ZERO, vec2(width, 600.));
            let mut create_center = None;
            let mut out = ctx.run_ui(
                RawInput {
                    screen_rect: Some(bounds),
                    events,
                    ..Default::default()
                },
                |ui| {
                    ai_generate(app, ui);
                    // end_pass swaps the widget lists. Read this pass while
                    // it is current, especially on a 560 to 180 point resize.
                    for mode in MODES {
                        let tab = ctx.read_response(tab_id(mode)).expect("mode available");
                        assert!(
                            bounds.contains_rect(tab.rect),
                            "{mode:?} at {width} points: {:?} outside {bounds:?}",
                            tab.rect
                        );
                        if mode == Mode::Create {
                            create_center = Some(tab.rect.center());
                        }
                    }
                    let info = ctx.read_response(Id::new("aigen_about")).expect("info");
                    assert!(
                        bounds.contains_rect(info.rect),
                        "info at {width} points: {:?} outside {bounds:?}",
                        info.rect
                    );
                },
            );
            out.textures_delta.clear();
            create_center.expect("Create tab")
        };
        let key = |key, modifiers| Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        };
        frame(&mut app, 180., vec![]);
        ctx.memory_mut(|m| m.request_focus(tab_id(Mode::Create)));
        for (width, expected) in [
            (180., Mode::Remix),
            (240., Mode::Vector),
            (340., Mode::Draw),
            (560., Mode::Create),
        ] {
            frame(&mut app, width, vec![]);
            frame(&mut app, width, vec![key(Key::ArrowRight, Modifiers::NONE)]);
            assert_eq!(app.ai_image.mode, expected);
            assert_eq!(ctx.memory(|m| m.focused()), Some(tab_id(expected)));
        }
        frame(&mut app, 180., vec![]);
        frame(&mut app, 180., vec![key(Key::ArrowLeft, Modifiers::SHIFT)]);
        assert_eq!(app.ai_image.mode, Mode::Create);
        frame(&mut app, 180., vec![key(Key::ArrowLeft, Modifiers::NONE)]);
        assert_eq!(app.ai_image.mode, Mode::Draw);
        let info = Id::new("aigen_about");
        ctx.memory_mut(|m| m.request_focus(info));
        frame(&mut app, 340., vec![]);
        let pos = frame(&mut app, 340., vec![key(Key::Enter, Modifiers::NONE)]);
        assert!(app.ai_image.info);
        for pressed in [true, false] {
            frame(
                &mut app,
                340.,
                vec![
                    Event::PointerMoved(pos),
                    Event::PointerButton {
                        pos,
                        pressed,
                        button: egui::PointerButton::Primary,
                        modifiers: Modifiers::NONE,
                    },
                ],
            );
        }
        assert!(!app.ai_image.info);
        assert_eq!(app.ai_image.mode, Mode::Create);
        let edit = Id::new("aigen_prompt");
        ctx.memory_mut(|m| m.request_focus(edit));
        frame(&mut app, 340., vec![]);
        frame(&mut app, 240., vec![key(Key::ArrowLeft, Modifiers::NONE)]);
        assert_eq!(ctx.memory(|m| m.focused()), Some(edit));
        assert_eq!(app.ai_image.mode, Mode::Create);
        assert_eq!(app.ai_image.prompt, "A blue poster");
        assert_eq!(app.ai_image.remix_prompt, "A green border");
        assert!(app.ai_image.sent.is_empty());
        crate::batch_shot::render("409", 340., 640., |ui| ai_generate(&mut app, ui));
    }

    #[test]
    fn consecutive_arrows_move_focus_exactly_one_tab_at_a_time() {
        let ctx = crate::theme::ui_context();
        let mut app = example();
        for width in [180., 340.] {
            let mut frame = |key: Option<Key>| {
                let mut input = RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(width, 90.))),
                    ..Default::default()
                };
                if let Some(key) = key {
                    for pressed in [true, false] {
                        input.events.push(Event::Key {
                            key,
                            physical_key: None,
                            pressed,
                            repeat: false,
                            modifiers: Modifiers::NONE,
                        });
                    }
                }
                let mut out = ctx.run_ui(input, |ui| show(&mut app, ui));
                out.textures_delta.clear();
                app.ai_image.mode
            };
            frame(None);
            ctx.memory_mut(|m| m.request_focus(tab_id(Mode::Create)));
            // No settling frame after a tab has gained focus.
            for (key, expected) in [
                (Key::ArrowRight, Mode::Remix),
                (Key::ArrowRight, Mode::Vector),
                (Key::ArrowRight, Mode::Draw),
                (Key::ArrowRight, Mode::Create),
                (Key::ArrowLeft, Mode::Draw),
                (Key::ArrowLeft, Mode::Vector),
                (Key::ArrowLeft, Mode::Remix),
                (Key::ArrowLeft, Mode::Create),
            ] {
                assert_eq!(frame(Some(key)), expected);
                assert_eq!(ctx.memory(|m| m.focused()), Some(tab_id(expected)));
            }
        }
    }

    #[test]
    fn primary_action_stays_visible_while_the_form_scrolls() {
        assert!(scrolls_together(239., 100.));
        assert!(!scrolls_together(240., 100.));
        for (mode, scroll, key) in [
            (Mode::Create, "aigen_scroll", "aigen.start_generate"),
            (Mode::Draw, "aigen_draw", "ai.draw"),
        ] {
            let ctx = crate::theme::ui_context();
            ctx.enable_accesskit();
            let mut app = example();
            app.ai_image.mode = mode;
            app.ai.output = vec!["A result line".into(); 40];
            let bounds = Rect::from_min_size(Pos2::ZERO, vec2(280., 480.));
            let title = tr(key);
            let mut frame = |offset: f32| {
                let mut out = ctx.run_ui(
                    RawInput {
                        screen_rect: Some(bounds),
                        ..Default::default()
                    },
                    |ui| {
                        let id = ui.make_persistent_id(egui::IdSalt::new(scroll));
                        if let Some(mut state) = egui::scroll_area::State::load(&ctx, id) {
                            state.offset.y = offset;
                            state.store(&ctx, id);
                        }
                        ai_generate(&mut app, ui);
                    },
                );
                out.textures_delta.clear();
                out.platform_output.accesskit_update.and_then(|u| {
                    u.nodes.iter().find_map(|(_, n)| {
                        if n.role() == egui::accesskit::Role::Button
                            && n.label().is_some_and(|s| s.ends_with(&title))
                        {
                            n.bounds()
                        } else {
                            None
                        }
                    })
                })
            };
            for _ in 0..3 {
                frame(0.);
            }
            let before = frame(0.).expect("primary action");
            let after = frame(150.).expect("visible after scroll");
            assert!(before.y0 > 0. && before.y1 <= 480.5, "{mode:?}: {before:?}");
            assert!(
                (before.y0 - after.y0).abs() < 1.,
                "{mode:?}: {before:?} -> {after:?}"
            );
        }
    }
}
