//! Edit local workflow defaults and pass an explicit preview to the assistant.

use super::{hint, primary_button, tr, App, SectionCard, SectionId, Tokens, Ui};
use crate::assistant::panel_input::{self, LastBatch};
use crate::assistant::workflow_cards::{
    CardError, CardPreview, WorkflowCard, WorkflowParams, WorkflowTemplate, FONT_PERCENT_MAX,
    FONT_PERCENT_MIN, MOVE_MM_MAX, MOVE_MM_MIN,
};
use crate::ui::{btn_icons::Ib, keyboard_actions};
use tracedraw_core::ShapeKind;

#[derive(Clone, Copy)]
struct Draft {
    open: bool,
    card: WorkflowCard,
    error: Option<(egui::Id, &'static str)>,
}

// A move affects every selected object, while a font change affects text only.
// Never let the title card move a neighbouring shape or guess which title to use.
fn workflow_blocked(app: &App) -> Option<&'static str> {
    if app.assistant_sequence.is_some() || app.assistant_preview.is_some() {
        return Some("assistant.workflow_pending");
    }
    if app.assistant_panel.clarification.is_some() {
        return Some("assistant.status_needs_clarification");
    }
    if panel_input::current_request(app).is_some() || app.assistant_panel.ime.is_composing() {
        return Some("assistant.workflow_busy");
    }
    if app.selection.len() == 1
        && app
            .selected_rc()
            .first()
            .is_some_and(|shape| matches!(shape.kind, ShapeKind::Text { .. }))
    {
        return None;
    }
    Some("assistant.workflow_target")
}

// Use the selection-only card preview even if the instruction box has a draft.
// The usual checklist owns confirmation, cancellation and the single undo step.
fn stage_workflow(app: &mut App, card: WorkflowCard) -> Result<(), &'static str> {
    if let Some(reason) = workflow_blocked(app) {
        return Err(reason);
    }
    let result = card.preview(app).map_err(|error| match error {
        CardError::Blocked | CardError::NoSelection => "assistant.notice_blocked",
        CardError::StepFailed(_) => "assistant.notice_step_failed",
        _ => "assistant.workflow_invalid",
    })?;
    let CardPreview::Sequence { preview, .. } = result else {
        return Err("assistant.workflow_invalid");
    };
    // A read-only move lesson can outlive its section. Never show two previews.
    crate::assistant::teaching::exit(app);
    // A follow-up belongs to this card, not to an earlier typed session.
    app.assistant_panel.sessions.pause();
    app.assistant_panel.last_batch = Some(LastBatch {
        instance: app.engine.instance(),
        revision: app.engine.revision(),
        page: app.page,
        scope: panel_input::scope::Scope::Selection,
        ids: preview.snapshot.objects.iter().map(|o| o.id).collect(),
        intents: preview.steps.iter().map(|step| step.intent).collect(),
        applied: false,
    });
    app.assistant_panel.notice = None;
    app.assistant_panel.folded_sections.unfold(SectionId::Sequence);
    app.assistant_sequence = Some(*preview);
    Ok(())
}

pub(super) fn show(app: &mut App, ui: &mut Ui, editable: bool) -> bool {
    let id = ui.make_persistent_id(("assistant_workflows", app.engine.instance()));
    let mut draft = ui
        .data(|d| d.get_temp::<Draft>(id))
        .unwrap_or_else(|| Draft {
            open: true,
            card: WorkflowCard::for_template(WorkflowTemplate::TitleUpFontScale),
            error: None,
        });
    let staged = super::card(ui, |ui| {
        let title = tr("assistant.workflow_cards");
        let header =
            SectionCard::disclosure(ui, id.with("header"), &title, draft.open, |ui, open| {
                SectionCard::title_bar(ui);
                SectionCard::chevron(ui, open, Tokens::text_dim());
                let label = egui::RichText::new(&title).font(crate::theme::bold(13.5));
                ui.add(egui::Label::new(label).truncate());
            });
        if header.clicked() {
            draft.open = !draft.open;
        }
        if !draft.open {
            return false;
        }
        ui.add_space(6.0);
        ui.push_id(id, |ui| editor(app, ui, &mut draft, editable)).inner
    });
    ui.data_mut(|d| d.insert_temp(id, draft));
    staged
}

