//! One local preview at a time. Only the ordinary Apply control commits edits.
use super::{App, ApplyOutcome, LastBatch, SubmitOutcome};
use crate::i18n::tr;
use crate::ui::{btn_icons::Ib, tips::RichTip};
use std::collections::VecDeque;

#[derive(Clone, Debug, Default)]
pub(crate) struct Queue {
    drawing: Option<u64>,
    items: VecDeque<String>,
    preview: Option<LastBatch>,
    failed: bool,
    advance: bool,
}

impl Queue {
    pub(super) fn owns(&self, app: &App) -> bool {
        self.drawing == Some(app.engine.instance())
            && self.preview.is_some()
            && self.preview == app.assistant_panel.last_batch
            && app.assistant_sequence.is_some()
    }

    pub(super) fn interrupt(&mut self) {
        self.preview = None;
        self.advance = false;
    }

    pub(super) fn applied(&mut self, result: ApplyOutcome) {
        match result {
            ApplyOutcome::Nothing => return,
            ApplyOutcome::Failed(_) => self.failed = true,
            ApplyOutcome::Applied { .. } => {
                self.items.pop_front();
                self.advance = !self.items.is_empty();
            }
        }
        self.preview = None;
    }

    fn accepts(&self, text: &str) -> bool {
        self.items.len() < 20
            && !text.trim().is_empty()
            && text.chars().count() <= crate::assistant::variables::MAX_TEMPLATE_LEN
    }
}

fn add(app: &mut App) {
    let drawing = app.engine.instance();
    let panel = &mut app.assistant_panel;
    if panel.queue.accepts(&panel.input) {
        panel.queue.drawing = Some(drawing);
        panel
            .queue
            .items
            .push_back(std::mem::take(&mut panel.input));
    }
}

fn idle(app: &App) -> bool {
    app.assistant_sequence.is_none()
        && app.assistant_preview.is_none()
        && app.assistant_panel.clarification.is_none()
        && super::current_request(app).is_none()
}

fn next(app: &mut App) {
    if !idle(app) || app.assistant_panel.queue.drawing != Some(app.engine.instance()) {
        return;
    }
    let Some(text) = app.assistant_panel.queue.items.front().cloned() else {
        return;
    };
    let draft = std::mem::replace(&mut app.assistant_panel.input, text);
    let result = crate::assistant::sessions::submit(app);
    let panel = &mut app.assistant_panel;
    panel.input = draft;
    panel.queue.failed = !matches!(result, SubmitOutcome::Previewed { steps: 1.., .. });
    if panel.queue.failed {
        // A queued instruction must be unambiguous before it can run.
        panel.clarification = None;
    } else {
        panel.queue.preview = panel.last_batch.clone();
    }
}

fn cancel(app: &mut App) {
    if app.assistant_panel.queue.owns(app) {
        super::cancel_pending(app);
    }
    app.assistant_panel.queue = Queue::default();
}

fn skip(queue: &mut Queue) {
    if queue.failed {
        queue.items.pop_front();
        queue.failed = false;
        queue.advance = !queue.items.is_empty();
    }
}

