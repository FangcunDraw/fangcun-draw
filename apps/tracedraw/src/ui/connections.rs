//! Q03: the connection manager in the Fangcun Assistant panel.
//!
//! Two connections, text planning and image generation, each with its
//! own base URL, protocol and model name. The settings keep only a key
//! reference (`env:NAME`); a key typed here stays in egui's temporary
//! memory for this session and is never written to disk.

use crate::app::App;
use crate::assistant::capability_check::{Capability as CheckCapability, Outcome};
use crate::assistant::capability_panel::CapabilityPanel;
use crate::assistant::provider::{ConfigError, ProviderProtocol};
use crate::assistant::scale_recommendation::{recommend, Reason};
use crate::connections::{key_ref_supported, Channel, Connection, LocalRate};
use crate::connection_overview::PanelArea;
use connection_status::Jump;

#[path = "connection_status.rs"]
mod connection_status;
use crate::i18n::{tr, trf};
use crate::theme::Tokens;
use crate::ui::panel_style;
use crate::ui::panel_components::{BannerVariant, HintBanner, PillStatus, SectionCard, StatusPill};
use crate::ui::time_text::DisplayFormat;
use egui::{Color32, Id, Ui};

const SESSION_KEYS: &str = "connections_session_keys";
const CARD_RADIUS: f32 = 6.0;

/// Shared ink for the dashboard and its connection cards.
fn accent_ink() -> Color32 {
    Tokens::info()
}

fn ok_ink() -> Color32 {
    Tokens::success()
}

fn error_ink() -> Color32 {
    Tokens::error()
}

/// `ink` as a translucent wash, for pill and notice backgrounds.
fn wash(ink: Color32, alpha: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(ink.r(), ink.g(), ink.b(), alpha)
}

fn card_shadow() -> egui::epaint::Shadow {
    if crate::theme::shadows() {
        egui::epaint::Shadow {
            offset: [0, 2],
            blur: 8,
            spread: 0,
            color: Color32::from_black_alpha(24),
        }
    } else {
        egui::epaint::Shadow::NONE
    }
}

/// Keep the manager's optional shadow outside the shared card.
fn card() -> egui::Frame {
    SectionCard::frame().shadow(card_shadow())
}

/// A smaller tile nested in a card: form groups, capability rows and
/// service entries.
fn tile() -> egui::Frame {
    egui::Frame::new()
        .fill(Tokens::control_fill())
        .stroke(egui::Stroke::new(1.0, Tokens::border()))
        .corner_radius(7.0)
        .inner_margin(egui::Margin::same(panel_style::section_gap() as i8))
}

/// Keep severity explicit even when high contrast gives two states the same ink.
fn notice(ui: &mut Ui, text: &str, variant: BannerVariant) {
    let ink = match variant {
        BannerVariant::Info => accent_ink(),
        BannerVariant::Note => Tokens::text_dim(),
        BannerVariant::Warning => Tokens::warning(),
        BannerVariant::Error => error_ink(),
    };
    HintBanner::plain(ui, variant, ink, text);
}

fn status_dot(ui: &mut Ui, ink: Color32) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(8.0, 8.0), egui::Sense::hover());
    ui.painter().circle_filled(rect.center(), 3.5, ink);
}

fn paint_chevron(painter: &egui::Painter, rect: egui::Rect, openness: f32, color: Color32) {
    SectionCard::paint_chevron(painter, rect, openness > 0.5, color);
}

/// Two linked rings on a tinted square: the icon of the whole manager.
fn section_icon(ui: &mut Ui) {
    let accent = accent_ink();
    let (rect, _) = ui.allocate_exact_size(egui::vec2(22.0, 22.0), egui::Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, 6.0, wash(accent, 30));
    let c = rect.center();
    let line = egui::Stroke::new(1.5, accent);
    painter.circle_stroke(c + egui::vec2(-3.2, 0.0), 3.6, line);
    painter.circle_stroke(c + egui::vec2(3.2, 0.0), 3.6, line);
}

/// The channel's mark on a tinted square: text lines for planning, a
/// little picture for image generation.
fn channel_icon(ui: &mut Ui, channel: Channel) {
    let accent = accent_ink();
    let (rect, _) = ui.allocate_exact_size(egui::vec2(28.0, 28.0), egui::Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, 8.0, wash(accent, 30));
    let c = rect.center();
    match channel {
        Channel::Text => {
            let line = egui::Stroke::new(1.7, accent);
            for (row, dy) in [-4.5_f32, 0.0, 4.5].into_iter().enumerate() {
                let right = if row == 2 { 4.0 } else { 7.0 };
                painter.line_segment(
                    [c + egui::vec2(-7.0, dy), c + egui::vec2(right, dy)],
                    line,
                );
            }
        }
        Channel::Image => {
            let frame = rect.shrink(6.0);
            painter.rect_stroke(
                frame,
                2.5,
                egui::Stroke::new(1.5, accent),
                egui::StrokeKind::Inside,
            );
            painter.circle_filled(frame.left_top() + egui::vec2(4.2, 4.2), 1.7, accent);
            let line = egui::Stroke::new(1.5, accent);
            painter.line_segment(
                [
                    frame.left_bottom() + egui::vec2(2.0, -2.0),
                    frame.center() + egui::vec2(-0.5, 1.0),
                ],
                line,
            );
            painter.line_segment(
                [
                    frame.center() + egui::vec2(-0.5, 1.0),
                    frame.right_bottom() + egui::vec2(-2.0, -2.0),
                ],
                line,
            );
        }
    }
}

/// A hairline with a short accent head, under a card's title bar.
fn accent_divider(ui: &mut Ui) {
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(egui::vec2(width, 2.0), egui::Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, 1.0, Tokens::border());
    let head = egui::Rect::from_min_size(rect.min, egui::vec2((width * 0.24).max(30.0), 2.0));
    painter.rect_filled(head, 1.0, accent_ink());
}

/// A collapsible card: its header is the whole rounded card top, with a
/// chevron, an optional icon, the title and an optional count badge.
fn collapsible_card(
    ui: &mut Ui,
    salt: &str,
    title_key: &str,
    badge: Option<(String, Color32)>,
    default_open: bool,
    add_body: impl FnOnce(&mut Ui, bool),
) {
    let id = ui.make_persistent_id(salt);
    let mut state = egui::collapsing_header::CollapsingState::load_with_default_open(
        ui.ctx(),
        id,
        default_open,
    );
    let openness = state.openness(ui.ctx());
    let with_badge = badge.is_some();
    let header = badge.as_ref().filter(|_| title_key == "conn.title").and_then(|badge| {
        super::panel_header::connections(ui, id, state.is_open(), badge)
    });
    let draw_card = || card()
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                SectionCard::title_bar(ui);
                let (rect, _) =
                    ui.allocate_exact_size(egui::vec2(16.0, 16.0), egui::Sense::hover());
                paint_chevron(ui.painter(), rect, openness, accent_ink());
                if with_badge && ui.available_width() >= 180.0 {
                    section_icon(ui);
                }
                let font = if with_badge { 14.0 } else { 13.0 };
                let reserve = badge.as_ref().map_or(0., |(text, ink)| {
                    ui.painter().layout_no_wrap(
                        text.clone(), egui::FontId::proportional(11.5), *ink,
                    ).size().x + 24.
                });
                let width = (ui.available_width() - reserve).max(1.);
                ui.add_sized([width, 20.], egui::Label::new(
                    egui::RichText::new(tr(title_key)).size(font).strong().color(Tokens::text()),
                ).truncate());
                if let Some((text, ink)) = badge {
                    StatusPill::show(ui, PillStatus::Ok, &text, ink, false);
                }
            });
        })
        .response
        .interact(egui::Sense::click());
    let (response, arrow) = header.unwrap_or_else(|| (draw_card(), false));
    if response.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        ui.painter().rect_stroke(
            response.rect,
            CARD_RADIUS,
            egui::Stroke::new(1.0, accent_ink()),
            egui::StrokeKind::Inside,
        );
    }
    if arrow || response.clicked() {
        state.toggle(ui);
    }
    let _ = state.show_body_unindented(ui, |ui| add_body(ui, openness >= 1.0));
}