fn editor(app: &mut App, ui: &mut Ui, draft: &mut Draft, editable: bool) -> bool {
    // Reuse the panel's guard result. Card preview rechecks it on the click.
    let blocked = workflow_blocked(app).or((!editable).then_some("assistant.notice_blocked"));
    let context = egui::Id::new((app.engine.revision(), app.page, app.selection.first()));
    let previous = draft.card;
    ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Wrap);
    if app.assistant_sequence.is_some() || app.assistant_preview.is_some() {
        ui.disable();
    }
    for (template, icon, key) in [
        (
            WorkflowTemplate::TitleUpFontScale,
            "preset.builtin_move_up_3_mm",
            "assistant.workflow_title",
        ),
        (
            WorkflowTemplate::SubtitleDownFontScale,
            "preset.builtin_move_down_3_mm",
            "assistant.workflow_subtitle",
        ),
    ] {
        let selected = draft.card.template == template;
        let button = Ib::selectable_text(selected, icon, tr(key))
            .min_size(egui::vec2(ui.available_width(), 28.0));
        let response = ui.add(button);
        keyboard_actions::mark(ui, &response);
        if response.clicked() && !selected {
            draft.card = WorkflowCard::for_template(template);
        }
    }

    // Keep in-progress numeric edits separate when changing templates.
    ui.push_id(draft.card.template, |ui| fields(ui, &mut draft.card.params));
    if draft.card != previous || blocked.is_some() {
        draft.error = None;
    }
    let invalid = draft.card.params.validate().is_err();
    let reason = blocked.or(invalid.then_some("assistant.workflow_invalid"));
    let preview = primary_button(
        ui,
        reason.is_none(),
        "assistant.preview_btn",
        tr("assistant.workflow_preview"),
        32.0,
    );
    if reason.is_none() && preview.clicked() {
        match stage_workflow(app, draft.card) {
            Ok(()) => {
                draft.error = None;
                return true;
            }
            Err(key) => draft.error = Some((context, key)),
        }
    }
    let error = draft
        .error
        .filter(|(stamp, _)| *stamp == context)
        .map(|(_, key)| key);
    let message = reason.or(error).unwrap_or("assistant.workflow_hint");
    hint(ui, &tr(message));
    false
}

fn fields(ui: &mut Ui, params: &mut WorkflowParams) {
    let mut distance = |ui: &mut Ui| {
        field(
            ui,
            "assistant.workflow_distance",
            &mut params.move_mm,
            0.1,
            MOVE_MM_MIN..=MOVE_MM_MAX,
        )
    };
    let mut font = |ui: &mut Ui| {
        field(
            ui,
            "assistant.workflow_font",
            &mut params.font_percent,
            1.0,
            FONT_PERCENT_MIN..=FONT_PERCENT_MAX,
        )
    };
    if ui.available_width() < 240.0 {
        distance(ui);
        font(ui);
    } else {
        ui.columns(2, |columns| {
            if let [left, right] = columns {
                distance(left);
                font(right);
            }
        });
    }
}

fn field(
    ui: &mut Ui,
    key: &str,
    value: &mut f64,
    speed: f64,
    range: std::ops::RangeInclusive<f64>,
) {
    let caption = ui.add(egui::Label::new(tr(key)).wrap());
    let response = ui
        .add_sized(
            [ui.available_width(), 28.0],
            egui::DragValue::new(value)
                .speed(speed)
                .range(range)
                .max_decimals(2),
        )
        .labelled_by(caption.id);
    keyboard_actions::mark(ui, &response);
}

#[cfg(test)]
mod tests {
    use super::{stage_workflow, workflow_blocked, SectionId};
    use crate::app::App;
    use crate::assistant::batch::BatchError;
    use crate::assistant::movement::MoveDirection;
    use crate::assistant::panel_input::{
        self, scope::Scope, ApplyOutcome, ClarifyChoice, ClarifyOutcome, SubmitOutcome,
    };
    use crate::assistant::workflow_cards::{WorkflowCard, WorkflowTemplate};
    use tracedraw_core::{Point, ShapeId, ShapeKind, TextSpan};

    fn title(app: &mut App) -> ShapeId {
        let id = app
            .new_shape(ShapeKind::Text {
                spans: vec![TextSpan::new("Title", "Arial", 24.0)],
                origin: Point::new(30.0, 40.0),
                frame: None,
                align: Default::default(),
                para: Default::default(),
                on_path: None,
            })
            .expect("title");
        app.select(vec![id]);
        id
    }

