//! The Create panel's order. A round never increases the image budget:
//! a final short round consumes only the remaining slots.
use super::{
    build_generate_sized, build_reference_sized, picture_requests, sizing::SizePlan, App, Aspect,
    ImageGenMode, ImagePrefs, ImageProvider, ImageSession, Job, MAX_COUNT,
};
use crate::assistant::provider::Secret;
use crate::ai_model_compare::Side;
use crate::generation_controls::{GenerationControls, GenerationMode};
use crate::i18n::tr;

// Only a successful response can start a picture download. The original
// error response remains available to the normal provider error parser.
pub(super) fn success_body(result: &super::HttpResult) -> String {
    match result {
        Ok(r) if (200..300).contains(&r.status) => r.body.clone(),
        _ => String::new(),
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Plan {
    pub(crate) count: u8,
    pub(crate) per_round: u8,
    pub(crate) rounds: u8,
}

impl Plan {
    fn new(count: u8, mode: ImageGenMode, per_round: u8) -> Option<Self> {
        let count = count.clamp(1, MAX_COUNT);
        let per_round = per_round.clamp(1, count);
        let mut selection = GenerationControls::default();
        if count > 1 {
            if mode == ImageGenMode::Concurrent {
                selection.set_mode(GenerationMode::Batch);
                selection.set_quantity(count.into());
            } else {
                selection.set_mode(GenerationMode::Rounds);
                selection.set_per_round(per_round.into());
                selection.set_rounds(count.div_ceil(per_round).into());
            }
        }
        let valid = selection.validate().ok()?;
        Some(Self {
            // The model describes full rounds. The panel sets a hard total.
            count: valid.total().min(u32::from(count)) as u8,
            per_round: valid.per_round() as u8,
            rounds: valid.rounds() as u8,
        })
    }

    fn batch(self, index: u8) -> u8 {
        self.count
            .saturating_sub(index.saturating_mul(self.per_round))
            .min(self.per_round)
    }

    pub(crate) fn requests(self, provider: ImageProvider, reference: bool) -> usize {
        (0..self.rounds)
            .map(|i| picture_requests(provider, reference, self.batch(i)))
            .sum()
    }
}

// Keep the approved inputs only until the run ends. No settings, logs or
// serialized jobs. Never use a replacement credential with an older prompt.
pub(super) struct PictureRequest {
    pub(super) prefs: ImagePrefs,
    pub(super) prompt: String,
    pub(super) reference: Option<Vec<u8>>,
    pub(super) aspect: Aspect,
    pub(super) size: SizePlan,
    /// The random seed of the run (#419); None asks nothing about it.
    pub(super) seed: Option<u64>,
}

pub(super) struct Order {
    plan: Plan,
    groups: u8,
    request: Option<PictureRequest>,
    // Offline orders have no PictureRequest to hold the resolved ratio.
    pub(super) mock_aspect: Option<Aspect>,
    session_key: Option<Secret>,
    instance: u64,
    page: tracedraw_core::PageId,
    round: u8,
    submitted: usize,
    queued: bool,
    excess: bool,
    timed_out: bool,
}

#[derive(Clone, Copy)]
pub(crate) struct Outcome {
    pub(crate) done: usize,
    pub(crate) total: u8,
    pub(crate) cancelled: bool,
    pub(crate) timed_out: bool,
}

impl ImageSession {
    pub(crate) fn create_plan(&self) -> Option<Plan> {
        Plan::new(self.count, self.gen_mode, self.per_round)
    }

    pub(crate) fn active_create_requests(&self) -> Option<(ImageProvider, usize)> {
        let request = self.order.as_ref()?.request.as_ref()?;
        Some((request.prefs.provider, self.total))
    }

    pub(crate) fn current_round(&self) -> Option<(u8, u8, bool)> {
        let order = self.order.as_ref()?;
        Some((
            order.round + u8::from(order.queued),
            order.plan.rounds,
            order.queued,
        ))
    }

    // Keep the in-flight batch intact. finish_round will no longer enqueue another.
    pub(crate) fn stop_after_current_round(&mut self) {
        let Some(order) = &mut self.order else { return };
        if order.queued || order.round >= order.plan.rounds {
            return;
        }
        // Each submitted round is full here. Count pictures across both models
        // separately from the requests already sent, including completed ones.
        order.plan.rounds = order.round;
        order.plan.count = order.round * order.plan.per_round;
        if let Some(progress) = &mut self.progress {
            progress.keep_rounds(u32::from(order.round), u32::from(order.plan.per_round));
        }
        self.total = order.submitted;
        if let super::ImageStatus::Waiting { total, .. } = &mut self.status {
            *total = self.total;
        }
    }

    pub(super) fn round_queued(&self) -> bool {
        self.order.as_ref().is_some_and(|o| o.queued)
    }

    // Limit both inline and linked files before conversion, placement and
    // candidate insertion. A single-picture request cannot fill a sibling's
    // slot. An unexpected excess also stops later paid rounds.
    pub(super) fn limit_pictures(&mut self, files: &mut Vec<Vec<u8>>) {
        let Some(order) = &mut self.order else { return };
        let Some(request) = &order.request else {
            return;
        };
        let batch = order.plan.batch(order.round.saturating_sub(1)) / order.groups;
        let per_request =
            if picture_requests(request.prefs.provider, request.reference.is_some(), batch) == 1 {
                batch
            } else {
                1
            };
        let approved = order.plan.count.min(order.round * order.plan.per_round);
        let available = usize::from(approved).saturating_sub(self.made);
        let limit = available.min(usize::from(per_request));
        if files.len() > limit {
            order.excess = true;
            files.truncate(limit);
        }
    }

    pub(super) fn note_response(&mut self, response: &super::HttpResult) {
        if let Some(order) = &mut self.order {
            order.timed_out |= match response {
                Ok(r) => matches!(r.status, 408 | 504 | 524),
                Err(e) => e == &tr("ai.error_timeout"),
            };
        }
    }

    pub(super) fn end_order(&mut self, cancelled: bool) {
        if let Some(order) = self.order.take() {
            self.outcome = Some(Outcome {
                done: self.made,
                total: order.plan.count,
                cancelled,
                timed_out: order.timed_out,
            });
        }
    }

    // Wait for every response and any linked pictures. Never issue more
    // paid requests after a failure, timeout or short response.
    pub(super) fn finish_round(&mut self, done: usize) -> usize {
        let waiting = self.busy();
        let Some(order) = &mut self.order else {
            return done;
        };
        let done = done.saturating_sub(self.total.saturating_sub(order.submitted));
        if !waiting {
            if self.errors.is_empty()
                && !order.excess
                && !order.timed_out
                && order.round < order.plan.rounds
                && self.made == usize::from(order.round * order.plan.per_round)
            {
                order.queued = true;
            } else {
                self.end_order(false);
            }
        }
        done
    }
}

impl App {
    pub(super) fn start_create(
        &mut self,
        request: Option<PictureRequest>,
        vector: bool,
        panel: bool,
    ) {
        // Script calls and Vector keep their original single-batch behaviour.
        let plan = if panel {
            self.ai_image.create_plan()
        } else {
            Plan::new(self.ai_image.count, ImageGenMode::Concurrent, 1)
        };
        let Some(plan) = plan else {
            self.ai_image.status = super::ImageStatus::Failed(tr("aigen.invalid_count"));
            return;
        };
        let groups = if panel { self.ai_image.image_groups() } else { 1 };
        let requests = request.as_ref().map_or(usize::from(plan.count), |r| {
            plan.requests(r.prefs.provider, r.reference.is_some())
        }) * usize::from(groups);
        // Requests are per model. Progress, partial results and the guard
        // before the next paid round count both groups together.
        let plan = Plan {
            count: plan.count * groups,
            per_round: plan.per_round * groups,
            ..plan
        };
        if plan.count == plan.rounds * plan.per_round {
            self.begin_picture_rounds(requests, plan.rounds, plan.per_round);
        } else {
            self.begin_pictures(requests, plan.count);
        }
        if groups == 1 {
            self.ai_image.results.clear();
            self.ai_candidates.clear();
        }
        let mut order = Order {
            plan,
            groups,
            mock_aspect: request.is_none().then(|| self.ai_aspect()),
            session_key: request
                .as_ref()
                .filter(|_| plan.rounds > 1 || groups > 1)
                .map(|_| Secret::new(self.ai.key.clone())),
            request,
            instance: self.engine.instance(),
            page: self.page,
            round: 0,
            submitted: 0,
            queued: false,
            excess: false,
            timed_out: false,
        };
        self.send_create_round(&mut order, vector);
        if panel {
            self.ai_image.order = Some(order);
        }
        if !self.settings.ai.mock {
            self.poll_ai_image();
        }
    }

    fn send_create_round(&mut self, order: &mut Order, vector: bool) {
        let batch = order.plan.batch(order.round) / order.groups;
        order.queued = false;
        order.round += 1;
        for side in Side::ALL.into_iter().take(usize::from(order.groups)) {
            let side = (order.groups > 1).then_some(side);
            order.submitted += self.send_create_group(order.request.as_ref(), batch, vector, side);
        }
    }

    fn send_create_group(
        &mut self,
        request: Option<&PictureRequest>,
        batch: u8,
        vector: bool,
        side: Option<Side>,
    ) -> usize {
        let job = || side.map_or(Job::Generate { vector }, Job::Compare);
        if let Some(r) = request {
            let mut prefs = r.prefs.clone();
            let size = if let Some(side) = side {
                let Some(run) = self.ai_image.compare.last.as_ref() else { return 0 };
                let Ok(approved) = run.session.start(side) else { return 0 };
                prefs.model = approved.model().to_owned();
                run.size(side).clone()
            } else {
                r.size.clone()
            };
            let requests = picture_requests(r.prefs.provider, r.reference.is_some(), batch);
            for _ in 0..requests {
                let http = match &r.reference {
                    Some(png) => build_reference_sized(
                        &prefs,
                        &self.ai.key,
                        &r.prompt,
                        png,
                        r.aspect,
                        Some(&size),
                        r.seed,
                    ),
                    None => build_generate_sized(
                        &prefs,
                        &self.ai.key,
                        &r.prompt,
                        r.aspect,
                        batch,
                        Some(&size),
                        r.seed,
                    ),
                };
                self.send_with_metadata(
                    http,
                    job(),
                    Some(super::ResultRequest::new(&prefs, r.seed)),
                );
            }
            requests
        } else {
            for _ in 0..batch {
                self.ai_image_send(Self::mock_request(), job());
            }
            usize::from(batch)
        }
    }

    pub(super) fn advance_create_order(&mut self) -> bool {
        let Some(order) = self.ai_image.order.as_ref() else {
            return true;
        };
        if !self.has_document()
            || self.engine.instance() != order.instance
            || self.page != order.page
            || self.settings.ai.mock != order.request.is_none()
            || (order.queued && order.groups > 1 && self.comparison_blocker().is_some())
            || order
                .request
                .as_ref()
                .is_some_and(|r| self.ai_image_prefs().as_ref() != Some(&r.prefs))
            || order
                .session_key
                .as_ref()
                .is_some_and(|key| self.ai.key != key.expose())
        {
            self.ai_image_cancel();
            return false;
        }
        if order.queued {
            if let Some(mut order) = self.ai_image.order.take() {
                if self.settings.ai.mock {
                    self.queue_samples();
                }
                self.send_create_round(&mut order, false);
                self.ai_image.order = Some(order);
            }
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ai_image::{b64, ImageStatus, SourceImage};
    use crate::net::{HttpRequest, HttpResponse, HttpResult};
    use serde_json::{json, Value};

    fn png() -> Vec<u8> {
        crate::bitmap_fx::encode(&image::RgbaImage::new(4, 4)).expect("png")
    }

    fn reply(http: &HttpRequest) -> HttpResult {
        let data = b64(&png());
        let body = if http.url.contains("generateContent") {
            json!({"candidates": [{"content": {"parts": [
                {"inlineData": {"mimeType": "image/png", "data": data}}
            ]}}]})
        } else {
            let n = serde_json::from_str::<Value>(&http.body)
                .ok()
                .and_then(|v| v["n"].as_u64())
                .unwrap_or(1);
            json!({"data": vec![json!({"b64_json": data}); n as usize]})
        };
        Ok(HttpResponse {
            status: 200,
            body: body.to_string(),
            retry_after: None,
        })
    }

    fn ready(provider: ImageProvider) -> App {
        let mut app = App::headless();
        app.settings.ai_enabled = true;
        app.settings.ai.mock = false;
        app.ai_image_set_provider(provider);
        app.ai.key = "fake".into();
        app.ai_image.fake = Some(reply);
        app.ai_image.auto_place = false;
        app.ai_image.prompt = "Paper boats".into();
        app.ai_image.count = 3;
        app.ai_image.gen_mode = ImageGenMode::Sequential;
        app.ai_image.per_round = 2;
        app
    }

    #[test]
    fn stopping_future_rounds_keeps_the_current_request() {
        let mut app = ready(ImageProvider::OpenAi);
        app.ai_image.fake = Some(|_| {
            Ok(HttpResponse {
                status: 503,
                body: String::new(),
                retry_after: None,
            })
        });
        app.ai_image.fake_wait = std::time::Duration::from_secs(600);
        app.generate_from_panel();
        assert!(app.poll_ai_image());
        assert_eq!(app.ai_image.current_round(), Some((1, 2, false)));
        assert_eq!(app.ai_image.active_create_requests(), Some((ImageProvider::OpenAi, 2)));
        app.ai_image.stop_after_current_round();
        assert_eq!(app.ai_image.current_round(), Some((1, 1, false)));
        assert_eq!(app.ai_image.active_create_requests(), Some((ImageProvider::OpenAi, 1)));
        assert_eq!(app.ai_image.progress.as_ref().unwrap().total(), 2);
        assert!(app.ai_image.retry_note().is_some());
        assert_eq!(app.ai_image.sent.len(), 1);
        app.ai_image_cancel();
        assert!(!app.poll_ai_image());
        assert_eq!(app.ai_image.sent.len(), 1);
    }

    #[test]
    fn stopping_after_one_sample_finishes_only_the_submitted_round() {
        let mut app = ready(ImageProvider::OpenAi);
        app.settings.ai.mock = true;
        app.generate_from_panel();
        assert!(app.poll_ai_image());
        assert!(app.poll_ai_image());
        assert_eq!(app.ai_image.progress.as_ref().unwrap().total(), 3);
        app.ai_image.stop_after_current_round();
        let run = app.ai_image.progress.as_ref().unwrap();
        assert_eq!((run.completed(), run.remaining()), (1, 1));
        assert_eq!(app.ai_image.status, ImageStatus::Waiting { done: 1, total: 2 });
        assert!(!app.poll_ai_image());
        let outcome = app.ai_image.outcome.unwrap();
        assert_eq!((outcome.done, outcome.total), (2, 2));
        assert!(!outcome.cancelled && !outcome.timed_out);
        assert_eq!(app.ai_image.results.len(), 2);
        assert_eq!((app.ai_image.count, app.ai_image.per_round), (3, 2));
        assert!(app.ai_image.sent.is_empty());
    }

    #[test]
    fn mock_comparison_keeps_the_approved_aspect_across_rounds() {
        let mut app = ready(ImageProvider::OpenAi);
        app.settings.ai.mock = true;
        app.ai_image.count = 2;
        app.ai_image.per_round = 1;
        app.ai_image.aspect = Aspect::Tall916;
        app.ai_image.toggle_comparison();
        app.sync_comparison();
        app.generate_from_panel();
        app.ai_image.aspect = Aspect::Square;
        for _ in 0..8 {
            if !app.poll_ai_image() {
                break;
            }
        }
        assert_eq!(app.ai_image.status, ImageStatus::Done(4));
        assert!(app.ai_image.sent.is_empty());
        let run = app.ai_image.compare.last.as_mut().expect("mock pair");
        for side in Side::ALL {
            assert_eq!(run.size(side).ratio, "9:16");
            assert_eq!(run.size(side).pixels.as_deref(), Some("288x512"));
            let pictures = &run.group_mut(side).pictures;
            assert_eq!(pictures.len(), 2);
            for picture in pictures {
                assert_eq!((picture.image.width, picture.image.height), (288, 512));
            }
        }
    }

    #[test]
    #[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
    fn comparison_cannot_replace_references_during_an_import() {
        let mut app = ready(ImageProvider::OpenAi);
        app.settings.ai.mock = true;
        app.ai_image.count = 1;
        app.ai_image.toggle_comparison();
        app.sync_comparison();
        app.generate_from_panel();
        for _ in 0..8 {
            if !app.poll_ai_image() {
                break;
            }
        }
        assert!(app.can_continue_comparison(Side::A));
        crate::files::test_pick::answer(Vec::new());
        app.ai_reference_from_file();
        assert!(app.ai_image.picking_references());
        assert!(!app.continue_comparison(Side::A));
        assert!(app.ai_image.comparing());
        crate::files::test_save::finish(&mut app);
        assert!(app.continue_comparison(Side::A));
        assert!(app.ai_image.sent.is_empty());
    }

    #[test]
    fn paired_rounds_share_the_prompt_and_keep_separate_picture_budgets() {
        let mut app = ready(ImageProvider::OpenAi);
        app.settings.ai.image_model = "gpt-image-1".to_owned();
        app.ai_image.prompt = "Paper boats\n\nDusk".to_owned();
        app.ai_image.auto_place = true;
        app.ai_image.toggle_comparison();
        app.sync_comparison();
        let other = app.ai_image.compare.b.model.clone();
        let original = app.doc().all_layers().map(|l| l.shapes.len()).sum::<usize>();
        app.generate_from_panel();
        assert_eq!(app.ai_image.sent.len(), 2);
        assert_eq!(app.ai_image.progress.as_ref().expect("progress").total(), 6);
        assert!(!app.continue_comparison(Side::A));
        assert!(!app.poll_ai_image());
        let submitted: Vec<Value> = app.ai_image.sent.iter().map(|http| {
            serde_json::from_str(&http.body).expect("request body")
        }).collect();
        assert_eq!(submitted.len(), 4);
        for (pair, expected) in submitted.chunks_exact(2).zip([2, 1]) {
            assert_eq!(pair[0]["model"], "gpt-image-1");
            assert_eq!(pair[1]["model"], other);
            for request in pair {
                assert_eq!(request["n"], expected);
                assert_eq!(request["prompt"], "Paper boats\n\nDusk");
            }
        }
        assert_eq!(app.ai_image.status, ImageStatus::Done(6));
        assert!(app.ai_image.results.is_empty());
        assert!(app.ai_candidates.is_empty());
        let run = app.ai_image.compare.last.as_ref().expect("pair");
        let before_a = run.session.side(Side::A).clone();
        assert_eq!(before_a.result_count(), 3);
        assert_eq!(run.session.side(Side::B).result_count(), 3);
        app.ai_image.prompt = "Another draft".to_owned();
        assert!(app.continue_comparison(Side::B));
        assert_eq!(app.settings.ai.image_model, other);
        assert_eq!(app.ai_image.prompt, "Paper boats\n\nDusk");
        assert_eq!(app.ai_image.results.len(), 3);
        for image in &app.ai_image.results {
            assert_eq!(image.meta.model.as_deref(), Some(other.as_str()));
            assert_eq!(image.meta.seed, None, "OpenAI omits the seed");
            assert!(image.meta.elapsed_ms.is_some());
        }
        assert!(!app.ai_image.comparing());
        app.ai_image.toggle_comparison();
        app.sync_comparison();
        let run = app.ai_image.compare.last.as_ref().expect("preserved pair");
        assert_eq!(run.session.chosen(), Some(Side::B));
        assert_eq!(run.session.side(Side::A), &before_a);
        assert_eq!(app.ai_image.compare.a.model, "gpt-image-1");
        assert!(app.continue_comparison(Side::A));
        assert_eq!(app.settings.ai.image_model, "gpt-image-1");
        assert_eq!(app.ai_image.sent.len(), 4);
        assert_eq!(app.doc().all_layers().map(|l| l.shapes.len()).sum::<usize>(), original);
        assert!(app.ai_image.auto_place);
    }

    #[test]
    fn paired_orders_reject_invalid_models_and_stale_credentials_before_sending() {
        let mut app = ready(ImageProvider::OpenAi);
        app.settings.ai.image_model = "gpt-image-1".to_owned();
        app.ai_image.toggle_comparison();
        app.sync_comparison();
        let b = app.ai_image.compare.b.model.clone();
        for invalid in ["gpt-image-1", "missing", "bad\nname"] {
            app.ai_image.compare.b.model = invalid.to_owned();
            app.generate_from_panel();
            assert!(app.ai_image.sent.is_empty() && !app.ai_image.busy());
        }
        app.ai_image.compare.b.model = b;
        app.ai_image.compare.b.resolution = super::super::ImageResolution::K4;
        app.generate_from_panel();
        assert!(app.ai_image.sent.is_empty());
        app.ai_image.compare.b.resolution = super::super::ImageResolution::K1;
        app.ai.key.clear();
        app.generate_from_panel();
        assert!(app.ai_image.sent.is_empty());
        app.ai.key = "fake".to_owned();
        app.generate_from_panel();
        assert_eq!(app.ai_image.sent.len(), 2);
        app.ai.key.clear();
        assert!(!app.poll_ai_image());
        assert!(!app.continue_comparison(Side::A));
        assert_eq!(app.ai_image.sent.len(), 2);
        assert!(app.ai_image.outcome.expect("cancelled order").cancelled);
    }

    #[test]
    fn a_failed_partner_stops_later_rounds_and_keeps_the_successful_side() {
        let mut app = ready(ImageProvider::OpenAi);
        app.settings.ai.image_model = "gpt-image-1".to_owned();
        app.ai_image.fake = Some(|http| {
            if http.body.contains("gpt-image-1-mini") {
                Ok(HttpResponse { status: 400, body: "{}".to_owned(), retry_after: None })
            } else {
                reply(http)
            }
        });
        app.ai_image.toggle_comparison();
        app.sync_comparison();
        app.generate_from_panel();
        assert!(!app.poll_ai_image());
        assert_eq!(app.ai_image.sent.len(), 2);
        assert_eq!(app.ai_image.outcome.expect("partial").done, 2);
        assert!(!app.continue_comparison(Side::B));
        assert!(app.continue_comparison(Side::A));
        assert_eq!(app.ai_image.results.len(), 2);
    }

    #[test]
    fn comparison_labels_use_the_actual_sizes_and_stop_at_a_changed_model_list() {
        let mut app = ready(ImageProvider::OpenAi);
        app.settings.ai.image_model = "gpt-image-1".to_owned();
        app.ai_image.models_scope = app.ai_image_prefs().map(|p| (p.provider, p.endpoint()));
        app.ai_image.models = vec!["gpt-image-1".into(), "gpt-image-2".into()];
        app.ai_image.count = 1;
        app.ai_image.aspect = Aspect::Square;
        app.ai_image.toggle_comparison();
        app.sync_comparison();
        app.ai_image.compare.b.resolution = super::super::ImageResolution::K2;
        app.generate_from_panel();
        let run = app.ai_image.compare.last.as_ref().expect("paired results");
        assert!(run.different_sizes);
        for (side, http) in Side::ALL.into_iter().zip(&app.ai_image.sent) {
            let body: Value = serde_json::from_str(&http.body).expect("body");
            assert_eq!(run.session.side(side).param("aigen.resolution"), body["size"].as_str());
        }
        app.ai_image.models.pop();
        assert!(!app.continue_comparison(Side::B));
        app.generate_from_panel();
        assert_eq!(app.ai_image.sent.len(), 2);
        assert!(app.continue_comparison(Side::A));
    }

    #[test]
    fn downloaded_comparison_pictures_keep_their_side_when_b_arrives_first() {
        use crate::ai_image::{LinkJob, PendingLink};
        let mut app = ready(ImageProvider::OpenAi);
        app.ai_image.auto_place = true;
        app.ai_image.toggle_comparison();
        app.sync_comparison();
        app.prepare_comparison().expect("approved pair");
        app.ai_image_begin(2);
        let (a_tx, a_rx) = std::sync::mpsc::channel();
        let (b_tx, b_rx) = std::sync::mpsc::channel();
        for (side, rx) in [(Side::A, a_rx), (Side::B, b_rx)] {
            let params = crate::ai_candidates::current_params(&app);
            let mut prefs = app.ai_image_prefs().expect("image settings");
            prefs.model = match side {
                Side::A => app.ai_image.compare.a.model.clone(),
                Side::B => app.ai_image.compare.b.model.clone(),
            };
            app.ai_image.pending_links.push(PendingLink {
                request: Some(crate::ai_image::ResultRequest::new(&prefs, None)),
                params,
                job: LinkJob::Compare(side),
                rx,
            });
        }
        b_tx.send(Ok(vec![png()])).expect("first reply");
        assert!(app.ai_image_poll_links());
        let run = app.ai_image.compare.last.as_ref().expect("results");
        assert_eq!(run.session.side(Side::A).result_count(), 0);
        assert_eq!(run.session.side(Side::B).result_count(), 1);
        let expected = app.ai_image.compare.b.model.clone();
        let run = app.ai_image.compare.last.as_mut().expect("results");
        let meta = &run.group_mut(Side::B).pictures[0].image.meta;
        assert_eq!(meta.model.as_deref(), Some(expected.as_str()));
        assert!(meta.elapsed_ms.is_some());
        a_tx.send(Ok(vec![png()])).expect("last reply");
        assert!(!app.ai_image_poll_links());
        assert_eq!(app.ai_image.status, ImageStatus::Done(2));
        assert!(app.ai_image.results.is_empty() && app.ai_candidates.is_empty());
        assert!(app.ai_image.sent.is_empty());
    }

    #[test]
    fn every_batch_stays_within_the_selected_budget() {
        for mode in ImageGenMode::ALL {
            for count in [0, 1, 2, 3, 4, 255] {
                for per_round in [0, 1, 2, 3, 4, 255] {
                    let plan = Plan::new(count, mode, per_round).expect("bounded");
                    let total = count.clamp(1, 4);
                    let per = if mode == ImageGenMode::Concurrent {
                        total
                    } else {
                        per_round.clamp(1, total)
                    };
                    assert_eq!(plan.rounds, total.div_ceil(per));
                    assert_eq!((0..plan.rounds).map(|i| plan.batch(i)).sum::<u8>(), total);
                    assert_eq!(
                        plan.requests(ImageProvider::OpenAi, false),
                        usize::from(plan.rounds)
                    );
                    for p in [
                        ImageProvider::OpenAi,
                        ImageProvider::Gemini,
                        ImageProvider::OpenRouter,
                    ] {
                        assert_eq!(plan.requests(p, true), usize::from(total));
                    }
                }
            }
        }
    }

    #[test]
    fn openai_stops_at_the_short_final_batch_and_rejects_a_second_start() {
        let mut app = ready(ImageProvider::OpenAi);
        app.generate_from_panel();
        assert_eq!(
            app.ai_image.status,
            ImageStatus::Waiting { done: 1, total: 2 }
        );
        assert_eq!(app.ai_image.progress.as_ref().expect("run").completed(), 2);
        assert_eq!(app.ai_image.current_round(), Some((2, 2, true)));
        app.generate_from_panel();
        assert_eq!(app.ai_image.sent.len(), 1);
        assert!(!app.poll_ai_image());
        assert_eq!(app.ai_image.status, ImageStatus::Done(3));
        assert_eq!(app.ai_image.results.len(), 3);
        let amounts: Vec<_> = app
            .ai_image
            .sent
            .iter()
            .map(|request| {
                serde_json::from_str::<Value>(&request.body).expect("body")["n"]
                    .as_u64()
                    .expect("amount")
            })
            .collect();
        assert_eq!(amounts, vec![2, 1]);
        assert!(app.ai_image.progress.is_none());
        assert_eq!(app.ai_image.outcome.expect("completed").done, 3);
    }

    #[test]
    fn single_picture_providers_and_references_start_only_the_first_round() {
        for provider in [ImageProvider::Gemini, ImageProvider::OpenAi] {
            let mut app = ready(provider);
            if provider == ImageProvider::OpenAi {
                app.ai_image.source = Some(SourceImage {
                    png: png(),
                    width: 4,
                    height: 4,
                    shape: None,
                });
            }
            app.generate_from_panel();
            assert_eq!(app.ai_image.sent.len(), 2);
            assert_eq!(app.ai_image.results.len(), 2);
            assert!(!app.poll_ai_image());
            assert_eq!(app.ai_image.sent.len(), 3);
            assert_eq!(app.ai_image.results.len(), 3);
            app.ai_image.gen_mode = ImageGenMode::Concurrent;
            app.generate_from_panel();
            assert_eq!(app.ai_image.sent.len(), 6);
            assert!(!app.ai_image.busy());
            assert_eq!(app.ai_image.results.len(), 3);
        }
    }

    #[test]
    fn a_timeout_stops_unsent_batches_and_keeps_completed_pictures() {
        let mut app = ready(ImageProvider::OpenAi);
        app.ai_image.count = 4;
        app.ai_image.per_round = 1;
        app.generate_from_panel();
        app.ai_image.fake = Some(|_| Err(crate::net::TIMED_OUT.into()));
        assert!(!app.poll_ai_image());
        assert_eq!(app.ai_image.sent.len(), 2);
        let outcome = app.ai_image.outcome.expect("partial timeout");
        assert!(outcome.timed_out && !outcome.cancelled);
        assert_eq!((outcome.done, outcome.total), (1, 4));
        assert_eq!(app.ai_image.results.len(), 1);
        app.generate_from_panel();
        assert_eq!(
            app.ai_image.status,
            ImageStatus::Failed(tr("ai.error_timeout"))
        );
        assert_eq!(app.ai_image.sent.len(), 3);
        assert!(!app.poll_ai_image());
    }

    #[test]
    fn cancelling_or_changing_the_target_prevents_the_next_request() {
        for change in 0..5 {
            let mut app = ready(ImageProvider::OpenAi);
            app.generate_from_panel();
            match change {
                0 => app.ai_image_cancel(),
                1 => {
                    let original = app.engine.instance();
                    app.new_document();
                    assert_ne!(app.engine.instance(), original);
                    assert!(!app.poll_ai_image());
                    assert!(app.ai_image.sent.is_empty());
                    assert!(!app.ai_image.busy());
                    app.switch_document(0);
                    assert_eq!(app.engine.instance(), original);
                }
                2 => app.ai.key = "different".into(),
                3 => app.settings.ai.endpoint = "https://example.org/v1".into(),
                _ => app.set_ai_enabled(false),
            }
            assert!(!app.poll_ai_image());
            assert_eq!(app.ai_image.sent.len(), 1);
            assert!(!app.ai_image.busy());
            assert!(app.ai_image.outcome.expect("cancelled").cancelled);
            assert_eq!(app.ai_image.status, ImageStatus::Idle);
        }
    }

    #[test]
    fn retries_and_link_downloads_keep_the_next_round_blocked() {
        use crate::ai_image::{LinkJob, PendingLink};
        let mut app = ready(ImageProvider::OpenAi);
        app.ai_image.count = 2;
        app.ai_image.per_round = 1;
        app.ai_image.fake = Some(|_| {
            Ok(HttpResponse {
                status: 503,
                body: String::new(),
                retry_after: None,
            })
        });
        app.ai_image.fake_wait = std::time::Duration::from_secs(600);
        app.generate_from_panel();
        assert!(app.poll_ai_image());
        assert!(app.ai_image.retry_note().is_some());
        assert_eq!(app.ai_image.sent.len(), 1);
        assert_eq!(app.ai_image.current_round(), Some((1, 2, false)));
        app.generate_from_panel();
        assert_eq!(app.ai_image.sent.len(), 1);

        // Substitute an in-memory picture download, never start a URL fetch.
        app.ai_image.pending.clear();
        let (tx, rx) = std::sync::mpsc::channel();
        let params = crate::ai_candidates::current_params(&app);
        app.ai_image.pending_links.push(PendingLink {
            request: None,
            params,
            job: LinkJob::Generate { vector: false },
            rx,
        });
        app.ai_image.fake = Some(reply);
        assert!(app.poll_ai_image());
        assert_eq!(app.ai_image.sent.len(), 1);
        tx.send(Ok(vec![png()])).expect("link response");
        assert!(app.poll_ai_image());
        assert_eq!(app.ai_image.current_round(), Some((2, 2, true)));
        assert_eq!(
            app.ai_image.progress.as_ref().expect("run").current_round(),
            2
        );
        assert_eq!(app.ai_image.sent.len(), 1);
        assert!(!app.poll_ai_image());
        assert_eq!(app.ai_image.sent.len(), 2);
        assert_eq!(app.ai_image.results.len(), 2);
    }

    #[test]
    fn short_response_keeps_the_first_picture_without_extra_calls() {
        let mut app = ready(ImageProvider::OpenAi);
        app.ai_image.fake = Some(|_| {
            Ok(HttpResponse {
                status: 200,
                body: json!({"data": [{"b64_json": b64(&png())}]}).to_string(),
                retry_after: None,
            })
        });
        app.generate_from_panel();
        assert!(!app.poll_ai_image());
        assert_eq!(app.ai_image.sent.len(), 1);
        let outcome = app.ai_image.outcome.expect("incomplete");
        assert_eq!((outcome.done, outcome.total), (1, 3));
        assert!(!outcome.cancelled && !outcome.timed_out);
        assert_eq!(app.ai_image.results.len(), 1);
    }

    #[test]
    fn an_error_with_a_picture_url_cannot_enter_the_download_path() {
        let mut response = HttpResponse {
            status: 400,
            body: json!({"data": [{"url": "https://example.invalid/unused.png"}]}).to_string(),
            retry_after: None,
        };
        assert!(crate::ai_candidates::answer_has_link(&response.body));
        assert!(success_body(&Ok(response.clone())).is_empty());
        response.status = 200;
        assert!(crate::ai_candidates::answer_has_link(&success_body(&Ok(
            response
        ))));
    }

    #[test]
    fn extra_files_never_fill_another_slot_or_start_another_round() {
        use crate::ai_image::{LinkJob, PendingLink};
        for linked in [false, true] {
            let mut app = ready(ImageProvider::OpenAi);
            app.ai_image.per_round = 1;
            if linked {
                app.ai_image.fake = Some(|_| {
                    Ok(HttpResponse {
                        status: 503,
                        body: String::new(),
                        retry_after: None,
                    })
                });
                app.ai_image.fake_wait = std::time::Duration::from_secs(600);
                app.generate_from_panel();
                app.ai_image.pending.clear();
                let (tx, rx) = std::sync::mpsc::channel();
                let params = crate::ai_candidates::current_params(&app);
                app.ai_image.pending_links.push(PendingLink {
                    request: None,
                    params,
                    job: LinkJob::Generate { vector: false },
                    rx,
                });
                tx.send(Ok(vec![png(), png()])).expect("two linked files");
            } else {
                app.ai_image.fake = Some(|_| {
                    Ok(HttpResponse {
                        status: 200,
                        body: json!({"data": vec![json!({"b64_json": b64(&png())}); 2]})
                            .to_string(),
                        retry_after: None,
                    })
                });
                app.generate_from_panel();
            }
            assert!(!app.poll_ai_image());
            assert_eq!(app.ai_image.sent.len(), 1);
            assert_eq!(app.ai_image.results.len(), 1);
            assert_eq!(app.ai_candidates.len(), 1);
            assert_eq!(app.ai_image.outcome.expect("finished").done, 1);
        }
    }

    #[test]
    fn a_busy_provider_retries_only_the_active_request() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        static ATTEMPTS: AtomicUsize = AtomicUsize::new(0);
        fn busy(_: &HttpRequest) -> HttpResult {
            Ok(HttpResponse {
                status: 503,
                body: String::new(),
                retry_after: None,
            })
        }
        let mut app = ready(ImageProvider::OpenAi);
        app.ai_image.fake = Some(busy);
        app.generate_from_panel();
        assert!(!app.poll_ai_image());
        assert_eq!(app.ai_image.sent.len(), crate::ai_retry::MAX_TRIES as usize);
        assert!(matches!(app.ai_image.status, ImageStatus::Failed(_)));

        let mut app = ready(ImageProvider::OpenAi);
        app.ai_image.fake = Some(|http| {
            if ATTEMPTS.fetch_add(1, Ordering::Relaxed) == 0 {
                busy(http)
            } else {
                reply(http)
            }
        });
        app.generate_from_panel();
        assert_eq!(app.ai_image.sent.len(), 2);
        assert_eq!(app.ai_image.current_round(), Some((2, 2, true)));
        assert!(!app.poll_ai_image());
        assert_eq!(app.ai_image.sent.len(), 3);
        assert_eq!(app.ai_image.results.len(), 3);
    }

    #[test]
    fn script_path_stays_synchronous_and_uses_the_original_batch() {
        let mut app = ready(ImageProvider::OpenAi);
        app.ai_generate();
        assert_eq!(app.ai_image.sent.len(), 1);
        assert_eq!(app.ai_image.results.len(), 3);
        assert!(!app.ai_image.busy());
    }
}