/// The collapsible connection manager at the bottom of the assistant
/// panel: closed at first so the panel stays short.
pub fn section(app: &mut App, ui: &mut Ui) {
    ui.add_space(panel_style::section_gap());
    ui.separator();
    ui.add_space(panel_style::row_gap());
    let (ready, jump) = overview(app, ui);
    let id = ui.make_persistent_id("connections_section");
    let target_id = id.with("repair");
    if let Some(target) = jump {
        let mut state = egui::collapsing_header::CollapsingState::load_with_default_open(
            ui.ctx(), id, false,
        );
        state.set_open(true);
        state.store(ui.ctx());
        ui.data_mut(|data| data.insert_temp(target_id, target));
        ui.ctx().request_repaint();
    }
    ui.add_space(panel_style::section_gap());
    let total = Channel::ALL.len();
    let ink = if ready == total {
        ok_ink()
    } else {
        accent_ink()
    };
    collapsible_card(
        ui,
        "connections_section",
        "conn.title",
        Some((format!("{ready}/{total}"), ink)),
        false,
        |ui, fully_open| {
            // Scrolling before the opening animation ends would stop short.
            let jump = if fully_open {
                ui.data_mut(|data| data.remove_temp::<Jump>(target_id))
            } else {
                None
            };
            body_at(app, ui, jump);
        },
    );
    // Edits in the expanded body must cancel a pending step before it runs.
    connection_status::advance(app, ui);
}

fn overview(app: &mut App, ui: &mut Ui) -> (usize, Option<Jump>) {
    let offline = !app.ai_features_on();
    let panel = &mut app.assistant_capabilities;
    let ready = Channel::ALL.map(|channel| {
        let conn = app.settings.connections.channel(channel);
        (channel, panel.sync_configuration(channel, conn, false))
    });
    if offline {
        panel.stop_checks();
    }
    // Collect a manual check even after the user folds the manager.
    if panel.poll() {
        ui.ctx().request_repaint();
    }
    if panel.busy() {
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(100));
    }
    let ready_count = ready.iter().filter(|(_, valid)| *valid).count();
    let mut jump = None;
    card().show(ui, |ui| {
        ui.set_width(ui.available_width());
        jump = connection_status::show(app, ui, ready);
        let panel = &app.assistant_capabilities;
        ui.add_space(panel_style::row_gap());
        ui.label(
            egui::RichText::new(tr("conn.overview_registry"))
                .strong()
                .size(11.0),
        );
        ui.add_space(panel_style::row_gap());
        ui.horizontal_wrapped(|ui| {
            for entry in examples().0.values() {
                let text = format!("{} · v{} · {}×", entry.service, entry.version, entry.scale);
                ui.label(
                    egui::RichText::new(text)
                        .size(11.0)
                        .color(Tokens::text_dim()),
                );
            }
        });
        ui.add_space(panel_style::row_gap());
        accent_divider(ui);
        ui.add_space(panel_style::row_gap());
        ui.label(
            egui::RichText::new(tr("conn.overview_last"))
                .strong()
                .size(11.0),
        );
        ui.add_space(panel_style::row_gap());
        ui.horizontal_wrapped(|ui| {
            for cap in CheckCapability::ALL {
                let outcome = panel.outcome(cap);
                let (state, ink) = if panel.is_running(cap) {
                    ("conn.cap_checking", accent_ink())
                } else if outcome.unchecked() && !capability_declared(app, cap) {
                    // No recorded check. Match the declaration shown in the expanded rows.
                    ("conn.cap_filter_none", Tokens::text_dim())
                } else {
                    let ink = match outcome {
                        Outcome::Passed { .. } => ok_ink(),
                        Outcome::Failed(_) | Outcome::Unsupported(_) => error_ink(),
                        Outcome::Unchecked => Tokens::text_dim(),
                    };
                    (outcome.key(), ink)
                };
                let text = format!("{} · {}", tr(cap.key()), tr(state));
                ui.label(
                    egui::RichText::new(text)
                        .size(11.0)
                        .color(ink),
                );
            }
        });
        usage_meter(app, ui);
    });
    (ready_count, jump)
}

fn yuan(fen: u64) -> String {
    format!("{}.{:02}", fen / 100, fen % 100)
}

/// Keep the estimate next to the session counts. Only the separate
/// lifetime counters travel with the settings on this device.
fn usage_meter(app: &mut App, ui: &mut Ui) {
    ui.add_space(panel_style::row_gap());
    accent_divider(ui);
    ui.add_space(panel_style::row_gap());
    ui.label(
        egui::RichText::new(tr("conn.usage_title"))
            .strong()
            .size(11.0),
    );
    ui.add_space(panel_style::row_gap());
    let session = app.ai_image.usage;
    let usage = session.counts;
    let display = DisplayFormat::current();
    let number = |n: u32| display.number(&n.to_string());
    let amount = |fen| display.number(&yuan(fen));
    let estimate = trf(
        "conn.usage_session",
        &[("amount", &amount(session.estimated_fen))],
    );
    ui.add(egui::Label::new(egui::RichText::new(estimate).size(11.5)).wrap());
    let reset_id = Id::new("conn_usage_reset_at");
    let cleared_at: Option<f64> = ui.data(|d| d.get_temp(reset_id));
    let just_cleared = cleared_at.is_some_and(|at| ui.input(|i| i.time) - at < 2.5);
    if just_cleared {
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(500));
    }
    ui.horizontal_wrapped(|ui| {
        for (key, count, ink) in [
            ("conn.usage_requests", usage.requests, Tokens::text()),
            ("conn.usage_ok", usage.ok, ok_ink()),
            ("conn.usage_failed", usage.failed, error_ink()),
        ] {
            let text = format!("{} {}", tr(key), number(count));
            ui.label(egui::RichText::new(text).size(11.5).color(ink));
        }
        // One click clears the counters; no question in between. The green
        // note below is the acknowledgement, for a moment.
        let clear = crate::ui::btn_icons::Ib::with_text("aigen.reset", tr("conn.usage_reset"));
        if ui.add(clear.small()).on_hover_text(tr("conn.usage_clear_tip")).clicked() {
            app.ai_image.usage.clear(&mut app.settings.connections.usage);
            app.autosave_settings(Some(ui.ctx()));
            let now = ui.input(|i| i.time);
            ui.data_mut(|d| d.insert_temp(reset_id, now));
            ui.ctx().request_repaint();
        }
    });
    let totals = app.settings.connections.usage;
    let saved = trf(
        "conn.usage_saved",
        &[
            ("all", &number(totals.requests)),
            ("ok", &number(totals.ok)),
            ("failed", &number(totals.failed)),
        ],
    );
    let prices = trf(
        "conn.usage_prices",
        &[
            ("picture", &amount(LocalRate::Picture.fen())),
            ("svg", &amount(LocalRate::Svg.fen())),
        ],
    );
    for text in [saved, prices] {
        let label = egui::RichText::new(text).size(11.0).color(Tokens::text_dim());
        ui.add(egui::Label::new(label).wrap());
    }
    if just_cleared {
        HintBanner::plain(ui, BannerVariant::Info, ok_ink(), &tr("conn.usage_note"));
    } else {
        ui.label(
            egui::RichText::new(tr("conn.usage_note"))
                .size(11.0)
                .color(Tokens::text_dim()),
        );
    }
}

/// The two connection groups; drawn on their own by the render tests.
#[cfg(test)]
pub(crate) fn body(app: &mut App, ui: &mut Ui) {
    body_at(app, ui, None);
}

