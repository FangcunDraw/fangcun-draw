//! Picture progress and cancellation shared by the service and offline samples.
use super::{notice_frame, tr, trf, App, ImageStatus, RichText, RichTip, Tokens, Ui};
use crate::ai_progress::{Progress, ProgressState};
use crate::ui::btn_icons::{self, Ib};
use egui::{vec2, Rect, Sense, Stroke, StrokeKind};

const SLOT_HEIGHT: f32 = 44.0;
const SEGMENT_HEIGHT: f32 = 6.0;

#[path = "ai_generation_queue.rs"]
mod generation_queue;

pub(super) fn queue(app: &mut App, ui: &mut Ui) {
    generation_queue::show(app, ui);
}

pub(super) fn show(app: &mut App, ui: &mut Ui) {
    if !app.ai_image.busy() {
        return;
    }
    notice_frame(Tokens::info()).show(ui, |ui| {
        ui.set_width(ui.available_width());
        if let Some(run) = &app.ai_image.progress {
            let round = app.ai_image.current_round();
            let stage = if run.state() == ProgressState::Queued || round.is_some_and(|(_, _, queued)| queued) {
                tr("aigen.progress_preparing")
            } else if app.ai_image.downloading() {
                tr("aigen.progress_receiving")
            } else {
                tr("aigen.in_progress")
            };
            let count = trf(
                "aigen.progress_count",
                &[
                    ("done", &run.completed().to_string()),
                    ("total", &run.total().to_string()),
                ],
            );
            if ui.available_width() < 240. {
                ui.strong(stage);
                ui.label(count);
            } else {
                ui.horizontal_wrapped(|ui| {
                    ui.strong(stage);
                    ui.label(count);
                });
            }
            if let Some((current, rounds, _)) = round.filter(|(_, total, _)| *total > 1) {
                ui.add(egui::Label::new(trf("aigen.round_current", &[
                    ("current", &current.to_string()),
                    ("rounds", &rounds.to_string()),
                ])).wrap());
            }
            pictures(ui, run);
        } else {
            // Model lookups and photo jobs have no planned picture slots.
            let label = match app.ai_image.status {
                ImageStatus::Waiting { done, total } if total > 1 => trf(
                    "aigen.waiting",
                    &[("done", &done.to_string()), ("total", &total.to_string())],
                ),
                _ => tr("aigen.in_progress"),
            };
            ui.horizontal_wrapped(|ui| {
                ui.spinner();
                ui.label(label);
            });
        }
        let cancel = Ib::with_text("docker.stop", RichText::new(tr("dialog.cancel")).strong())
            .min_size(vec2(ui.available_width(), 32.0));
        let response = ui.add(cancel).rich_tip(tr("aigen.progress_cancel_tip"));
        if response.has_focus() {
            ui.memory_mut(|m| m.set_focus_lock_filter(response.id, egui::EventFilter {
                escape: true,
                ..Default::default()
            }));
        }
        if response.clicked()
            || (response.has_focus() && super::panel_keys::plain(app, ui, egui::Key::Escape, "Esc"))
        {
            app.ai_image_cancel();
            ui.ctx().request_repaint();
        }
    });
}

