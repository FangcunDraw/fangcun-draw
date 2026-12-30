//! Result progress for Create, Remix and Create Vectors.
use super::{App, ImageSession, Job, Mode};
use crate::ai_progress::{Progress, ProgressConfig};
use std::collections::VecDeque;

/// Only panel-initiated samples are queued. Keep the synchronous scripting
/// path, and never carry the document or any network request in the queue.
pub(super) struct Samples {
    pub(super) jobs: VecDeque<Job>,
    instance: u64,
    page: tracedraw_core::PageId,
}

impl ImageSession {
    pub(crate) fn downloading(&self) -> bool {
        !self.pending_links.is_empty()
    }

    pub(super) fn update_progress(&mut self) {
        let busy = self.busy();
        if !busy {
            self.placement_target = None;
        }
        if let Some(run) = &mut self.progress {
            // A single answer can deliver several pictures, or a URL that
            // still needs to be fetched. Count only accepted pictures.
            for _ in run.completed() as usize..self.made {
                if !run.record_success() {
                    break;
                }
            }
            if !busy {
                if run.is_busy() {
                    run.record_failure("incomplete");
                }
                self.progress = None;
            }
        }
    }
}

impl App {
    // Create orders and offline samples already check their own targets.
    // Standalone jobs can also insert shapes when their replies arrive.
    pub(super) fn cancel_stale_placement(&mut self) -> bool {
        let Some((drawing, page)) = self.ai_image.placement_target else {
            return false;
        };
        if self.has_document() && drawing == self.engine.instance() {
            if page == self.page {
                return false;
            }
            // A photo job returning a link stores the download in Results only.
            if self.ai_image.pending.is_empty()
                && self.ai_image.pending_links.iter().all(|link| {
                    matches!(link.job, super::LinkJob::Other)
                })
            {
                return false;
            }
        }
        self.ai_image_cancel();
        self.status = format!(
            "{} · {}",
            super::tr("docker.ai_generate"),
            super::tr("status.cancelled")
        );
        true
    }

    pub(super) fn queue_samples(&mut self) {
        self.ai_image.samples = Some(Samples {
            jobs: VecDeque::new(),
            instance: self.engine.instance(),
            page: self.page,
        });
    }

    pub(crate) fn generate_from_panel(&mut self) {
        if self.ai_image.busy() {
            return;
        }
        if self.settings.ai.mock && self.ai_image.mode != Mode::Draw {
            self.queue_samples();
        }
        if self.ai_image.mode == Mode::Create {
            self.ai_generate_order(true);
        } else {
            self.ai_generate();
        }
        // Validation can fail before any job is queued.
        if self
            .ai_image
            .samples
            .as_ref()
            .is_some_and(|s| s.jobs.is_empty())
        {
            self.ai_image.samples = None;
        }
    }

    pub(super) fn begin_pictures(&mut self, requests: usize, count: u8) {
        self.begin_picture_rounds(requests, 1, count);
    }

    pub(super) fn begin_picture_rounds(&mut self, requests: usize, rounds: u8, per_round: u8) {
        crate::ai_gallery::history::record(self);
        self.ai_image_begin(requests);
        self.ai_image.picture_batch = self.ai_image.picture_batch.wrapping_add(1);
        self.ai_image.generation_started = Some(web_time::Instant::now());
        let prompt = if self.ai_image.mode == Mode::Remix {
            &self.ai_image.remix_prompt
        } else {
            &self.ai_image.prompt
        };
        self.ai_image.queue_summary = prompt.trim().chars().take(48).collect();
        if self.settings.ai.mock && self.ai_image.samples.is_none() {
            return;
        }
        // Keep an exact number of result slots even with a short last round.
        // The panel order tracks submissions and round boundaries separately.
        if let Ok(config) = ProgressConfig::new(u32::from(rounds), u32::from(per_round)) {
            let mut run = Progress::new(config);
            if !self.settings.ai.mock {
                run.start();
            }
            self.ai_image.progress = Some(run);
        }
    }

    /// One sample per poll, with a first pass for the busy state. Do not
    /// send anything if mock mode is turned off while samples are queued.
    pub(super) fn poll_samples(&mut self) -> bool {
        let Some(queue) = self.ai_image.samples.as_ref() else {
            return false;
        };
        if !self.settings.ai.mock
            || !self.has_document()
            || queue.instance != self.engine.instance()
            || queue.page != self.page
        {
            self.ai_image_cancel();
            return false;
        }
        if self.ai_image.progress.as_mut().is_some_and(Progress::start) {
            return true;
        }
        let Some(queue) = self.ai_image.samples.as_mut() else {
            return false;
        };
        let job = queue.jobs.pop_front();
        let remaining = queue.jobs.len();
        if remaining == 0 {
            self.ai_image.samples = None;
        }
        if let Some(job) = job {
            self.ai_image_mock(job);
            self.usage_record_mock();
            self.ai_image_finish(self.ai_image.total.saturating_sub(remaining));
        }
        self.ai_image.busy()
    }
}

