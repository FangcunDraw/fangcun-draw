//! The connection summary is independent of the edit guard. Reading it
//! never starts a check, reads a key or displays a transport message.
use super::{tr, App, PillStatus, SectionId, StatusPill, Tokens, Ui};
use crate::assistant::{history, panel_input};
use crate::connection_overview::{channel_status, ChannelId, ChannelStatus, OverviewState};
use crate::connections::Channel;
use crate::i18n::trf;
use crate::ui::btn_icons::{with_icons_only, Ib};
use crate::ui::tips::RichTip;
use egui::{Color32, FontId, RichText};

#[derive(Debug, PartialEq, Eq)]
struct State {
    status: PillStatus,
    label: &'static str,
    tip: &'static str,
}

fn connection(app: &mut App) -> State {
    let enabled = app.ai_features_on();
    let request = panel_input::current_request(app).is_some();
    let panel = &mut app.assistant_capabilities;
    let channels = Channel::ALL.map(|channel| {
        let conn = app.settings.connections.channel(channel);
        let configured = panel.sync_configuration(channel, conn, false);
        let (id, declared) = match channel {
            Channel::Text => (ChannelId::Text, conn.text),
            Channel::Image => (ChannelId::Image, conn.images),
        };
        (id, configured && declared)
    });
    if !enabled {
        panel.stop_checks();
    }
    // A pending response must settle even if the manager was folded.
    panel.poll();
    if request || (enabled && (panel.running().is_some() || panel.next_overview().is_some())) {
        return State {
            status: PillStatus::Busy,
            label: "assistant.hero_busy",
            tip: "assistant.hero_busy_desc",
        };
    }
    let states = channels.map(|(id, configured)| {
        if enabled && configured {
            channel_status(panel.checks(), id)
        } else {
            ChannelStatus::NotConfigured
        }
    });
    let partial = OverviewState::from_channels(states) == OverviewState::PartiallyAvailable;
    if states.contains(&ChannelStatus::Offline) {
        State {
            status: PillStatus::Error,
            label: if partial {
                "conn.overview_partial"
            } else {
                "conn.cap_state_failed"
            },
            tip: "assistant.hero_error_desc",
        }
    } else if states.contains(&ChannelStatus::Online) {
        State {
            status: PillStatus::Ok,
            label: if partial {
                "conn.overview_partial"
            } else {
                "conn.overview_online"
            },
            tip: "assistant.hero_ready_desc",
        }
    } else if states.contains(&ChannelStatus::Pending) {
        State {
            status: PillStatus::Off,
            label: "conn.cap_state_unchecked",
            tip: "conn.overview_check_desc",
        }
    } else {
        State {
            status: PillStatus::Off,
            label: if enabled {
                "conn.overview_none"
            } else {
                "conn.overview_off"
            },
            tip: "assistant.hero_offline_desc",
        }
    }
}

/// Only the current drawing's committed operation metadata and fixed
/// messages are suitable for the header, never the instruction or reply.
fn latest(app: &App) -> String {
    let key = history::status(app);
    if matches!(
        key,
        "assistant.history_failed" | "assistant.history_undone" | "assistant.history_no_change"
    ) {
        return tr(key);
    }
    let Some(entry) = history::recent(app).next() else {
        return tr("assistant.history_empty");
    };
    let now = jiff::Timestamp::now().as_second();
    let ago = crate::ui::time_text::ago_text((now - entry.at).max(0) as u64);
    let row = trf(
        "assistant.history_row",
        &[
            ("time", &ago),
            ("action", &tr(entry.name)),
            ("n", &entry.count.to_string()),
        ],
    );
    if app.engine.step_in_effect(entry.step) {
        row
    } else {
        trf("assistant.history_inactive", &[("row", &row)])
    }
}

pub(super) fn summary(app: &mut App, ui: &mut Ui) {
    let state = connection(app);
    if app.assistant_capabilities.running().is_some() {
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(100));
    }
    let ink = match state.status {
        PillStatus::Ok if crate::theme::theme().is_dark() => Color32::from_rgb(116, 201, 124),
        PillStatus::Ok => Color32::from_rgb(46, 125, 50),
        PillStatus::Busy => crate::theme::link_color(),
        PillStatus::Error => ui.visuals().error_fg_color,
        PillStatus::Off | PillStatus::Warn => Tokens::text_dim(),
    };
    egui::Frame::new()
        .fill(Tokens::panel())
        .corner_radius(8)
        .inner_margin(7)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            let tip = tr(state.tip);
            let label = tr(state.label);
            ui.horizontal(|ui| {
                let title = tr("conn.title");
                let room = (ui.available_width() - super::BADGE_CHROME - 4.).max(1.);
                let font = FontId::proportional(11.5);
                let measured = ui
                    .painter()
                    .layout_no_wrap(label.clone(), font.clone(), ink)
                    .size()
                    .x;
                let text = if measured > room {
                    super::shorten(&label, room, &font, ui)
                } else {
                    label.clone()
                };
                StatusPill::show(ui, state.status, &text, ink, true)
                    .rich_tip(format!("{title} · {label}\n{tip}"));
                if ui.available_width() > 62. {
                    ui.add(
                        egui::Label::new(RichText::new(title).size(11.).color(Tokens::text_dim()))
                            .truncate(),
                    );
                }
            });
            ui.add(egui::Label::new(RichText::new(&tip).size(11.5).color(Tokens::text())).wrap());
            ui.separator();
            let title = tr("assistant.history_section");
            let result = latest(app);
            ui.add(
                egui::Label::new(RichText::new(&title).size(11.).color(Tokens::text_dim()))
                    .truncate(),
            )
            .rich_tip(&title);
            ui.add(
                egui::Label::new(RichText::new(&result).size(12.).color(Tokens::text())).truncate(),
            )
            .rich_tip(&result);
        });
}

