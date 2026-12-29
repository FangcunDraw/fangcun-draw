//! The capability checks of the connection manager (R02).
//!
//! One manual check per channel, never on the interface thread: a check goes out
//! on a thread (in the browser, as a fetch) and its answer is taken in on
//! a later frame, so the panel stays responsive while a service is slow
//! or silent. Each answer is kept for its own capability only.
//!
//! Nothing here keeps a key: the key is read when the check starts and
//! travels as a [`Secret`], whose `Debug` and `Display` print `***`.
//! What is kept for display is an [`Outcome`], which holds no key, no
//! header value and no answer text.

use crate::assistant::capability_check::{
    check, Capability, CapabilityChecks, Declarations, Failure, Outcome, Unsupported,
};
use crate::assistant::provider::{ConfigError, NetTransport, ProviderClient, Secret};
use crate::connections::{key_ref_supported, Channel, Connection};
use std::sync::mpsc::{self, Receiver, TryRecvError};

#[derive(Default)]
struct SeenConfiguration {
    marker: Option<u64>,
    ready: bool,
}

struct Pending {
    answer: Receiver<(Outcome, u64, web_time::Instant)>,
    limits: Option<Receiver<crate::net::quota::Limits>>,
    discard: bool,
}

/// The state of the capability checks in the connection manager.
#[derive(Default)]
pub struct CapabilityPanel {
    checks: CapabilityChecks,
    pub(crate) recent: crate::connections::history::History,
    pending: std::collections::HashMap<Capability, Pending>,
    limits: std::collections::HashMap<Capability, crate::net::quota::Limits>,
    timings: std::collections::HashMap<Capability, u64>,
    completed: std::collections::HashMap<Capability, web_time::Instant>,
    // Only capability IDs, never credentials or copies of a connection.
    overview_queue: std::collections::VecDeque<Capability>,
    configuration_ids: std::collections::hash_map::RandomState,
    text: SeenConfiguration,
    image: SeenConfiguration,
}

impl CapabilityPanel {
    /// Every capability unchecked, nothing running.
    pub fn new() -> CapabilityPanel {
        CapabilityPanel::default()
    }

    /// A panel that already holds `checks`, with nothing running.
    pub fn with_checks(checks: CapabilityChecks) -> CapabilityPanel {
        CapabilityPanel {
            checks,
            ..Default::default()
        }
    }

    /// The outcome of `capability`.
    pub fn outcome(&self, capability: Capability) -> &Outcome {
        self.checks.outcome(capability)
    }

    pub(crate) fn limits(&self, cap: Capability) -> crate::net::quota::Limits {
        self.limits.get(&cap).copied().unwrap_or_default()
    }

    /// Worker time of the most recent check, excluding frame and polling delays.
    pub(crate) fn elapsed_ms(&self, capability: Capability) -> Option<u64> {
        self.timings.get(&capability).copied()
    }

    pub(crate) fn last_check_age(&self) -> Option<std::time::Duration> {
        self.completed.values().max().map(|time| time.elapsed())
    }

    pub(crate) fn checks(&self) -> &CapabilityChecks {
        &self.checks
    }

    fn record(&mut self, cap: Capability, outcome: Outcome) {
        self.recent
            .record(cap, &outcome, None, web_time::Instant::now());
        self.completed.insert(cap, web_time::Instant::now());
        self.checks.record(cap, outcome);
    }

    /// Called only by the overview button. A pending queue also blocks
    /// individual starts between a completed check and the next one.
    pub(crate) fn queue_overview(&mut self, checks: impl IntoIterator<Item = Capability>) {
        if !self.busy() {
            self.overview_queue.extend(checks);
        }
    }

    pub(crate) fn next_overview(&self) -> Option<Capability> {
        if !self.pending.is_empty() {
            return None;
        }
        self.overview_queue.front().copied()
    }

    pub(crate) fn advance_overview(&mut self, conn: &Connection, key: &str) {
        if let Some(cap) = self.next_overview() {
            self.overview_queue.pop_front();
            self.start_probe(cap, conn, key);
        }
    }

    /// The user left the connections panel. Do not send a delayed request
    /// when the panel is opened again.
    pub(crate) fn cancel_queued(&mut self) {
        self.overview_queue.clear();
    }

    /// AI was switched off. Do not launch another check or accept a
    /// result from a request that was already in flight.
    pub(crate) fn stop_checks(&mut self) {
        self.cancel_queued();
        for pending in self.pending.values_mut() {
            pending.discard = true;
        }
    }

