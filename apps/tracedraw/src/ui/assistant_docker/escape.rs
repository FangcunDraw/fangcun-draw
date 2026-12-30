//! egui releases focus on Escape before the drawing handles its shortcuts.
//! Only route the key back to controls shown in the preceding pass.
use super::{enabled, App, DockerTab, SectionId};
use crate::assistant::{
    panel_input::{self, BoxAction, BoxContext},
    request::RequestId,
};
use egui::{Context, Id, Key, Modifiers, Response, Ui};

const CONTROLS: [&str; 6] = [
    "assistant_instruction_box",
    "assistant.move_distance",
    "assistant.preview_section",
    "assistant.preview_btn",
    "assistant.preview_apply",
    "assistant.preview_cancel",
];

fn control(key: &str) -> Id {
    Id::new(("assistant_escape_control", key))
}

type Steps = [Option<Id>; crate::assistant::preview_diff::MAX_ROWS];

// Arrow navigation can move focus at the end of a pass. Retain all
// visible steps, not just the one that had focus while being painted.
pub(super) fn remember_steps(app: &App, ctx: &Context, steps: Steps) {
    let pass = ctx.cumulative_pass_nr();
    ctx.data_mut(|data| {
        data.insert_temp(control("assistant.diff_include"), (pass, app.engine.instance(), steps));
    });
}

pub(super) fn remember(app: &App, response: &Response, key: &str) {
    let pass = response.ctx.cumulative_pass_nr();
    response.ctx.data_mut(|data| {
        data.insert_temp(control(key), (pass, app.engine.instance(), response.id));
    });
}

fn route() -> Id {
    Id::new("assistant_escape_pass")
}

#[derive(Clone, Copy)]
struct Route {
    pass: u64,
    drawing: u64,
    held: bool,
}

pub(crate) fn release(ctx: &Context) {
    // A press and release can arrive together. In that case reserve()
    // records the final key state while the editor still needs this pass.
    if ctx.input(|i| i.key_released(Key::Escape) && !i.key_pressed(Key::Escape)) {
        ctx.data_mut(|d| d.remove::<Route>(route()));
    }
}

/// The drawing calls this for plain Escape after menus and dialogs.
pub(crate) fn reserve(app: &mut App, ctx: &Context, first_press: bool) -> bool {
    let pass = ctx.cumulative_pass_nr();
    let drawing = app.engine.instance();
    let owns_key = enabled(app)
        && app.docker_shown(DockerTab::Assistant)
        && ctx.memory(|m| {
            if !first_press {
                return m
                    .data
                    .get_temp::<Route>(route())
                    .is_some_and(|r| r.held && r.drawing == drawing);
            }
            let step_focused = m.data
                .get_temp::<(u64, u64, Steps)>(control("assistant.diff_include"))
                .is_some_and(|(last, instance, ids)| {
                    last + 1 == pass
                        && instance == drawing
                        && ids.into_iter().flatten().any(|id| m.had_focus_last_frame(id))
                });
            step_focused || CONTROLS.iter().any(|key| {
                m.data.get_temp::<(u64, u64, Id)>(control(key)).is_some_and(
                    |(last, instance, id)| {
                        last + 1 == pass && instance == drawing && m.had_focus_last_frame(id)
                    },
                )
            })
        });
    if !owns_key {
        app.assistant_panel.was_focused = false;
        ctx.data_mut(|d| d.remove::<Route>(route()));
        return false;
    }
    let held = ctx.input(|i| i.key_down(Key::Escape));
    ctx.data_mut(|d| d.insert_temp(route(), Route { pass, drawing, held }));
    if !first_press {
        ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape));
    }
    true
}

pub(crate) fn reserved(app: &App, ctx: &Context) -> bool {
    let pass = ctx.cumulative_pass_nr();
    ctx.data(|d| d.get_temp::<Route>(route()))
        .is_some_and(|r| r.pass == pass && r.drawing == app.engine.instance())
}