    fn check_title(app: &App, id: ShapeId, y: f64, size: f64) {
        let shape = app.doc().shape_on_page(id).expect("title");
        let ShapeKind::Text { origin, spans, .. } = &shape.kind else {
            panic!("expected text");
        };
        let anchor = shape.transform * *origin;
        assert!((anchor.x - 30.0).abs() < 0.01 && (anchor.y - y).abs() < 0.01);
        assert!((spans.first().expect("span").size_pt - size).abs() < 0.01);
    }

    #[test]
    fn title_preview_preserves_the_draft_and_applies_as_one_undo() {
        let mut app = App::headless();
        let id = title(&mut app);
        let card = WorkflowCard::for_template(WorkflowTemplate::TitleUpFontScale);
        app.assistant_panel.input = "unfinished draft".into();
        let revision = app.engine.revision();
        let undo = app.engine.undo_len();
        app.assistant_panel.folded_sections.fold(SectionId::Sequence);
        assert_eq!(workflow_blocked(&app), None);
        stage_workflow(&mut app, card).expect("preview");
        let preview = app.assistant_sequence.as_ref().expect("sequence");
        assert!(preview.is_valid(&app));
        assert_eq!(preview.len(), 2);
        let movement = &preview.steps[0];
        let before = app.view.rect_to_screen(movement.before);
        let after = app.view.rect_to_screen(movement.after);
        assert!((before.top() - after.top() - 3.0 * app.view.zoom).abs() < 0.01);
        assert!(!app.assistant_panel.is_folded(SectionId::Sequence));
        let batch = app.assistant_panel.last_batch.as_ref().expect("follow-up");
        assert_eq!(batch.ids, vec![id]);
        assert_eq!(batch.intents.len(), 2);
        assert!(!batch.applied);
        assert_eq!(app.assistant_panel.input, "unfinished draft");
        assert_eq!(app.engine.revision(), revision);
        check_title(&app, id, 40.0, 24.0);
        panel_input::cancel_pending(&mut app);
        assert!(app.assistant_sequence.is_none());
        assert_eq!(app.assistant_panel.input, "unfinished draft");
        assert_eq!(app.engine.revision(), revision);
        assert_eq!(app.engine.undo_len(), undo);
        assert!(app.assistant_panel.last_batch.is_none());

        stage_workflow(&mut app, card).expect("preview again");
        assert_eq!(
            panel_input::apply_current(&mut app),
            ApplyOutcome::Applied { steps: 2, count: 1 }
        );
        assert!(app.assistant_sequence.is_none());
        check_title(&app, id, 43.0, 28.8);
        assert_eq!(app.engine.undo_len(), undo + 1);
        app.undo();
        check_title(&app, id, 40.0, 24.0);
    }

    #[test]
    fn existing_previews_are_preserved_and_changed_selection_blocks_apply() {
        let mut app = App::headless();
        let other = title(&mut app);
        let id = title(&mut app);
        let revision = app.engine.revision();
        let card = WorkflowCard::for_template(WorkflowTemplate::TitleUpFontScale);
        let movement = crate::assistant::preview::build(&app, MoveDirection::Up, 5.0);
        app.assistant_preview = Some(movement.expect("move"));
        app.move_lesson = Some(crate::assistant::teaching::Lesson::Confirm);
        assert!(workflow_blocked(&app).is_some());
        assert!(stage_workflow(&mut app, card).is_err());
        assert!(app.assistant_sequence.is_none());
        assert_eq!(app.assistant_preview.as_ref().expect("move").dy, 5.0);
        panel_input::cancel_pending(&mut app);

        stage_workflow(&mut app, card).expect("sequence");
        assert!(app.move_lesson.is_none());
        let pending = app.assistant_sequence.clone();
        let subtitle = WorkflowCard::for_template(WorkflowTemplate::SubtitleDownFontScale);
        assert!(workflow_blocked(&app).is_some());
        assert!(stage_workflow(&mut app, subtitle).is_err());
        assert_eq!(app.assistant_sequence, pending);
        app.select(vec![other]);
        assert_eq!(
            panel_input::apply_current(&mut app),
            ApplyOutcome::Failed(BatchError::Stale)
        );
        assert_eq!(app.engine.revision(), revision);
        check_title(&app, id, 40.0, 24.0);
        check_title(&app, other, 40.0, 24.0);
    }