pub(super) fn settings_button(ui: &mut Ui) -> bool {
    let response = with_icons_only(true, || {
        ui.add_sized(
            [28., 28.],
            Ib::with_text("preflight.show_settings", tr("conn.title")),
        )
        .rich_tip(tr("assistant.hero_settings"))
    });
    crate::ui::keyboard_actions::mark(ui, &response);
    #[cfg(test)]
    ui.data_mut(|d| d.insert_temp(egui::Id::new("hero_settings_test"), response.rect));
    response.clicked()
}

/// Both folds belong to the manager. The outer section and its body
/// use the same Ui, so the settings card sees this state in this frame.
pub(super) fn open_settings(app: &mut App, ui: &mut Ui) {
    app.assistant_panel
        .folded_sections
        .unfold(SectionId::Connections);
    let id = ui.make_persistent_id("connections_section");
    let mut card =
        egui::collapsing_header::CollapsingState::load_with_default_open(ui.ctx(), id, false);
    card.set_open(true);
    card.store(ui.ctx());
    ui.scroll_to_cursor(Some(egui::Align::TOP));
    ui.ctx().request_repaint();
}

/// Wrap a whole chip before laying out its two labels. Long filenames
/// use the remaining room and keep their complete value in the tip.
pub(super) fn chip_size(ui: &Ui, label: &str, value: &str) -> (egui::Vec2, f32) {
    let measure = |text: &str, size| {
        ui.painter()
            .layout_no_wrap(text.into(), FontId::proportional(size), Color32::WHITE)
            .size()
            .x
            .ceil()
            + 2.
    };
    let room = ui.max_rect().width();
    let label_width = measure(label, 10.5).min((room - 49.).max(1.));
    let width = (label_width + measure(value, 12.) + 26.).min(room);
    (egui::vec2(width, 25.), label_width)
}

#[cfg(test)]
mod tests {
    use super::super::{assistant, hero_card};
    use super::*;
    use crate::assistant::{
        capability_check::{Capability, CapabilityChecks, Failure, Outcome},
        capability_panel::CapabilityPanel,
        movement::{apply, MoveDirection},
        protocol::PlanContext,
    };
    use egui::{Context, Event, Id, Pos2, Rect};
    use tracedraw_core::{Rect as PageRect, ShapeKind};

    fn fixture(status: PillStatus) -> App {
        let mut app = App::headless();
        app.settings.assistant_panel = true;
        app.settings.ai_enabled = status != PillStatus::Off;
        app.assistant_panel.input = "private-instruction".into();
        app.status = "private-message".into();
        for channel in Channel::ALL {
            let conn = app.settings.connections.channel_mut(channel);
            conn.base_url = "https://example.invalid/private-endpoint".into();
            conn.key_ref = "env:PRIVATE_REFERENCE".into();
            conn.model = "private-model".into();
        }
        let mut checks = CapabilityChecks::new();
        match status {
            PillStatus::Ok => {
                for cap in [Capability::Text, Capability::Image] {
                    checks.record(
                        cap,
                        Outcome::Passed {
                            text: cap == Capability::Text,
                            tools: false,
                            model: Some("private-reply".into()),
                        },
                    );
                }
            }
            PillStatus::Error => checks.record(
                Capability::Text,
                Outcome::Failed(Failure::Transport("private-response".into())),
            ),
            PillStatus::Busy => {
                let plan = PlanContext::take(&app, "private-session");
                app.assistant_requests.begin(&plan, app.engine.instance());
            }
            _ => {}
        }
        app.assistant_capabilities = CapabilityPanel::with_checks(checks);
        app
    }

    fn edit(app: &mut App) {
        let id = app
            .new_shape(ShapeKind::Rect {
                rect: PageRect::new(4., 4., 14., 14.),
                radius: 0.,
                corners: None,
            })
            .unwrap();
        app.select(vec![id]);
        assert_eq!(apply(app, MoveDirection::Right, 2.), Some(1));
    }

