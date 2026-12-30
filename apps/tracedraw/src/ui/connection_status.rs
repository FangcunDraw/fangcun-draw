//! The live E69 dashboard. Only an explicit button press queues probes.
use super::{
    accent_ink, capability_declared, connection_for, error_ink, error_key, key_ref_supported,
    ok_ink, section_icon, session_key_for, status_dot, tile, tr, App, Channel,
    CheckCapability as Cap, Color32, Id, Outcome, Tokens, Ui, SESSION_KEYS,
};
use crate::assistant::capability_check::Failure;
use crate::connection_overview::{
    channel_status, ChannelId, ChannelStatus, OfflineReason, OverviewState, PanelArea,
};
use crate::ui::btn_icons::Ib;
use crate::ui::tips::{self, RichTip};
use egui::RichText;

#[path = "connection_diagnosis.rs"]
mod diagnosis;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Jump {
    #[default]
    Enable,
    Field(Channel, PanelArea),
    Checks,
}

#[derive(Clone, Copy)]
struct Row {
    channel: Channel,
    configured: bool,
    status: ChannelStatus,
    probe: Option<Cap>,
    issue: Option<(&'static str, Jump)>,
}

fn failure(channel: Channel, problem: &Failure) -> (&'static str, Jump) {
    let reason = match problem {
        Failure::Config(error) => error_key(*error),
        _ => problem.key(),
    };
    let target = OfflineReason::from_failure(problem).fix_target();
    (reason, Jump::Field(channel, target))
}

fn row(app: &App, channel: Channel, configured: bool) -> Row {
    let (id, cap) = match channel {
        Channel::Text => (ChannelId::Text, Cap::Text),
        Channel::Image => (ChannelId::Image, Cap::Image),
    };
    let panel = &app.assistant_capabilities;
    let enabled = app.ai_features_on();
    let probe = (enabled && configured && capability_declared(app, cap)).then_some(cap);
    let status = if probe.is_some() {
        channel_status(panel.checks(), id)
    } else {
        ChannelStatus::NotConfigured
    };
    // Never interpolate connection fields, service replies or transport details.
    let issue = if !enabled {
        None
    } else if !configured {
        let conn = app.settings.connections.channel(channel);
        if !key_ref_supported(&conn.key_ref) {
            Some((
                "conn.key_ref_unsupported",
                Jump::Field(channel, PanelArea::Key),
            ))
        } else {
            conn.validate()
                .err()
                .map(|e| failure(channel, &Failure::Config(e)))
        }
    } else if probe.is_none() {
        Some(("conn.cap_unsupported_not_declared", Jump::Checks))
    } else if status == ChannelStatus::Offline {
        id.capabilities()
            .into_iter()
            .find_map(|cap| match panel.outcome(cap) {
                Outcome::Failed(problem) => Some(failure(channel, problem)),
                _ => None,
            })
    } else {
        None
    };
    Row {
        channel,
        configured,
        status,
        probe,
        issue,
    }
}

fn summary(rows: [Row; 2], is_running: impl Fn(Cap) -> bool) -> (&'static str, Color32, usize) {
    // A retry keeps the previous outcome until it finishes. Count only settled channels.
    let mut online = 0;
    let mut checking = false;
    for row in rows {
        if row.probe.is_some_and(&is_running) {
            checking = true;
        } else if row.status.online() {
            online += 1;
        }
    }
    if checking {
        return ("conn.cap_checking", accent_ink(), online);
    }
    let status = rows.map(|row| row.status);
    let (key, ink) = match OverviewState::from_channels(status) {
        OverviewState::AllAvailable => ("conn.overview_all", ok_ink()),
        OverviewState::PartiallyAvailable => ("conn.overview_partial", Tokens::warning()),
        OverviewState::Offline => ("conn.overview_offline", error_ink()),
        OverviewState::NotConfigured if status.contains(&ChannelStatus::Pending) => {
            ("conn.cap_state_unchecked", Tokens::text_dim())
        }
        OverviewState::NotConfigured => ("conn.overview_none", Tokens::text_dim()),
    };
    (key, ink, online)
}

fn overview_button(enabled: bool, busy: bool, task: Option<Cap>) -> (&'static str, bool) {
    // Discarded probes still occupy their slots, but are no longer checking
    // the current configuration. Keep retries blocked until they finish.
    let key = if enabled && task.is_some() {
        "conn.cap_checking"
    } else {
        "conn.overview_check"
    };
    (key, enabled && !busy)
}

fn repair(ui: &mut Ui, target: Jump, jump: &mut Option<Jump>) {
    if ui
        .add(Ib::with_text("preflight.show_settings", tr("conn.overview_fix")).small())
        .rich_tip_always(tips::pair("conn.overview_fix", "conn.overview_fix_desc"))
        .clicked()
    {
        *jump = Some(target);
    }
}

fn show_limits(ui: &mut Ui, limits: crate::net::quota::Limits) {
    let reset = limits
        .reset
        .and_then(|n| jiff::Timestamp::from_second(n as i64).ok());
    if limits.remaining.is_none() && reset.is_none() {
        ui.add(egui::Label::new(tr("conn.limit_unknown")).wrap());
        return;
    }
    let left = limits
        .remaining
        .map_or_else(|| "-".to_string(), |n| n.to_string());
    let when = reset.map_or_else(|| "-".to_string(), |t| t.to_string());
    ui.add(egui::Label::new(format!("{} {left}", tr("conn.limit_remaining"))).wrap());
    ui.add(egui::Label::new(format!("{} {when}", tr("conn.limit_reset"))).wrap());
}

fn channel_card(ui: &mut Ui, row: Row, app: &mut App, jump: &mut Option<Jump>) {
    let panel = &app.assistant_capabilities;
    let running = row.probe.is_some_and(|cap| panel.is_running(cap));
    let available = row.probe.is_some_and(|cap| panel.can_test(cap));
    let name = match row.channel {
        Channel::Text => "conn.overview_text",
        Channel::Image => "conn.cap_image",
    };
    let (key, ink) = if running {
        ("conn.cap_checking", accent_ink())
    } else {
        match row.status {
            ChannelStatus::Online => ("conn.overview_online", ok_ink()),
            ChannelStatus::Offline => ("conn.overview_offline", error_ink()),
            ChannelStatus::Pending => ("conn.cap_state_unchecked", Tokens::text_dim()),
            ChannelStatus::NotConfigured if row.configured => {
                ("conn.overview_ready", Tokens::text_dim())
            }
            ChannelStatus::NotConfigured => ("conn.overview_setup", Tokens::text_dim()),
        }
    };
    tile().show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal_wrapped(|ui| {
            status_dot(ui, ink);
            ui.label(RichText::new(tr(name)).size(12.).strong());
            ui.label(RichText::new(tr(key)).size(11.).strong().color(ink));
            if row.configured && key != "conn.overview_ready" {
                ui.label(
                    RichText::new(tr("conn.overview_ready"))
                        .size(11.)
                        .color(Tokens::text_dim()),
                );
            }
        });
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(
                    available,
                    Ib::with_text("aiui.test", tr("conn.channel_test")).small(),
                )
                .rich_tip_always(tips::pair("conn.channel_test", "conn.channel_test_desc"))
                .clicked()
                && available
            {
                if let Some(cap) = row.probe {
                    let keys = ui
                        .data(|d| d.get_temp::<(String, String)>(Id::new(SESSION_KEYS)))
                        .unwrap_or_default();
                    let conn = connection_for(app, cap);
                    app.assistant_capabilities.test_channel(
                        cap,
                        &conn,
                        session_key_for(cap, &keys),
                    );
                    ui.ctx().request_repaint();
                }
            }
            if let Some(cap) = row.probe {
                let panel = &app.assistant_capabilities;
                if !panel.is_running(cap) && !panel.outcome(cap).unchecked() {
                    let (status, color) = if panel.outcome(cap).available() {
                        (super::PillStatus::Ok, ok_ink())
                    } else {
                        (super::PillStatus::Error, error_ink())
                    };
                    super::StatusPill::show(
                        ui,
                        status,
                        &tr(panel.outcome(cap).key()),
                        color,
                        false,
                    );
                    if let Some(ms) = panel.elapsed_ms(cap) {
                        ui.label(
                            RichText::new(crate::ui::time_text::duration_secs_text(
                                ms as f64 / 1000.,
                            ))
                            .size(11.),
                        );
                    }
                }
            }
        });
        if app.ai_features_on() {
            diagnosis::show(ui, app, row);
        }
        if let Some((reason, target)) = row.issue.filter(|_| !running) {
            ui.label(RichText::new(tr(reason)).size(11.).color(error_ink()));
            repair(ui, target, jump);
        }
        if let Some(cap) = row.probe.filter(|_| !running) {
            show_limits(ui, app.assistant_capabilities.limits(cap));
        }
    });
}