    #[test]
    fn staging_rejects_missing_targets_and_invalid_edits() {
        let mut app = App::headless();
        let mut card = WorkflowCard::for_template(WorkflowTemplate::TitleUpFontScale);
        assert!(stage_workflow(&mut app, card).is_err());
        assert!(app.assistant_sequence.is_none());
        title(&mut app);
        let revision = app.engine.revision();
        for (distance, percent) in [(0.0, 20.0), (3.0, 0.0), (3.0, f64::NAN)] {
            card.params.move_mm = distance;
            card.params.font_percent = percent;
            assert!(stage_workflow(&mut app, card).is_err());
            assert!(app.assistant_sequence.is_none());
            assert_eq!(app.engine.revision(), revision);
        }
        app.assistant_panel.input = "放大".into();
        assert_eq!(
            panel_input::submit(&mut app),
            panel_input::SubmitOutcome::NeedsClarification
        );
        let valid = WorkflowCard::for_template(WorkflowTemplate::TitleUpFontScale);
        assert_eq!(
            stage_workflow(&mut app, valid),
            Err("assistant.status_needs_clarification")
        );
        assert!(app.assistant_panel.clarification.is_some());
        assert!(app.assistant_sequence.is_none());
    }

    #[test]
    fn card_follow_ups_only_move_the_title_even_with_page_input_scope() {
        let mut app = App::headless();
        let other = title(&mut app);
        let id = title(&mut app);
        app.assistant_panel.scope = Scope::Page;
        app.assistant_panel.input = "再往下 2 毫米".into();
        let card = WorkflowCard::for_template(WorkflowTemplate::TitleUpFontScale);
        stage_workflow(&mut app, card).expect("preview");
        assert_eq!(app.assistant_panel.input, "再往下 2 毫米");
        assert_eq!(app.assistant_panel.scope, Scope::Page);
        assert_eq!(
            panel_input::submit(&mut app),
            SubmitOutcome::Previewed { steps: 3, merged: true }
        );
        check_title(&app, id, 40.0, 24.0);
        check_title(&app, other, 40.0, 24.0);
        assert_eq!(
            panel_input::apply_current(&mut app),
            ApplyOutcome::Applied { steps: 3, count: 1 }
        );
        check_title(&app, id, 41.0, 28.8);
        check_title(&app, other, 40.0, 24.0);

        app.assistant_panel.input = "再往上 2 毫米".into();
        assert_eq!(
            panel_input::submit(&mut app),
            SubmitOutcome::Previewed { steps: 1, merged: false }
        );
        assert_eq!(
            panel_input::apply_current(&mut app),
            ApplyOutcome::Applied { steps: 1, count: 1 }
        );
        assert_eq!(app.assistant_panel.scope, Scope::Page);
        check_title(&app, id, 43.0, 28.8);
        check_title(&app, other, 40.0, 24.0);
    }