    fn context() -> Context {
        let ctx = crate::theme::ui_context();
        App::setup_context(&ctx);
        ctx.data_mut(|d| {
            d.insert_temp(
                Id::new("connections_session_keys"),
                ("private-key".to_string(), String::new()),
            )
        });
        ctx
    }

    fn draw(ctx: &Context, app: &mut App, width: f32) -> Vec<String> {
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(width, 1250.))),
                ..Default::default()
            },
            |ui| {
                assert!(!hero_card(app, ui));
                assert!(
                    ui.min_rect().right() <= width + 1.,
                    "hero {width} {:?}",
                    ui.min_rect()
                );
            },
        );
        out.textures_delta.clear();
        let settings = ctx
            .data(|d| d.get_temp::<Rect>(Id::new("hero_settings_test")))
            .unwrap();
        assert!(settings.right() <= width && settings.center().x >= width - 60.);
        let mut texts = vec![];
        fn collect(shape: &egui::Shape, found: &mut Vec<String>) {
            match shape {
                egui::Shape::Text(text) => found.push(text.galley.text().to_owned()),
                egui::Shape::Vec(shapes) => shapes.iter().for_each(|s| collect(s, found)),
                _ => {}
            }
        }
        for shape in out.shapes {
            collect(&shape.shape, &mut texts);
        }
        assert!(!texts.join(" ").to_lowercase().contains("private"));
        texts
    }

    #[test]
    fn configuration_alone_is_not_a_pass_and_changes_invalidate_an_old_result() {
        let mut app = fixture(PillStatus::Ok);
        assert_eq!(connection(&mut app).label, "conn.overview_online");
        app.settings.connections.image.model.clear();
        assert_eq!(connection(&mut app).label, "conn.overview_partial");
        app.settings.connections.image.model = "other-image".into();
        assert_eq!(connection(&mut app).label, "conn.overview_partial");
        app.settings.connections.text.model = "replacement".into();
        let unchecked = connection(&mut app);
        assert_eq!(unchecked.label, "conn.cap_state_unchecked");
        assert_eq!(unchecked.tip, "conn.overview_check_desc");
        app.assistant_capabilities
            .queue_overview([Capability::Text]);
        assert_eq!(connection(&mut app).status, PillStatus::Busy);
        app.settings.ai_enabled = false;
        assert_eq!(connection(&mut app).label, "conn.overview_off");
        assert!(app.assistant_capabilities.next_overview().is_none());
        app.settings.ai_enabled = true;
        for channel in Channel::ALL {
            app.settings.connections.channel_mut(channel).model.clear();
        }
        assert_eq!(connection(&mut app).label, "conn.overview_none");
    }

    #[test]
    fn recent_operation_tracks_failure_undo_and_the_active_drawing() {
        let mut app = fixture(PillStatus::Ok);
        assert_eq!(latest(&app), tr("assistant.history_empty"));
        edit(&mut app);
        let row = latest(&app);
        assert!(row.contains(&tr("assistant.move_section")));
        let ctx = context();
        assert!(draw(&ctx, &mut app, 560.).contains(&row));
        let source = app.active_doc;
        app.new_document();
        assert_eq!(latest(&app), tr("assistant.history_empty"));
        app.switch_document(source);
        assert_eq!(latest(&app), row);
        let step = history::target(&app).unwrap();
        assert!(history::undo(&mut app, step));
        assert_eq!(latest(&app), tr("assistant.history_undone"));
        app.select(Vec::new());
        assert_eq!(apply(&mut app, MoveDirection::Right, 2.), None);
        assert_eq!(latest(&app), tr("assistant.history_failed"));
    }

    #[test]
    fn shortcut_unfolds_and_scrolls_to_settings_without_a_check() {
        let mut app = fixture(PillStatus::Ok);
        app.assistant_panel.folded_sections.fold_all();
        edit(&mut app);
        let selection = app.selection.clone();
        let ctx = context();
        let revision = app.engine.revision();
        let mut time = 0.;
        let mut frame = |app: &mut App, events| {
            time += 0.25;
            let mut visible = (false, 0., false);
            let mut out = ctx.run_ui(
                egui::RawInput {
                    time: Some(time),
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(340., 380.))),
                    events,
                    ..Default::default()
                },
                |ui| {
                    let panel = egui::ScrollArea::vertical().show(ui, |ui| {
                        assistant(app, ui);
                        let id = ui.make_persistent_id("connections_section");
                        egui::collapsing_header::CollapsingState::load_with_default_open(
                            ui.ctx(),
                            id,
                            false,
                        )
                        .is_open()
                    });
                    let section = Id::new(("assistant_section", SectionId::Connections));
                    let in_view = ui
                        .ctx()
                        .read_response(section)
                        .is_some_and(|r| panel.inner_rect.contains(r.rect.center()));
                    visible = (panel.inner, panel.state.offset.y, in_view);
                },
            );
            out.textures_delta.clear();
            visible
        };
        assert!(!frame(&mut app, vec![]).0);
        frame(&mut app, vec![]);
        let pos = ctx
            .data(|d| d.get_temp::<Rect>(Id::new("hero_settings_test")))
            .unwrap()
            .center();
        frame(&mut app, vec![Event::PointerMoved(pos)]);
        for pressed in [true, false] {
            frame(
                &mut app,
                vec![Event::PointerButton {
                    pos,
                    pressed,
                    button: egui::PointerButton::Primary,
                    modifiers: egui::Modifiers::NONE,
                }],
            );
        }
        // Allow the scroll animation and both folds to settle.
        for _ in 0..3 {
            frame(&mut app, vec![]);
        }
        let (inner_open, y, in_view) = frame(&mut app, vec![]);
        assert!(!app.assistant_panel.is_folded(SectionId::Connections));
        assert!(app.assistant_panel.is_folded(SectionId::History));
        assert!(
            inner_open && y > 0. && in_view,
            "manager open={inner_open}, offset={y}, in view={in_view}"
        );
        assert_eq!(connection(&mut app).status, PillStatus::Ok);
        assert_eq!(app.engine.revision(), revision);
        assert_eq!(app.selection, selection);
        assert!(!app.assistant_capabilities.busy());
        assert!(app.assistant_requests.pending().is_empty());
        assert_eq!(app.assistant_panel.input, "private-instruction");
    }

    #[test]
    fn long_localized_chip_labels_share_the_narrow_panel_with_their_value() {
        let ctx = context();
        for width in [140., 180., 340., 560.] {
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(width, 300.))),
                    ..Default::default()
                },
                |ui| {
                    ui.horizontal_wrapped(|ui| {
                        super::super::hero_chip(ui, "Dateiname", "Flyer");
                        super::super::hero_chip(ui, &"Ausgewählte Objekte".repeat(8), "42");
                    });
                    assert!(ui.min_rect().right() <= width + 1., "{:?}", ui.min_rect());
                },
            );
            out.textures_delta.clear();
            assert!(out.shapes.iter().any(|shape| {
                matches!(&shape.shape, egui::Shape::Text(text) if text.galley.text() == "42"
                    && text.pos.x + text.galley.rect.right() <= width + 1.)
            }));
        }
    }

    #[test]
    fn ui_pr281_shots() {
        let cases = [
            (
                PillStatus::Off,
                "conn.overview_off",
                "assistant.hero_offline_desc",
            ),
            (
                PillStatus::Ok,
                "conn.overview_online",
                "assistant.hero_ready_desc",
            ),
            (
                PillStatus::Busy,
                "assistant.hero_busy",
                "assistant.hero_busy_desc",
            ),
            (
                PillStatus::Error,
                "conn.cap_state_failed",
                "assistant.hero_error_desc",
            ),
        ];
        let ctx = context();
        for (status, label, tip) in cases {
            let mut app = fixture(status);
            assert_eq!(connection(&mut app), State { status, label, tip });
            for (language, name) in [
                ("zh-CN", "海报".to_string()),
                ("en", "Seasonal display".to_string()),
                ("de", "Ausstellungsplanung".repeat(14)),
            ] {
                crate::i18n::with_thread_language(language, || {
                    app.file = Some(format!("{name}.tdraw").into());
                    for width in [180., 220., 260., 320., 340., 560.] {
                        let texts = draw(&ctx, &mut app, width);
                        assert!(texts.contains(&tr(tip)), "{texts:?}");
                        if width >= 320. {
                            assert!(texts.contains(&tr(label)), "{texts:?}");
                            for key in [
                                "assistant.context_file",
                                "assistant.context_page",
                                "assistant.context_selected",
                                "assistant.context_locked",
                            ] {
                                assert!(texts.contains(&tr(key)), "{texts:?}");
                            }
                        }
                    }
                });
            }
        }
        if std::env::var_os("FANGCUN_SHOTS").is_some() {
            let mut apps = cases.map(|(status, _, _)| Box::new(fixture(status)));
            for app in &mut apps {
                app.file = Some("海报.tdraw".into());
            }
            if let Some(ready) = apps.get_mut(1) {
                edit(ready);
            }
            crate::batch_shot::render("281", 688., 690., |ui| {
                for pair in apps.chunks_mut(2) {
                    ui.columns(2, |columns| {
                        for (column, app) in columns.iter_mut().zip(pair) {
                            hero_card(app, column);
                        }
                    });
                    ui.add_space(4.);
                }
            });
        }
    }
}