pub(super) fn show(app: &mut App, ui: &mut Ui, ready: [(Channel, bool); 2]) -> Option<Jump> {
    let rows = ready.map(|(channel, valid)| row(app, channel, valid));
    let enabled = app.ai_features_on();
    let (key, ink, online) = if enabled {
        summary(rows, |cap| app.assistant_capabilities.is_running(cap))
    } else {
        ("conn.overview_off", error_ink(), 0)
    };
    let mut jump = None;
    ui.horizontal_wrapped(|ui| {
        section_icon(ui);
        ui.label(
            RichText::new(tr("conn.overview"))
                .strong()
                .size(13.)
                .color(Tokens::text()),
        );
    });
    ui.horizontal_wrapped(|ui| {
        ui.label(RichText::new(tr(key)).size(12.).strong().color(ink));
        ui.label(
            RichText::new(format!("{online}/{}", rows.len()))
                .size(12.)
                .strong()
                .color(ink),
        );
        if !enabled {
            repair(ui, Jump::Enable, &mut jump);
        }
    });
    let size = egui::vec2(ui.available_width(), 5.);
    let (bar, _) = ui.allocate_exact_size(size, egui::Sense::hover());
    ui.painter().rect_filled(bar, 2., Tokens::border());
    if online > 0 {
        let fill = egui::vec2(size.x * online as f32 / rows.len() as f32, size.y);
        ui.painter()
            .rect_filled(egui::Rect::from_min_size(bar.min, fill), 2., ink);
    }
    for row in rows {
        ui.add_space(4.);
        channel_card(ui, row, app, &mut jump);
    }
    let panel = &mut app.assistant_capabilities;
    ui.add_space(4.);
    ui.horizontal_wrapped(|ui| {
        let (key, available) = overview_button(
            enabled,
            panel.busy(),
            panel.running().or_else(|| panel.next_overview()),
        );
        let can_check = available && rows.iter().any(|row| row.probe.is_some());
        if ui
            .add_enabled(can_check, Ib::with_text("aiui.test", tr(key)).small())
            .rich_tip_always(tips::pair(
                "conn.overview_check",
                "conn.overview_check_desc",
            ))
            .clicked()
            && can_check
        {
            panel.queue_overview(rows.into_iter().filter_map(|row| row.probe));
        }
        if let Some(age) = panel.last_check_age() {
            let seconds = age.as_secs();
            let delay = if seconds < 60 {
                1
            } else if seconds < 3600 {
                60 - seconds % 60
            } else {
                3600 - seconds % 3600
            };
            let stamp = ui.label(
                RichText::new(crate::ui::time_text::ago_text(seconds))
                    .size(11.)
                    .color(Tokens::text_dim()),
            );
            if ui.is_rect_visible(stamp.rect) {
                ui.ctx()
                    .request_repaint_after(std::time::Duration::from_secs(delay));
            }
        }
    });
    jump
}