    /// Whether a check is on its way.
    pub fn busy(&self) -> bool {
        !self.pending.is_empty() || !self.overview_queue.is_empty()
    }

    /// The capability being checked.
    pub fn running(&self) -> Option<Capability> {
        Capability::ALL
            .into_iter()
            .find(|&cap| self.is_running(cap))
    }

    pub(crate) fn is_running(&self, cap: Capability) -> bool {
        self.pending.get(&cap).is_some_and(|p| !p.discard)
    }

    pub(crate) fn can_test(&self, cap: Capability) -> bool {
        let pair = match cap {
            Capability::Text => [Capability::Text, Capability::Vision],
            Capability::Image => [Capability::Image, Capability::Upscale],
            _ => return false,
        };
        self.overview_queue.is_empty() && !pair.iter().any(|c| self.pending.contains_key(c))
    }

    pub(crate) fn test_channel(&mut self, cap: Capability, conn: &Connection, key: &str) {
        if self.can_test(cap) {
            self.start_probe(cap, conn, key);
        }
    }

    /// Compare even two incomplete configurations, since either can
    /// have its own local check failure. Keep only a per-panel change
    /// marker and a boolean. Never read a session or environment key.
    pub fn sync_configuration(
        &mut self,
        channel: Channel,
        conn: &Connection,
        edited: bool,
    ) -> bool {
        use crate::assistant::provider::MappedAuth;
        use std::hash::BuildHasher;

        let mapping = conn.mapping.as_ref().map(|fields| {
            let auth = match &fields.auth {
                MappedAuth::Header { name, prefix } => (name, Some(prefix)),
                MappedAuth::Query { name } => (name, None),
            };
            (
                auth,
                &fields.model_field,
                &fields.prompt_field,
                &fields.reply_pointer,
            )
        });
        let marker = self.configuration_ids.hash_one((
            &conn.name,
            &conn.base_url,
            &conn.protocol,
            mapping,
            &conn.model,
            &conn.key_ref,
            conn.timeout_secs,
            (conn.max_concurrency, conn.slot_retries),
            conn.cost_limit.map(f64::to_bits),
            conn.text,
            conn.tools,
            conn.images,
        ));
        let seen = match channel {
            Channel::Text => &mut self.text,
            Channel::Image => &mut self.image,
        };
        let previous = seen.marker.replace(marker);
        if previous != Some(marker) {
            seen.ready = key_ref_supported(&conn.key_ref) && conn.validate().is_ok();
        }
        let ready = seen.ready;
        if edited || previous.is_some_and(|old| old != marker) {
            self.invalidate(channel);
        }
        ready
    }

    /// An edit to one service must not invalidate checks of the other.
    /// Keep the active slot until the previous request finishes, but
    /// never attribute its reply to the new configuration.
    fn invalidate(&mut self, channel: Channel) {
        self.cancel_queued();
        let affected = match channel {
            Channel::Text => [Capability::Text, Capability::Vision],
            Channel::Image => [Capability::Image, Capability::Upscale],
        };
        for capability in affected {
            self.timings.remove(&capability);
            self.limits.remove(&capability);
            self.completed.remove(&capability);
            self.checks.record(capability, Outcome::Unchecked);
            if let Some(pending) = self.pending.get_mut(&capability) {
                pending.discard = true;
            }
        }
    }

    /// Start checking `capability` of `conn`, with `session_key` when
    /// the user typed one for this session. Only one check runs at a
    /// time, so a second press changes nothing. A capability the
    /// connection does not declare is closed at once, with no request.
    pub fn start(&mut self, capability: Capability, conn: &Connection, session_key: &str) {
        if !self.busy() {
            self.start_probe(capability, conn, session_key);
        }
    }

