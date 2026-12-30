//! The checklist is bound to the preview, never to a widget or a document name.
use super::{
    hint, note, primary_button, secondary_button, tr, App, BannerVariant, HintBanner, RichTip,
    Tokens, Ui,
};
use crate::assistant::{
    intent::Intent,
    movement::MoveDirection,
    panel_input::{self, ApplyOutcome, Notice},
    preview::PreviewState,
    preview_diff::{layout, DiffLayout},
    sequence::SequencePreview,
};
use crate::i18n::trf;
use egui::RichText;
use tracedraw_core::geometry::Rect;

/// Keep the timeline arrow a fixed size in screen space, including reversed moves.
fn move_arrow(direction: MoveDirection, distance_mm: f64) -> egui::Vec2 {
    let (x, y) = direction.unit();
    egui::vec2(x as f32, -y as f32) * (14.0 * distance_mm.signum() as f32)
}

fn step_label(index: usize, intent: Intent, count: usize) -> String {
    let i = (index + 1).to_string();
    let n = count.to_string();
    match intent {
        Intent::Move {
            direction,
            distance_mm,
        } => trf(
            "assistant.sequence_step_move",
            &[
                ("i", &i),
                ("dir", &tr(direction.name_key())),
                ("mm", &format!("{distance_mm:.2}")),
                ("n", &n),
            ],
        ),
        Intent::ScaleFont { factor } => {
            // Two decimal places in the card's percentage need four in the multiplier.
            let mut shown = egui::emath::format_with_decimals_in_range(factor, 2..=4);
            // Typed percentages can be finer. Never label a real change as 1.00.
            if factor != 1.0 && shown.trim_end_matches('0') == "1." {
                shown = factor.to_string();
            }
            trf(
                "assistant.sequence_step_font",
                &[("i", &i), ("factor", &shown), ("n", &n)],
            )
        }
    }
}

fn side(ui: &mut Ui, key: &str, bounds: Rect, font: Option<f64>) {
    let mut text = trf(
        "assistant.preview_box",
        &[
            ("side", &tr(key)),
            ("x", &format!("{:.2}", bounds.x0)),
            ("y", &format!("{:.2}", bounds.y0)),
            ("w", &format!("{:.2}", bounds.width())),
            ("h", &format!("{:.2}", bounds.height())),
        ],
    );
    if let Some(pt) = font {
        text.push('\n');
        text.push_str(&trf("assistant.diff_font", &[("pt", &format!("{pt:.2}"))]));
    }
    note(ui, RichText::new(text).color(Tokens::text()).size(12.0));
}

/// Compare the whole selection. Font changes can leave the box unchanged,
/// for instance when a larger object surrounds the selected text.
fn boxes(ui: &mut Ui, before: Rect, after: Rect, fonts: (Option<f64>, Option<f64>)) {
    let original = |ui: &mut Ui| side(ui, "assistant.preview_before", before, fonts.0);
    let result = |ui: &mut Ui| side(ui, "assistant.preview_after", after, fonts.1);
    match layout(ui.available_width()) {
        DiffLayout::Stacked => {
            original(ui);
            ui.add_space(4.);
            result(ui);
        }
        DiffLayout::SideBySide => ui.columns(2, |columns| {
            if let [first, second] = columns {
                original(first);
                result(second);
            }
        }),
    }
}