pub(super) fn advance(app: &mut App, ui: &mut Ui) {
    if !app.ai_features_on() {
        app.assistant_capabilities.stop_checks();
        return;
    }
    if let Some(cap) = app.assistant_capabilities.next_overview() {
        let keys = ui
            .data(|data| data.get_temp::<(String, String)>(Id::new(SESSION_KEYS)))
            .unwrap_or_default();
        let conn = connection_for(app, cap);
        app.assistant_capabilities
            .advance_overview(&conn, session_key_for(cap, &keys));
        ui.ctx().request_repaint();
    }
}

#[cfg(test)]
mod tests {
    use super::super::overview;
    use super::*;
    use crate::assistant::capability_check::CapabilityChecks;
    use crate::assistant::capability_panel::CapabilityPanel;

    #[test]
    fn provider_limits_fit_narrow_cards() {
        let ctx = crate::theme::ui_context();
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            ui.set_width(180.);
            show_limits(ui, Default::default());
            show_limits(
                ui,
                crate::net::quota::Limits {
                    remaining: Some(u64::MAX),
                    reset: Some(1800000000),
                },
            );
            assert!(ui.min_rect().width() <= 181.);
        });
        out.textures_delta.clear();
    }

    fn configured() -> App {
        let mut app = App::headless();
        app.settings.ai_enabled = true;
        for channel in Channel::ALL {
            let conn = app.settings.connections.channel_mut(channel);
            conn.base_url = "https://example.invalid/private-service".into();
            conn.key_ref = "env:PRIVATE_TEST".into();
            conn.model = "private-model".into();
        }
        app
    }

    fn passed() -> Outcome {
        Outcome::Passed {
            text: true,
            tools: false,
            model: Some("private-reply".into()),
        }
    }

    fn sample() -> App {
        let mut app = configured();
        let mut checks = CapabilityChecks::new();
        checks.record(Cap::Text, passed());
        checks.record(Cap::Image, Outcome::Failed(Failure::Unauthorized));
        app.assistant_capabilities = CapabilityPanel::with_checks(checks);
        app
    }

    #[test]
    fn retries_hide_the_previous_result_only_for_running_channels() {
        let mut app = configured();
        let mut checks = CapabilityChecks::new();
        checks.record(Cap::Text, passed());
        checks.record(Cap::Image, passed());
        app.assistant_capabilities = CapabilityPanel::with_checks(checks);
        let heading = |app: &App, running: &[Cap]| {
            let rows = Channel::ALL.map(|channel| row(app, channel, true));
            let (key, _, online) = summary(rows, |cap| running.contains(&cap));
            (key, online)
        };
        assert_eq!(heading(&app, &[]), ("conn.overview_all", 2));
        for cap in [Cap::Text, Cap::Image] {
            assert_eq!(heading(&app, &[cap]), ("conn.cap_checking", 1));
        }
        assert_eq!(
            heading(&app, &[Cap::Text, Cap::Image]),
            ("conn.cap_checking", 0)
        );
        let failed_image = sample();
        assert_eq!(heading(&failed_image, &[]), ("conn.overview_partial", 1));
        assert_eq!(heading(&failed_image, &[Cap::Image]), ("conn.cap_checking", 1));
        assert_eq!(heading(&failed_image, &[Cap::Text]), ("conn.cap_checking", 0));
        assert_eq!(heading(&app, &[]), ("conn.overview_all", 2));
    }

    #[test]
    fn discarded_checks_block_retries_without_showing_progress() {
        let blocked = ("conn.overview_check", false);
        assert_eq!(overview_button(true, true, None), blocked);
        assert_eq!(overview_button(false, true, None), blocked);
        assert_eq!(overview_button(false, true, Some(Cap::Text)), blocked);
        assert_eq!(
            overview_button(true, true, Some(Cap::Image)),
            ("conn.cap_checking", false)
        );
        assert_eq!(
            overview_button(true, false, None),
            ("conn.overview_check", true)
        );
    }

    // Deliberately omit dispatch at the end of section. Even a successful
    // synthetic click can only leave capability IDs in the queue.
    fn frame(
        app: &mut App,
        ctx: &egui::Context,
        width: f32,
        events: Vec<egui::Event>,
    ) -> (Vec<(String, egui::Pos2)>, Option<Jump>) {
        let mut jump = None;
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(width, 1200.),
            )),
            events,
            ..Default::default()
        };
        let mut out = ctx.run_ui(input, |ui| {
            let (_, target) = overview(app, ui);
            jump = jump.or(target);
            assert!(ui.min_rect().width() <= width + 1., "{:?}", ui.min_rect());
        });
        out.textures_delta.clear();
        let labels = out
            .shapes
            .into_iter()
            .filter_map(|s| match s.shape {
                egui::Shape::Text(text) => Some((
                    text.galley.text().to_owned(),
                    text.pos + text.galley.rect.center().to_vec2(),
                )),
                _ => None,
            })
            .collect();
        (labels, jump)
    }

    fn click(app: &mut App, ctx: &egui::Context, key: &str) -> Option<Jump> {
        let _ = frame(app, ctx, 320., vec![]);
        let (labels, _) = frame(app, ctx, 320., vec![]);
        let pos = labels
            .iter()
            .find(|(text, _)| *text == tr(key))
            .expect("button label")
            .1;
        let mut jump = None;
        for pressed in [true, false] {
            let events = vec![
                egui::Event::PointerMoved(pos),
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                },
            ];
            let (_, target) = frame(app, ctx, 320., events);
            jump = jump.or(target);
        }
        jump
    }

    #[test]
    fn both_channel_tests_render_without_starting_a_probe() {
        let mut app = configured();
        for width in [180., 240., 340.] {
            let ctx = crate::theme::ui_context();
            let (labels, _) = frame(&mut app, &ctx, width, vec![]);
            assert_eq!(
                labels
                    .iter()
                    .filter(|(text, _)| *text == tr("conn.channel_test"))
                    .count(),
                2
            );
            assert!(!app.assistant_capabilities.busy());
        }
    }

    #[test]
    fn overview_buttons_route_repairs_and_queue_declared_connections_only_on_click() {
        let ctx = crate::theme::ui_context();
        let mut app = sample();
        assert_eq!(
            click(&mut app, &ctx, "conn.overview_fix"),
            Some(Jump::Field(Channel::Image, PanelArea::Key))
        );
        assert!(!app.assistant_capabilities.busy());
        app.settings.connections.text.model.clear();
        assert_eq!(
            click(&mut app, &ctx, "conn.overview_fix"),
            Some(Jump::Field(Channel::Text, PanelArea::Model))
        );
        assert_eq!(click(&mut app, &ctx, "conn.overview_check"), None);
        assert_eq!(app.assistant_capabilities.next_overview(), Some(Cap::Image));
        let (busy, _) = frame(&mut app, &ctx, 320., vec![]);
        assert!(busy
            .iter()
            .any(|(text, _)| *text == tr("conn.cap_checking")));
        app.settings.ai_enabled = false;
        let (off, _) = frame(&mut app, &ctx, 320., vec![]);
        assert!(!off.iter().any(|(text, _)| *text == tr("conn.cap_checking")));
        assert!(!app.assistant_capabilities.busy());
        assert_eq!(click(&mut app, &ctx, "conn.overview_check"), None);
        assert!(!app.assistant_capabilities.busy());
        assert_eq!(
            click(&mut app, &ctx, "conn.overview_fix"),
            Some(Jump::Enable)
        );
        app.settings.ai_enabled = true;
        app.settings.connections.image.images = false;
        let _ = click(&mut app, &ctx, "conn.overview_check");
        assert!(!app.assistant_capabilities.busy());
    }

    #[test]
    fn ui_pr354_shots() {
        for language in ["en", "zh-CN"] {
            crate::i18n::with_thread_language(language, || {
                let ctx = crate::theme::ui_context();
                let mut app = configured();
                for (state, count) in [
                    ("conn.cap_state_unchecked", "0/2"),
                    ("conn.overview_none", "0/2"),
                    ("conn.overview_partial", "1/2"),
                    ("conn.overview_all", "2/2"),
                    ("conn.overview_offline", "0/2"),
                ] {
                    match state {
                        "conn.overview_none" => {
                            app.settings.connections.text.model.clear();
                            app.settings.connections.image.model.clear();
                        }
                        "conn.overview_partial" => app = sample(),
                        "conn.overview_all" | "conn.overview_offline" => {
                            let mut checks = CapabilityChecks::new();
                            for cap in [Cap::Text, Cap::Image] {
                                let outcome = if count == "2/2" {
                                    passed()
                                } else {
                                    Outcome::Failed(Failure::Transport("private-data".into()))
                                };
                                checks.record(cap, outcome);
                            }
                            app.assistant_capabilities = CapabilityPanel::with_checks(checks);
                        }
                        _ => {}
                    }
                    for width in [180., 260., 340.] {
                        let (labels, _) = frame(&mut app, &ctx, width, vec![]);
                        assert!(
                            labels.iter().any(|(text, _)| *text == tr(state)),
                            "{state} {labels:?}"
                        );
                        assert!(labels.iter().any(|(text, _)| text == count));
                        assert!(!labels
                            .iter()
                            .any(|(text, _)| text.to_lowercase().contains("private")));
                        assert!(!app.assistant_capabilities.busy());
                    }
                }
            });
        }
        if std::env::var_os("FANGCUN_SHOTS").is_some() {
            let mut app = sample();
            crate::batch_shot::render("354", 320., 425., |ui| {
                let _ = overview(&mut app, ui);
            });
        }
    }
}