    fn start_probe(&mut self, capability: Capability, conn: &Connection, session_key: &str) {
        self.timings.remove(&capability);
        self.limits.remove(&capability);
        let config = conn.config();
        if !Declarations::from_config(&config).get(capability) {
            self.record(capability, Outcome::Unsupported(Unsupported::NotDeclared));
            return;
        }
        let key = if session_key.trim().is_empty() {
            conn.resolve_key().unwrap_or_default()
        } else {
            session_key.trim().to_string()
        };
        if key.trim().is_empty() {
            // No key to send: the adapter would refuse an empty key, and
            // the key status already says where the key is missing. Record
            // it here instead of starting a request that cannot succeed.
            self.record(
                capability,
                Outcome::Failed(Failure::Config(ConfigError::EmptySecret)),
            );
            return;
        }
        let (limits_tx, limits_rx) = mpsc::channel();
        let (tx, answer) = mpsc::channel();
        let secret = Secret::new(key);
        let channel = match capability {
            Capability::Text | Capability::Vision => Channel::Text,
            Capability::Image | Capability::Upscale => Channel::Image,
        };
        let transport = NetTransport::new(channel, conn);
        let probe = move || {
            let client = ProviderClient::new(transport);
            let started = web_time::Instant::now();
            let (outcome, limits) =
                crate::net::quota::capture(|| check(&client, capability, true, &config, &secret));
            let _ = limits_tx.send(limits);
            let elapsed = started.elapsed().as_millis().min(u128::from(u64::MAX)) as u64;
            let _ = tx.send((outcome, elapsed, web_time::Instant::now()));
        };
        #[cfg(not(target_arch = "wasm32"))]
        if std::thread::Builder::new().spawn(probe).is_err() {
            // The thread could not start: say so instead of leaving the
            // capability looking as if it had been checked.
            self.record(
                capability,
                Outcome::Failed(Failure::Transport(
                    "the check could not be started".to_string(),
                )),
            );
            return;
        }
        #[cfg(target_arch = "wasm32")]
        probe();
        self.track(capability, answer);
        if let Some(worker) = self.pending.get_mut(&capability) {
            worker.limits = Some(limits_rx);
        }
    }

    fn track(&mut self, cap: Capability, answer: Receiver<(Outcome, u64, web_time::Instant)>) {
        self.pending.insert(
            cap,
            Pending {
                answer,
                limits: None,
                discard: false,
            },
        );
    }

    /// Drain every ready worker, even when a different channel is slow.
    pub fn poll(&mut self) -> bool {
        let mut changed = false;
        for cap in Capability::ALL {
            let Some(worker) = self.pending.get(&cap) else {
                continue;
            };
            let result = worker.answer.try_recv();
            if matches!(result, Err(TryRecvError::Empty)) {
                continue;
            }
            let discard = worker.discard;
            if !discard && result.is_ok() {
                if let Some(data) = worker.limits.as_ref().and_then(|rx| rx.try_recv().ok()) {
                    self.limits.insert(cap, data);
                }
            }
            self.pending.remove(&cap);
            changed = true;
            if !discard {
                self.finish(cap, result.ok());
            }
        }
        changed
    }

