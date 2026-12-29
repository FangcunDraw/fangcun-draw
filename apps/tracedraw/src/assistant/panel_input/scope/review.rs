//! Review one local instruction in each distinct open drawing.
//! Never carry object IDs, expanded variables or approval across tabs.
use super::{choose, App, Scope};
use crate::i18n::tr;
use crate::ui::btn_icons::Ib;
use crate::ui::tips::RichTip;
use std::collections::{HashSet, VecDeque};

#[derive(Clone, Debug)]
pub(crate) struct Review {
    pub(crate) previous: Scope,
    remaining: VecDeque<u64>,
    total: usize,
    pub(crate) template: String,
}

pub(super) fn begin(app: &mut App) {
    let Some(active) = app.docs.get(app.active_doc) else {
        return;
    };
    let mut seen = HashSet::from([active.drawing]);
    let remaining = app
        .docs
        .iter()
        .map(|d| d.drawing)
        .filter(|id| seen.insert(*id))
        .collect::<VecDeque<_>>();
    if remaining.is_empty() {
        return;
    }
    let previous = app.assistant_panel.scope;
    super::super::cancel_pending(app);
    app.assistant_panel.last_batch = None;
    app.assistant_panel.scope = Scope::Document;
    app.assistant_panel.review = Some(Review {
        previous,
        total: remaining.len() + 1,
        remaining,
        template: String::new(),
    });
}

pub(crate) fn stop(app: &mut App) {
    if let Some(review) = app.assistant_panel.review.take() {
        app.assistant_panel.scope = review.previous;
    }
}

pub(super) fn advance(app: &mut App) {
    let Some(mut review) = app.assistant_panel.review.take() else {
        return;
    };
    let Some(index) = review
        .remaining
        .front()
        .and_then(|id| app.docs.iter().position(|d| d.drawing == *id))
    else {
        app.assistant_panel.scope = review.previous;
        super::super::cancel_pending(app);
        return;
    };
    if !ready(app, &review) {
        app.assistant_panel.review = Some(review);
        return;
    }
    review.remaining.pop_front();
    app.assistant_panel.scope = review.previous;
    app.assistant_panel.input.clear();
    app.switch_document(index);
    review.previous = app.assistant_panel.scope;
    app.assistant_panel.scope = Scope::Document;
    app.assistant_panel.input = review.template.clone();
    app.assistant_panel.review = Some(review);
    // Reparse the typed template against the destination. Apply remains explicit.
    crate::assistant::sessions::submit(app);
}

fn ready(app: &App, review: &Review) -> bool {
    let panel = &app.assistant_panel;
    let blocked = matches!(panel.notice, Some(super::super::Notice::Sequence(_)))
        && panel.input.trim() == review.template;
    (panel.input.is_empty() || blocked)
        && !review.template.is_empty()
        && app.assistant_sequence.is_none()
        && app.assistant_preview.is_none()
        && panel.clarification.is_none()
}

pub(super) fn chip(app: &mut App, ui: &mut egui::Ui) {
    if app.assistant_panel.review.is_none()
        && app
            .docs
            .first()
            .is_some_and(|first| app.docs.iter().any(|d| d.drawing != first.drawing))
        && ui
            .selectable_label(false, tr("assistant.scope_all_open"))
            .rich_tip(tr("assistant.scope_review_hint"))
            .clicked()
    {
        begin(app);
    }
}

pub(super) fn controls(app: &mut App, ui: &mut egui::Ui, blocked: bool) {
    let Some(review) = &app.assistant_panel.review else {
        return;
    };
    let previous = review.previous;
    let title = app.drawing_title(app.active_doc);
    ui.add(
        egui::Label::new(format!(
            "{} · {}/{} · {}",
            tr("assistant.scope_all_open"),
            review.total - review.remaining.len(),
            review.total,
            title
        ))
        .wrap(),
    );
    ui.add(egui::Label::new(tr("assistant.scope_review_hint")).wrap());
    let next = review
        .remaining
        .front()
        .and_then(|id| app.docs.iter().position(|d| d.drawing == *id));
    let ready = ready(app, review);
    ui.add_enabled_ui(!blocked, |ui| {
        if let Some(index) = next {
            let label = format!(
                "{} · {}",
                tr("assistant.scope_next"),
                app.drawing_title(index)
            );
            if ui
                .add_enabled(ready, Ib::with_text("assistant.input_submit", label))
                .rich_tip(tr("assistant.scope_review_hint"))
                .clicked()
            {
                advance(app);
                return;
            }
        }
        if ui
            .add(Ib::with_text("assistant.preview_cancel", tr("assistant.scope_end")))
            .rich_tip(tr("assistant.scope_end"))
            .clicked()
        {
            choose(app, previous);
        }
    });
}