fn pictures(ui: &mut Ui, run: &Progress) {
    let gap = 4.0;
    let row = |ui: &mut Ui, height: f32, count: u32| {
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
        let width = ((rect.width() + gap) / count.max(1) as f32 - gap).max(1.0);
        (rect, width)
    };
    let (bar, width) = row(ui, SEGMENT_HEIGHT, run.total());
    let high_contrast = crate::theme::theme() == crate::theme::Theme::HighContrast;
    for i in 0..run.total() {
        let origin = bar.min + vec2(i as f32 * (width + gap), 0.0);
        let segment = Rect::from_min_size(origin, vec2(width, SEGMENT_HEIGHT));
        if i < run.completed() {
            ui.painter().rect_filled(segment, 3.0, Tokens::info());
        } else if high_contrast {
            // The desktop can use the same colour for text and borders.
            ui.painter().rect_stroke(
                segment,
                3.0,
                Stroke::new(1.0, Tokens::border()),
                StrokeKind::Inside,
            );
        } else {
            ui.painter().rect_filled(segment, 3.0, Tokens::border());
        }
    }
    if run.remaining() == 0 {
        return;
    }
    let (slots, width) = row(ui, SLOT_HEIGHT, run.remaining());
    for i in 0..run.remaining() {
        let origin = slots.min + vec2(i as f32 * (width + gap), 0.0);
        let rect = Rect::from_min_size(origin, vec2(width, SLOT_HEIGHT));
        let painter = ui.painter();
        painter.rect_filled(rect, 5.0, Tokens::control_fill());
        painter.rect_stroke(
            rect,
            5.0,
            Stroke::new(1.0, Tokens::border()),
            StrokeKind::Inside,
        );
        let icon = Rect::from_center_size(
            rect.center() - vec2(0., 4.),
            egui::Vec2::splat(width.min(18.)),
        );
        btn_icons::draw(painter, icon, "aigen.place_again", Tokens::text_dim());
        let placeholder =
            Rect::from_center_size(rect.center() + vec2(0., 12.), vec2(width * 0.55, 3.));
        painter.rect_filled(placeholder, 2., Tokens::border());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Event, Pos2};

    fn frame(
        ctx: &egui::Context,
        app: &mut App,
        width: f32,
        events: Vec<Event>,
    ) -> egui::FullOutput {
        ctx.enable_accesskit();
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(width, 420.))),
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

    fn check_row(out: &egui::FullOutput, done: usize, total: usize) {
        let mut slots = 0;
        let mut segments = 0;
        let high_contrast = crate::theme::theme() == crate::theme::Theme::HighContrast;
        for shape in &out.shapes {
            if let egui::Shape::Rect(r) = &shape.shape {
                if r.rect.height() == SLOT_HEIGHT && r.fill == Tokens::control_fill() {
                    slots += 1;
                }
                if r.rect.height() == SEGMENT_HEIGHT {
                    if segments < done {
                        assert_eq!(r.fill, Tokens::info());
                    } else if high_contrast {
                        assert_eq!(r.fill, egui::Color32::TRANSPARENT);
                        assert_eq!(r.stroke, Stroke::new(1.0, Tokens::border()));
                    } else {
                        assert_eq!(r.fill, Tokens::border());
                    }
                    segments += 1;
                }
            }
        }
        assert_eq!((slots, segments), (total - done, total));
    }

    #[test]
    fn unfinished_segments_are_hollow_only_in_high_contrast() {
        use crate::ai_progress::ProgressConfig;
        use crate::theme::{self, Theme};
        let before = theme::theme();
        let ctx = theme::ui_context();
        let mut run = Progress::new(ProgressConfig::new(1, 4).expect("four pictures"));
        assert!(run.start());
        assert!(run.record_success());
        for palette in Theme::ALL {
            theme::set_theme(palette);
            let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
                ui.set_width(180.);
                pictures(ui, &run);
            });
            out.textures_delta.clear();
            check_row(&out, 1, 4);
        }
        theme::set_theme(before);
    }

    #[test]
    fn ui_pr373_shots() {
        let mut app = App::headless();
        app.settings.ai_enabled = true;
        app.settings.ai.mock = true;
        app.ai_image.prompt = "Paper boats".into();
        app.ai_image.count = 4;
        app.ai_image.auto_place = false;
        app.generate_from_panel();
        let ctx = crate::theme::ui_context();
        assert_eq!(
            app.ai_image.progress.as_ref().unwrap().state(),
            ProgressState::Queued
        );
        check_row(&frame(&ctx, &mut app, 180., vec![]), 0, 4);
        assert!(app.poll_ai_image());
        assert!(app.poll_ai_image());
        assert_eq!(app.ai_image.results.len(), 1);
        for width in [180., 240., 320., 340.] {
            let out = frame(&ctx, &mut app, width, vec![]);
            check_row(&out, 1, 4);
            for label in [
                tr("aigen.in_progress"),
                trf("aigen.progress_count", &[("done", "1"), ("total", "4")]),
            ] {
                assert!(out
                    .shapes
                    .iter()
                    .any(|s| matches!(&s.shape, egui::Shape::Text(t) if t.galley.text() == label)));
            }
        }
        if std::env::var_os("FANGCUN_SHOTS").is_some() {
            crate::batch_shot::render("373", 300., 206., |ui| {
                ui.strong(tr("aigen.mock"));
                show(&mut app, ui);
            });
        }
        let out = frame(&ctx, &mut app, 180., vec![]);
        let bounds = out
            .platform_output
            .accesskit_update
            .unwrap()
            .nodes
            .into_iter()
            .find_map(|(_, node)| {
                (node.role() == egui::accesskit::Role::Button
                    && node.label().unwrap_or_default() == tr("dialog.cancel"))
                .then(|| node.bounds())
                .flatten()
            })
            .expect("cancel button");
        let pos = egui::pos2(
            ((bounds.x0 + bounds.x1) * 0.5) as f32,
            ((bounds.y0 + bounds.y1) * 0.5) as f32,
        );
        for pressed in [true, false] {
            frame(
                &ctx,
                &mut app,
                180.,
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
        assert_eq!(app.ai_image.status, ImageStatus::Idle);
        assert!(!app.poll_ai_image());
        assert!(app.ai_image.progress.is_none());
        check_row(&frame(&ctx, &mut app, 180., vec![]), 0, 0);
        assert_eq!(app.ai_image.results.len(), 1);
        assert!(app.ai_image.sent.is_empty());
    }

    #[test]
    fn single_request_for_four_images_uses_the_same_four_slots() {
        let mut app = App::headless();
        app.settings.ai_enabled = true;
        app.settings.ai.mock = false;
        let (_, kind, endpoint) = crate::ai::PRESETS
            .iter()
            .find(|(k, _, _)| *k == "aipreset.openai")
            .copied()
            .unwrap();
        app.settings.ai.provider = kind;
        app.settings.ai.endpoint = endpoint.into();
        app.ai.key = "offline".into();
        app.ai_image.fake = Some(|_| {
            Ok(crate::net::HttpResponse {
                status: 503,
                body: String::new(),
                retry_after: None,
            })
        });
        app.ai_image.fake_wait = std::time::Duration::from_secs(3600);
        app.ai_image.prompt = "Paper boats".into();
        app.ai_image.count = 4;
        app.generate_from_panel();
        assert_eq!(app.ai_image.sent.len(), 1);
        assert_eq!(
            app.ai_image.status,
            ImageStatus::Waiting { done: 0, total: 1 }
        );
        check_row(
            &frame(&crate::theme::ui_context(), &mut app, 180., vec![]),
            0,
            4,
        );
        app.ai_image_cancel();
        assert_eq!(app.ai_image.status, ImageStatus::Idle);
        assert!(!app.poll_ai_image());
    }
}