fn body_at(app: &mut App, ui: &mut Ui, jump: Option<Jump>) {
    if jump == Some(Jump::Enable) {
        ui.scroll_to_cursor(Some(egui::Align::TOP));
    }
    ui.add_space(panel_style::section_gap());
    card().show(ui, |ui| {
        ui.set_width(ui.available_width());
        if crate::ui::ai_ui::enable_switch(app, ui) {
            app.autosave_settings(Some(ui.ctx()));
        }
        if !app.ai_features_on() {
            ui.add_space(panel_style::row_gap());
            notice(ui, &tr("aiui.banner_off"), BannerVariant::Error);
        }
        ui.add_space(panel_style::row_gap());
        // Shared AI service presets are separate from these two check channels.
        if ui
            .add(crate::ui::btn_icons::Ib::with_text("aiui.set_up", tr("aipreset.shared")))
            .on_hover_text(tr("aipreset.tip"))
            .clicked()
        {
            crate::ui::ai_ui::open_options(app, crate::ui::dialogs::OptionsPage::AiService);
        }
        ui.label(
            egui::RichText::new(tr("conn.hint"))
                .color(Tokens::text_dim())
                .size(11.0),
        );
    });
    let previous = app.settings.connections.clone();
    let mut keys: (String, String) = ui
        .data(|d| d.get_temp::<(String, String)>(Id::new(SESSION_KEYS)))
        .unwrap_or_default();
    ui.add_space(panel_style::section_gap());
    crate::assistant::upscale_compare::panel::section(app, ui);
    for (index, channel) in Channel::ALL.into_iter().enumerate() {
        ui.add_space(panel_style::section_gap());
        let input = if index == 0 { &mut keys.0 } else { &mut keys.1 };
        let key_changed = group(app, ui, channel, input, jump);
        if sync_connection_edit(
            &mut app.assistant_capabilities,
            channel,
            previous.channel(channel),
            app.settings.connections.channel(channel),
            key_changed,
        ) {
            ui.ctx().request_repaint();
        }
    }
    ui.add_space(panel_style::section_gap());
    crate::assistant::upscale_budget::panel::section(app, ui, || selected_resolution(app), |key| examples().0.get(key).map(|e| (e.input, e.version, e.scale, e.max_pixels)));
    if jump == Some(Jump::Checks) {
        ui.scroll_to_cursor(Some(egui::Align::TOP));
    }
    capability_checks(app, ui, &keys);
    let history = &mut app.settings.connections.history;
    history.collect(&mut app.assistant_capabilities.recent);
    history.show(ui);
    ui.add_space(panel_style::section_gap());
    collapsible_card(
        ui,
        "service_capabilities",
        "dialog.preview",
        None,
        true,
        |ui, _| capability_preview(app, ui),
    );
    ui.data_mut(|d| d.insert_temp(Id::new(SESSION_KEYS), keys));
    if previous != app.settings.connections {
        app.autosave_settings(Some(ui.ctx()));
    }
}

fn sync_connection_edit(
    panel: &mut CapabilityPanel,
    channel: Channel,
    before: &Connection,
    after: &Connection,
    key_changed: bool,
) -> bool {
    if !key_changed && before == after {
        return false;
    }
    // The overview normally records the old marker. Seed it for a standalone
    // editor too. Bookmarks do not affect it. Only a session key edit forces a reset.
    panel.sync_configuration(channel, before, false);
    panel.sync_configuration(channel, after, key_changed);
    true
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Deserialize)]
struct Capability<'a> {
    service: &'a str,
    version: u32,
    input: &'a str,
    output: &'a str,
    scale: u32,
    max_pixels: u64,
}

#[derive(Default)]
struct Registry<'a>(std::collections::BTreeMap<&'a str, Capability<'a>>);

impl<'a> Registry<'a> {
    fn register(&mut self, entry: Capability<'a>) -> bool {
        if entry.service.trim().is_empty()
            || entry.input.trim().is_empty()
            || entry.output.trim().is_empty()
            || entry.version == 0
            || entry.scale == 0
            || entry.max_pixels == 0
            || self
                .0
                .get(entry.service)
                .is_some_and(|old| old.version >= entry.version)
        {
            return false;
        }
        self.0.insert(entry.service, entry);
        true
    }
}

fn examples() -> Registry<'static> {
    let mut registry = Registry::default();
    registry.register(Capability {
        service: "mock/iris",
        version: 1,
        input: "PNG, JPEG",
        output: "PNG",
        scale: 2,
        max_pixels: 4_000_000,
    });
    registry.register(Capability {
        service: "mock/reed",
        version: 3,
        input: "WebP",
        output: "JPEG, WebP",
        scale: 4,
        max_pixels: 16_000_000,
    });
    registry
}

fn selected_resolution(app: &App) -> Result<([f64; 2], u64), &'static str> {
    let select = "conn.scale_select";
    let invalid = "conn.scale_invalid";
    if app.selection.len() != 1 {
        return Err(select);
    }
    let id = app.selected_bitmap().ok_or(select)?;
    let shape = app.doc().find_shape(id).ok_or(select)?;
    let tracedraw_core::document::ShapeKind::Bitmap {
        rect, width_px, height_px, ..
    } = &shape.kind else {
        return Err(select);
    };
    let transform = app.doc().parent_transform(id).ok_or(invalid)? * shape.transform;
    let ppi = crate::assistant::reminder::placed_ppi(transform, *rect, *width_px, *height_px)
        .ok_or(invalid)?;
    let target = app.settings.preflight.min_dpi;
    if !ppi.iter().chain([&target]).all(|v| v.is_finite() && *v > 0.0) {
        return Err(invalid);
    }
    Ok((ppi, u64::from(*width_px) * u64::from(*height_px)))
}

fn recommendation_text(entry: &Capability<'_>, ppi: [f64; 2], target: f64, pixels: u64) -> String {
    match recommend(ppi, target, pixels, &[entry.scale], Some(entry.max_pixels)) {
        Ok(1) => tr("conn.scale_met"),
        Ok(scale) => trf("conn.scale_pick", &[("scale", &scale.to_string())]),
        Err(Reason::InvalidResolution) => tr("conn.scale_invalid"),
        Err(Reason::MissingScales) => tr("conn.scale_missing"),
        Err(Reason::MissingLimit) => tr("conn.scale_limit_missing"),
        Err(Reason::InsufficientScale) => tr("conn.scale_short"),
        Err(Reason::PixelLimit) => tr("conn.scale_over"),
    }
}

fn display_ppi(current: f64, target: f64, registry: &Registry<'_>) -> String {
    let rounded = (current * 100.0).round() / 100.0;
    if rounded <= 0.0 || !rounded.is_finite() || registry.0.values().any(|entry| {
        let decision = |ppi| recommend([ppi; 2], target, 1, &[entry.scale], Some(entry.max_pixels));
        decision(current) != decision(rounded)
    }) {
        return current.to_string();
    }
    format!("{rounded:.2}")
}

#[test]
fn displayed_ppi_preserves_target_and_service_thresholds() {
    let registry = examples();
    for current in [199.996, 99.996, 49.996, 0.004] {
        assert_eq!(display_ppi(current, 200.0, &registry), current.to_string());
    }
    assert_eq!(display_ppi(200.0, 200.0, &registry), "200.00");
    assert_eq!(display_ppi(123.456, 200.0, &registry), "123.46");
}

fn capability_preview(app: &App, ui: &mut Ui) {
    let registry = examples();
    let resolution = selected_resolution(app);
    let target = app.settings.preflight.min_dpi;
    match resolution {
        Ok(([x, y], _)) => {
            let text = trf(
                "conn.scale_ppi",
                &[
                    ("current", &display_ppi(x.min(y), target, &registry)),
                    ("target", &target.to_string()),
                ],
            );
            notice(ui, &text, BannerVariant::Info);
        }
        Err(key) => notice(ui, &tr(key), BannerVariant::Note),
    };
    for entry in registry.0.values() {
        ui.add_space(panel_style::row_gap());
        tile().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    egui::RichText::new(entry.service)
                        .strong()
                        .size(12.5)
                        .color(accent_ink()),
                );
                let version = format!("v{}", entry.version);
                let scale = format!("{}×", entry.scale);
                StatusPill::show(ui, PillStatus::Ok, &version, accent_ink(), false);
                StatusPill::show(ui, PillStatus::Ok, &scale, ok_ink(), false);
            });
            ui.add_space(panel_style::row_gap());
            for line in [
                format!("{}: {}", tr("flow.step_input"), entry.input),
                format!("{}: {}", tr("docker.output"), entry.output),
                format!("{}: {}×", tr("toolbar.scale"), entry.scale),
                format!("{}: {} px", tr("fx.maximum"), entry.max_pixels),
            ] {
                ui.label(
                    egui::RichText::new(line)
                        .size(11.0)
                        .color(Tokens::text_dim()),
                );
            }
            if let Ok((ppi, pixels)) = resolution {
                ui.add_space(panel_style::row_gap());
                notice(
                    ui,
                    &recommendation_text(entry, ppi, target, pixels),
                    BannerVariant::Info,
                );
            }
        });
    }
}

