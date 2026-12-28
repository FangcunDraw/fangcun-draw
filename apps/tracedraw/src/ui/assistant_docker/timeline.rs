//! Read-only transcript of local instructions. Apply and Cancel stay on
//! the existing, guarded preview controls.
use super::{tr, with_alpha, App, RichTip, Tokens, Ui};
use crate::assistant::message_timeline::{MessageStatus, Role, StepStatus, TimelineEntry};
use crate::assistant::panel_input::conversation::Turn;
use crate::i18n::trf;
use crate::ui::btn_icons::{self, Ib};
use egui::{vec2, Color32, Frame, Id, Label, RichText, Stroke};

#[path = "reply_feedback.rs"]
mod feedback;

pub(super) fn show(app: &mut App, ui: &mut Ui) {
    let mut action = None;
    render(app, ui, &mut action);
    if let Some(change) = action {
        change.apply(&mut app.settings.reply_votes);
        app.settings.save();
    }
}

fn render(app: &App, ui: &mut Ui, action: &mut Option<feedback::Change>) {
    feedback::clear_button(app, ui, action);
    let turns = &app.assistant_panel.conversation.turns;
    let Some(last) = turns.back() else { return };
    ui.add_space(6.);
    let id = ui.make_persistent_id(("assistant_transcript", app.engine.instance()));
    let older = turns.len() > 1
        && toggle(
            ui,
            id,
            "assistant.timeline_older",
            "assistant.timeline_recent",
            "assistant.timeline_history",
        );
    egui::ScrollArea::vertical()
        .id_salt((id, last.id, older))
        .max_height(252.)
        .auto_shrink([false, true])
        .show(ui, |ui| {
            ui.set_width((ui.available_width() - 8.).max(1.));
            for turn in turns.iter().filter(|t| older || t.id == last.id) {
                ui.push_id(turn.id, |ui| draw_turn(ui, turn, app, action));
            }
        });
}

fn draw_turn(ui: &mut Ui, turn: &Turn, app: &App, action: &mut Option<feedback::Change>) {
    let (rows, full_reply) = turn.rows_with_reply(app);
    let mut current = true;
    for entry in rows.entries() {
        match entry {
            TimelineEntry::Message {
                id,
                role,
                status,
                text,
            } => {
                let failed = *status == MessageStatus::Failed;
                let (icon, key, color) = match role {
                    Role::User => (
                        "preset.rename",
                        "assistant.timeline_you",
                        crate::theme::link_color(),
                    ),
                    _ if failed => (
                        "assistant.preview_cancel",
                        "assistant.timeline_failed",
                        Tokens::error(),
                    ),
                    _ => (
                        "comments.reply",
                        "assistant.timeline_reply",
                        Tokens::text_dim(),
                    ),
                };
                bubble(ui, color, false, |ui| {
                    heading(ui, icon, color, key);
                    let message = if *role == Role::User {
                        turn.input.as_str()
                    } else {
                        text
                    };
                    let key = ui.make_persistent_id(("expanded", *id));
                    message_text(ui, key, message);
                    if *role != Role::User {
                        feedback::buttons(app, ui, &turn.feedback_id, &full_reply, action);
                        elapsed(ui, "assistant.timeline_reads", turn.elapsed);
                        if let Some(time) = turn.applied {
                            elapsed(ui, "assistant.timeline_writes", time);
                        }
                    }
                });
            }
            TimelineEntry::Step {
                id, status, title, ..
            } => {
                let active = current && matches!(status, StepStatus::Pending | StepStatus::Running);
                current &= !active;
                let (icon, key, color) = match status {
                    StepStatus::Done => (
                        "assistant.preview_apply",
                        "assistant.timeline_done",
                        Tokens::success(),
                    ),
                    StepStatus::Failed => (
                        "assistant.preview_cancel",
                        "assistant.timeline_failed",
                        Tokens::error(),
                    ),
                    StepStatus::Skipped => (
                        "preset.delete",
                        "assistant.timeline_skip",
                        Tokens::text_dim(),
                    ),
                    _ if active => (
                        "assistant.input_submit",
                        "assistant.timeline_current",
                        Tokens::info(),
                    ),
                    _ => (
                        "assistant.preview_btn",
                        "assistant.timeline_waiting",
                        Tokens::text_dim(),
                    ),
                };
                ui.indent(("step", id), |ui| {
                    bubble(ui, color, active, |ui| {
                        heading(ui, icon, color, key);
                        ui.add(
                            Label::new(RichText::new(title).size(12.).color(Tokens::text())).wrap(),
                        );
                    });
                });
            }
        }
        ui.add_space(3.);
    }
}

fn elapsed(ui: &mut Ui, key: &str, time: std::time::Duration) {
    let took = crate::ui::time_text::duration_compact(time.as_secs_f64());
    ui.label(
        RichText::new(trf(key, &[("time", &took)]))
            .size(11.)
            .color(Tokens::text_dim()),
    );
}

