//! Local connection check timeline. No endpoint, key, model or reply strings.
use crate::assistant::capability_check::{Capability, Failure, Outcome};
use crate::i18n::{tr, trf};
use crate::ui::btn_icons::Ib;
use serde::{Deserialize, Serialize};

const LIMIT: usize = 30;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
enum Detail {
    Passed { text: bool, tools: bool },
    Unsupported,
    Config,
    Unauthorized,
    NotFound,
    RateLimited,
    Http(u16),
    BadResponse,
    Timeout,
    Transport,
}

impl Detail {
    fn status(&self) -> &'static str {
        match self {
            Self::Passed { .. } => "conn.cap_state_passed",
            Self::Unsupported => "conn.cap_state_unsupported",
            _ => "conn.cap_state_failed",
        }
    }
    fn description(&self) -> String {
        tr(match self {
            Self::Passed { text, tools } => {
                let yn = |yes| tr(if yes { "dialog.yes" } else { "dialog.no" });
                return trf(
                    "conn.cap_payload",
                    &[("text", &yn(*text)), ("tools", &yn(*tools))],
                );
            }
            Self::Unsupported => "conn.cap_unsupported_not_declared",
            Self::Config => "conn.history_config",
            Self::Unauthorized => "conn.cap_err_unauthorized",
            Self::NotFound => "conn.cap_err_not_found",
            Self::RateLimited => "conn.cap_err_rate_limited",
            Self::Http(status) => return trf("conn.cap_http", &[("status", &status.to_string())]),
            Self::BadResponse => "conn.cap_err_bad_response",
            Self::Timeout => "conn.cap_err_timeout",
            Self::Transport => "conn.cap_err_transport",
        })
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Entry {
    at_ms: i64,
    capability: Capability,
    elapsed_ms: Option<u64>,
    detail: Detail,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(from = "Vec<Entry>")]
pub(crate) struct History(Vec<Entry>);

impl From<Vec<Entry>> for History {
    fn from(entries: Vec<Entry>) -> Self {
        let mut history = Self(entries);
        history.bound();
        history
    }
}

impl History {
    pub(crate) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
    fn bound(&mut self) {
        self.0.sort_by_key(|entry| std::cmp::Reverse(entry.at_ms));
        self.0.truncate(LIMIT);
    }
    pub(crate) fn collect(&mut self, recent: &mut Self) {
        if !recent.is_empty() {
            self.0.splice(..0, recent.0.drain(..));
            self.bound();
        }
    }
    pub(crate) fn record(
        &mut self,
        capability: Capability,
        outcome: &Outcome,
        elapsed_ms: Option<u64>,
        finished: web_time::Instant,
    ) {
        let detail = match outcome {
            Outcome::Unchecked => return,
            Outcome::Passed { text, tools, .. } => Detail::Passed {
                text: *text,
                tools: *tools,
            },
            Outcome::Unsupported(_) => Detail::Unsupported,
            Outcome::Failed(failure) => match failure {
                Failure::Config(_) => Detail::Config,
                Failure::Unauthorized => Detail::Unauthorized,
                Failure::NotFound => Detail::NotFound,
                Failure::RateLimited { .. } => Detail::RateLimited,
                Failure::Http { status } => Detail::Http(*status),
                Failure::BadResponse => Detail::BadResponse,
                Failure::Timeout => Detail::Timeout,
                Failure::Transport(_) => Detail::Transport,
            },
        };
        // Subtract time spent waiting for a UI poll, including folded panels.
        let at_ms = jiff::Timestamp::now()
            .as_millisecond()
            .saturating_sub(finished.elapsed().as_millis() as i64);
        self.0.insert(
            0,
            Entry {
                at_ms,
                capability,
                elapsed_ms,
                detail,
            },
        );
        self.bound();
    }
    pub(crate) fn show(&mut self, ui: &mut egui::Ui) {
        let id = ui.make_persistent_id("connection_history_clear");
        // A check may finish between pressing and releasing Yes. At the limit
        // a new row replaces an old one without changing the length.
        let mut confirm = ui
            .data_mut(|d| d.remove_temp::<History>(id))
            .filter(|seen| seen.0 == self.0);
        let response = ui.collapsing(tr("conn.history"), |ui| {
            if self.is_empty() {
                ui.label(tr("conn.history_empty"));
                return;
            }
            let button = |ui: &mut egui::Ui, icon: &str, key: &str| {
                ui.add(Ib::with_text(icon, tr(key)).small())
                    .on_hover_text(tr(key))
                    .clicked()
            };
            if confirm.is_some() {
                ui.label(tr("conn.history_confirm"));
                if button(ui, "docker.apply", "dialog.yes") {
                    self.0.clear();
                    confirm = None;
                    return;
                }
                if button(ui, "assistant.preview_cancel", "dialog.cancel") {
                    confirm = None;
                }
            } else if button(ui, "shelf.delete_folder", "sessions.clear") {
                confirm = Some(self.clone());
            }
            let zone = crate::time_tracker::local_zone();
            for (i, entry) in self.0.iter().enumerate() {
                ui.separator();
                if let Ok(t) = jiff::Timestamp::from_millisecond(entry.at_ms) {
                    ui.small(
                        t.to_zoned(zone.clone())
                            .strftime("%Y-%m-%d %H:%M:%S")
                            .to_string(),
                    );
                }
                ui.label(format!(
                    "{} · {}",
                    tr(entry.capability.key()),
                    tr(entry.detail.status())
                ));
                if let Some(ms) = entry.elapsed_ms {
                    ui.small(format!("{ms} ms"));
                } else {
                    ui.small(tr("conn.history_unmeasured"));
                }
                ui.push_id((entry.at_ms, i), |ui| {
                    ui.collapsing(tr("conn.cap_show_detail"), |ui| {
                        ui.label(entry.detail.description());
                    });
                });
            }
        });
        if let Some(seen) = confirm.filter(|_| response.body_returned.is_some()) {
            ui.data_mut(|d| d.insert_temp(id, seen));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::connections::Connections;
    #[test]
    fn newest_checks_survive_settings_roundtrip_without_private_strings() {
        let mut settings = Connections::default();
        for i in 0..=LIMIT {
            settings.history.record(
                Capability::Text,
                &Outcome::Failed(Failure::Transport("private-url".into())),
                Some(i as u64),
                web_time::Instant::now(),
            );
        }
        settings.history.record(
            Capability::Image,
            &Outcome::Passed {
                text: false,
                tools: true,
                model: Some("private-model".into()),
            },
            Some(0),
            web_time::Instant::now(),
        );
        let json = serde_json::to_string(&settings).unwrap();
        assert!(!json.contains("private-"));
        let loaded: Connections = serde_json::from_str(&json).unwrap();
        assert_eq!(loaded.history, settings.history);
        assert_eq!(loaded.history.0.len(), LIMIT);
        assert_eq!(loaded.history.0[0].capability, Capability::Image);
        assert_eq!(loaded.history.0.last().unwrap().elapsed_ms, Some(2));
    }
    #[test]
    fn oversized_saved_history_is_ordered_and_capped() {
        let entries: Vec<_> = (0..=LIMIT)
            .map(|i| Entry {
                at_ms: i as i64,
                capability: Capability::Text,
                elapsed_ms: None,
                detail: Detail::Config,
            })
            .collect();
        let loaded: History =
            serde_json::from_value(serde_json::to_value(entries).unwrap()).unwrap();
        assert_eq!(loaded.0.len(), LIMIT);
        assert_eq!(loaded.0[0].at_ms, LIMIT as i64);
        assert_eq!(loaded.0.last().unwrap().at_ms, 1);
    }

    fn click_history(
        ctx: &egui::Context,
        history: &mut History,
        key: &str,
        after_press: impl FnOnce(&mut History),
    ) {
        let frame = |history: &mut History, events| {
            let mut output = ctx.run_ui(
                egui::RawInput {
                    events,
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(180., 900.),
                    )),
                    ..Default::default()
                },
                |ui| {
                    history.show(ui);
                    assert!(ui.min_rect().width() <= 181.);
                },
            );
            output.textures_delta.clear();
            output
        };
        let _ = frame(history, vec![]);
        let pos = frame(history, vec![])
            .shapes
            .into_iter()
            .find_map(|s| match s.shape {
                egui::Shape::Text(t) if t.galley.text() == tr(key) => {
                    Some(t.pos + t.galley.rect.center().to_vec2())
                }
                _ => None,
            })
            .unwrap_or_else(|| panic!("missing {key}"));
        let pointer = |pressed| {
            vec![
                egui::Event::PointerMoved(pos),
                egui::Event::PointerButton {
                    pos,
                    pressed,
                    button: egui::PointerButton::Primary,
                    modifiers: egui::Modifiers::NONE,
                },
            ]
        };
        let _ = frame(history, pointer(true));
        after_press(history);
        let _ = frame(history, pointer(false));
    }

    #[test]
    fn narrow_history_requires_confirmation_and_supports_cancel() {
        crate::i18n::with_thread_language("en", || {
            let ctx = egui::Context::default();
            ctx.all_styles_mut(|style| style.animation_time = 0.0);
            let mut history = History::default();
            history.record(
                Capability::Image,
                &Outcome::Failed(Failure::Timeout),
                Some(42),
                web_time::Instant::now(),
            );
            for key in [
                "conn.history",
                "conn.cap_show_detail",
                "sessions.clear",
                "dialog.cancel",
                "sessions.clear",
                "dialog.yes",
            ] {
                click_history(&ctx, &mut history, key, |_| {});
                assert_eq!(history.is_empty(), key == "dialog.yes");
            }
        });
    }

    #[test]
    fn new_check_during_confirmation_click_requires_reconfirmation_even_at_capacity() {
        crate::i18n::with_thread_language("en", || {
            for count in [1, LIMIT] {
                let ctx = egui::Context::default();
                ctx.all_styles_mut(|style| style.animation_time = 0.0);
                let prior = Entry {
                    at_ms: 0,
                    capability: Capability::Text,
                    elapsed_ms: None,
                    detail: Detail::Config,
                };
                let mut history = History::from(vec![prior; count]);
                click_history(&ctx, &mut history, "conn.history", |_| {});
                click_history(&ctx, &mut history, "sessions.clear", |_| {});
                click_history(&ctx, &mut history, "dialog.yes", |history| {
                    let mut recent = History::default();
                    recent.record(
                        Capability::Image,
                        &Outcome::Failed(Failure::Timeout),
                        Some(42),
                        web_time::Instant::now(),
                    );
                    history.collect(&mut recent);
                });
                assert_eq!(history.0.len(), (count + 1).min(LIMIT));
                assert_eq!(history.0[0].capability, Capability::Image);
                click_history(&ctx, &mut history, "sessions.clear", |_| {});
                click_history(&ctx, &mut history, "dialog.yes", |_| {});
                assert!(history.is_empty());
            }
        });
    }
}
