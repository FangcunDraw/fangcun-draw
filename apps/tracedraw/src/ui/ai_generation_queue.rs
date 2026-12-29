//! Queue presentation backed by the live image session state.
use super::{App, ImageStatus, RichTip, Ui};
use crate::i18n::tr;
use crate::ui::btn_icons::Ib;

use crate::ai_features::QueueStatus as QueueState;

pub(crate) fn show(app: &mut App, ui: &mut Ui) {
    let Some(start) = app.ai_image.generation_started else {
        return;
    };
    let id = egui::Id::new(("queue_rows", app.engine.instance(), start));
    let cleared = ui.data(|d| d.get_temp::<usize>(id)).unwrap_or(0);
    let done = app.ai_image.made.saturating_sub(cleared);
    let failed =
        !app.ai_image.errors.is_empty() || matches!(app.ai_image.status, ImageStatus::Failed(_));
    let busy = app.ai_image.busy();
    if !busy && !failed && done == 0 {
        return;
    }
    let summary = app.ai_image.queue_summary.clone();
    let (current, total, queued) = app.ai_image.current_round().unwrap_or((1, 1, false));
    egui::CollapsingHeader::new(tr("aigen.queue"))
        .id_salt(id)
        .default_open(total > 1)
        .show(ui, |ui| {
            let row = |ui: &mut Ui, state, n| {
                ui.add(egui::Label::new(format!("{} · {n} · {summary}", tr(label(state)))).wrap());
            };
            if busy {
                if !queued {
                    row(ui, QueueState::Generating, current as usize);
                }
                for n in current.saturating_add(u8::from(!queued))..=total {
                    row(ui, QueueState::Queued, n as usize);
                }
                if queued || current < total {
                    if ui
                        .add(Ib::new("aigen.queue_cancel").small())
                        .rich_tip(tr("aigen.queue_cancel"))
                        .clicked()
                    {
                        if queued {
                            app.ai_image_cancel();
                        } else {
                            app.ai_image.stop_after_current_round();
                        }
                        ui.ctx().request_repaint();
                    }
                }
            }
            if done > 0 {
                row(ui, QueueState::Complete, done);
                if ui
                    .add(Ib::new("aigen.queue_clear_completed").small())
                    .rich_tip(tr("aigen.queue_clear_completed"))
                    .clicked()
                {
                    ui.data_mut(|d| d.insert_temp(id, app.ai_image.made));
                }
            }
            if failed {
                row(ui, QueueState::Failed, app.ai_image.errors.len().max(1));
            }
        });
}

fn label(state: QueueState) -> &'static str {
    match state {
        QueueState::Queued => "aigen.queue_queued",
        QueueState::Generating => "aigen.queue_generating",
        QueueState::Complete => "aigen.queue_completed",
        QueueState::Failed => "aigen.queue_failed",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn completed_queue_renders_without_dropping_results() {
        let mut app = App::headless();
        app.ai_image.generation_started = Some(web_time::Instant::now());
        app.ai_image.made = 1;
        app.ai_image.results.push(crate::ai_image::GenImage {
            png: vec![7],
            width: 1,
            height: 1,
            ..Default::default()
        });
        let ctx = crate::theme::ui_context();
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            ui.set_width(180.);
            show(&mut app, ui);
            assert!(ui.min_rect().width() <= 181.);
        });
        out.textures_delta.clear();
        assert_eq!(app.ai_image.results.len(), 1);
    }

    #[test]
    fn labels_cover_all_queue_states() {
        for state in [
            QueueState::Queued,
            QueueState::Generating,
            QueueState::Complete,
            QueueState::Failed,
        ] {
            assert!(!label(state).is_empty());
        }
    }
}