#[cfg(test)]
mod tests {
    use super::super::{ImageStatus, LinkJob, PendingLink};
    use super::*;

    #[test]
    fn only_new_picture_batches_change_the_result_identity() {
        let mut app = App::headless();
        let before = app.ai_image.picture_batch;
        app.begin_picture_rounds(3, 3, 1);
        let started = app.ai_image.picture_batch;
        assert_ne!(started, before);
        app.ai_image_begin(1);
        assert_eq!(app.ai_image.picture_batch, started);
        app.begin_pictures(1, 1);
        assert_ne!(app.ai_image.picture_batch, started);
    }

    #[test]
    fn only_picture_requests_capture_queue_prompts() {
        let mut app = App::headless();
        app.ai_image.mode = Mode::Remix;
        app.ai_image.remix_prompt = "  paper boats  ".into();
        app.begin_pictures(1, 1);
        assert!(app.ai_image.generation_started.is_some());
        assert_eq!(app.ai_image.queue_summary, "paper boats");
        app.ai_image_begin(1);
        assert!(app.ai_image.generation_started.is_none());
        assert!(app.ai_image.queue_summary.is_empty());
    }

    #[test]
    fn cancel_during_link_download_returns_idle_and_drops_late_result() {
        let mut app = App::headless();
        app.settings.ai_enabled = true;
        app.settings.ai.mock = false;
        app.begin_pictures(1, 1);
        let (tx, rx) = std::sync::mpsc::channel();
        let params = crate::ai_candidates::current_params(&app);
        app.ai_image.pending_links.push(PendingLink {
            request: None,
            params,
            job: LinkJob::Other,
            rx,
        });
        assert!(app.ai_image.downloading());
        app.ai_image_cancel();
        assert!(!app.poll_ai_image());
        assert_eq!(app.ai_image.status, ImageStatus::Idle);
        assert!(app.ai_image.progress.is_none());
        assert!(tx.send(Ok(vec![])).is_err());
    }

    fn two_pages() -> App {
        let mut app = App::headless();
        app.add_page();
        app.goto_page(0);
        app.settings.ai_enabled = true;
        app.settings.ai.mock = false;
        app
    }

    #[test]
    fn vector_replies_belong_to_the_original_page_even_with_auto_place_off() {
        for moved in [false, true] {
            let mut app = two_pages();
            app.ai_image.mode = Mode::Vector;
            app.ai_image.auto_place = false;
            app.ai_image.fake = Some(|_| {
                Ok(crate::net::HttpResponse {
                    status: 200,
                    retry_after: None,
                    body: serde_json::json!({
                        "content": [{"type": "text", "text": crate::ai_image::MOCK_SVG}],
                        "stop_reason": "end_turn"
                    })
                    .to_string(),
                })
            });
            app.begin_pictures(1, 1);
            app.ai_image_send(App::mock_request(), Job::Svg);
            app.ai_image.mode = Mode::Create;
            if moved {
                app.goto_page(1);
            }
            let before = app.engine.undo_len();
            app.status.clear();
            assert!(!app.poll_ai_image());
            assert!(app.ai_image.progress.is_none());
            if moved {
                assert_eq!(app.engine.undo_len(), before);
                assert_eq!(app.ai_image.status, ImageStatus::Idle);
                assert!(!app.status.is_empty());
            } else {
                assert_eq!(app.engine.undo_len(), before + 1);
                assert_eq!(app.ai_image.status, ImageStatus::Done(1));
            }
        }
    }

    #[test]
    fn switching_pages_stops_a_vector_trace_waiting_to_retry() {
        let mut app = two_pages();
        app.ai_image.mode = Mode::Vector;
        app.ai_image.auto_place = false;
        app.ai_image.fake = Some(|_| {
            Ok(crate::net::HttpResponse {
                status: 503,
                retry_after: None,
                body: String::new(),
            })
        });
        app.ai_image.fake_wait = std::time::Duration::from_secs(3600);
        app.begin_pictures(1, 1);
        app.ai_image_send(App::mock_request(), Job::Generate { vector: true });
        assert!(app.poll_ai_image());
        assert!(app.ai_image.retry_note().is_some());
        app.goto_page(1);
        assert!(!app.poll_ai_image());
        assert!(app.ai_image.retry_note().is_none());
        assert_eq!(app.ai_image.sent.len(), 1);
        assert_eq!(app.ai_image.status, ImageStatus::Idle);
    }

    const PICTURE: &[u8] = include_bytes!("../../testdata/palette.png");