#[test]
fn missing_pixel_limit_is_not_an_unlimited_service() {
    let json = r#"{"service":"mock/iris","input":"PNG","output":"JPEG","version":1,"scale":2}"#;
    assert!(serde_json::from_str::<Capability<'_>>(json).is_err());
}

#[test]
fn only_newer_valid_capabilities_replace_a_service() {
    let mut registry = examples();
    let old = registry.0["mock/iris"];
    let other = registry.0["mock/reed"];
    assert!(!registry.register(old));
    let new = Capability {
        version: 2,
        scale: 3,
        ..old
    };
    assert!(!registry.register(Capability { output: "", ..new }));
    assert!(registry.register(new));
    assert!(!registry.register(old));
    assert_eq!(registry.0.len(), 2);
    assert_eq!(registry.0[old.service], new);
    assert_eq!(registry.0[other.service], other);
}

fn error_key(error: ConfigError) -> &'static str {
    use ConfigError::*;
    match error {
        EmptyName => "conn.err_name",
        EmptyModel => "conn.err_model",
        EmptyKeyRef => "conn.err_key_ref",
        EmptySecret => "conn.err_secret",
        BadBaseUrl => "conn.err_base_url",
        NotHttps => "conn.err_https",
        UserInfoNotAllowed => "conn.err_userinfo",
        ZeroTimeout | TimeoutTooLong => "conn.err_timeout",
        ZeroConcurrency | TooMuchConcurrency => "conn.err_concurrency",
        BadCostLimit => "conn.err_cost",
    }
}

fn protocol_key(protocol: ProviderProtocol) -> &'static str {
    match protocol {
        ProviderProtocol::ChatCompletions => "conn.protocol_chat",
        ProviderProtocol::Responses => "conn.protocol_responses",
    }
}

#[path = "connection_secret.rs"]
mod secret_input;

fn group(
    app: &mut App,
    ui: &mut Ui,
    channel: Channel,
    key_input: &mut String,
    jump: Option<Jump>,
) -> bool {
    let seek = |ui: &mut Ui, area| {
        if jump == Some(Jump::Field(channel, area)) {
            ui.scroll_to_cursor(Some(egui::Align::TOP));
        }
    };
    let mut key_changed = false;
    let mut bookmark_action: Option<BookmarkAction> = None;
    let conn = app.settings.connections.channel_mut(channel);
    let supported = key_ref_supported(&conn.key_ref);
    let (badge_key, status, ink) = if !supported {
        ("conn.overview_setup", PillStatus::Error, error_ink())
    } else if conn.validate().is_ok() {
        ("conn.overview_ready", PillStatus::Ok, ok_ink())
    } else {
        ("conn.overview_setup", PillStatus::Off, Tokens::text_dim())
    };
    card().show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal_top(|ui| {
            channel_icon(ui, channel);
            ui.vertical(|ui| {
                ui.label(
                    egui::RichText::new(tr(channel.key()))
                        .strong()
                        .size(13.5)
                        .color(accent_ink()),
                );
                StatusPill::show(ui, status, &tr(badge_key), ink, false);
                ui.label(
                    egui::RichText::new(tr(channel.hint_key()))
                        .color(Tokens::text_dim())
                        .size(11.0),
                );
            });
        });
        ui.add_space(panel_style::row_gap());
        accent_divider(ui);
        ui.add_space(panel_style::row_gap());
        tile().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.scope(|ui| {
                ui.visuals_mut().widgets.inactive.corner_radius = egui::CornerRadius::same(8);
                ui.visuals_mut().widgets.hovered.corner_radius = egui::CornerRadius::same(8);
                ui.visuals_mut().widgets.active.corner_radius = egui::CornerRadius::same(8);
                seek(ui, PanelArea::Provider);
                field(ui, "conn.name", |ui| {
                    ui.add(egui::TextEdit::singleline(&mut conn.name).desired_width(f32::INFINITY));
                });
                seek(ui, PanelArea::Url);
                field(ui, "conn.base_url", |ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut conn.base_url)
                            .hint_text("https://api.example.com/v1")
                            .desired_width(f32::INFINITY),
                    );
                });
                field(ui, "conn.protocol", |ui| {
                    let current = conn.protocol();
                    crate::ui::keynav::ComboBox::from_id_salt(format!(
                        "conn_protocol_{}",
                        channel.key()
                    ))
                    .named("conn.protocol")
                    .width(ui.available_width())
                    .selected_text(tr(protocol_key(current)))
                    .show_ui(ui, |ui| {
                        for p in [
                            ProviderProtocol::ChatCompletions,
                            ProviderProtocol::Responses,
                        ] {
                            if ui
                                .selectable_label(current == p, tr(protocol_key(p)))
                                .clicked()
                            {
                                conn.set_protocol(p);
                            }
                        }
                    });
                });
            });
        });
        ui.add_space(panel_style::row_gap());
        bookmark_tile(ui, channel, conn, &mut bookmark_action);
        ui.add_space(panel_style::row_gap());
        tile().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.scope(|ui| {
                ui.visuals_mut().widgets.inactive.corner_radius = egui::CornerRadius::same(8);
                ui.visuals_mut().widgets.hovered.corner_radius = egui::CornerRadius::same(8);
                ui.visuals_mut().widgets.active.corner_radius = egui::CornerRadius::same(8);
                seek(ui, PanelArea::Model);
                field(ui, "conn.model", |ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut conn.model)
                            .hint_text(tr("conn.model_hint"))
                            .desired_width(f32::INFINITY),
                    );
                });
                seek(ui, PanelArea::Key);
                field(ui, "conn.key_ref", |ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut conn.key_ref)
                            .hint_text("env:OPENAI_API_KEY")
                            .desired_width(f32::INFINITY),
                    );
                });
                key_changed = secret_input::show(ui, channel, key_input);
                key_status(ui, conn, key_input);
            });
        });
        ui.add_space(panel_style::row_gap());
        egui::CollapsingHeader::new(tr("conn.advanced"))
            .id_salt(("connection_advanced", channel))
            .show(ui, |ui| advanced_tile(ui, conn));
        ui.add_space(panel_style::row_gap());
        if !supported {
            return;
        }
        match conn.validate() {
            Ok(_) => HintBanner::plain(ui, BannerVariant::Info, ok_ink(), &tr("conn.ready")),
            Err(e) => notice(ui, &tr(error_key(e)), BannerVariant::Error),
        }
    });
    // Bookmark actions run after the field borrow ends; the caller then
    // notices the changed connection and re-syncs like any provider edit.
    if let Some(action) = bookmark_action {
        let conn = app.settings.connections.channel_mut(channel);
        let changed = match action {
            BookmarkAction::Save => conn.save_bookmark(),
            BookmarkAction::Apply(index) => conn.apply_bookmark(index),
            BookmarkAction::Rename(index, name) => conn.rename_bookmark(index, &name),
            BookmarkAction::Delete(index) => conn.delete_bookmark(index),
        };
        if changed {
            ui.ctx().request_repaint();
        }
    }
    key_changed
}

/// What the bookmark block asked the connection to do; applied after
/// the field borrow ends so `settings.connections` is free again.
#[derive(Debug, Clone)]
enum BookmarkAction {
    Save,
    Apply(usize),
    Rename(usize, String),
    Delete(usize),
}

/// A small square icon button for the row-end rename and delete.
fn small_icon(ui: &mut Ui, glyph: &str) -> egui::Response {
    ui.add_sized(
        [18.0, 18.0],
        egui::Button::new(egui::RichText::new(glyph).size(10.0)),
    )
}