fn bubble(ui: &mut Ui, color: Color32, active: bool, body: impl FnOnce(&mut Ui)) {
    let line = if active {
        Stroke::new(1.5, color)
    } else {
        Stroke::new(1., Tokens::border())
    };
    Frame::new()
        .fill(with_alpha(color, if active { 24 } else { 10 }))
        .stroke(line)
        .corner_radius(8.)
        .inner_margin(egui::Margin::same(6))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            body(ui);
        });
}

fn heading(ui: &mut Ui, icon: &str, color: Color32, key: &str) {
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 5.;
        let (rect, _) = ui.allocate_exact_size(vec2(16., 16.), egui::Sense::hover());
        btn_icons::draw(ui.painter(), rect, icon, color);
        ui.add(
            Label::new(
                RichText::new(tr(key))
                    .strong()
                    .size(12.)
                    .color(Tokens::text()),
            )
            .wrap(),
        );
    });
}

fn message_text(ui: &mut Ui, id: Id, text: &str) {
    let short: String = text
        .lines()
        .take(2)
        .collect::<Vec<_>>()
        .join("\n")
        .chars()
        .take(64)
        .collect();
    let long = short != text;
    let expanded = ui.data(|d| d.get_temp::<bool>(id)).unwrap_or_default();
    let content = if long && !expanded {
        format!("{short}…")
    } else {
        text.to_owned()
    };
    ui.add(Label::new(RichText::new(content).size(12.).color(Tokens::text())).wrap());
    if long {
        toggle(
            ui,
            id,
            "assistant.timeline_more",
            "assistant.timeline_less",
            "assistant.timeline_toggle",
        );
    }
}