    fn finish(&mut self, cap: Capability, answer: Option<(Outcome, u64, web_time::Instant)>) {
        if let Some((outcome, elapsed, finished)) = answer {
            self.timings.insert(cap, elapsed);
            self.recent.record(cap, &outcome, Some(elapsed), finished);
            self.completed.insert(cap, finished);
            self.checks.record(cap, outcome);
        } else {
            self.record(
                cap,
                Outcome::Failed(Failure::Transport(
                    "the check ended without an answer".to_string(),
                )),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn connection(images: bool) -> Connection {
        Connection {
            name: "测试连接".into(),
            base_url: "https://api.example.com/v1".into(),
            model: "gpt-test".into(),
            key_ref: "env:FANGCUN_R02_PANEL_MISSING".into(),
            text: true,
            images,
            ..Connection::default()
        }
    }

    #[test]
    fn overview_queues_only_one_sequence_and_drains_before_the_next_check() {
        let mut panel = CapabilityPanel::new();
        let checks = [Capability::Text, Capability::Image];
        panel.queue_overview(checks);
        panel.queue_overview(checks);
        assert!(panel.busy());
        assert_eq!(panel.next_overview(), Some(Capability::Text));
        panel.start(Capability::Vision, &connection(false), "");
        assert!(panel.outcome(Capability::Vision).unchecked());

        // Simulate a pending first check and a reply with a known duration.
        panel.overview_queue.pop_front();
        let (tx, rx) = mpsc::channel();
        panel.track(Capability::Text, rx);
        assert_eq!(panel.next_overview(), None);
        assert!(!panel.poll());
        let finished = web_time::Instant::now();
        tx.send((Outcome::Failed(Failure::Timeout), 234, finished))
            .unwrap();
        assert!(panel.poll());
        assert_eq!(panel.elapsed_ms(Capability::Text), Some(234));
        assert_eq!(panel.completed.get(&Capability::Text), Some(&finished));
        assert!(panel.last_check_age().is_some());
        assert_eq!(panel.next_overview(), Some(Capability::Image));

        // An empty reference forces local validation without a network request.
        let mut image = connection(true);
        image.key_ref.clear();
        panel.advance_overview(&image, "");
        assert!(!panel.busy());
        assert_eq!(
            panel.outcome(Capability::Image),
            &Outcome::Failed(Failure::Config(ConfigError::EmptySecret))
        );
        panel.invalidate(Channel::Image);
        assert!(panel.last_check_age().is_some());
        panel.invalidate(Channel::Text);
        assert!(panel.last_check_age().is_none());
    }

    #[test]
    fn overview_aborts_queued_checks_on_edits_or_ai_shutdown() {
        let mut panel = CapabilityPanel::new();
        let mut conn = connection(false);
        panel.sync_configuration(Channel::Text, &conn, false);
        panel.queue_overview([Capability::Image]);
        panel.sync_configuration(Channel::Text, &conn, true);
        assert!(!panel.busy(), "session key changed");
        panel.queue_overview([Capability::Image]);
        conn.model.push('2');
        panel.sync_configuration(Channel::Text, &conn, false);
        assert!(!panel.busy(), "configuration changed");

        panel.queue_overview([Capability::Image]);
        let (tx, rx) = mpsc::channel();
        panel.track(Capability::Text, rx);
        panel.stop_checks();
        tx.send((
            Outcome::Failed(Failure::Unauthorized),
            15,
            web_time::Instant::now(),
        ))
        .unwrap();
        assert!(panel.poll());
        assert!(!panel.busy());
        assert!(panel.outcome(Capability::Text).unchecked());
        assert!(panel.last_check_age().is_none());
    }

    #[test]
    fn overview_does_not_resume_after_ai_toggle_or_assistant_close() {
        use crate::app::{App, DockerTab};

        let mut app = App::headless();
        app.set_ai_enabled(true);
        app.assistant_capabilities
            .queue_overview([Capability::Image]);
        let (tx, rx) = mpsc::channel();
        app.assistant_capabilities.track(Capability::Text, rx);
        app.set_ai_enabled(false);
        app.set_ai_enabled(true);
        tx.send((
            Outcome::Failed(Failure::Unauthorized),
            5,
            web_time::Instant::now(),
        ))
        .unwrap();
        assert!(app.assistant_capabilities.poll());
        assert!(!app.assistant_capabilities.busy());
        assert!(app
            .assistant_capabilities
            .outcome(Capability::Text)
            .unchecked());

        app.assistant_capabilities
            .queue_overview([Capability::Image]);
        app.close_docker(DockerTab::Assistant);
        assert!(!app.assistant_capabilities.busy());
    }

    #[test]
    fn a_pending_probe_of_an_edited_connection_is_drained_without_reusing_its_result() {
        for disconnect in [false, true] {
            let (send, receive) = mpsc::channel();
            let mut panel = CapabilityPanel::new();
            let failed = Outcome::Failed(Failure::Unauthorized);
            for cap in Capability::ALL {
                panel.checks.record(cap, failed.clone());
            }
            panel.track(Capability::Text, receive);
            panel.invalidate(Channel::Text);
            assert!(panel.busy() && !panel.poll());
            assert_eq!(panel.running(), None);
            panel.start(Capability::Upscale, &connection(false), "");
            assert_eq!(panel.outcome(Capability::Upscale), &failed);
            if !disconnect {
                send.send((
                    Outcome::Passed {
                        text: true,
                        tools: false,
                        model: None,
                    },
                    25,
                    web_time::Instant::now(),
                ))
                .unwrap();
            }
            drop(send);
            assert!(panel.poll());
            assert!(!panel.busy());
            assert_eq!(panel.elapsed_ms(Capability::Text), None);
            assert!(panel.outcome(Capability::Text).unchecked());
            assert!(panel.outcome(Capability::Vision).unchecked());
            assert_eq!(panel.outcome(Capability::Image), &failed);
            assert_eq!(panel.outcome(Capability::Upscale), &failed);
        }
    }

    #[test]
    fn independent_channels_finish_in_reverse_order_and_reject_duplicates() {
        let mut panel = CapabilityPanel::new();
        let (text, rx) = mpsc::channel();
        panel.track(Capability::Text, rx);
        assert!(panel.can_test(Capability::Image));
        panel.test_channel(Capability::Text, &connection(false), "");
        assert!(panel.outcome(Capability::Text).unchecked());
        let (image, rx) = mpsc::channel();
        panel.track(Capability::Image, rx);
        assert!(!panel.can_test(Capability::Image));
        image
            .send((
                Outcome::Failed(Failure::Timeout),
                17,
                web_time::Instant::now(),
            ))
            .unwrap();
        assert!(panel.poll() && panel.is_running(Capability::Text));
        assert!(panel.can_test(Capability::Image));
        text.send((
            Outcome::Failed(Failure::Unauthorized),
            89,
            web_time::Instant::now(),
        ))
        .unwrap();
        assert!(panel.poll() && !panel.busy());
        assert_eq!(panel.elapsed_ms(Capability::Image), Some(17));
        assert_eq!(panel.elapsed_ms(Capability::Text), Some(89));
        let mut saved = crate::connections::Connections::default();
        saved.history.collect(&mut panel.recent);
        saved.history.collect(&mut panel.recent);
        let json = serde_json::to_string(&saved).unwrap();
        assert!(json.contains("Timeout") && json.contains("Unauthorized"));
        assert_eq!(json.matches("elapsed_ms").count(), 2);
        assert_eq!(
            panel.outcome(Capability::Image),
            &Outcome::Failed(Failure::Timeout)
        );
        assert_eq!(
            panel.outcome(Capability::Text),
            &Outcome::Failed(Failure::Unauthorized)
        );
    }

    #[test]
    fn timing_tracks_the_latest_completed_attempt_only() {
        let mut panel = CapabilityPanel::new();
        let cap = Capability::Text;
        let (send, receive) = mpsc::channel();
        panel.track(cap, receive);
        send.send((
            Outcome::Failed(Failure::Timeout),
            371,
            web_time::Instant::now(),
        ))
        .unwrap();
        assert!(panel.poll());
        assert_eq!(panel.elapsed_ms(cap), Some(371));
        panel.invalidate(Channel::Image);
        assert_eq!(panel.elapsed_ms(cap), Some(371));
        panel.invalidate(Channel::Text);
        assert_eq!(panel.elapsed_ms(cap), None);
    }

    #[test]
    fn distinct_invalid_values_are_not_collapsed_to_the_same_saved_setting() {
        let mut panel = CapabilityPanel::new();
        let mut conn = connection(false);
        conn.key_ref = "invalid reference".into();
        conn.base_url = "https://example.invalid/a?x=1".into();
        for (address, reference) in [
            ("https://example.invalid/b?x=2", "invalid reference"),
            ("https://example.invalid/b?x=2", "another invalid reference"),
        ] {
            assert!(!panel.sync_configuration(Channel::Text, &conn, false));
            panel.start(Capability::Text, &conn, "");
            assert!(!panel.sync_configuration(Channel::Text, &conn, false));
            assert!(panel.outcome(Capability::Text).closed());
            conn.base_url = address.into();
            conn.key_ref = reference.into();
            assert!(!panel.sync_configuration(Channel::Text, &conn, false));
            assert!(panel.outcome(Capability::Text).unchecked());
        }
    }

    /// A capability nothing declares is closed at once, with no request
    /// and nothing running.
    #[test]
    fn an_undeclared_capability_is_closed_without_a_request() {
        let mut panel = CapabilityPanel::new();
        panel.start(Capability::Upscale, &connection(false), "");
        assert_eq!(
            panel.outcome(Capability::Upscale),
            &Outcome::Unsupported(Unsupported::NotDeclared)
        );
        assert!(!panel.busy(), "nothing was sent");
        assert!(
            panel.outcome(Capability::Text).unchecked(),
            "others untouched"
        );
    }

    /// A declared capability with no key fails as a configuration
    /// problem, and the others stay unchecked.
    #[test]
    fn a_missing_key_is_a_configuration_failure() {
        let mut panel = CapabilityPanel::new();
        panel.start(Capability::Text, &connection(false), "");
        assert_eq!(
            panel.outcome(Capability::Text),
            &Outcome::Failed(Failure::Config(ConfigError::EmptySecret))
        );
        assert!(panel.outcome(Capability::Image).unchecked());
    }

    /// Polling with nothing on its way changes nothing.
    #[test]
    fn polling_without_a_check_changes_nothing() {
        let mut panel = CapabilityPanel::new();
        assert!(!panel.poll());
        assert!(!panel.busy());
        assert_eq!(panel.running(), None);
        for capability in Capability::ALL {
            assert!(panel.outcome(capability).unchecked());
        }
    }
}