pub(crate) enum Preview<'a> {
    Sequence(&'a SequencePreview),
    Move(&'a PreviewState),
}

pub(crate) enum Action {
    Check(usize, bool),
    Apply,
    Cancel,
    None,
}

fn cancel(ui: &mut Ui, owner: Option<&App>) -> Action {
    let key = "assistant.preview_cancel";
    let response = secondary_button(ui, true, key, tr(key), 32.).rich_tip(tr(key));
    if let Some(app) = owner {
        super::escape::remember(app, &response, key);
    }
    if response.clicked() {
        Action::Cancel
    } else {
        Action::None
    }
}

/// The asynchronous local parser and the instruction form keep separate
/// requests. This view cannot consume or update the other form's preview.
pub(crate) fn draw(ui: &mut Ui, app: &App, preview: Preview<'_>) -> Action {
    draw_card(ui, app, preview, false)
}

fn draw_card(ui: &mut Ui, app: &App, preview: Preview<'_>, main: bool) -> Action {
    let stale = match &preview {
        Preview::Sequence(plan) => plan.stale_reason(app),
        Preview::Move(plan) => plan.stale_reason(app),
    };
    if let Some(reason) = stale {
        HintBanner::show(ui, BannerVariant::Warning, Tokens::warning(), tr(reason));
        ui.add_space(6.);
        return cancel(ui, main.then_some(app));
    }

    HintBanner::show(
        ui,
        BannerVariant::Info,
        Tokens::info(),
        RichText::new(tr("assistant.diff_unchanged")).strong(),
    );
    ui.add_space(6.);
    ui.strong(tr("assistant.execution_timeline"));
    let mut change = None;
    let mut previous = None;
    let mut step_ids = [None; crate::assistant::preview_diff::MAX_ROWS];
    let mut row = |index, mut checked: bool, arrow: Option<egui::Vec2>, text: String| {
        use egui::{vec2, Align2, FontId, Stroke};
        let label = RichText::new(text).size(12.);
        let label = if checked {
            label
        } else {
            label.strikethrough()
        };
        let response = egui::Frame::NONE
            .inner_margin(egui::Margin {
                left: 24,
                ..Default::default()
            })
            .show(ui, |ui| ui.checkbox(&mut checked, label))
            .inner
            .rich_tip(tr("assistant.diff_include"));
        if let Some(slot) = step_ids.get_mut(index) {
            *slot = Some(response.id);
        }
        let center = response.rect.left_center() - vec2(14., 0.);
        let gap = vec2(0., 9.);
        let painter = ui.painter();
        if let Some(start) = previous {
            painter.line_segment([start, center - gap], Stroke::new(1., Tokens::border()));
        }
        previous = Some(center + gap);
        let color = if checked {
            Tokens::info()
        } else {
            Tokens::border()
        };
        if let Some(delta) = arrow {
            painter.arrow(center - delta * 0.5, delta, Stroke::new(1.6, color));
        } else {
            painter.text(
                center,
                Align2::CENTER_CENTER,
                "Aa",
                FontId::proportional(12.),
                color,
            );
        }
        if response.changed() {
            change = Some((index, checked));
        }
    };
    let (total, checked, count, before, after, fonts) = match preview {
        Preview::Sequence(plan) => {
            let list = &plan.choices;
            for (item, &(intent, count)) in list.diff.rows().iter().zip(&list.actions) {
                row(
                    item.step,
                    item.checked,
                    match intent {
                        Intent::Move {
                            direction,
                            distance_mm,
                        } => Some(move_arrow(direction, distance_mm)),
                        Intent::ScaleFont { .. } => None,
                    },
                    step_label(item.step, intent, count),
                );
            }
            let mut fonts = plan
                .steps
                .iter()
                .filter(|s| matches!(s.intent, Intent::ScaleFont { .. }));
            let sizes = fonts.next().map_or((None, None), |first| {
                (
                    first.font_before,
                    fonts.next_back().unwrap_or(first).font_after,
                )
            });
            (
                list.diff.total(),
                plan.len(),
                plan.target_count(),
                plan.before,
                plan.after,
                sizes,
            )
        }
        Preview::Move(plan) => {
            row(
                0,
                plan.checked,
                Some(move_arrow(plan.direction, plan.distance_mm)),
                trf(
                    "assistant.preview_summary",
                    &[
                        ("dir", &tr(plan.direction.name_key())),
                        ("mm", &format!("{:.2}", plan.distance_mm)),
                        ("n", &plan.len().to_string()),
                    ],
                ),
            );
            let count = if plan.checked { plan.len() } else { 0 };
            let after = if plan.checked {
                plan.after
            } else {
                plan.before
            };
            (
                1,
                usize::from(plan.checked),
                count,
                plan.before,
                after,
                (None, None),
            )
        }
    };
    if main {
        super::escape::remember_steps(app, ui.ctx(), step_ids);
    }
    ui.add_space(4.);
    hint(
        ui,
        &trf(
            "assistant.diff_selected",
            &[
                ("checked", &checked.to_string()),
                ("total", &total.to_string()),
            ],
        ),
    );
    ui.add_space(4.);
    boxes(ui, before, after, fonts);
    ui.add_space(8.);
    let key = "assistant.preview_apply";
    let text = trf(key, &[("n", &count.to_string())]);
    let apply = primary_button(ui, checked > 0 && count > 0, key, text.clone(), 36.)
        .rich_tip(text)
        .rich_disabled_tip(tr("assistant.diff_include"));
    if main {
        super::escape::remember(app, &apply, key);
    }
    ui.add_space(6.);
    let other = cancel(ui, main.then_some(app));
    if let Some((index, checked)) = change {
        // Never act on a same-frame Apply click for the old row set.
        ui.ctx().request_repaint();
        Action::Check(index, checked)
    } else if apply.clicked() {
        Action::Apply
    } else {
        other
    }
}

pub(super) fn show(app: &mut App, ui: &mut Ui) {
    let preview = if let Some(plan) = &app.assistant_sequence {
        Preview::Sequence(plan)
    } else if let Some(plan) = &app.assistant_preview {
        Preview::Move(plan)
    } else {
        return;
    };
    match draw_card(ui, app, preview, true) {
        Action::Check(index, checked) => {
            if let Err(error) = panel_input::check_step(app, index, checked) {
                app.assistant_panel.notice = Some(Notice::Sequence(error));
            }
            return;
        }
        Action::Cancel => {
            crate::assistant::teaching::exit(app);
            panel_input::cancel_pending(app);
            return;
        }
        Action::None => return,
        Action::Apply => {}
    }
    let precise = app
        .assistant_preview
        .as_ref()
        .map(|p| (p.direction, p.distance_mm));
    if let ApplyOutcome::Applied { steps, count } = panel_input::apply_current(app) {
        let n = count.to_string();
        app.status = if let Some((direction, mm)) = precise {
            panel_input::remember_move_applied(app, direction, mm, count);
            trf(
                "assistant.preview_applied",
                &[
                    ("dir", &tr(direction.name_key())),
                    ("mm", &format!("{mm:.2}")),
                    ("n", &n),
                ],
            )
        } else {
            trf(
                "assistant.sequence_applied",
                &[("steps", &steps.to_string()), ("n", &n)],
            )
        };
        panel_input::restore_canvas_focus(ui.ctx(), egui::Id::new("assistant_instruction_box"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::assistant::{batch::BatchError, preview};
    use egui::{accesskit::Role, Event, Pos2};
    use tracedraw_core::{ShapeId, ShapeKind};

    #[test]
    fn timeline_arrows_follow_the_signed_move_on_screen() {
        assert_eq!(move_arrow(MoveDirection::Up, 10.), egui::vec2(0., -14.));
        assert_eq!(move_arrow(MoveDirection::Down, 2.), egui::vec2(0., 14.));
        assert_eq!(move_arrow(MoveDirection::Up, -10.), egui::vec2(0., 14.));
        assert_eq!(move_arrow(MoveDirection::Left, -3.), egui::vec2(14., 0.));
    }

    #[test]
    fn checklist_preserves_fractional_font_percentages_from_cards() {
        use crate::assistant::workflow_cards::{WorkflowCard, WorkflowTemplate};

        let mut card = WorkflowCard::for_template(WorkflowTemplate::TitleUpFontScale);
        for (percent, expected) in [
            (0.25, "1.0025"),
            (-0.01, "0.9999"),
            (0.001, "1.00001"),
            (-0.001, "0.99999"),
            (0.0001, "1.000001"),
            (20.0, "1.20"),
        ] {
            card.params.font_percent = percent;
            let text = card.instruction().expect("valid card");
            let steps = crate::assistant::intent::parse_all(&text).expect("card steps");
            assert_eq!(
                step_label(1, steps[1], 1),
                trf(
                    "assistant.sequence_step_font",
                    &[("i", "2"), ("factor", expected), ("n", "1")],
                )
            );
        }
    }

    fn example() -> (App, ShapeId) {
        let mut app = App::headless();
        let id = app
            .new_shape(ShapeKind::Rect {
                rect: Rect::new(10., 10., 40., 30.),
                radius: 0.,
                corners: None,
            })
            .unwrap();
        app.select(vec![id]);
        app.engine.mark_saved();
        app.assistant_panel.input = "上移 3 毫米，右移 4 毫米，下移 2 毫米".into();
        assert!(matches!(
            panel_input::submit(&mut app),
            panel_input::SubmitOutcome::Previewed { steps: 3, .. }
        ));
        (app, id)
    }

    fn frame(
        ctx: &egui::Context,
        app: &mut App,
        width: f32,
        events: Vec<Event>,
    ) -> egui::FullOutput {
        ctx.enable_accesskit();
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    Pos2::ZERO,
                    egui::vec2(width, 900.),
                )),
                events,
                ..Default::default()
            },
            |ui| {
                show(app, ui);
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

    fn click(ctx: &egui::Context, app: &mut App, role: Role, label: &str) {
        let out = frame(ctx, app, 320., vec![]);
        let bounds = out
            .platform_output
            .accesskit_update
            .unwrap()
            .nodes
            .into_iter()
            .find_map(|(_, node)| {
                (node.role() == role && node.label().unwrap_or_default() == label)
                    .then(|| node.bounds())
                    .flatten()
            })
            .expect("visible control");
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
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
            );
        }
    }

    #[test]
    fn ui_pr356_shots() {
        let (mut app, id) = example();
        let revision = app.engine.revision();
        let undo = app.engine.undo_len();
        let original = app.doc().find_shape(id).unwrap().bounds();
        let ctx = crate::theme::ui_context();
        let label = step_label(
            0,
            app.assistant_sequence.as_ref().unwrap().steps[0].intent,
            1,
        );
        frame(&ctx, &mut app, 320., vec![]);
        click(&ctx, &mut app, Role::CheckBox, &label);
        let plan = app.assistant_sequence.as_ref().unwrap();
        assert_eq!(plan.len(), 2);
        assert_eq!(plan.steps[0].before, original);
        assert_eq!(plan.after, Rect::new(14., 8., 44., 28.));
        for width in [180., 320., 479., 480., 560.] {
            let output = frame(&ctx, &mut app, width, vec![]);
            let text_at = |key: &str| {
                let side = tr(key);
                output
                    .shapes
                    .iter()
                    .find_map(|s| match &s.shape {
                        egui::Shape::Text(t) if t.galley.text().starts_with(&side) => Some(t.pos),
                        _ => None,
                    })
                    .expect("visible text")
            };
            text_at("assistant.diff_unchanged");
            let before = text_at("assistant.preview_before");
            let after = text_at("assistant.preview_after");
            if width < 480. {
                assert!(before.y < after.y && (before.x - after.x).abs() < 1.);
            } else {
                assert!(before.x < after.x && (before.y - after.y).abs() < 1.);
            }
        }
        assert_eq!(app.engine.revision(), revision);
        assert_eq!(app.engine.undo_len(), undo);
        assert!(!app.engine.is_dirty());
        if std::env::var_os("FANGCUN_SHOTS").is_some() {
            crate::batch_shot::render("356", 320., 410., |ui| {
                super::super::card(ui, |ui| {
                    ui.strong(tr("assistant.sequence_section"));
                    show(&mut app, ui);
                });
            });
        }
        let apply = trf("assistant.preview_apply", &[("n", "1")]);
        frame(&ctx, &mut app, 320., vec![]);
        click(&ctx, &mut app, Role::Button, &apply);
        assert_eq!(
            app.doc().find_shape(id).unwrap().bounds(),
            Rect::new(14., 8., 44., 28.)
        );
        assert_eq!(app.engine.undo_len(), undo + 1);
        assert_eq!(panel_input::apply_current(&mut app), ApplyOutcome::Nothing);
        app.undo();
        assert_eq!(app.doc().find_shape(id).unwrap().bounds(), original);
        assert!(!app.engine.is_dirty());
    }

    #[test]
    fn execution_timeline_skips_middle_step_without_renumbering() {
        let (mut app, id) = example();
        let ctx = crate::theme::ui_context();
        let labels: Vec<_> = app
            .assistant_sequence
            .as_ref()
            .unwrap()
            .choices
            .actions
            .iter()
            .enumerate()
            .map(|(i, &(intent, count))| step_label(i, intent, count))
            .collect();
        let revision = app.engine.revision();
        frame(&ctx, &mut app, 320., vec![]);
        click(&ctx, &mut app, Role::CheckBox, &labels[1]);
        for width in [180., 340.] {
            let output = frame(&ctx, &mut app, width, vec![]);
            let update = output.platform_output.accesskit_update.unwrap();
            // AccessKit updates need not enumerate nodes in visual order.
            let mut rows: Vec<_> = update
                .nodes
                .iter()
                .filter(|(_, node)| node.role() == Role::CheckBox)
                .map(|(_, node)| {
                    let top = node.bounds().expect("visible step bounds").y0;
                    (top, node.label().expect("step label").to_owned())
                })
                .collect();
            rows.sort_by(|a, b| a.0.total_cmp(&b.0));
            assert!(rows.windows(2).all(|pair| pair[0].0 < pair[1].0));
            let visible: Vec<_> = rows.into_iter().map(|(_, label)| label).collect();
            assert_eq!(visible, labels);
        }
        assert_eq!(app.engine.revision(), revision);
        assert!(!app.engine.is_dirty());
        let expected = Rect::new(10., 11., 40., 31.);
        assert_eq!(app.assistant_sequence.as_ref().unwrap().after, expected);
        if std::env::var_os("FANGCUN_SHOTS").is_some() {
            crate::batch_shot::render("437", 320., 460., |ui| {
                super::super::card(ui, |ui| show(&mut app, ui));
            });
        }
        frame(&ctx, &mut app, 320., vec![]);
        click(
            &ctx,
            &mut app,
            Role::Button,
            &trf("assistant.preview_apply", &[("n", "1")]),
        );
        assert_eq!(app.doc().find_shape(id).unwrap().bounds(), expected);
    }

    #[test]
    fn preview_diff_empty_scope_cancel_and_stale_keep_the_original() {
        let (mut app, id) = example();
        let revision = app.engine.revision();
        let undo = app.engine.undo_len();
        for index in 0..3 {
            panel_input::check_step(&mut app, index, false).unwrap();
        }
        assert_eq!(panel_input::apply_current(&mut app), ApplyOutcome::Nothing);
        panel_input::check_step(&mut app, 1, true).unwrap();
        assert_eq!(app.assistant_sequence.as_ref().unwrap().len(), 1);
        assert!(panel_input::check_step(&mut app, 9, true).is_err());
        let ctx = crate::theme::ui_context();
        click(
            &ctx,
            &mut app,
            Role::Button,
            &tr("assistant.preview_cancel"),
        );
        assert!(app.assistant_sequence.is_none());
        assert!(app.assistant_panel.last_batch.is_none());
        app.assistant_preview = Some(preview::build(&app, MoveDirection::Up, 3.).unwrap());
        panel_input::remember_move_preview(&mut app);
        panel_input::check_step(&mut app, 0, false).unwrap();
        assert_eq!(panel_input::apply_current(&mut app), ApplyOutcome::Nothing);
        assert_eq!(preview::apply(&mut app), None);
        app.close_docker(crate::app::DockerTab::Assistant);
        assert!(app.assistant_preview.is_none());
        assert!(app.assistant_panel.last_batch.is_none());

        app.assistant_panel.input = "上移 3 毫米，右移 4 毫米".into();
        panel_input::submit(&mut app);
        panel_input::check_step(&mut app, 0, false).unwrap();
        app.select(Vec::new());
        assert!(panel_input::check_step(&mut app, 0, true).is_err());
        assert_eq!(
            panel_input::apply_current(&mut app),
            ApplyOutcome::Failed(BatchError::Stale)
        );
        assert_eq!(
            app.doc().find_shape(id).unwrap().bounds(),
            Rect::new(10., 10., 40., 30.)
        );
        assert_eq!(app.engine.revision(), revision);
        assert_eq!(app.engine.undo_len(), undo);
        assert!(!app.engine.is_dirty());
    }

    #[test]
    fn preview_diff_font_only_counts_text_and_keeps_deselected_moves_out_of_followups() {
        let (mut app, id) = example();
        panel_input::cancel_pending(&mut app);
        let text = app
            .new_shape(ShapeKind::Text {
                spans: vec![tracedraw_core::TextSpan::new("Sample", "Arial", 20.)],
                origin: tracedraw_core::Point::new(12., 18.),
                frame: None,
                align: Default::default(),
                para: Default::default(),
                on_path: None,
            })
            .unwrap();
        app.select(vec![id, text]);
        app.assistant_panel.input = "上移 3 毫米，字号增加 20%".into();
        panel_input::submit(&mut app);
        panel_input::check_step(&mut app, 0, false).unwrap();
        let plan = app.assistant_sequence.as_ref().unwrap();
        assert_eq!(plan.target_count(), 1);
        assert_eq!(plan.steps[0].font_before, Some(20.));
        assert_eq!(plan.steps[0].font_after, Some(24.));
        app.assistant_panel.input = "再往上 2 毫米".into();
        assert!(matches!(
            panel_input::submit(&mut app),
            panel_input::SubmitOutcome::Previewed {
                steps: 2,
                merged: true
            }
        ));
        let plan = app.assistant_sequence.as_ref().unwrap();
        assert_eq!(plan.steps[1].dy, 2.);
        panel_input::check_step(&mut app, 1, false).unwrap();
        assert_eq!(
            panel_input::apply_current(&mut app),
            ApplyOutcome::Applied { steps: 1, count: 1 }
        );
        assert_eq!(
            app.doc().find_shape(id).unwrap().bounds(),
            Rect::new(10., 10., 40., 30.)
        );
        let ShapeKind::Text { spans, .. } = &app.doc().find_shape(text).unwrap().kind else {
            panic!("expected text");
        };
        assert_eq!(spans[0].size_pt, 24.);
    }
}
