//! Picture progress and cancellation shared by the service and offline samples.
use super::{notice_frame, tr, trf, App, ImageStatus, RichText, RichTip, Tokens, Ui};
use crate::ai_progress::{Progress, ProgressState};
use crate::ui::btn_icons::{self, Ib};
use egui::{vec2, Rect, Sense, Stroke, StrokeKind};
use std::time::Duration;

const SLOT_HEIGHT: f32 = 44.0;
const SEGMENT_HEIGHT: f32 = 6.0;

#[path = "ai_generation_queue.rs"]
mod generation_queue;

pub(super) fn queue(app: &mut App, ui: &mut Ui) {
    generation_queue::show(app, ui);
}

// Only the queued frame follows a fully received round. If the panel missed
// that frame, time already spent in the next round is not a usable sample.
fn time_left(
    sample: &mut Option<(egui::Id, Duration)>,
    generation: egui::Id,
    (current, rounds, queued): (u8, u8, bool),
    elapsed: Duration,
) -> Option<Duration> {
    if current < 2 || current > rounds {
        return None;
    }
    let key = generation.with((current, rounds));
    let measured = match *sample {
        Some((id, time)) if id == key => time,
        _ if queued => {
            *sample = Some((key, elapsed));
            elapsed
        }
        _ => return None,
    };
    let done = u32::from(current - 1);
    // Ignore clock reversals and averages beyond the five-minute request timeout.
    if measured > elapsed || measured > Duration::from_secs(300) * done {
        return None;
    }
    let finish = measured * u32::from(rounds) / done;
    let left = finish.checked_sub(elapsed)?;
    (!left.is_zero()).then_some(left)
}

fn round_eta(
    app: &App,
    ui: &Ui,
    run: &Progress,
    round: (u8, u8, bool),
    now: web_time::Instant,
) -> Option<String> {
    if round.0 < 2
        || run.state() != ProgressState::Running
        || app.settings.ai.mock
        || !app.ai_image.errors.is_empty()
        || app.ai_image.retry_note().is_some()
    {
        return None;
    }
    let start = app.ai_image.generation_started?;
    let elapsed = now.saturating_duration_since(start);
    let id = egui::Id::new(("aigen_round_eta", app.engine.instance()));
    let left = ui.data_mut(|d| {
        time_left(d.get_temp_mut_or_default(id), id.with(start), round, elapsed)
    })?;
    Some(crate::ui::update_progress::left_text(left.as_secs_f64()))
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
            if let Some(round @ (current, rounds, _)) = round.filter(|(_, total, _)| *total > 1) {
                let mut label = trf(
                    "aigen.round_current",
                    &[
                        ("current", &current.to_string()),
                        ("rounds", &rounds.to_string()),
                    ],
                );
                if let Some(eta) = round_eta(app, ui, run, round, web_time::Instant::now()) {
                    label = format!("{label} · {eta}");
                }
                ui.add(egui::Label::new(label).wrap());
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

    #[test]
    fn eta_counts_down_from_completed_rounds_only() {
        let mut sample = None;
        let generation = egui::Id::new("run");
        let mut eta = |round, ms| {
            time_left(&mut sample, generation, round, Duration::from_millis(ms))
                .map(|left| left.as_millis())
        };
        assert_eq!(eta((1, 3, false), 9_000), None);
        assert_eq!(eta((2, 3, true), 10_000), Some(20_000));
        assert_eq!(eta((2, 3, true), 11_000), Some(19_000));
        assert_eq!(eta((2, 3, false), 16_200), Some(13_800));
        assert_eq!(eta((3, 3, true), 24_000), Some(12_000));
        assert_eq!(eta((3, 3, false), 35_900), Some(100));
        assert_eq!(eta((3, 3, false), 36_000), None);
        assert_eq!(eta((3, 3, false), 40_000), None);
    }

    #[test]
    fn eta_skips_missing_stale_or_implausible_samples() {
        let mut sample = None;
        let mut eta = |run, round, secs| {
            time_left(&mut sample, egui::Id::new(run), round, Duration::from_secs(secs))
        };
        assert_eq!(eta(1, (1, 1, false), 5), None);
        assert_eq!(eta(1, (2, 4, false), 6), None);
        assert_eq!(eta(1, (2, 4, true), 10), Some(Duration::from_secs(30)));
        assert_eq!(eta(1, (2, 4, false), 9), None);
        assert_eq!(eta(1, (2, 2, false), 11), None);
        assert_eq!(eta(1, (3, 4, false), 24), None);
        assert_eq!(eta(2, (2, 4, false), 11), None);
        assert_eq!(eta(2, (2, 4, true), u64::MAX), None);
        assert_eq!(eta(3, (2, 4, true), 0), None);
        assert_eq!(eta(4, (2, 4, true), 301), None);
    }

    #[test]
    fn picture_progress_uses_shared_eta_labels_until_cancelled() {
        use crate::ai_progress::ProgressConfig;
        let mut app = App::headless();
        app.settings.ai.mock = false;
        let start = web_time::Instant::now();
        app.ai_image.generation_started = Some(start);
        let ctx = crate::theme::ui_context();
        let mut out = ctx.run_ui(Default::default(), |ui| {
            let eta = |run: &Progress, queued, seconds| {
                let round = (run.current_round() as u8, run.config().rounds() as u8, queued);
                round_eta(&app, ui, run, round, start + Duration::from_secs(seconds))
            };
            let mut run = Progress::new(ProgressConfig::new(2, 2).expect("two rounds"));
            assert!(run.start());
            assert!(run.record_success());
            assert_eq!(eta(&run, false, 30), None);
            assert!(run.record_success());
            assert_eq!(eta(&run, true, 61), Some(trf("updates.left_seconds", &[("n", "65")])));
            assert_eq!(eta(&run, false, 119), Some(trf("updates.left_seconds", &[("n", "3")])));
            assert!(run.cancel());
            assert_eq!(eta(&run, false, 119), None);
        });
        out.textures_delta.clear();
        assert!(app.ai_image.sent.is_empty());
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