    #[test]
    fn clarifying_a_follow_up_keeps_the_card_steps_and_the_selected_title() {
        use crate::assistant::sessions::{submit, Summary};

        let mut app = App::headless();
        let other = title(&mut app);
        let id = title(&mut app);
        app.assistant_panel.scope = Scope::Page;
        let undo = app.engine.undo_len();
        let card = WorkflowCard::for_template(WorkflowTemplate::TitleUpFontScale);
        stage_workflow(&mut app, card).expect("preview");
        app.assistant_panel.input = "再放大".into();
        assert_eq!(submit(&mut app), SubmitOutcome::NeedsClarification);
        app.assistant_panel.input = "new draft".into();
        assert_eq!(
            panel_input::choose(&mut app, ClarifyChoice::FontSize),
            ClarifyOutcome::Previewed { steps: 3 }
        );
        assert!(app.assistant_panel.clarification.is_none());
        assert_eq!(app.assistant_panel.input, "new draft");
        assert_eq!(app.assistant_panel.scope, Scope::Page);
        let rows = &app.settings.assistant_sessions.entries;
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].turns, [Summary::Clarification]);
        let turns = &app.assistant_panel.conversation.turns;
        assert_eq!(turns.len(), 2);
        assert_eq!(turns.back().expect("choice").rows(&app).len(), 5);
        check_title(&app, id, 40.0, 24.0);
        assert_eq!(
            panel_input::apply_current(&mut app),
            ApplyOutcome::Applied { steps: 3, count: 1 }
        );
        check_title(&app, id, 43.0, 34.56);
        check_title(&app, other, 40.0, 24.0);
        assert_eq!(app.engine.undo_len(), undo + 1);
        app.undo();
        check_title(&app, id, 40.0, 24.0);
    }

    #[test]
    fn a_clarified_follow_up_rechecks_selection_before_replacing_the_preview() {
        let mut app = App::headless();
        let other = title(&mut app);
        let id = title(&mut app);
        app.assistant_panel.scope = Scope::Page;
        let card = WorkflowCard::for_template(WorkflowTemplate::TitleUpFontScale);
        stage_workflow(&mut app, card).expect("preview");
        let preview = app.assistant_sequence.clone();
        app.assistant_panel.input = "接着缩小".into();
        assert_eq!(
            panel_input::submit(&mut app),
            SubmitOutcome::NeedsClarification
        );
        app.select(vec![other]);
        assert_eq!(
            panel_input::choose(&mut app, ClarifyChoice::FontSize),
            ClarifyOutcome::FollowUpInvalid
        );
        assert_eq!(
            app.assistant_panel.notice,
            Some(panel_input::Notice::FollowUpInvalid)
        );
        assert_eq!(app.assistant_sequence, preview);
        assert!(app.assistant_panel.clarification.is_none());
        let turns = &app.assistant_panel.conversation.turns;
        assert_eq!(turns.len(), 2);
        let turn = turns.back().expect("choice");
        assert_eq!(
            turn.rows_with_reply(&app).1,
            crate::i18n::tr("assistant.notice_follow_up_invalid")
        );
        panel_input::cancel_pending(&mut app);
        assert!(app.assistant_panel.last_batch.is_none());
        check_title(&app, id, 40.0, 24.0);
        check_title(&app, other, 40.0, 24.0);

        app.assistant_panel.input = "放大".into();
        assert_eq!(
            panel_input::submit(&mut app),
            SubmitOutcome::NeedsClarification
        );
        assert_eq!(
            panel_input::choose(&mut app, ClarifyChoice::FontSize),
            ClarifyOutcome::Previewed { steps: 1 }
        );
        assert_eq!(
            panel_input::apply_current(&mut app),
            ApplyOutcome::Applied { steps: 1, count: 2 }
        );
        check_title(&app, id, 40.0, 28.8);
        check_title(&app, other, 40.0, 28.8);
    }

    #[test]
    fn a_direct_move_clears_a_folded_question_about_another_title() {
        let mut app = App::headless();
        let second = title(&mut app);
        let first = title(&mut app);
        let card = WorkflowCard::for_template(WorkflowTemplate::TitleUpFontScale);
        stage_workflow(&mut app, card).expect("preview");
        assert_eq!(
            panel_input::apply_current(&mut app),
            ApplyOutcome::Applied { steps: 2, count: 1 }
        );
        app.assistant_panel.input = "再放大".into();
        assert_eq!(
            panel_input::submit(&mut app),
            SubmitOutcome::NeedsClarification
        );
        let action = panel_input::box_action(
            egui::Key::Escape,
            egui::Modifiers::NONE,
            panel_input::BoxContext {
                overlay_open: true,
                ..Default::default()
            },
        );
        let ctx = crate::theme::ui_context();
        let mut out = ctx.run_ui(Default::default(), |ui| {
            super::super::escape::handle(&mut app, ui.ctx(), None, action);
        });
        out.textures_delta.clear();
        let question = app.assistant_panel.clarification.as_ref().expect("question");
        assert!(!question.overlay_open);

        app.assistant_panel.input = "new draft".into();
        app.select(vec![second]);
        let direction = MoveDirection::Down;
        let moved = crate::assistant::movement::apply(&mut app, direction, 2.0).expect("move");
        crate::assistant::preview::cancel(&mut app);
        panel_input::remember_move_applied(&mut app, direction, 2.0, moved);
        assert!(app.assistant_panel.clarification.is_none());
        assert_eq!(
            panel_input::choose(&mut app, ClarifyChoice::FontSize),
            ClarifyOutcome::Failed(crate::assistant::sequence::SequenceError::Empty)
        );
        assert_eq!(app.assistant_panel.input, "new draft");
        assert!(app.assistant_sequence.is_none());
        let batch = app.assistant_panel.last_batch.as_ref().expect("new move");
        assert!(batch.applied && batch.still_valid(&app));
        assert_eq!(batch.ids, vec![second]);
        check_title(&app, first, 43.0, 28.8);
        check_title(&app, second, 38.0, 24.0);
    }

    #[test]
    fn page_scope_cannot_revive_a_deselected_card_target() {
        let mut app = App::headless();
        let id = title(&mut app);
        app.assistant_panel.scope = Scope::Page;
        let card = WorkflowCard::for_template(WorkflowTemplate::TitleUpFontScale);
        stage_workflow(&mut app, card).expect("preview");
        assert_eq!(
            panel_input::apply_current(&mut app),
            ApplyOutcome::Applied { steps: 2, count: 1 }
        );
        app.select(vec![]);
        app.assistant_panel.input = "再往下 2 毫米".into();
        assert_eq!(panel_input::submit(&mut app), SubmitOutcome::FollowUpInvalid);
        assert!(app.assistant_sequence.is_none());
        assert_eq!(app.assistant_panel.input, "再往下 2 毫米");
        assert_eq!(app.assistant_panel.scope, Scope::Page);
        check_title(&app, id, 43.0, 28.8);
    }

    #[test]
    fn a_card_follow_up_does_not_append_to_an_earlier_session() {
        use crate::assistant::sessions::{submit, Summary};

        let mut app = App::headless();
        let id = title(&mut app);
        app.assistant_panel.input = "上移 3 毫米".into();
        assert!(matches!(submit(&mut app), SubmitOutcome::Previewed { .. }));
        assert!(matches!(
            panel_input::apply_current(&mut app),
            ApplyOutcome::Applied { .. }
        ));
        app.select(vec![id]);
        let card = WorkflowCard::for_template(WorkflowTemplate::TitleUpFontScale);
        stage_workflow(&mut app, card).expect("preview");
        assert!(matches!(
            panel_input::apply_current(&mut app),
            ApplyOutcome::Applied { .. }
        ));
        app.assistant_panel.input = "再往下 2 毫米".into();
        assert_eq!(
            submit(&mut app),
            SubmitOutcome::Previewed { steps: 1, merged: false }
        );
        let rows = &app.settings.assistant_sessions.entries;
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].turns, [Summary::Up]);
        assert_eq!(rows[1].turns, [Summary::Down]);
    }

    #[test]
    fn only_a_single_editable_text_can_be_targeted() {
        let mut app = App::headless();
        let text = title(&mut app);
        let rect = app
            .new_shape(ShapeKind::Rect {
                rect: tracedraw_core::geometry::Rect::new(1.0, 2.0, 10.0, 20.0),
                radius: 0.0,
                corners: None,
            })
            .expect("shape");
        let card = WorkflowCard::for_template(WorkflowTemplate::TitleUpFontScale);
        for ids in [vec![rect], vec![text, rect]] {
            app.select(ids);
            assert_eq!(stage_workflow(&mut app, card), Err("assistant.workflow_target"));
        }
        app.select(vec![text]);
        app.run(tracedraw_core::Command::SetLocked {
            shapes: vec![text],
            locked: true,
        });
        assert!(stage_workflow(&mut app, card).is_err());
        assert!(app.assistant_sequence.is_none());
        check_title(&app, text, 40.0, 24.0);
    }

    #[test]
    fn subtitle_edits_respect_the_checklist_and_do_not_cross_documents() {
        let mut app = App::headless();
        let id = title(&mut app);
        let mut card = WorkflowCard::for_template(WorkflowTemplate::SubtitleDownFontScale);
        card.params.move_mm = 4.5;
        card.params.font_percent = -25.0;
        stage_workflow(&mut app, card).expect("preview");
        panel_input::check_step(&mut app, 1, false).expect("skip font change");
        assert_eq!(
            panel_input::apply_current(&mut app),
            ApplyOutcome::Applied { steps: 1, count: 1 }
        );
        check_title(&app, id, 35.5, 24.0);
        app.undo();
        check_title(&app, id, 40.0, 24.0);

        app.select(vec![id]);
        stage_workflow(&mut app, card).expect("preview again");
        app.new_document();
        let other = title(&mut app);
        assert!(!matches!(
            panel_input::apply_current(&mut app),
            ApplyOutcome::Applied { .. }
        ));
        check_title(&app, other, 40.0, 24.0);
    }

    #[test]
    fn workflow_controls_fit_without_staging_on_render() {
        let mut app = App::headless();
        title(&mut app);
        let revision = app.engine.revision();
        for width in [180.0, 340.0] {
            let ctx = crate::theme::ui_context();
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(width, 900.0),
                )),
                ..Default::default()
            };
            let mut out = ctx.run_ui(input, |ui| {
                super::show(&mut app, ui, true);
                assert!(ui.min_rect().width() <= width + 1.0);
            });
            out.textures_delta.clear();
            assert!(!out.shapes.is_empty());
            assert!(app.assistant_sequence.is_none());
            assert_eq!(app.engine.revision(), revision);
        }
    }
}