/// E139: the endpoint bookmark block between the address and the model
/// fields: save the current endpoint as a bookmark, list the saved
/// ones (name plus truncated address), click one to switch the
/// endpoint, and rename or delete at the row end. Only names and
/// addresses are shown and stored, never a key.
fn bookmark_tile(
    ui: &mut Ui,
    channel: Channel,
    conn: &Connection,
    action: &mut Option<BookmarkAction>,
) {
    let edit_id = ui.make_persistent_id(("conn_bookmark_edit", channel));
    let mut edit: Option<(usize, String, bool)> = ui.data(|d| d.get_temp(edit_id));
    tile().show(ui, |ui| {
        ui.set_width(ui.available_width());
        let save = if conn.bookmarks.is_empty() {
            crate::ui::empty_state::EmptyState::Bookmarks.show(ui, true)
        } else {
            ui.add(crate::ui::btn_icons::Ib::with_text(
                "aiui.set_up", tr("conn.bookmark_save"),
            )).clicked()
        };
        if save {
            *action = Some(BookmarkAction::Save);
        }
        for index in 0..conn.bookmarks.len() {
            let Some(bookmark) = conn.bookmarks.get(index) else {
                continue;
            };
            ui.add_space(panel_style::row_gap());
            let editing = edit.as_ref().is_some_and(|(row, _, _)| *row == index);
            if editing {
                let (_, buffer, request_focus) = edit.as_mut().unwrap();
                let response =
                    ui.add(egui::TextEdit::singleline(buffer).desired_width(f32::INFINITY));
                if *request_focus {
                    response.request_focus();
                    *request_focus = false;
                }
                if response.lost_focus() {
                    if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                        edit = None;
                    } else {
                        *action = Some(BookmarkAction::Rename(index, buffer.trim().to_string()));
                        edit = None;
                    }
                }
                continue;
            }
            ui.horizontal(|ui| {
                // Two 18 px row-end buttons plus spacing stay inside the
                // 240 px panel; the name truncates instead of wrapping.
                let width = (ui.available_width() - 44.0).max(40.0);
                let active = conn.base_url.trim() == bookmark.url;
                let mut label = egui::RichText::new(&bookmark.name).size(11.5);
                if active {
                    label = label.strong().color(ok_ink());
                }
                if ui
                    .add_sized([width, 18.0], egui::Button::new(label).truncate())
                    .on_hover_text(&bookmark.url)
                    .clicked()
                {
                    *action = Some(BookmarkAction::Apply(index));
                }
                if small_icon(ui, "✎")
                    .on_hover_text(tr("conn.bookmark_rename"))
                    .clicked()
                {
                    edit = Some((index, bookmark.name.clone(), true));
                }
                if small_icon(ui, "✕")
                    .on_hover_text(tr("conn.bookmark_delete"))
                    .clicked()
                {
                    *action = Some(BookmarkAction::Delete(index));
                }
            });
            ui.add(
                egui::Label::new(
                    egui::RichText::new(&bookmark.url)
                        .size(10.5)
                        .color(Tokens::text_dim()),
                )
                .truncate(),
            );
        }
    });
    ui.data_mut(|d| {
        if let Some(value) = edit {
            d.insert_temp(edit_id, value);
        } else {
            d.remove::<(usize, String, bool)>(edit_id);
        }
    });
}

fn field(ui: &mut Ui, label_key: &str, add: impl FnOnce(&mut Ui)) {
    ui.label(
        egui::RichText::new(tr(label_key))
            .size(11.0)
            .color(Tokens::text_dim()),
    );
    add(ui);
    ui.add_space(panel_style::row_gap());
}

fn advanced_tile(ui: &mut Ui, conn: &mut Connection) {
    use crate::assistant::provider::{MAX_CONCURRENCY, MAX_TIMEOUT_SECS};
    tile().show(ui, |ui| {
        field(ui, "conn.timeout_secs", |ui| {
            ui.add(egui::DragValue::new(&mut conn.timeout_secs).range(1..=MAX_TIMEOUT_SECS));
        });
        field(ui, "conn.max_concurrency", |ui| {
            ui.add(egui::DragValue::new(&mut conn.max_concurrency).range(1..=MAX_CONCURRENCY));
        });
        field(ui, "conn.slot_retries", |ui| {
            ui.add(
                egui::DragValue::new(&mut conn.slot_retries)
                    .range(0..=crate::connections::MAX_SLOT_RETRIES),
            );
        });
        ui.add(egui::Label::new(tr("conn.slot_hint")).wrap());
    });
}

fn key_status(ui: &mut Ui, conn: &Connection, key_input: &str) {
    if !key_input.trim().is_empty() {
        notice(ui, &tr("conn.key_session_set"), BannerVariant::Info);
    } else if !key_ref_supported(&conn.key_ref) {
        notice(ui, &tr("conn.key_ref_unsupported"), BannerVariant::Error);
    } else if conn.resolve_key().is_some() {
        let text = trf("conn.key_found", &[("ref", conn.key_ref.trim())]);
        HintBanner::plain(ui, BannerVariant::Info, ok_ink(), &text);
    } else {
        let text = trf("conn.key_missing", &[("ref", conn.key_ref.trim())]);
        notice(ui, &text, BannerVariant::Error);
    }
}

#[path = "connection_rows.rs"]
mod connection_rows;

fn capability_checks(app: &mut App, ui: &mut Ui, keys: &(String, String)) {
    if let Some(capability) = connection_rows::show(app, ui) {
        let conn = connection_for(app, capability);
        app.assistant_capabilities
            .start(capability, &conn, session_key_for(capability, keys));
        ui.ctx().request_repaint();
    }
}

/// The stored outcome belongs to the last completed check until the next answer arrives.
fn capability_reason(outcome: &Outcome, running: bool) -> Option<&'static str> {
    match outcome {
        _ if running => None,
        Outcome::Failed(failure) => Some(failure.key()),
        Outcome::Unsupported(reason) => Some(reason.key()),
        _ => None,
    }
}

/// Whether the connection a capability is checked on declares it.
fn capability_declared(app: &App, capability: CheckCapability) -> bool {
    let conn = connection_for(app, capability);
    crate::assistant::capability_check::Declarations::from_config(&conn.config()).get(capability)
}

/// The connection a capability is checked on: text and vision on the
/// text connection, image generation and upscaling on the image one.
fn connection_for(app: &App, capability: CheckCapability) -> Connection {
    let channel = match capability {
        CheckCapability::Text | CheckCapability::Vision => Channel::Text,
        CheckCapability::Image | CheckCapability::Upscale => Channel::Image,
    };
    app.settings.connections.channel(channel).clone()
}

/// The key typed for this session, when the user typed one for that
/// connection.
fn session_key_for<'a>(capability: CheckCapability, keys: &'a (String, String)) -> &'a str {
    match capability {
        CheckCapability::Text | CheckCapability::Vision => &keys.0,
        CheckCapability::Image | CheckCapability::Upscale => &keys.1,
    }
}

#[cfg(test)]
mod render_tests {
    use super::*;
    use crate::assistant::capability_check::{CapabilityChecks, Failure};