pub(crate) fn show(app: &mut App, ui: &mut egui::Ui, composing: bool) {
    let q = &app.assistant_panel.queue;
    if q.drawing.is_some_and(|id| id != app.engine.instance()) {
        app.assistant_panel.queue = Queue::default();
    } else if q.preview.is_some() && !q.owns(app) {
        app.assistant_panel.queue.interrupt();
    }
    egui::CollapsingHeader::new(tr("assistant.queue_title"))
        .id_salt(("instruction_queue", app.engine.instance()))
        .show(ui, |ui| {
            if !composing && app.assistant_panel.queue.advance && idle(app) {
                next(app);
            }
            ui.add(egui::Label::new(tr("assistant.queue_hint")).wrap());
            let q = &app.assistant_panel.queue;
            let state = if q.failed {
                "assistant.queue_failed"
            } else if q.preview.is_some() {
                "assistant.queue_review"
            } else {
                "assistant.queue_next"
            };
            for (i, text) in q.items.iter().enumerate() {
                let mut label = egui::RichText::new(format!("{}. {}", i + 1, text));
                if i == 0 {
                    label = label.strong().color(ui.visuals().hyperlink_color);
                }
                ui.add(egui::Label::new(label).truncate())
                    .on_hover_text(text.as_str());
            }
            if !q.items.is_empty() {
                ui.label(tr(state));
            }
            let can_add = !composing && q.accepts(&app.assistant_panel.input);
            let can_start = !composing && idle(app) && !q.items.is_empty();
            let failed = q.failed;
            let has_items = !q.items.is_empty();
            ui.horizontal_wrapped(|ui| {
                let mut button = |enabled, icon, key| {
                    ui.add_enabled(enabled, Ib::with_text(icon, tr(key)).small())
                        .rich_tip_always(tr(key))
                        .clicked()
                };
                if button(can_add, "aigen.add_reference", "assistant.queue_add") {
                    add(app);
                }
                if has_items {
                    let key = if failed {
                        "macros.retry"
                    } else {
                        "assistant.queue_start"
                    };
                    if button(can_start, "assistant.preview_btn", key) {
                        next(app);
                    }
                    if failed && button(can_start, "dialog.cancel", "assistant.queue_skip") {
                        skip(&mut app.assistant_panel.queue);
                    }
                    if button(true, "dialog.cancel", "assistant.queue_cancel") {
                        cancel(app);
                    }
                }
            });
            if !composing && app.assistant_panel.queue.advance && idle(app) {
                ui.ctx().request_repaint();
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;
    use tracedraw_core::{Rect, ShapeKind};

    #[test]
    fn queue_serializes_confirmed_edits_and_preserves_draft_and_undo() {
        let mut app = App::headless();
        let original = Rect::new(10., 10., 40., 30.);
        let id = app
            .new_shape(ShapeKind::Rect {
                rect: original,
                radius: 0.,
                corners: None,
            })
            .unwrap();
        app.select(vec![id]);
        for text in ["上移 3 毫米", "???", "右移 4 毫米"] {
            app.assistant_panel.input = text.into();
            add(&mut app);
        }
        app.assistant_panel.input = "draft".into();
        let undo = app.engine.undo_len();
        next(&mut app);
        next(&mut app);
        assert!(app.assistant_panel.queue.owns(&app));
        assert_eq!(app.engine.undo_len(), undo);
        assert!(matches!(
            super::super::apply_current(&mut app),
            ApplyOutcome::Applied { .. }
        ));
        assert_eq!(app.assistant_panel.queue.items.len(), 2);
        next(&mut app);
        assert!(app.assistant_panel.queue.failed);
        next(&mut app);
        assert_eq!(app.assistant_panel.queue.items.len(), 2);
        skip(&mut app.assistant_panel.queue);
        next(&mut app);
        assert!(matches!(
            super::super::apply_current(&mut app),
            ApplyOutcome::Applied { .. }
        ));
        assert_eq!(app.engine.undo_len(), undo + 2);
        assert_eq!(app.assistant_panel.input, "draft");
        assert!(app.assistant_panel.queue.items.is_empty());
        app.undo();
        assert_eq!(
            app.doc().find_shape(id).unwrap().bounds(),
            Rect::new(10., 13., 40., 33.)
        );
        app.undo();
        assert_eq!(app.doc().find_shape(id).unwrap().bounds(), original);
    }

    #[test]
    fn cancellation_discards_only_the_queued_preview() {
        let mut app = App::headless();
        let id = app
            .new_shape(ShapeKind::Rect {
                rect: Rect::new(1., 1., 20., 20.),
                radius: 0.,
                corners: None,
            })
            .unwrap();
        app.select(vec![id]);
        let revision = app.engine.revision();
        app.assistant_panel.input = "上移 3 毫米".into();
        add(&mut app);
        next(&mut app);
        assert!(app.assistant_panel.queue.owns(&app));
        cancel(&mut app);
        assert_eq!(super::super::apply_current(&mut app), ApplyOutcome::Nothing);
        assert_eq!(app.engine.revision(), revision);
        app.assistant_panel.input = "右移 4 毫米".into();
        add(&mut app);
        app.assistant_panel.forget_targets();
        assert!(app.assistant_panel.queue.items.is_empty());
    }

    #[test]
    fn bounded_queue_cancels_without_touching_the_document() {
        let mut app = App::headless();
        let revision = app.engine.revision();
        for _ in 0..21 {
            app.assistant_panel.input = "example".into();
            add(&mut app);
        }
        assert_eq!(app.assistant_panel.queue.items.len(), 20);
        assert_eq!(app.assistant_panel.input, "example");
        cancel(&mut app);
        assert!(app.assistant_panel.queue.items.is_empty());
        assert_eq!(app.engine.revision(), revision);
    }
}