    #[test]
    fn photo_insertions_stop_on_page_change_but_brush_depth_is_kept() {
        let mut app = two_pages();
        let source = app.place_png_at(PICTURE.to_vec(), 8, 4, None, None).unwrap();
        app.ai_image.auto_place = false;
        app.ai_image.fake = Some(|_| {
            Ok(crate::net::HttpResponse {
                status: 200,
                retry_after: None,
                body: serde_json::json!({"candidates": [{"content": {"parts": [
                    {"inlineData": {"mimeType": "image/png", "data": crate::ai_image::b64(PICTURE)}}
                ]}}]})
                .to_string(),
            })
        });
        for (job, places) in [
            (Job::Turn { source, transparent: false }, true),
            (Job::Sketch { source }, true),
            (Job::Depth { shape: source, place: true }, true),
            (Job::Depth { shape: source, place: false }, false),
        ] {
            app.goto_page(0);
            app.ai_image_begin(1);
            app.ai_image_send(App::mock_request(), job);
            app.goto_page(1);
            let before = app.engine.undo_len();
            assert!(!app.poll_ai_image());
            assert_eq!(app.engine.undo_len(), before);
            assert!(app.ai_image.placement_target.is_none());
            if places {
                assert_eq!(app.ai_image.status, ImageStatus::Idle);
                assert!(app.ai_take_depth(source).is_none());
            } else {
                assert_eq!(app.ai_image.status, ImageStatus::Done(1));
                assert_eq!(app.ai_take_depth(source).unwrap().dimensions(), (8, 4));
            }
        }
    }

    // Replace the fake reply with a local channel, never a real download.
    fn download(app: &mut App, job: Job) -> std::sync::mpsc::Sender<Result<Vec<Vec<u8>>, String>> {
        app.ai_image.fake = Some(|_| Err("replaced by local download".into()));
        app.ai_image_send(App::mock_request(), job);
        let pending = app.ai_image.pending.pop().expect("fake request");
        let (tx, rx) = std::sync::mpsc::channel();
        let params = crate::ai_candidates::current_params(app);
        app.ai_image.pending_links.push(PendingLink {
            request: None,
            params,
            job: LinkJob::of(&pending.job),
            rx,
        });
        tx
    }

    #[test]
    fn a_photo_link_that_only_fills_results_survives_a_page_change() {
        let mut app = two_pages();
        let source = app.place_png_at(PICTURE.to_vec(), 8, 4, None, None).unwrap();
        app.ai_image_begin(1);
        let reply = download(&mut app, Job::Sketch { source });
        app.goto_page(1);
        let before = app.engine.undo_len();
        reply.send(Ok(vec![PICTURE.to_vec()])).unwrap();
        assert!(!app.poll_ai_image());
        assert_eq!(app.engine.undo_len(), before);
        assert_eq!(app.ai_image.status, ImageStatus::Done(1));
        assert_eq!(app.ai_image.results.len(), 1);
    }

    #[test]
    fn a_late_remix_download_keeps_finished_results_without_writing_another_page() {
        for (auto_place, moved) in [(true, true), (false, true), (true, false)] {
            let mut app = two_pages();
            app.ai_image.mode = Mode::Remix;
            app.ai_image.auto_place = auto_place;
            app.begin_pictures(2, 2);
            let first = download(&mut app, Job::Remix { source: None });
            let second = download(&mut app, Job::Remix { source: None });
            first.send(Ok(vec![PICTURE.to_vec()])).unwrap();
            assert!(app.poll_ai_image());
            assert_eq!(app.ai_image.results.len(), 1);
            if moved {
                app.goto_page(1);
            }
            let before = app.engine.undo_len();
            second.send(Ok(vec![PICTURE.to_vec()])).unwrap();
            assert!(!app.poll_ai_image());
            assert!(!app.ai_image.downloading());
            assert!(app.ai_image.progress.is_none());
            assert_eq!(
                app.engine.undo_len(),
                before + usize::from(auto_place && !moved)
            );
            if moved && auto_place {
                assert_eq!(app.ai_image.status, ImageStatus::Idle);
                assert_eq!(app.ai_image.results.len(), 1);
            } else {
                assert_eq!(app.ai_image.status, ImageStatus::Done(2));
                assert_eq!(app.ai_image.results.len(), 2);
            }
        }
    }

    #[test]
    fn samples_finish_or_stop_when_mock_is_turned_off() {
        let mut app = App::headless();
        app.settings.ai_enabled = true;
        app.settings.ai.mock = true;
        app.ai_image.prompt = "Card".into();
        app.ai_image.count = 1;
        app.ai_image.auto_place = false;
        app.generate_from_panel();
        assert!(app.poll_ai_image());
        assert!(!app.poll_ai_image());
        assert_eq!(app.ai_image.status, ImageStatus::Done(1));
        assert!(app.ai_image.progress.is_none());
        app.generate_from_panel();
        app.settings.ai.mock = false;
        assert!(!app.poll_ai_image());
        assert_eq!(app.ai_image.status, ImageStatus::Idle);
        assert!(app.ai_image.results.is_empty());
        assert!(app.ai_image.sent.is_empty());
    }
}