    #[test]
    fn advanced_controls_fit_narrow_panels() {
        for width in [180.0, 240.0, 340.0] {
            let ctx = crate::theme::ui_context();
            let mut conn = Connection::default();
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(width, 600.0),
                    )),
                    ..Default::default()
                },
                |ui| {
                    let right = ui.max_rect().right();
                    advanced_tile(ui, &mut conn);
                    assert!(ui.min_rect().right() <= right + 1.0);
                },
            );
            output.textures_delta.clear();
            assert_eq!(conn, Connection::default());
        }
    }

    #[test]
    fn bookmark_rename_keeps_the_draft_until_enter_then_closes() {
        let mut conn = Connection {
            name: "Studio".into(),
            base_url: "https://studio.example.com/v1".into(),
            key_ref: String::new(),
            ..Default::default()
        };
        assert!(conn.save_bookmark());
        let ctx = crate::theme::ui_context();
        let frame = |events| {
            let mut action = None;
            let mut out = ctx.run_ui(
                egui::RawInput {
                    events,
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO, egui::vec2(320., 240.),
                    )),
                    ..Default::default()
                },
                |ui| bookmark_tile(ui, Channel::Text, &conn, &mut action),
            );
            out.textures_delta.clear();
            let pencil = out.shapes.iter().find_map(|s| match &s.shape {
                egui::Shape::Text(t) if t.galley.text() == "✎" => Some(t.pos + t.galley.size() * 0.5),
                _ => None,
            });
            (action, pencil)
        };
        let pos = frame(vec![]).1.expect("rename button");
        for pressed in [true, false] {
            let (action, _) = frame(vec![
                egui::Event::PointerMoved(pos),
                egui::Event::PointerButton {
                    pos, pressed, button: egui::PointerButton::Primary, modifiers: egui::Modifiers::NONE,
                },
            ]);
            assert!(action.is_none());
        }
        // Give the editor focus, type and idle for one frame before committing.
        for events in [vec![], vec![egui::Event::Text(" East".into())], vec![]] {
            let (action, pencil) = frame(events);
            assert!(action.is_none() && pencil.is_none());
        }
        let (action, _) = frame(vec![egui::Event::Key {
            key: egui::Key::Enter, physical_key: None, pressed: true,
            repeat: false, modifiers: egui::Modifiers::NONE,
        }]);
        assert!(matches!(action, Some(BookmarkAction::Rename(0, name)) if name == "Studio East"));
        let (action, pencil) = frame(vec![]);
        assert!(action.is_none() && pencil.is_some(), "editing ended without a second rename");
    }

    fn bookmarked_connection() -> Connection {
        let mut conn = Connection {
            name: "Studio".into(),
            base_url: "https://archive.example.com/v1".into(),
            model: "model-1".into(),
            ..Default::default()
        };
        assert!(conn.save_bookmark());
        conn.base_url = "https://studio.example.com/v1".into();
        conn
    }

    fn panel_with_queued_check() -> CapabilityPanel {
        let mut checks = CapabilityChecks::new();
        checks.record(
            CheckCapability::Text,
            Outcome::Passed { text: true, tools: false, model: None },
        );
        checks.record(CheckCapability::Image, Outcome::Failed(Failure::Timeout));
        let mut panel = CapabilityPanel::with_checks(checks);
        panel.queue_overview([CheckCapability::Image]);
        panel
    }

    #[test]
    fn bookmark_only_edits_preserve_checks_and_the_queued_channel() {
        let mut conn = bookmarked_connection();
        let mut panel = panel_with_queued_check();
        panel.sync_configuration(Channel::Text, &conn, false);
        let checked = panel.checks().clone();
        let mut edit = |change: fn(&mut Connection) -> bool| {
            let before = conn.clone();
            assert!(change(&mut conn));
            assert!(sync_connection_edit(&mut panel, Channel::Text, &before, &conn, false));
            assert_eq!(panel.checks(), &checked);
            assert_eq!(panel.next_overview(), Some(CheckCapability::Image));
        };
        edit(Connection::save_bookmark);
        edit(|conn| conn.rename_bookmark(1, "Studio East"));
        edit(|conn| conn.delete_bookmark(0));
    }

    #[test]
    fn address_model_and_session_key_edits_reset_only_their_channel() {
        let before = bookmarked_connection();
        let mut address = before.clone();
        assert!(address.apply_bookmark(0));
        let mut model = before.clone();
        model.model = "model-2".into();
        for (channel, after, key_changed) in [
            (Channel::Text, address, false),
            (Channel::Image, model, false),
            (Channel::Text, before.clone(), true),
        ] {
            let mut panel = panel_with_queued_check();
            let mut expected = panel.checks().clone();
            let changed = match channel {
                Channel::Text => CheckCapability::Text,
                Channel::Image => CheckCapability::Image,
            };
            expected.record(changed, Outcome::Unchecked);
            assert!(sync_connection_edit(&mut panel, channel, &before, &after, key_changed));
            assert_eq!(panel.checks(), &expected);
            assert_eq!(panel.next_overview(), None);
        }
    }

    #[test]
    fn preview_uses_the_capabilities_of_each_service_separately() {
        let services = examples();
        let iris = &services.0["mock/iris"];
        let reed = &services.0["mock/reed"];
        let preview = |service| recommendation_text(service, [149.0, 300.0], 300.0, 100);
        assert_eq!(preview(iris), tr("conn.scale_short"));
        assert_eq!(preview(reed), trf("conn.scale_pick", &[("scale", "4")]));
        assert_eq!(selected_resolution(&App::headless()), Err("conn.scale_select"));
    }

    #[test]
    fn semantic_status_banners_keep_their_severity_in_every_theme() {
        use crate::theme::{self, Theme};
        let before = theme::theme();
        let ctx = theme::ui_context();
        for theme in Theme::ALL {
            theme::set_theme(theme);
            assert_eq!((ok_ink(), accent_ink(), error_ink()),
                (Tokens::success(), Tokens::info(), Tokens::error()));
            let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
                ui.set_width(320.);
                notice(ui, &tr("conn.cap_checking"), BannerVariant::Info);
                notice(ui, &tr("conn.overview_partial"), BannerVariant::Warning);
                notice(ui, &tr("conn.cap_state_failed"), BannerVariant::Error);
            });
            out.textures_delta.clear();
            let mut markers = Vec::new();
            let mut borders = Vec::new();
            for shape in out.shapes {
                match shape.shape {
                    egui::Shape::Circle(dot) => markers.push(("dot", dot.fill)),
                    egui::Shape::Path(path) => markers.push(("triangle", path.fill)),
                    egui::Shape::LineSegment { stroke, .. } => markers.push(("stroke", stroke.color)),
                    egui::Shape::Rect(rect) => borders.push(rect.stroke.color.a()),
                    _ => {}
                }
            }
            if theme == Theme::HighContrast {
                let ink = Tokens::text();
                assert_eq!(markers, [("dot", ink), ("triangle", ink), ("stroke", ink), ("stroke", ink)]);
            } else {
                assert_eq!(markers, [
                    ("dot", Tokens::info()), ("dot", Tokens::warning()), ("dot", Tokens::error())
                ], "{theme:?}");
            }
            // Warning and error outlines stay stronger even with identical ink.
            assert_eq!(borders.len(), 3, "{theme:?}");
            assert!(borders[1] > borders[0] && borders[2] > borders[0], "{theme:?}");
        }
        theme::set_theme(before);
    }

    fn texts(app: &mut App, width: f32) -> Vec<String> {
        draw_texts(app, width, &crate::theme::ui_context(), body)
    }

    fn capability_texts(app: &mut App, width: f32) -> Vec<String> {
        // The connection forms can push the results below the viewport.
        // Follow the manager's jump on the first frame and read the next one.
        draw_texts(app, width, &crate::theme::ui_context(), |app, ui| {
            egui::ScrollArea::vertical().animated(false).show(ui, |ui| {
                body_at(app, ui, Some(Jump::Checks));
            });
        })
    }

    #[test]
    fn local_estimate_distinguishes_this_session_from_saved_totals_at_small_widths() {
        let mut app = App::headless();
        app.settings.connections.usage.record(false);
        app.ai_image.usage.record(
            &mut app.settings.connections.usage,
            true,
            LocalRate::Picture,
        );
        for lang in ["en", "zh-CN", "zh-TW"] {
            crate::i18n::with_thread_language(lang, || {
                for width in [180.0, 240.0, 340.0] {
                    let ctx = crate::theme::ui_context();
                    let shown = draw_texts(&mut app, width, &ctx, |app, ui| {
                        let bounds = ui.max_rect();
                        usage_meter(app, ui);
                        assert!(ui.min_rect().right() <= bounds.right() + 1.0);
                    });
                    assert!(shown.contains(&trf("conn.usage_session", &[("amount", "0.10")])));
                    let saved = trf(
                        "conn.usage_saved",
                        &[("all", "2"), ("ok", "1"), ("failed", "1")],
                    );
                    assert!(shown.contains(&saved));
                    assert!(shown.contains(&tr("conn.usage_note")));
                }
            });
        }
        assert_eq!(yuan(1), "0.01");
        assert_eq!(yuan(105), "1.05");
    }

    #[test]
    fn usage_labels_follow_language_changes_without_changing_counts_or_fen() {
        use crate::connections::Usage;
        let mut app = App::headless();
        let ctx = crate::theme::ui_context();
        app.ai_image.usage.counts = Usage {
            requests: 13_579,
            ok: 12_345,
            failed: 1_234,
        };
        app.ai_image.usage.estimated_fen = 123_450;
        app.settings.connections.usage = Usage {
            requests: 17_899,
            ok: 15_554,
            failed: 2_345,
        };
        let session = app.ai_image.usage;
        let saved = app.settings.connections.usage;
        for (lang, group, decimal) in [("zh-CN", ",", "."), ("de", ".", ","), ("en", ",", ".")] {
            crate::i18n::with_thread_language(lang, || {
                let shown = draw_texts(&mut app, 320.0, &ctx, usage_meter);
                assert!(shown.contains(&trf(
                    "conn.usage_session",
                    &[("amount", &format!("1{group}234{decimal}50"))],
                )));
                for (key, count) in [
                    ("conn.usage_requests", format!("13{group}579")),
                    ("conn.usage_ok", format!("12{group}345")),
                    ("conn.usage_failed", format!("1{group}234")),
                ] {
                    assert!(shown.contains(&format!("{} {count}", tr(key))));
                }
                assert!(shown.contains(&trf(
                    "conn.usage_saved",
                    &[
                        ("all", &format!("17{group}899")),
                        ("ok", &format!("15{group}554")),
                        ("failed", &format!("2{group}345")),
                    ],
                )));
                assert!(shown.contains(&trf(
                    "conn.usage_prices",
                    &[
                        ("picture", &format!("0{decimal}10")),
                        ("svg", &format!("0{decimal}01")),
                    ],
                )));
                assert_eq!(app.ai_image.usage, session);
                assert_eq!(app.settings.connections.usage, saved);
            });
        }
    }

    #[test]
    fn a_recent_reset_keeps_the_usage_note_visible() {
        let ctx = crate::theme::ui_context();
        ctx.data_mut(|data| data.insert_temp(Id::new("conn_usage_reset_at"), 0.0_f64));
        let mut app = App::headless();
        let shown = draw_texts(&mut app, 320.0, &ctx, usage_meter);
        assert!(shown.contains(&tr("conn.usage_note")));
    }

    fn draw_texts(
        app: &mut App,
        width: f32,
        ctx: &egui::Context,
        render: fn(&mut App, &mut Ui),
    ) -> Vec<String> {
        let mut found = Vec::new();
        for _ in 0..2 {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(width, 2000.0),
                )),
                ..Default::default()
            };
            let mut out = ctx.run_ui(input, |ui| render(app, ui));
            out.textures_delta.clear();
            found.clear();
            fn walk(s: &egui::Shape, texts: &mut Vec<String>) {
                match s {
                    egui::Shape::Text(t) => texts.push(t.galley.text().to_string()),
                    egui::Shape::Vec(v) => v.iter().for_each(|s| walk(s, texts)),
                    _ => {}
                }
            }
            out.shapes.iter().for_each(|c| walk(&c.shape, &mut found));
        }
        found
    }

    #[test]
    fn collapsed_overview_distinguishes_undeclared_from_unchecked_without_probing() {
        use crate::assistant::capability_check::Capability::{Image, Text, Upscale, Vision};
        for language in ["en", "zh-CN"] {
            crate::i18n::with_thread_language(language, || {
                let mut app = App::headless();
                let ctx = crate::theme::ui_context();
                let show = |app: &mut App| draw_texts(app, 220.0, &ctx, section);
                let label = |cap: CheckCapability, state: &str| {
                    format!("{} · {}", tr(cap.key()), tr(state))
                };
                let initial = show(&mut app);
                for cap in [Text, Image] {
                    assert!(initial.contains(&label(cap, "conn.cap_state_unchecked")));
                }
                for cap in [Vision, Upscale] {
                    assert!(initial.contains(&label(cap, "conn.cap_filter_none")));
                    assert!(!initial.contains(&label(cap, "conn.cap_state_unchecked")));
                }

                app.settings.ai_enabled = true;
                app.settings.connections.image.images = false;
                let changed = show(&mut app);
                assert!(changed.contains(&label(Image, "conn.cap_filter_none")));
                assert!(!changed.contains(&label(Image, "conn.cap_state_unchecked")));
                assert!(changed.contains(&label(Text, "conn.cap_state_unchecked")));
                assert!(!app.assistant_capabilities.busy());
                for cap in CheckCapability::ALL {
                    assert!(app.assistant_capabilities.outcome(cap).unchecked());
                }
            });
        }
    }

    #[test]
    fn collapsed_overview_separates_configuration_from_last_checks_and_never_shows_credentials() {
        use crate::assistant::capability_check::Unsupported;
        use crate::assistant::capability_panel::CapabilityPanel;
        for language in ["en", "zh-CN"] {
            crate::i18n::with_thread_language(language, || {
                let mut app = App::headless();
                let ctx = crate::theme::ui_context();
                let show = |app: &mut App| draw_texts(app, 220.0, &ctx, section);
                let missing = show(&mut app);
                assert!(missing.contains(&tr("conn.overview_off")));
                assert_eq!(
                    missing
                        .iter()
                        .filter(|s| **s == tr("conn.overview_setup"))
                        .count(),
                    2
                );
                assert!(!missing.contains(&tr("conn.base_url")));
                assert!(missing.contains(&tr("conn.title")));
                assert!(missing.contains(&tr("conn.overview_registry")));
                assert!(missing.iter().any(|s| s.contains("v1") && s.contains("2×")));
                assert!(missing.iter().any(|s| s.contains("v3") && s.contains("4×")));

                app.settings.ai_enabled = true;
                for channel in Channel::ALL {
                    let config = app.settings.connections.channel_mut(channel);
                    config.model = "private-model".into();
                    config.key_ref = "env:PRIVATE_REFERENCE".into();
                    config.base_url = "https://example.invalid/private-endpoint".into();
                }
                ctx.data_mut(|d| {
                    d.insert_temp(
                        Id::new(SESSION_KEYS),
                        ("private-key".to_string(), String::new()),
                    )
                });
                let ready = show(&mut app);
                assert!(!ready.contains(&tr("conn.overview_off")));
                assert_eq!(
                    ready
                        .iter()
                        .filter(|s| **s == tr("conn.overview_ready"))
                        .count(),
                    2
                );
                let mut checks = CapabilityChecks::new();
                checks.record(
                    CheckCapability::Text,
                    Outcome::Passed {
                        text: true,
                        tools: false,
                        model: Some("private-reply".into()),
                    },
                );
                checks.record(
                    CheckCapability::Vision,
                    Outcome::Unsupported(Unsupported::NotDeclared),
                );
                checks.record(
                    CheckCapability::Image,
                    Outcome::Failed(Failure::Transport("private-response".into())),
                );
                app.assistant_capabilities = CapabilityPanel::with_checks(checks);
                let checked = show(&mut app);
                for (cap, state) in [
                    (CheckCapability::Text, "conn.cap_state_passed"),
                    (CheckCapability::Vision, "conn.cap_state_unsupported"),
                    (CheckCapability::Image, "conn.cap_state_failed"),
                    (CheckCapability::Upscale, "conn.cap_filter_none"),
                ] {
                    let label = format!("{} · {}", tr(cap.key()), tr(state));
                    assert!(checked.contains(&label), "{label}: {checked:?}");
                }

                app.settings.connections.text.base_url =
                    "https://example.invalid/?key=private-query".into();
                let changed = show(&mut app);
                assert!(changed.contains(&tr("conn.overview_setup")));
                assert!(changed.contains(&tr("conn.overview_ready")));
                assert!(app
                    .assistant_capabilities
                    .outcome(CheckCapability::Text)
                    .unchecked());
                assert!(app
                    .assistant_capabilities
                    .outcome(CheckCapability::Vision)
                    .unchecked());
                assert!(app
                    .assistant_capabilities
                    .outcome(CheckCapability::Image)
                    .closed());
                for labels in [ready, checked, changed] {
                    let rendered = labels.join("\n").to_ascii_lowercase();
                    assert!(!rendered.contains("private") && !rendered.contains("example.invalid"));
                }
            });
        }
    }

    #[test]
    fn importing_a_different_incomplete_connection_clears_only_its_old_failure() {
        use crate::workspace_file::{WorkspaceFile, WorkspaceParts};
        let mut app = App::headless();
        let ctx = crate::theme::ui_context();
        for channel in Channel::ALL {
            let conn = app.settings.connections.channel_mut(channel);
            conn.model.clear();
            conn.key_ref.clear();
        }
        draw_texts(&mut app, 220.0, &ctx, section);
        for cap in [CheckCapability::Text, CheckCapability::Image] {
            let conn = connection_for(&app, cap);
            app.assistant_capabilities.start(cap, &conn, "");
            assert_eq!(
                app.assistant_capabilities.outcome(cap),
                &Outcome::Failed(Failure::Config(ConfigError::EmptySecret))
            );
        }
        let mut next = app.settings.connections.clone();
        next.text.model = "planner-2".into();
        let mut prefs = serde_json::Map::new();
        prefs.insert("connections".into(), serde_json::to_value(&next).unwrap());
        let file = WorkspaceFile {
            preferences: Some(prefs),
            ..Default::default()
        };
        app.import_workspace(&file, WorkspaceParts::ALL);
        assert_eq!(app.settings.connections, next);
        let shown = draw_texts(&mut app, 220.0, &ctx, section);
        assert_eq!(
            shown
                .iter()
                .filter(|s| **s == tr("conn.overview_setup"))
                .count(),
            2
        );
        assert!(app
            .assistant_capabilities
            .outcome(CheckCapability::Text)
            .unchecked());
        assert!(app
            .assistant_capabilities
            .outcome(CheckCapability::Image)
            .closed());
        assert!(!app.assistant_capabilities.busy());
    }

    #[test]
    fn the_manager_shows_both_connections_and_never_shows_a_key() {
        let mut app = App::headless();
        let name = "TRACEDRAW_Q03_UI_SECRET";
        let secret = "sk-q03-ui-secret-77b1";
        std::env::set_var(name, secret);
        app.settings.connections.text.key_ref = format!("env:{name}");
        app.settings.connections.text.model = "planner-1".into();
        app.settings.connections.image.key_ref = format!("env:{name}");
        app.settings.connections.image.model = "painter-2".into();

        let drawn = texts(&mut app, 320.0);
        let all = drawn.join("\n");
        assert!(all.contains(&tr("conn.text")), "{drawn:?}");
        assert!(all.contains(&tr("conn.image")), "{drawn:?}");
        assert!(all.contains(&tr("conn.ready")), "{drawn:?}");
        assert!(!all.contains(secret), "the key value was drawn: {all}");
        assert!(
            all.contains(&trf("conn.key_found", &[("ref", &format!("env:{name}")),])),
            "{drawn:?}"
        );

        std::env::remove_var(name);
        let drawn = texts(&mut app, 320.0);
        let all = drawn.join("\n");
        assert!(
            all.contains(&trf(
                "conn.key_missing",
                &[("ref", &format!("env:{name}")),]
            )),
            "{drawn:?}"
        );
    }

    #[test]
    fn an_unfinished_connection_says_what_is_missing() {
        let mut app = App::headless();
        app.settings.connections.text.model.clear();
        let drawn = texts(&mut app, 320.0);
        let all = drawn.join("\n");
        assert!(all.contains(&tr("conn.err_model")), "{drawn:?}");

        app.settings.connections.text.model = "planner-1".into();
        app.settings.connections.text.base_url = "http://example.com/v1".into();
        let drawn = texts(&mut app, 320.0);
        let all = drawn.join("\n");
        assert!(all.contains(&tr("conn.err_https")), "{drawn:?}");
    }

    /// R02: the four capabilities are listed with their own state, and a
    /// capability nothing declares says so instead of offering a check.
    #[test]
    fn the_capability_rows_show_each_state_and_never_show_a_key() {
        let mut app = App::headless();
        let name = "TRACEDRAW_R02_UI_SECRET";
        let secret = "sk-test-secret";
        std::env::set_var(name, secret);
        app.settings.connections.text.key_ref = format!("env:{name}");
        app.settings.connections.text.model = "planner-1".into();
        app.settings.connections.image.key_ref = format!("env:{name}");
        app.settings.connections.image.model = "painter-2".into();

        assert!(!texts(&mut app, 320.0).join("\n").contains(secret));
        let drawn = capability_texts(&mut app, 320.0);
        let all = drawn.join("\n");
        for capability in CheckCapability::ALL {
            assert!(all.contains(&tr(capability.key())), "{capability:?}: {drawn:?}");
        }
        assert!(all.contains(&tr("conn.cap_state_unchecked")), "{drawn:?}");
        assert!(
            all.contains(&tr("conn.cap_unsupported_not_declared")),
            "an undeclared capability says so: {drawn:?}"
        );
        assert!(!all.contains(secret), "the key value was drawn: {all}");

        std::env::remove_var(name);
    }

    #[test]
    fn rechecking_hides_the_previous_reason_only_while_running() {
        use crate::assistant::capability_check::Unsupported;
        for (outcome, key) in [
            (Outcome::Failed(Failure::Unauthorized), "conn.cap_err_unauthorized"),
            (Outcome::Unsupported(Unsupported::NotDeclared), "conn.cap_unsupported_not_declared"),
        ] {
            assert_eq!(capability_reason(&outcome, true), None);
            assert_eq!(capability_reason(&outcome, false), Some(key));
        }
    }

    /// R02: a failed capability is shown closed with its reason, and the
    /// others keep their own state.
    #[test]
    fn a_failed_capability_is_shown_closed_with_its_reason() {
        let mut app = App::headless();
        app.settings.connections.text.model = "planner-1".into();
        app.settings.connections.image.model = "painter-2".into();
        let mut checks = CapabilityChecks::new();
        checks.record(
            CheckCapability::Text,
            Outcome::Failed(Failure::Unauthorized),
        );
        checks.record(
            CheckCapability::Image,
            Outcome::Passed {
                text: true,
                tools: false,
                model: Some("painter-2".to_string()),
            },
        );
        app.assistant_capabilities = crate::assistant::capability_panel::CapabilityPanel::with_checks(checks);

        let drawn = capability_texts(&mut app, 320.0);
        let all = drawn.join("\n");
        assert!(all.contains(&tr("conn.cap_state_failed")), "{drawn:?}");
        assert!(all.contains(&tr("conn.cap_state_passed")), "{drawn:?}");
        assert!(all.contains(&tr("conn.cap_err_unauthorized")), "{drawn:?}");
        assert!(all.contains(&tr("conn.cap_again")), "{drawn:?}");
    }

    #[test]
    fn disabled_ai_blocks_new_and_repeated_capability_checks() {
        for language in ["en", "zh-CN"] {
            crate::i18n::with_thread_language(language, check_capability_buttons);
        }
    }

    fn check_capability_buttons() {
        let mut app = App::headless();
        // No session or environment key: a click that reaches start records
        // EmptySecret immediately, without sending a real request.
        app.settings.connections.text.key_ref.clear();
        app.settings.connections.image.key_ref.clear();
        let ctx = crate::theme::ui_context();
        let frame = |app: &mut App, events| {
            let mut output = ctx.run_ui(
                egui::RawInput {
                    events,
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(480.0, 680.0),
                    )),
                    ..Default::default()
                },
                |ui| capability_checks(app, ui, &Default::default()),
            );
            output.textures_delta.clear();
            output.shapes
        };
        for cap in [CheckCapability::Text, CheckCapability::Image] {
            app.settings.connections.text.text = cap == CheckCapability::Text;
            app.settings.connections.image.images = cap == CheckCapability::Image;
            for initial in [Outcome::Unchecked, Outcome::Failed(Failure::Unauthorized)] {
                let mut checks = CapabilityChecks::new();
                checks.record(cap, initial.clone());
                app.assistant_capabilities =
                    crate::assistant::capability_panel::CapabilityPanel::with_checks(checks);
                let label = tr(if initial.unchecked() {
                    "conn.cap_run"
                } else {
                    "conn.cap_again"
                });
                for enabled in [false, true] {
                    app.settings.ai_enabled = enabled;
                    frame(&mut app, vec![]);
                    let pos = frame(&mut app, vec![])
                        .iter()
                        .find_map(|clip| match &clip.shape {
                            egui::Shape::Text(t) if t.galley.text() == label => {
                                Some(t.pos + t.galley.size() * 0.5)
                            }
                            _ => None,
                        })
                        .expect("declared capability button");
                    for pressed in [true, false] {
                        frame(
                            &mut app,
                            vec![
                                egui::Event::PointerMoved(pos),
                                egui::Event::PointerButton {
                                    pos,
                                    button: egui::PointerButton::Primary,
                                    pressed,
                                    modifiers: egui::Modifiers::NONE,
                                },
                            ],
                        );
                    }
                    let expected = if enabled {
                        Outcome::Failed(Failure::Config(ConfigError::EmptySecret))
                    } else {
                        initial.clone()
                    };
                    assert_eq!(app.assistant_capabilities.outcome(cap), &expected);
                    assert!(!app.assistant_capabilities.busy());
                }
            }
        }
    }
}