fn toggle(ui: &mut Ui, id: Id, expand: &str, collapse: &str, tip: &str) -> bool {
    let mut open = ui.data(|d| d.get_temp::<bool>(id)).unwrap_or_default();
    let icon = if open {
        "assistant.clarify_font_shrink"
    } else {
        "assistant.clarify_font_grow"
    };
    let label = tr(if open { collapse } else { expand });
    let button = Ib::with_text(icon, RichText::new(label).size(12.)).min_size(vec2(0., 24.));
    if ui.add(button).rich_tip(tr(tip)).clicked() {
        open = !open;
        ui.data_mut(|d| d.insert_temp(id, open));
        ui.ctx().request_repaint();
    }
    open
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::assistant::panel_input::{self, ApplyOutcome, SubmitOutcome};
    use egui::{Event, Pos2};
    use tracedraw_core::{Rect, ShapeKind};

    fn sample() -> App {
        let mut app = App::headless();
        let id = app
            .new_shape(ShapeKind::Rect {
                rect: Rect::new(12., 10., 42., 32.),
                radius: 0.,
                corners: None,
            })
            .unwrap();
        app.select(vec![id]);
        app
    }

    fn preview(app: &mut App, text: &str) {
        app.assistant_panel.input = text.into();
        assert!(matches!(
            panel_input::submit(app),
            SubmitOutcome::Previewed { .. }
        ));
    }

    fn frame(ctx: &egui::Context, app: &App, width: f32, events: Vec<Event>) -> egui::FullOutput {
        ctx.enable_accesskit();
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(Pos2::ZERO, vec2(width, 720.))),
                events,
                ..Default::default()
            },
            |ui| {
                super::super::card(ui, |ui| render(app, ui, &mut None));
                assert!(
                    ui.min_rect().right() <= width + 1.,
                    "width={width} used={:?}",
                    ui.min_rect()
                );
            },
        );
        out.textures_delta.clear();
        out
    }

    fn texts(out: &egui::FullOutput) -> Vec<&str> {
        out.shapes
            .iter()
            .filter_map(|s| match &s.shape {
                egui::Shape::Text(t) => Some(t.galley.text()),
                _ => None,
            })
            .collect()
    }

    fn click(ctx: &egui::Context, app: &App, key: &str) {
        let out = frame(ctx, app, 320., vec![]);
        let bounds = out
            .platform_output
            .accesskit_update
            .unwrap()
            .nodes
            .into_iter()
            .find_map(|(_, n)| {
                (n.role() == egui::accesskit::Role::Button
                    && n.label().unwrap_or_default() == tr(key))
                .then(|| n.bounds())
                .flatten()
            })
            .expect("visible disclosure button");
        let pos = egui::pos2(
            ((bounds.x0 + bounds.x1) * 0.5) as f32,
            ((bounds.y0 + bounds.y1) * 0.5) as f32,
        );
        for pressed in [true, false] {
            frame(
                ctx,
                app,
                320.,
                vec![
                    Event::PointerMoved(pos),
                    Event::PointerButton {
                        pos,
                        pressed,
                        button: egui::PointerButton::Primary,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
            );
        }
    }

    #[test]
    fn ui_pr374_shots() {
        let mut app = sample();
        let ctx = crate::theme::ui_context();
        let rev = app.engine.revision();
        preview(&mut app, "上移 3 毫米再右移 2 毫米");
        for width in [180., 220., 280., 320., 340.] {
            let out = frame(&ctx, &app, width, vec![]);
            let labels = texts(&out);
            assert!(labels.contains(&tr("assistant.timeline_you").as_str()));
            assert!(labels.contains(&tr("assistant.timeline_reply").as_str()));
            assert_eq!(
                labels
                    .iter()
                    .filter(|s| **s == tr("assistant.timeline_current"))
                    .count(),
                1
            );
        }
        let first = app.assistant_panel.conversation.turns.front().unwrap();
        let model = first.rows(&app);
        let steps: Vec<_> = model
            .rows()
            .into_iter()
            .filter(|(_, k, _, _)| *k == "step")
            .collect();
        assert_eq!(steps.len(), 2);
        assert!(steps[0].3.contains("3.00") && steps[1].3.contains("2.00"));
        assert_eq!(app.engine.revision(), rev);
        assert!(matches!(
            panel_input::apply_current(&mut app),
            ApplyOutcome::Applied { steps: 2, .. }
        ));
        let changed = app.engine.revision();
        assert_ne!(rev, changed);
        let applied = app.assistant_panel.conversation.turns.front().unwrap();
        assert!(applied.applied.is_some());
        assert_eq!(
            applied
                .rows(&app)
                .rows()
                .iter()
                .filter(|row| row.2 == "done")
                .count(),
            2
        );
        preview(&mut app, "下移 1 毫米");
        if std::env::var_os("FANGCUN_SHOTS").is_some() {
            crate::batch_shot::render("374", 316., 556., |ui| {
                for turn in &app.assistant_panel.conversation.turns {
                    ui.push_id(turn.id, |ui| draw_turn(ui, turn, &app, &mut None));
                }
            });
        }
        click(&ctx, &app, "assistant.timeline_older");
        let earlier = frame(&ctx, &app, 320., vec![]);
        assert!(texts(&earlier).contains(&"上移 3 毫米再右移 2 毫米"));
        click(&ctx, &app, "assistant.timeline_recent");
        panel_input::cancel_pending(&mut app);
        let cancelled = frame(&ctx, &app, 320., vec![]);
        let labels = texts(&cancelled);
        assert!(labels.contains(&tr("assistant.timeline_skip").as_str()));
        assert!(!labels.contains(&tr("assistant.timeline_current").as_str()));
        assert_eq!(app.engine.revision(), changed);
    }

    #[test]
    fn long_message_wraps_and_toggles_without_submitting_again() {
        let mut app = sample();
        let ctx = crate::theme::ui_context();
        let text = "纸船 ".repeat(29);
        app.assistant_panel.input = text.clone();
        assert!(matches!(
            panel_input::submit(&mut app),
            SubmitOutcome::Unparsed(_)
        ));
        let short = frame(&ctx, &app, 320., vec![]);
        assert!(!texts(&short).contains(&text.trim()));
        click(&ctx, &app, "assistant.timeline_more");
        for width in [320., 180.] {
            let out = frame(&ctx, &app, width, vec![]);
            assert!(
                out.shapes.iter().any(|shape| matches!(&shape.shape,
                egui::Shape::Text(t) if t.galley.text() == text.trim() && t.galley.rows.len() > 1))
            );
        }
        click(&ctx, &app, "assistant.timeline_less");
        let short = frame(&ctx, &app, 320., vec![]);
        assert!(!texts(&short).contains(&text.trim()));
        assert!(texts(&short).contains(&tr("assistant.timeline_failed").as_str()));
        assert_eq!(app.assistant_panel.conversation.turns.len(), 1);
        assert_eq!(app.assistant_panel.input, text);
        assert!(app.assistant_sequence.is_none());
    }

    #[test]
    fn failed_or_stale_instruction_cannot_overwrite_the_pending_turn() {
        let mut app = sample();
        preview(&mut app, "上移 3 毫米");
        for _ in 0..10 {
            app.assistant_panel.input = "纸船".into();
            let _ = panel_input::submit(&mut app);
        }
        let turns = &app.assistant_panel.conversation.turns;
        assert_eq!(turns.len(), 6);
        let turn = turns.front().unwrap();
        assert!(turn
            .rows(&app)
            .rows()
            .iter()
            .any(|entry| entry.2 == "pending"));
        app.select(vec![]);
        let rev = app.engine.revision();
        assert!(matches!(
            panel_input::apply_current(&mut app),
            ApplyOutcome::Failed(_)
        ));
        let turn = app.assistant_panel.conversation.turns.front().unwrap();
        let rows = turn.rows(&app);
        assert!(rows
            .rows()
            .iter()
            .any(|entry| entry.1 == "step" && entry.2 == "failed"));
        assert_eq!(app.engine.revision(), rev);
        app.assistant_panel.forget_targets();
        assert!(app.assistant_panel.conversation.turns.is_empty());
    }
}