/// A folded editor still follows the same overlay, request, preview order.
pub(super) fn folded(app: &mut App, ui: &mut Ui) {
    let request = panel_input::current_request(app);
    let context = BoxContext {
        composing: app.assistant_panel.ime.is_composing(),
        overlay_open: app
            .assistant_panel
            .clarification
            .as_ref()
            .is_some_and(|c| c.overlay_open),
        request_pending: request.is_some(),
        preview_open: app.assistant_preview.is_some() || app.assistant_sequence.is_some(),
    };
    let action = panel_input::take_box_action(ui, context, false);
    handle(app, ui.ctx(), request, action);
}

pub(super) fn handle(app: &mut App, ctx: &Context, request: Option<RequestId>, action: BoxAction) {
    let box_id = Id::new("assistant_instruction_box");
    match action {
        BoxAction::CloseOverlay => {
            if let Some(clarification) = app.assistant_panel.clarification.as_mut() {
                clarification.overlay_open = false;
            }
            if !app.assistant_panel.is_folded(SectionId::Instruction) {
                ctx.memory_mut(|m| m.request_focus(box_id));
                app.assistant_panel.was_focused = true;
            }
        }
        BoxAction::CancelRequest => {
            if request.is_some_and(|id| app.assistant_requests.cancel(id)) {
                app.assistant_panel.notice = Some(panel_input::Notice::Cancelled);
                panel_input::restore_canvas_focus(ctx, box_id);
            }
        }
        BoxAction::CancelPreview => {
            panel_input::cancel_pending(app);
            panel_input::restore_canvas_focus(ctx, box_id);
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::assistant::{movement::MoveDirection, preview};
    use tracedraw_core::{Rect, ShapeKind};

    fn drawing() -> App {
        let mut app = App::headless();
        app.settings.assistant_panel = true;
        app.show_welcome = false;
        app.open_docker(DockerTab::Assistant);
        let id = app
            .new_shape(ShapeKind::Rect {
                rect: Rect::new(10., 10., 40., 30.),
                radius: 0.,
                corners: None,
            })
            .expect("rectangle");
        app.select(vec![id]);
        app
    }

    fn draw(app: &mut App, ctx: &Context, events: Vec<egui::Event>) -> egui::PlatformOutput {
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(720., 4000.),
            )),
            events,
            ..Default::default()
        };
        let mut out = ctx.run_ui(input, |ui| {
            // Match the root frame's order, including the drawing shortcuts.
            app.keyboard(ui.ctx());
            let _ = ui.interact(
                egui::Rect::from_min_max(egui::pos2(340., 0.), egui::pos2(720., 4000.)),
                Id::new("drawing"),
                egui::Sense::click_and_drag(),
            );
            ui.set_width(320.);
            if app.docker_shown(DockerTab::Assistant) {
                super::super::assistant(app, ui);
            }
        });
        out.textures_delta.clear();
        out.platform_output
    }

    fn frame(app: &mut App, ctx: &Context, escape_events: &[bool]) {
        let events = escape_events
            .iter()
            .map(|&pressed| egui::Event::Key {
                key: Key::Escape,
                physical_key: None,
                pressed,
                repeat: false,
                modifiers: Modifiers::NONE,
            })
            .collect();
        draw(app, ctx, events);
    }

    fn click(app: &mut App, ctx: &Context, pos: egui::Pos2) {
        for pressed in [true, false] {
            draw(
                app,
                ctx,
                vec![
                    egui::Event::PointerMoved(pos),
                    egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: Modifiers::NONE,
                    },
                ],
            );
        }
    }

    fn control_id(ctx: &Context, key: &str) -> Id {
        ctx.data(|d| d.get_temp::<(u64, u64, Id)>(control(key)))
            .expect(key)
            .2
    }

    fn previewing() -> App {
        let mut app = drawing();
        app.assistant_move.distance_text = "10".into();
        app.assistant_preview = Some(preview::build(&app, MoveDirection::Up, 10.).unwrap());
        panel_input::remember_move_preview(&mut app);
        app
    }

    fn focus(app: &mut App, ctx: &Context, key: &str) {
        frame(app, ctx, &[]);
        let id = control_id(ctx, key);
        ctx.memory_mut(|m| m.request_focus(id));
        frame(app, ctx, &[]);
        assert!(ctx.memory(|m| m.has_focus(id)), "{key}");
    }

    #[test]
    fn escape_after_clicking_preview_follows_focus_back_to_the_drawing() {
        for back_to_canvas in [false, true] {
            let mut app = drawing();
            let ctx = crate::theme::ui_context();
            let selection = app.selection.clone();
            let revision = app.engine.revision();
            let undo = app.engine.undo_len();
            app.assistant_move.distance_text = "10".into();
            frame(&mut app, &ctx, &[]);
            let id = control_id(&ctx, "assistant.preview_btn");
            let pos = ctx.read_response(id).expect("preview button").rect.center();
            click(&mut app, &ctx, pos);
            assert!(app.assistant_preview.is_some());
            if back_to_canvas {
                click(&mut app, &ctx, egui::pos2(500., 100.));
            }
            frame(&mut app, &ctx, &[true, false]);
            if back_to_canvas {
                assert!(app.selection.is_empty());
            } else {
                assert_eq!(app.selection, selection);
                assert!(app.assistant_preview.is_none());
                assert!(app.assistant_panel.last_batch.is_none());
            }
            assert_eq!(app.assistant_move.distance_text, "10");
            assert_eq!(app.engine.revision(), revision);
            assert_eq!(app.engine.undo_len(), undo);
        }
    }

    fn prepare_button(app: &mut App, ctx: &Context) -> Response {
        app.assistant_move.distance_text = "10".into();
        app.assistant_panel.folded_sections.fold(SectionId::Preview);
        ctx.enable_accesskit();
        frame(app, ctx, &[]);
        let tree = draw(app, ctx, Vec::new()).accesskit_update.unwrap();
        let label = crate::i18n::tr("assistant.teach_prepare");
        let (node_id, _) = tree
            .nodes
            .iter()
            .find(|(_, node)| {
                node.role() == egui::accesskit::Role::Button
                    && node.label().unwrap_or_default() == label
            })
            .expect("prepare button");
        let id = ctx.viewport(|v| {
            v.prev_pass.widgets.layers()
                .flat_map(|(_, widgets)| widgets)
                .find(|w| w.id.accesskit_id() == *node_id)
                .map(|w| w.id)
        });
        ctx.read_response(id.expect("prepare widget")).unwrap()
    }

    #[test]
    fn escape_after_teaching_prepare_respects_the_preview_and_canvas_focus() {
        for (settle, canvas) in [(false, false), (true, false), (true, true)] {
            let mut app = drawing();
            let ctx = crate::theme::ui_context();
            let selection = app.selection.clone();
            let before = (app.engine.revision(), app.engine.undo_len());
            let prepare = prepare_button(&mut app, &ctx);
            click(&mut app, &ctx, prepare.rect.center());
            assert!(app.assistant_preview.is_some());
            assert!(!app.assistant_panel.is_folded(SectionId::Preview));
            if settle {
                frame(&mut app, &ctx, &[]);
            }
            let heading = super::super::section_key(SectionId::Preview);
            assert!(ctx.memory(|m| m.has_focus(heading)));
            if canvas {
                click(&mut app, &ctx, egui::pos2(500., 100.));
            }
            frame(&mut app, &ctx, &[true, false]);
            if canvas {
                assert!(app.selection.is_empty());
            } else {
                assert_eq!(app.selection, selection);
                assert!(app.assistant_preview.is_none());
                assert!(app.assistant_panel.last_batch.is_none());
                assert!(app.move_lesson.is_none());
            }
            assert_eq!((app.engine.revision(), app.engine.undo_len()), before);
        }
    }

    #[test]
    fn enter_toggles_the_teaching_preview_heading_without_applying_the_move() {
        let mut app = drawing();
        let ctx = crate::theme::ui_context();
        let before = (app.engine.revision(), app.engine.undo_len());
        prepare_button(&mut app, &ctx).request_focus();
        let enter = || {
            [true, false]
                .into_iter()
                .map(|pressed| egui::Event::Key {
                    key: Key::Enter,
                    physical_key: None,
                    pressed,
                    repeat: false,
                    modifiers: Modifiers::NONE,
                })
                .collect()
        };
        draw(&mut app, &ctx, enter());
        assert!(app.assistant_preview.is_some());
        assert!(!app.assistant_panel.is_folded(SectionId::Preview));
        draw(&mut app, &ctx, enter());
        assert!(app.assistant_panel.is_folded(SectionId::Preview));
        assert!(app.assistant_preview.is_some());
        assert_eq!((app.engine.revision(), app.engine.undo_len()), before);
    }

    #[test]
    fn escape_in_move_controls_cancels_only_the_preview_then_returns_to_the_canvas() {
        for (key, folded) in [
            ("assistant.move_distance", false),
            ("assistant.preview_apply", false),
            ("assistant.preview_cancel", true),
        ] {
            let mut app = previewing();
            let ctx = crate::theme::ui_context();
            let selection = app.selection.clone();
            let revision = app.engine.revision();
            let undo = app.engine.undo_len();
            if folded {
                app.assistant_panel.folded_sections.fold(SectionId::Instruction);
            }
            focus(&mut app, &ctx, key);
            frame(&mut app, &ctx, &[true]);
            assert_eq!(app.selection, selection, "{key}");
            assert!(app.assistant_preview.is_none(), "{key}");
            assert!(app.assistant_panel.last_batch.is_none());
            assert_eq!(app.assistant_move.distance_text, "10");
            assert_eq!(app.engine.revision(), revision);
            assert_eq!(app.engine.undo_len(), undo);
            frame(&mut app, &ctx, &[true]);
            assert_eq!(app.selection, selection, "held Escape after {key}");
            frame(&mut app, &ctx, &[false]);
            assert!(ctx.data(|d| d.get_temp::<Route>(route())).is_none());
            frame(&mut app, &ctx, &[true, false]);
            assert!(app.selection.is_empty(), "canvas Escape after {key}");
        }
    }

    #[test]
    fn escape_on_a_preview_step_keeps_the_drawing_selection() {
        for (sequence, distance) in [(false, "10.00"), (true, "3.00"), (true, "4.00")] {
            let mut app = if sequence { drawing() } else { previewing() };
            if sequence {
                app.assistant_panel.input = "上移 3 毫米，右移 4 毫米".into();
                assert!(matches!(
                    panel_input::submit(&mut app),
                    panel_input::SubmitOutcome::Previewed { steps: 2, .. }
                ));
                app.assistant_panel.folded_sections.fold(SectionId::Instruction);
            }
            let ctx = crate::theme::ui_context();
            let selection = app.selection.clone();
            let before = (app.engine.revision(), app.engine.undo_len());
            ctx.enable_accesskit();
            frame(&mut app, &ctx, &[]);
            let tree = draw(&mut app, &ctx, vec![]).accesskit_update.unwrap();
            let (node, _) = tree
                .nodes
                .iter()
                .find(|(_, n)| {
                    n.role() == egui::accesskit::Role::CheckBox
                        && n.label().unwrap_or_default().contains(distance)
                })
                .expect("preview step");
            let id = ctx.viewport(|v| {
                v.prev_pass.widgets.layers()
                    .flat_map(|(_, widgets)| widgets)
                    .find(|w| w.id.accesskit_id() == *node)
                    .map(|w| w.id)
            });
            let id = id.expect("preview checkbox");
            ctx.memory_mut(|m| m.request_focus(id));
            // Also cover a focus change after paint with no intervening pass.
            if distance != "4.00" {
                frame(&mut app, &ctx, &[]);
            }
            assert!(ctx.memory(|m| m.has_focus(id)));
            frame(&mut app, &ctx, &[true, false]);
            assert_eq!(app.selection, selection);
            assert!(app.assistant_preview.is_none());
            assert!(app.assistant_sequence.is_none());
            assert!(app.assistant_panel.last_batch.is_none());
            assert_eq!((app.engine.revision(), app.engine.undo_len()), before);
            frame(&mut app, &ctx, &[true, false]);
            assert!(app.selection.is_empty());
        }
    }

    #[test]
    fn escape_in_the_instruction_box_closes_the_overlay_before_the_canvas() {
        let mut app = drawing();
        let ctx = crate::theme::ui_context();
        let selection = app.selection.clone();
        app.assistant_panel.input = "放大".into();
        assert_eq!(
            panel_input::submit(&mut app),
            panel_input::SubmitOutcome::NeedsClarification
        );
        focus(&mut app, &ctx, "assistant_instruction_box");
        frame(&mut app, &ctx, &[true, false]);
        assert_eq!(app.selection, selection);
        assert!(!app.assistant_panel.clarification.as_ref().unwrap().overlay_open);
        assert!(ctx.memory(|m| m.has_focus(Id::new("assistant_instruction_box"))));
    }

    #[test]
    fn a_dialog_consumes_escape_before_the_assistant() {
        use crate::ui::dialogs::Dialog;
        let mut app = previewing();
        let ctx = crate::theme::ui_context();
        let selection = app.selection.clone();
        focus(&mut app, &ctx, "assistant_instruction_box");
        app.dialog = Dialog::About;
        frame(&mut app, &ctx, &[true, false]);
        assert!(matches!(app.dialog, Dialog::None));
        assert_eq!(app.selection, selection);
        assert!(app.assistant_preview.as_ref().unwrap().is_valid(&app));
    }

    #[test]
    fn hidden_panels_and_previous_drawings_do_not_keep_escape() {
        for switch in [false, true] {
            let ctx = crate::theme::ui_context();
            let mut app = drawing();
            let selection = app.selection.clone();
            if switch {
                app.new_document();
            }
            let previous = app.engine.instance();
            focus(&mut app, &ctx, "assistant.move_distance");
            if switch {
                app.switch_document(0);
                assert_ne!(app.engine.instance(), previous);
                app.select(selection);
            } else {
                app.close_docker(DockerTab::Assistant);
            }
            assert!(!app.selection.is_empty());
            frame(&mut app, &ctx, &[true, false]);
            assert!(app.selection.is_empty());
        }
    }

    #[test]
    fn escape_while_composing_leaves_the_preview_and_selection_alone() {
        let mut app = previewing();
        let ctx = crate::theme::ui_context();
        focus(&mut app, &ctx, "assistant_instruction_box");
        let preedit = egui::Event::Ime(egui::ImeEvent::Preedit {
            text: "zi".into(),
            active_range_chars: None,
        });
        draw(&mut app, &ctx, vec![preedit]);
        assert!(app.assistant_panel.ime.is_composing());
        frame(&mut app, &ctx, &[true, false]);
        assert!(app.assistant_preview.as_ref().unwrap().is_valid(&app));
    }

    #[test]
    fn a_folded_editor_dismisses_one_pending_action_at_a_time() {
        use crate::assistant::protocol::PlanContext;
        let mut app = previewing();
        let ctx = crate::theme::ui_context();
        app.assistant_panel.folded_sections.fold(SectionId::Instruction);
        app.assistant_panel.clarification = panel_input::clarify("放大");
        let plan = PlanContext::take(&app, "preview");
        let request = app.assistant_requests.begin(&plan, app.engine.instance());
        focus(&mut app, &ctx, "assistant.preview_apply");
        frame(&mut app, &ctx, &[true, false]);
        assert!(!app.assistant_panel.clarification.as_ref().unwrap().overlay_open);
        assert!(app.assistant_requests.is_pending(request));
        focus(&mut app, &ctx, "assistant.preview_apply");
        frame(&mut app, &ctx, &[true, false]);
        assert!(!app.assistant_requests.is_pending(request));
        assert!(app.assistant_preview.as_ref().unwrap().is_valid(&app));
    }

    #[test]
    fn offline_preview_buttons_do_not_claim_the_main_previews_escape() {
        use super::super::comparison;
        let app = previewing();
        let ctx = crate::theme::ui_context();
        let offline = crate::assistant::sequence::from_text(&app, "右移 2 毫米").unwrap();
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            let _ = comparison::draw(ui, &app, comparison::Preview::Sequence(&offline));
        });
        out.textures_delta.clear();
        for key in ["assistant.preview_apply", "assistant.preview_cancel"] {
            assert!(ctx.data(|d| d.get_temp::<(u64, u64, Id)>(control(key))).is_none());
        }
    }
}
