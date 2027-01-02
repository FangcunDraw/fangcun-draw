//! The Fangcun Assistant panel: the native home of the assistant's
//! context, instruction box and preview. This first step (A04) gives the
//! panel its place in the docker system and a read-only context bar; the
//! instruction box, the preview and the apply step come with A05 to A10.
//!
//! The panel is switched off as a whole by Options > General >
//! "Fangcun Assistant panel": with the setting off the tab is not listed
//! in Window > Panels, cannot be opened, and the rest of the interface is
//! exactly as it was.

use crate::app::{App, DockerTab};
use crate::assistant::sections::{self, Badge, BadgeState, BadgeTone, SectionId};
use crate::i18n::tr;
use crate::theme::Tokens;
use crate::ui::panel_style;
use crate::ui::panel_components::{BannerVariant, HintBanner, PillStatus, SectionCard, StatusPill, TagChip};
use crate::ui::time_text::DisplayFormat;
use crate::ui::tips::RichTip;
use egui::Ui;

pub(crate) mod comparison;
pub(super) mod diagnosis;
pub(crate) mod escape;
mod history;
mod sessions;
pub(super) mod shortcuts;
mod suggestions;
mod timeline;
mod permission_card;

/// Whether the panel may be opened: the setting is on.
pub fn enabled(app: &App) -> bool {
    app.settings.assistant_panel
}

/// The panel's page.
pub fn assistant(app: &mut App, ui: &mut Ui) {
    // With the setting off nothing is drawn, even if a saved workspace
    // still lists the tab: the panel closes itself in that case.
    if !enabled(app) {
        close(app);
        crate::assistant::panel_input::restore_canvas_focus(
            ui.ctx(),
            egui::Id::new("assistant_instruction_box"),
        );
        return;
    }
    ui.add_space(panel_style::row_gap());
    crate::ui::coach::ensure_started(app);
    let open_connections = hero_card(app, ui);
    // Read badges after the header has collected any pending check result.
    let badges = badge_state(app);
    ui.add_space(panel_style::section_gap());
    crate::assistant::reminder::show(app, ui);
    panel_card(app, ui);
    if app.assistant_panel.is_folded(SectionId::Instruction) && escape::reserved(app, ui.ctx()) {
        escape::folded(app, ui);
    }
    ui.add_space(panel_style::section_gap());
    section(
        app,
        ui,
        SectionId::Instruction,
        &badges,
        true,
        |app, ui| instruction_section(app, ui),
    );
    crate::ui::coach::show_after(app, ui, "instruction");
    ui.add_space(panel_style::section_gap());
    section(
        app,
        ui,
        SectionId::Presets,
        &badges,
        true,
        |app, ui| preset_section(app, ui),
    );
    ui.add_space(panel_style::section_gap());
    let staged = workflows::show(app, ui, badges.ready);
    ui.add_space(panel_style::section_gap());
    command_editor::show(app, ui);
    ui.add_space(panel_style::section_gap());
    section(
        app,
        ui,
        SectionId::Selection,
        &badges,
        true,
        |app, ui| selection_card(app, ui),
    );
    ui.add_space(panel_style::section_gap());
    section(app, ui, SectionId::Guard, &badges, true, |app, ui| {
        guard_section(app, ui)
    });
    ui.add_space(panel_style::section_gap());
    let had_preview = app.assistant_preview.is_some();
    section(app, ui, SectionId::Move, &badges, true, |app, ui| {
        move_form(app, ui)
    });
    let prepared = !had_preview && teaching_preview(app);
    if prepared {
        app.assistant_panel.folded_sections.unfold(SectionId::Preview);
    }
    ui.add_space(panel_style::section_gap());
    if staged {
        ui.scroll_to_cursor(Some(egui::Align::TOP));
        ui.ctx().request_repaint();
    }
    section(
        app,
        ui,
        SectionId::Sequence,
        &badges,
        app.assistant_sequence.is_some(),
        |app, ui| sequence_section(app, ui),
    );
    section(app, ui, SectionId::Preview, &badges, true, |app, ui| {
        preview_section(app, ui)
    });
    // Prepare disappears on confirmation. Hand focus to the stable heading
    // after it has handled this frame's keys, never to Apply or Cancel.
    if prepared {
        if let Some(heading) = ui.ctx().read_response(section_key(SectionId::Preview)) {
            heading.request_focus();
            heading.scroll_to_me(Some(egui::Align::Center));
        }
    }
    crate::ui::coach::show_after(app, ui, "preview");
    ui.add_space(panel_style::section_gap());
    section(app, ui, SectionId::History, &badges, true, |app, ui| {
        history::show(app, ui);
    });
    crate::ui::coach::show_after(app, ui, "history");
    ui.add_space(panel_style::section_gap());
    section(app, ui, SectionId::Proof, &badges, true, |app, ui| {
        proof_section(app, ui)
    });
    ui.add_space(panel_style::section_gap());
    if shortcuts::requested(app, ui) || open_connections {
        hero::open_settings(app, ui);
    }
    section_in(
        app,
        ui,
        SectionId::Connections,
        &badges,
        true,
        false,
        |app, ui| connections_card(app, ui),
    );
    crate::ui::coach::show_after(app, ui, "connections");
    ui.add_space(panel_style::section_gap());
    shortcuts::show(app, ui, &badges);
    ui.add_space(panel_style::section_gap());
    crate::ui::coach::replay_button(app, ui);
}

/// The state every badge of the panel is computed from.
///
/// Every number is read from the live application state: the selection,
/// the edit check, the pending preview, the saved presets, the recent
/// actions and the connection manager. Nothing is remembered here.
fn badge_state(app: &App) -> BadgeState {
    use crate::assistant::guard::{check_app, GuardPolicy};
    use crate::connections::Channel;

    let report = check_app(app, &GuardPolicy::default());
    let (preview_ready, preview_count, preview_stale) = match app.assistant_sequence.as_ref() {
        Some(preview) => (
            preview.is_valid(app),
            preview.target_count(),
            !preview.is_valid(app),
        ),
        None => match app.assistant_preview.as_ref() {
            Some(preview) => (
                preview.is_valid(app),
                if preview.checked { preview.len() } else { 0 },
                !preview.is_valid(app),
            ),
            None => (false, 0, false),
        },
    };
    let mut connections_ready = 0usize;
    let connections_total = Channel::ALL.len();
    for channel in Channel::ALL {
        let conn = app.settings.connections.channel(channel);
        if crate::connections::key_ref_supported(&conn.key_ref) && conn.validate().is_ok() {
            connections_ready += 1;
        }
    }
    BadgeState {
        selected: app.selection.len(),
        blocked: report.blocked_count(),
        ready: report.can_apply(),
        preview_count,
        preview_ready,
        preview_stale,
        needs_clarification: app.assistant_panel.clarification.is_some(),
        presets: crate::assistant::presets::BUILTINS.len() + app.settings.assistant_presets.len(),
        history: crate::assistant::history::recent(app).count(),
        can_save_proof: app.drawing_shown() && !app.doc().pages.is_empty(),
        connections_ready,
        connections_total,
        // Discarded probes still block retries but no longer check this connection.
        connections_busy: app.ai_features_on()
            && (app.assistant_capabilities.running().is_some()
                || app.assistant_capabilities.next_overview().is_some()),
    }
}

// ---- Fangcun Assistant look: rounded cards, chips, badges and banners ----

/// A colour token at partial opacity, for tinted cards and banners that
/// stay readable in every light or dark theme.
fn with_alpha(color: egui::Color32, alpha: u8) -> egui::Color32 {
    egui::Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), alpha)
}

/// The same section surface as the connection manager.
fn card<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    SectionCard::frame()
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui)
        })
        .inner
}

/// The body of a section: the block itself, drawn inside the section's
/// card, below the heading.
///
/// A section is one card: the heading and the block share it, so a
/// folded section keeps the panel's card look.
fn body<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    ui.set_width(ui.available_width());
    add(ui)
}

/// The ink a badge uses: success when all is well, the warning
/// colour when something needs attention and the dim text colour when
/// the badge has nothing to report.
fn badge_ink(tone: BadgeTone) -> egui::Color32 {
    match tone {
        BadgeTone::Good => Tokens::success(),
        BadgeTone::Warn => Tokens::warning(),
        BadgeTone::Idle => Tokens::text_dim(),
    }
}

/// The width the badge's frame adds around its text: the dot, the
/// spacing between it and the text and the frame's own margins.
const BADGE_CHROME: f32 = 9.0 + 5.0 + 7.0 * 2.0;

/// The width of the heading's fixed parts: the accent bar, the chevron
/// and the spacing between them.
const HEADER_CHROME: f32 = 4.0 + 14.0 + 7.0 * 3.0;

/// The badge of a section: a coloured dot and the short value.
///
/// The text is measured first and cut short when the panel is narrow,
/// so the badge never pushes the section's controls out of the panel.
fn badge_chip(ui: &mut Ui, badge: &Badge, room: f32) {
    let ink = badge_ink(badge.tone);
    let font = egui::FontId::proportional(11.5);
    let measured = ui
        .painter()
        .layout_no_wrap(badge.text.clone(), font.clone(), ink)
        .size()
        .x;
    let room = (room - BADGE_CHROME).max(12.0);
    let shown = if measured > room {
        shorten(&badge.text, room, &font, ui)
    } else {
        badge.text.clone()
    };
    let description = badge.description.clone();
    let tone_name = tr(badge.tone.key());
    let status = match badge.tone {
        BadgeTone::Good => PillStatus::Ok,
        BadgeTone::Warn => PillStatus::Warn,
        BadgeTone::Idle => PillStatus::Off,
    };
    StatusPill::show(ui, status, &shown, ink, true)
        .on_hover_text(format!("{tone_name}: {description}"));
}

/// The text of a badge or a title, cut short to fit the room it has.
///
/// The cut keeps an ellipsis, so the reader knows the text continues.
fn shorten(text: &str, room: f32, font: &egui::FontId, ui: &Ui) -> String {
    let mark = "\u{2026}";
    let mark_width = ui
        .painter()
        .layout_no_wrap(mark.to_string(), font.clone(), Tokens::text())
        .size()
        .x;
    if mark_width > room {
        return String::new();
    }
    let mut cut = text.chars().collect::<Vec<_>>();
    while !cut.is_empty() {
        cut.pop();
        let candidate: String = cut.iter().collect::<String>() + mark;
        let width = ui
            .painter()
            .layout_no_wrap(candidate.clone(), font.clone(), Tokens::text())
            .size()
            .x;
        if width <= room {
            return candidate;
        }
    }
    String::new()
}

/// The heading of a collapsible section: the accent bar, the title, the
/// badge and the chevron that folds the section away.
///
/// The width of every part is known before it is drawn: the badge gets
/// what is left after the title and the chevron, and the title gives
/// way first, so a narrow panel shortens the badge and never cuts off
/// the chevron.
fn collapsible_header(ui: &mut Ui, title: &str, badge: &Badge, open: bool) {
    let ink = badge_ink(badge.tone);
    let title_font = crate::theme::bold(13.5);
    let badge_font = egui::FontId::proportional(11.5);
    let width = ui.available_width();
    let title_width = ui
        .painter()
        .layout_no_wrap(title.to_string(), title_font.clone(), Tokens::text())
        .size()
        .x;
    let badge_width = ui
        .painter()
        .layout_no_wrap(badge.text.clone(), badge_font, ink)
        .size()
        .x
        + BADGE_CHROME;
    // The room the badge may use: the panel's width less the bar, the
    // chevron and the title, with the title taking what it needs when
    // there is room for both.
    let free = width - HEADER_CHROME;
    let title_share = title_width.min(free * 0.55);
    let badge_room = (free - title_share).min(badge_width);
    // The title is given its own width, so it cannot push the badge
    // and the chevron out of the panel.
    let title_room = (free - badge_room).max(24.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = panel_style::section_gap();
        SectionCard::title_bar(ui);
        // The title is drawn into a box of its own width and cut to
        // fit, so the badge and the chevron keep their room.
        let title_text = if title_width > title_room {
            shorten(title, title_room, &title_font, ui)
        } else {
            title.to_string()
        };
        ui.add(
            egui::Label::new(egui::RichText::new(title_text).font(title_font).color(Tokens::text()))
                .truncate(),
        );
        badge_chip(ui, badge, badge_room);
        SectionCard::chevron(ui, open, ink);
    });
}

fn section_key(id: SectionId) -> egui::Id {
    egui::Id::new(("assistant_section", id))
}

fn teaching_preview(app: &App) -> bool {
    app.assistant_preview.is_some()
        && matches!(app.move_lesson, Some(crate::assistant::teaching::Lesson::Confirm))
}

/// One collapsible section of the panel: a heading card that carries
/// the section's badge, and the block itself below it.
///
/// The fold state lives in the panel's own state, so a folded section
/// stays folded while the panel is closed and reopened.
fn section(
    app: &mut App,
    ui: &mut Ui,
    id: SectionId,
    badges: &BadgeState,
    visible: bool,
    mut add: impl FnMut(&mut App, &mut Ui),
) {
    section_in(app, ui, id, badges, visible, true, add)
}

/// One collapsible section of the panel, with the block either inside
/// the section's card or below it.
///
/// The connection manager draws cards of its own, so its block goes
/// below the section's card rather than inside it.
fn section_in(
    app: &mut App,
    ui: &mut Ui,
    id: SectionId,
    badges: &BadgeState,
    visible: bool,
    in_card: bool,
    mut add: impl FnMut(&mut App, &mut Ui),
) {
    if !visible {
        return;
    }
    let badge = sections::badge_for(id, badges);
    let open = !app.assistant_panel.is_folded(id);
    let title = id.title();
    let mut toggled = false;
    card(ui, |ui| {
        ui.set_width(ui.available_width());
        let heading = SectionCard::disclosure(ui, section_key(id), &title, open, |ui, expanded| {
            collapsible_header(ui, &title, &badge, expanded);
        });
        if id == SectionId::Preview && teaching_preview(app) {
            escape::remember(app, &heading, id.key());
        }
        toggled = heading.clicked();
        if open && in_card {
            ui.add_space(panel_style::section_gap());
            add(app, ui);
        }
    });
    if toggled {
        if open && id == SectionId::Connections {
            app.assistant_capabilities.cancel_queued();
        }
        app.assistant_panel.toggle_section(id);
        return;
    }
    if open && !in_card {
        add(app, ui);
    }
}

/// A small coloured status dot inside a banner or chip.
fn dot(ui: &mut Ui, color: egui::Color32) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(9.0, 9.0), egui::Sense::hover());
    ui.painter().circle_filled(rect.center(), 3.5, color);
}

/// A rounded inset box for a value, a hint or an empty state.
fn note(ui: &mut Ui, text: impl Into<egui::WidgetText>) {
    egui::Frame::new()
        .fill(Tokens::control_fill())
        .stroke(egui::Stroke::new(1.0, Tokens::border()))
        .corner_radius(8.0)
        .inner_margin(panel_style::card_inset())
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.add(egui::Label::new(text).wrap());
        });
}

/// A timeline or step row: a rounded inset box with a coloured dot and
/// the entry's text.
fn timeline_row(ui: &mut Ui, marker: egui::Color32, text: impl Into<egui::WidgetText>) {
    egui::Frame::new()
        .fill(Tokens::control_fill())
        .corner_radius(8.0)
        .inner_margin(panel_style::row_inset())
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = panel_style::section_gap();
                dot(ui, marker);
                ui.add(egui::Label::new(text).wrap());
            });
        });
}

/// Small dim helper text.
fn hint(ui: &mut Ui, text: &str) {
    ui.add(
        egui::Label::new(
            egui::RichText::new(text)
                .color(Tokens::text_dim())
                .size(11.5),
        )
        .wrap(),
    );
}

/// A full-width primary action: accent tint, accent outline and bold
/// accent text, with the button's usual picture when it has one.
fn primary_button(
    ui: &mut Ui,
    enabled: bool,
    key: &str,
    text: impl Into<String>,
    height: f32,
) -> egui::Response {
    let width = ui.available_width();
    let text = text.into();
    let response = if enabled {
        let label = egui::RichText::new(text)
            .color(crate::theme::link_color())
            .font(crate::theme::bold(13.5));
        let fill = with_alpha(Tokens::accent(), 34);
        let hover = with_alpha(Tokens::accent(), 68);
        let stroke = egui::Stroke::new(1.25, Tokens::accent());
        ui.scope(|ui| {
            let widgets = &mut ui.visuals_mut().widgets;
            let hovered_fill = hover;
            widgets.inactive.weak_bg_fill = fill;
            widgets.inactive.bg_fill = fill;
            widgets.inactive.bg_stroke = stroke;
            widgets.inactive.corner_radius = egui::CornerRadius::same(10);
            widgets.hovered.weak_bg_fill = hovered_fill;
            widgets.hovered.bg_fill = hovered_fill;
            widgets.hovered.bg_stroke = stroke;
            widgets.hovered.corner_radius = egui::CornerRadius::same(10);
            widgets.active.weak_bg_fill = hovered_fill;
            widgets.active.bg_fill = hovered_fill;
            widgets.active.bg_stroke = stroke;
            widgets.active.corner_radius = egui::CornerRadius::same(10);
            ui.add(
                crate::ui::btn_icons::Ib::with_text(key, label)
                    .min_size(egui::vec2(width, height)),
            )
        })
        .inner
    } else {
        let label = egui::RichText::new(text)
            .color(Tokens::text_dim())
            .size(13.0);
        ui.add_enabled(
            false,
            crate::ui::btn_icons::Ib::with_text(key, label).min_size(egui::vec2(width, height)),
        )
    };
    super::keyboard_actions::mark(ui, &response);
    response
}

/// A full-width secondary action in the ordinary button look.
fn secondary_button(
    ui: &mut Ui,
    enabled: bool,
    key: &str,
    text: impl Into<egui::WidgetText>,
    height: f32,
) -> egui::Response {
    let width = ui.available_width();
    let response = ui.add_enabled(
        enabled,
        crate::ui::btn_icons::Ib::with_text(key, text).min_size(egui::vec2(width, height)),
    );
    super::keyboard_actions::mark(ui, &response);
    response
}

mod hero;
mod command_categories;

/// The hero header: the brand icon, the panel's name and tagline, the
/// drawing context as rounded chips, and the edit-readiness badge.
fn hero_card(app: &mut App, ui: &mut Ui) -> bool {
    use crate::assistant::guard::{check_app, GuardPolicy};

    let mut connected_or_busy = false;
    let mut open = false;
    let (title, page_no, selected, locked) = context(app);
    let report = check_app(app, &GuardPolicy::default());
    egui::Frame::new()
        .fill(Tokens::accent())
        .stroke(egui::Stroke::new(
            1.0,
            with_alpha(egui::Color32::WHITE, 64),
        ))
        .corner_radius(12.0)
        .inner_margin(panel_style::hero_inset())
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                let compact = ui.available_width() < 230.0;
                let side = if compact { 28.0 } else { 42.0 };
                ui.spacing_mut().item_spacing.x = if compact { 5.0 } else { 11.0 };
                let (tile, _) =
                    ui.allocate_exact_size(egui::Vec2::splat(side), egui::Sense::hover());
                ui.painter().rect(
                    tile,
                    egui::CornerRadius::same(10),
                    with_alpha(egui::Color32::WHITE, 34),
                    egui::Stroke::new(1.0, with_alpha(egui::Color32::WHITE, 88)),
                    egui::StrokeKind::Inside,
                );
                let icon = crate::ui::brand::icon(ui.ctx());
                crate::ui::brand::paint_icon(ui.painter(), icon.as_ref(), tile.shrink(5.0));
                let text_width = ui.available_width() - ui.spacing().item_spacing.x - 30.0;
                ui.vertical(|ui| {
                    ui.set_width(text_width.max(1.0));
                    ui.spacing_mut().item_spacing.y = panel_style::row_gap();
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(tr("docker.assistant"))
                                .color(egui::Color32::WHITE)
                                .font(crate::theme::bold(if compact { 14.0 } else { 17.0 })),
                        )
                        .truncate(),
                    );
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(tr("assistant.tagline"))
                                .color(crate::ui::brand::TAGLINE)
                                .size(11.0),
                        )
                        .wrap(),
                    );
                });
                open = hero::settings_button(ui);
            });
            ui.add_space(panel_style::section_gap());
            connected_or_busy = hero::summary(app, ui);
            ui.add_space(panel_style::row_gap());
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = egui::Vec2::splat(panel_style::row_gap());
                hero_chip(ui, &tr("assistant.context_file"), &title);
                hero_chip(ui, &tr("assistant.context_page"), &page_no);
                hero_chip(ui, &tr("assistant.context_selected"), &selected);
                hero_chip(ui, &tr("assistant.context_locked"), &locked);
            });
            ui.add_space(panel_style::section_gap());
            let ready = report.can_apply();
            let badge = if ready || !app.selection.is_empty() {
                report.headline()
            } else {
                tr("assistant.status_waiting_selection")
            };
            hero_status(ui, ready, &badge);
        });
    let setup = start_paths::show(app, ui, connected_or_busy);
    open || setup
}

mod start_paths;

/// One rounded chip of the hero: a dim label and its bold value.
fn hero_chip(ui: &mut Ui, label: &str, value: &str) {
    let (size, label_width) = hero::chip_size(ui, label, value);
    ui.allocate_ui_with_layout(size, egui::Layout::top_down(egui::Align::Min), |ui| {
        egui::Frame::new()
            .fill(with_alpha(egui::Color32::WHITE, 30))
            .stroke(egui::Stroke::new(
                1.0,
                with_alpha(egui::Color32::WHITE, 68),
            ))
            .corner_radius(12.0)
            .inner_margin(panel_style::row_inset())
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.x = panel_style::row_gap();
                ui.horizontal(|ui| {
                    ui.add_sized(
                        [label_width, 14.0],
                        egui::Label::new(
                            egui::RichText::new(label)
                                .color(crate::ui::brand::TAGLINE)
                                .size(10.5),
                        )
                        .truncate(),
                    );
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(value)
                                .color(egui::Color32::WHITE)
                                .size(12.0)
                                .strong(),
                        )
                        .truncate(),
                    )
                    .rich_tip(value);
                });
            });
    });
}

/// The hero's edit-readiness badge: panel pill, coloured dot and the
/// guard headline.
fn hero_status(ui: &mut Ui, ready: bool, text: &str) {
    let marker = if ready { Tokens::success() } else { Tokens::warning() };
    egui::Frame::new()
        .fill(Tokens::field())
        .stroke(egui::Stroke::new(1.0, with_alpha(marker, 140)))
        .corner_radius(9.0)
        .inner_margin(panel_style::row_inset())
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = panel_style::section_gap();
                dot(ui, marker);
                ui.add(
                    egui::Label::new(
                        egui::RichText::new(text)
                            .color(marker)
                            .font(crate::theme::bold(11.5)),
                    )
                    .wrap(),
                );
            });
        });
}

/// The offline instruction panel in a card.
fn panel_card(app: &mut App, ui: &mut Ui) {
    card(ui, |ui| crate::assistant::panel::show(app, ui));
}

/// The connections manager in a card.
fn connections_card(app: &mut App, ui: &mut Ui) {
    crate::ui::connections::section(app, ui);
}

mod recent;

/// The instruction box (B08): Enter submits, Shift+Enter adds a line, an
/// input method's Enter only confirms its candidate, Esc closes an open
/// overlay first and only then cancels the pending request, and losing
/// the panel's focus gives the canvas its shortcuts back.
fn instruction_section(app: &mut App, ui: &mut Ui) {
    use crate::assistant::panel_input::{self, BoxAction, BoxContext, PanelStatus};

    let box_id = egui::Id::new("assistant_instruction_box");
    let has_focus_now = ui.memory(|memory| memory.has_focus(box_id));
    let owns_escape = escape::reserved(app, ui.ctx());
    let composing = if has_focus_now {
        ui.input(|input| app.assistant_panel.ime.observe(&input.events))
    } else {
        let was_composing = owns_escape
            && app.assistant_panel.was_focused
            && app.assistant_panel.ime.is_composing();
        app.assistant_panel.ime.reset();
        was_composing
    };
    let overlay_open = app
        .assistant_panel
        .clarification
        .as_ref()
        .is_some_and(|clarification| clarification.overlay_open);
    // A completion only fills the box. Never let the same Enter submit it.
    let suggestions = suggestions::begin(app, ui, box_id, composing, overlay_open);
    // Bind both stop controls to the same id before handling this frame.
    let current_request = panel_input::current_request(app);
    let request_pending = current_request.is_some();
    let preview_open = app.assistant_sequence.is_some() || app.assistant_preview.is_some();
    let context = BoxContext {
        composing,
        overlay_open,
        request_pending,
        preview_open,
    };
    // Esc makes egui surrender the focus before the widgets run, so the
    // box remembers that it had the keyboard in the previous frame.
    let action = if has_focus_now || app.assistant_panel.was_focused || owns_escape {
        panel_input::take_box_action(ui, context, has_focus_now)
    } else {
        BoxAction::None
    };

    body(ui, |ui| {
        recent::show(app, ui, box_id, composing || overlay_open);
        let edit_frame = egui::Frame::new()
            .fill(Tokens::field())
            .stroke(egui::Stroke::new(
                if has_focus_now { 1.5 } else { 1.0 },
                if has_focus_now {
                    Tokens::accent()
                } else {
                    Tokens::control_border()
                },
            ))
            .corner_radius(10.0)
            .inner_margin(panel_style::card_inset());
        let edit = egui::TextEdit::multiline(&mut app.assistant_panel.input)
            .id(box_id)
            .desired_width(f32::INFINITY)
            .desired_rows(3)
            .font(egui::FontId::proportional(14.0))
            .frame(edit_frame)
            // Keep one overflow character so a clipped paste cannot become a
            // valid instruction after losing its final placeholder.
            .char_limit(crate::assistant::variables::MAX_TEMPLATE_LEN + 1)
            .hint_text(tr("assistant.input_hint"));
        let output = edit.show(ui);
        let response = output.response;
        escape::remember(app, &response, "assistant_instruction_box");
        suggestions.show(app, ui, &response, output.cursor_range);
        let has_focus = response.has_focus();
        if app.assistant_panel.was_focused && !has_focus {
            panel_input::restore_canvas_focus(ui.ctx(), box_id);
        }
        app.assistant_panel.was_focused = has_focus;
        let anchor = egui::pos2(response.rect.left(), response.rect.bottom() + 4.0);

        ui.add_space(panel_style::row_gap());
        let mut stop_clicked = false;
        let mut submit_clicked = false;
        let mut cancel_clicked = false;
        panel_input::scope::show(app, ui, composing || overlay_open || request_pending);
        let valid_template = variable_preview(app, ui);
        let can_submit =
            valid_template && !composing && !app.assistant_panel.input.trim().is_empty();
        let submit_key = "assistant.input_submit";
        let cancel_key = "assistant.preview_cancel";
        ui.add_space(panel_style::row_gap());
        if primary_button(ui, can_submit, submit_key, tr(submit_key), 36.0).clicked() {
            submit_clicked = true;
        }
        if request_pending || preview_open || app.assistant_panel.clarification.is_some() {
            ui.add_space(panel_style::row_gap());
            ui.horizontal_wrapped(|ui| {
                if request_pending {
                    stop_clicked = ui
                        .add(
                            crate::ui::btn_icons::Ib::new("docker.stop")
                                .min_size(egui::vec2(0.0, 30.0)),
                        )
                        .clicked();
                }
                if preview_open || app.assistant_panel.clarification.is_some() {
                    if ui
                        .add(
                            crate::ui::btn_icons::Ib::with_text(cancel_key, tr(cancel_key))
                                .min_size(egui::vec2(0.0, 30.0)),
                        )
                        .clicked()
                    {
                        cancel_clicked = true;
                    }
                }
            });
        }

        let status = panel_input::status(app);
        // A previous "applied" notice should not read like a result of this draft.
        let idle = matches!(
            status,
            PanelStatus::Ready { .. } | PanelStatus::Applied { .. }
        );
        if !idle || !app.assistant_panel.input.contains(['{', '}']) {
            ui.add_space(panel_style::row_gap());
            let text = match status {
                PanelStatus::Applied { count } => crate::i18n::trf(
                    "assistant.status_applied",
                    &[("n", &DisplayFormat::current().number(&count.to_string()))],
                ),
                _ => panel_input::status_text(app),
            };
            match status {
                PanelStatus::NeedsClarification | PanelStatus::PreviewStale | PanelStatus::Failed => {
                    let (variant, ink) = if matches!(status, PanelStatus::Failed) {
                        (BannerVariant::Error, Tokens::error())
                    } else {
                        (BannerVariant::Warning, Tokens::warning())
                    };
                    HintBanner::show(
                        ui,
                        variant,
                        ink,
                        egui::RichText::new(text).color(Tokens::text()).size(12.0),
                    );
                }
                PanelStatus::WaitingForApply { .. } | PanelStatus::Applied { .. } => {
                    let ink = if matches!(status, PanelStatus::Applied { .. }) {
                        Tokens::success()
                    } else {
                        Tokens::info()
                    };
                    HintBanner::show(
                        ui,
                        BannerVariant::Info,
                        ink,
                        egui::RichText::new(text).color(ink).size(12.0),
                    );
                }
                _ => {
                    note(
                        ui,
                        egui::RichText::new(text)
                            .color(Tokens::text_dim())
                            .size(12.0),
                    );
                }
            }
        }
        if let Some(notice) = app.assistant_panel.notice {
            if matches!(status, PanelStatus::Failed) {
                diagnosis::local(ui, notice);
            } else if let Some(text) = panel_input::notice_text(notice) {
                ui.add_space(panel_style::row_gap());
                note(
                    ui,
                    egui::RichText::new(text)
                        .color(Tokens::text_dim())
                        .size(11.5),
                );
            }
        }

        let action = if stop_clicked {
            BoxAction::CancelRequest
        } else {
            action
        };
        escape::handle(app, ui.ctx(), current_request, action);
        if action == BoxAction::CancelRequest {
            return;
        }
        if cancel_clicked {
            app.assistant_panel.clarification = None;
            panel_input::cancel_pending(app);
        }
        if can_submit && (submit_clicked || action == BoxAction::Submit) {
            let typed = app.assistant_panel.input.clone();
            let result = crate::assistant::sessions::submit(app);
            if matches!(result, panel_input::SubmitOutcome::Previewed { .. } | panel_input::SubmitOutcome::NeedsClarification) {
                recent::remember(app, &typed);
            }
        }

        sessions::show(app, ui);
        clarification_ui(app, ui, anchor);
        panel_input::queue::show(app, ui, composing || overlay_open);
        timeline::show(app, ui);
    });
}

mod command_editor;
mod workflows;

/// Quick instruction presets (E11, #181): the built-in common
/// instructions, the user's saved presets filtered by category, saving
/// the instruction box as a preset, deleting, and JSON import and
/// export. Choosing a preset only fills the instruction box; submitting
/// it still goes through the preview confirmation.
fn preset_section(app: &mut App, ui: &mut Ui) {
    use crate::assistant::presets::{self, Builtin, Preset, PresetNotice, BUILTINS};
    use crate::ui::btn_icons::Ib;

    let box_id = egui::Id::new("assistant_instruction_box");

    // The name and optional category for saving what the instruction box
    // holds now.
    ui.horizontal_wrapped(|ui| {
        // Keep text undo separate for the draft and each rename target.
        let name_id = egui::Id::new((
            "assistant_preset_name",
            app.assistant_panel.preset_renaming.as_deref(),
        ));
        ui.add(
            egui::TextEdit::singleline(&mut app.assistant_panel.preset_name)
                .id(name_id)
                .desired_width(120.0)
                .char_limit(presets::MAX_NAME_CHARS + 1)
                .hint_text(tr("preset.name_hint")),
        );
        ui.add(
            egui::TextEdit::singleline(&mut app.assistant_panel.preset_category)
                .id(egui::Id::new("assistant_preset_category"))
                .desired_width(96.0)
                .char_limit(presets::MAX_CATEGORY_CHARS + 1)
                .hint_text(tr("preset.category_hint")),
        );
    });
    let save_key = "preset.save";
    let save_clicked = ui
        .add(Ib::with_text(save_key, tr(save_key)))
        .on_hover_text(tr("preset.save_hint"))
        .clicked();
    if app.assistant_panel.preset_renaming.is_some()
        && ui.add(Ib::with_text("dialog.cancel", tr("dialog.cancel"))).clicked()
    {
        app.assistant_panel.end_preset_rename();
        app.assistant_panel.preset_notice = None;
    }

    // The category chips: All, the built-in categories, then the saved
    // ones. A chosen category that no longer exists goes back to All.
    let categories = presets::categories(&app.settings.assistant_presets);
    if app
        .assistant_panel
        .preset_filter
        .as_deref()
        .is_some_and(|chosen| chosen != presets::PINNED && !categories.iter().any(|c| c.as_str() == chosen))
    {
        app.assistant_panel.preset_filter = None;
    }
    let filter = app.assistant_panel.preset_filter.clone();
    command_categories::show(app, ui, &categories, filter.as_deref());

    let mut pending_builtin: Option<Builtin> = None;
    let mut pending_custom: Option<Preset> = None;
    let mut pending_delete: Option<String> = None;
    let mut pending_rename: Option<String> = None;
    let mut pending_pin: Option<String> = None;
    let filter = app.assistant_panel.preset_filter.clone();
    let mut has_builtin = false;
    for builtin in BUILTINS {
        if !presets::builtin_matches(&builtin, filter.as_deref()) {
            continue;
        }
        has_builtin = true;
        ui.horizontal_wrapped(|ui| {
            let name = tr(builtin.name_key);
            if ui
                .add(Ib::with_text(builtin.name_key, name))
                .on_hover_text(builtin.instruction)
                .clicked()
            {
                pending_builtin = Some(builtin);
            }
            ui.label(
                egui::RichText::new(builtin.instruction)
                    .color(Tokens::text_dim())
                    .size(11.0),
            );
        });
    }
    let saved: Vec<Preset> = app
        .settings
        .assistant_presets
        .iter()
        .filter(|preset| preset.validate().is_ok())
        .cloned()
        .collect();
    let mut shown: Vec<Preset> = saved
        .iter()
        .filter(|preset| presets::matches_filter(preset, filter.as_deref()))
        .cloned()
        .collect();
    shown.sort_by_key(|p| !p.pinned);
    let mut import_clicked = saved.is_empty()
        && super::empty_state::EmptyState::Presets.show(ui, true);
    if !saved.is_empty() && shown.is_empty() && !has_builtin {
        hint(ui, &tr("sprayer.no_matches"));
    }
    for preset in &shown {
        ui.horizontal_wrapped(|ui| {
            if ui
                .add(Ib::with_text("preset.item", preset.name.clone()))
                .on_hover_text(preset.instruction.clone())
                .clicked()
            {
                pending_custom = Some(preset.clone());
            }
            ui.label(
                egui::RichText::new(preset.instruction.clone())
                    .color(Tokens::text_dim())
                    .size(11.0),
            );
            if command_categories::actions(ui, preset) {
                pending_pin = Some(preset.name.clone());
            }
            let delete_key = "preset.delete";
            if ui
                .add(Ib::with_text(delete_key, tr(delete_key)).small())
                .clicked()
            {
                pending_delete = Some(preset.name.clone());
            }
            let rename_key = "preset.rename";
            if ui
                .add(Ib::with_text(rename_key, tr(rename_key)).small())
                .on_hover_text(tr("preset.rename_hint"))
                .clicked()
            {
                pending_rename = Some(preset.name.clone());
            }
        });
    }

    let import_key = "preset.import";
    let export_key = "preset.export";
    let mut export_clicked = false;
    ui.horizontal_wrapped(|ui| {
        if !saved.is_empty() && ui
            .add(Ib::with_text(import_key, tr(import_key)))
            .on_hover_text(tr("preset.import_hint"))
            .clicked()
        {
            import_clicked = true;
        }
        if ui
            .add_enabled(!saved.is_empty(), Ib::with_text(export_key, tr(export_key)))
            .on_hover_text(tr("preset.export_hint"))
            .clicked()
        {
            export_clicked = true;
        }
    });

    if pending_builtin.is_some() || pending_custom.is_some() {
        if let Some(builtin) = pending_builtin {
            presets::use_builtin(&builtin, &mut app.assistant_panel);
        }
        if let Some(preset) = pending_custom {
            presets::use_preset(&preset, &mut app.assistant_panel);
        }
        // The instruction section was drawn before the presets. Its heading
        // is already present even when the editor first appears next frame.
        app.assistant_panel
            .folded_sections
            .unfold(SectionId::Instruction);
        ui.memory_mut(|memory| memory.request_focus(box_id));
        if let Some(heading) = ui.ctx().read_response(section_key(SectionId::Instruction)) {
            heading.scroll_to_me(Some(egui::Align::TOP));
        }
        ui.ctx().request_repaint();
    }
    if let Some(name) = pending_pin {
        let _ = presets::toggle_pinned(&mut app.settings.assistant_presets, &name);
        app.save_settings();
    }
    if let Some(name) = pending_delete {
        if let Some(removed) = presets::remove_custom(&mut app.settings.assistant_presets, &name) {
            if app.assistant_panel.preset_renaming.as_deref() == Some(removed.as_str()) {
                app.assistant_panel.end_preset_rename();
            }
            app.assistant_panel.preset_notice = Some(PresetNotice::Deleted { name: removed });
            app.save_settings();
        }
    }
    if let Some(name) = pending_rename {
        // The name goes into the field, so the user can change it and
        // press Save. The preset it belongs to is remembered, so Save
        // renames it instead of adding another one.
        app.assistant_panel.begin_preset_rename(name);
        // The list shows all categories, so the preset stays visible
        // while it is being renamed.
        app.assistant_panel.preset_filter = None;
        app.assistant_panel.preset_notice = None;
    }
    if save_clicked {
        let name = app.assistant_panel.preset_name.clone();
        let category = app.assistant_panel.preset_category.clone();
        let instruction = app.assistant_panel.input.clone();
        match app.assistant_panel.preset_renaming.clone() {
            // A preset that is being renamed keeps its instruction and
            // category; only the name changes.
            Some(from) => {
                let renamed = presets::rename_custom(
                    &mut app.settings.assistant_presets,
                    &from,
                    &name,
                );
                match renamed {
                    Ok(notice) => {
                        app.assistant_panel.end_preset_rename();
                        app.assistant_panel.preset_notice = Some(notice);
                        app.save_settings();
                    }
                    Err(error) => {
                        app.assistant_panel.preset_notice =
                            Some(PresetNotice::Error(error))
                    }
                }
            }
            None => match presets::save_custom(
                &mut app.settings.assistant_presets,
                &name,
                &category,
                &instruction,
            ) {
                Ok(notice) => {
                    app.assistant_panel.preset_notice = Some(notice);
                    // The name and the category are of the preset just
                    // saved, so the fields are empty for the next one and
                    // the saved name does not stay on screen.
                    app.assistant_panel.preset_name.clear();
                    app.assistant_panel.preset_category.clear();
                    app.save_settings();
                }
                Err(error) => {
                    app.assistant_panel.preset_notice = Some(PresetNotice::Error(error))
                }
            },
        }
        // Never hide a newly saved row behind an unrelated category or pin filter.
        if matches!(
            app.assistant_panel.preset_notice.as_ref(),
            Some(PresetNotice::Saved { .. } | PresetNotice::Renamed { .. })
        ) {
            if app.settings.assistant_presets.iter().any(|p| {
                p.name == name.trim()
                    && !presets::matches_filter(p, app.assistant_panel.preset_filter.as_deref())
            }) {
                app.assistant_panel.preset_filter = None;
            }
            ui.ctx().request_repaint();
        }
    }
    if import_clicked {
        let filter_name = format!(
            "{} (*.{})",
            tr("preset.json_filter"),
            presets::FILE_EXTENSION
        );
        crate::files::Dialog::new()
            .add_filter(filter_name, &[presets::FILE_EXTENSION])
            .pick_file(app, |app, path| {
                let incoming = match crate::files::read_to_string(&path) {
                    Ok(text) => match presets::parse_import(text.as_bytes()) {
                        Ok(incoming) => incoming,
                        Err(error) => {
                            app.assistant_panel.preset_notice =
                                Some(PresetNotice::Error(error));
                            return;
                        }
                    },
                    Err(_) => {
                        app.assistant_panel.preset_notice = Some(PresetNotice::ReadFailed);
                        return;
                    }
                };
                match presets::merge_import(&mut app.settings.assistant_presets, &incoming) {
                    Ok((added, replaced)) => {
                        app.assistant_panel.preset_notice =
                            Some(PresetNotice::Imported { added, replaced });
                        app.save_settings();
                    }
                    Err(error) => {
                        app.assistant_panel.preset_notice = Some(PresetNotice::Error(error));
                    }
                }
            });
    }
    if export_clicked {
        match presets::export_json(&saved) {
            Ok(text) => {
                let filter_name = format!(
                    "{} (*.{})",
                    tr("preset.json_filter"),
                    presets::FILE_EXTENSION
                );
                crate::files::Dialog::new()
                    .add_filter(filter_name, &[presets::FILE_EXTENSION])
                    .set_file_name(presets::DEFAULT_FILE_NAME)
                    .save_file(app, move |app, path| {
                        let notice = match crate::files::write(&path, text.as_bytes()) {
                            Ok(()) => PresetNotice::Exported,
                            Err(_) => PresetNotice::WriteFailed,
                        };
                        app.assistant_panel.preset_notice = Some(notice);
                    });
            }
            Err(error) => app.assistant_panel.preset_notice = Some(PresetNotice::Error(error)),
        }
    }
    if let Some(notice) = &app.assistant_panel.preset_notice {
        ui.label(
            egui::RichText::new(notice.text())
                .color(Tokens::text_dim())
                .size(11.0),
        );
    }
}

mod variables_ui;

/// Render only local data. A literal or malformed template stays editable,
/// but neither Enter nor the submit button can build a command from it.
fn variable_preview(app: &mut App, ui: &mut Ui) -> bool {
    use crate::assistant::panel_input::{template_preview, TemplatePreview};
    use crate::assistant::variables::VarError;

    if app.assistant_panel.input.is_empty()
        && app.assistant_sequence.is_none()
        && app.assistant_preview.is_none()
    {
        hint(ui, &tr("assistant.variable_help"));
    }
    variables_ui::show(app, ui);
    let (key, value, ready) = match template_preview(app) {
        TemplatePreview::Plain => return true,
        TemplatePreview::Resolved(text) => ("assistant.variable_result", Some(text), true),
        TemplatePreview::Literal(text) => ("assistant.variable_literal", Some(text), false),
        TemplatePreview::Invalid(error) => {
            let key = match error {
                VarError::UnknownVariable(_) => "assistant.variable_unknown",
                VarError::InvalidDistance => "assistant.variable_distance",
                VarError::TemplateTooLong | VarError::OutputTooLong => "assistant.variable_long",
                VarError::UnclosedBrace | VarError::UnexpectedClose | VarError::EmptyName => {
                    "assistant.variable_syntax"
                }
            };
            (key, None, false)
        }
    };
    if ready {
        note(
            ui,
            egui::RichText::new(tr(key))
                .color(Tokens::text_dim())
                .size(11.5),
        );
    } else {
        HintBanner::show(
            ui,
            BannerVariant::Warning,
            Tokens::warning(),
            egui::RichText::new(tr(key)).color(Tokens::text()).size(12.0),
        );
    }
    if let Some(value) = value {
        ui.add_space(panel_style::row_gap());
        note(ui, egui::RichText::new(value).color(Tokens::text()).size(12.5));
    }
    ready
}

/// The clarification overlay (B08): "放大"/"缩小" asks whether the font
/// size or the object size is meant and keeps the original untouched
/// until a choice is made. Esc closes the overlay first; the question
/// stays with a button to reopen the options.
fn clarification_ui(app: &mut App, ui: &mut Ui, anchor: egui::Pos2) {
    use crate::assistant::panel_input::{self, ClarifyChoice};
    use crate::ui::btn_icons::Ib;

    let Some(clarification) = app.assistant_panel.clarification.clone() else {
        return;
    };
    let question = crate::i18n::trf(
        "assistant.clarify_scale_question",
        &[("text", &clarification.text)],
    );
    let box_id = egui::Id::new("assistant_instruction_box");
    let mut chosen: Option<ClarifyChoice> = None;
    let mut reopen = false;
    let mut cancel = false;
    if clarification.overlay_open {
        egui::Area::new(egui::Id::new("assistant_clarify_overlay"))
            .order(egui::Order::Foreground)
            .fixed_pos(anchor)
            .show(ui.ctx(), |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    ui.set_max_width(300.0);
                    ui.label(egui::RichText::new(question.clone()).size(12.0));
                    ui.horizontal_wrapped(|ui| {
                        for choice in ClarifyChoice::ALL {
                            let key = match choice {
                                ClarifyChoice::FontSize => {
                                    clarification.direction.font_choice_key()
                                }
                                ClarifyChoice::ObjectSize => "assistant.clarify_object_size",
                            };
                            if ui.add(Ib::new(key)).clicked() {
                                chosen = Some(choice);
                            }
                        }
                        if ui.add(Ib::new("assistant.clarify_cancel")).clicked() {
                            cancel = true;
                        }
                    });
                });
            });
    } else {
        ui.add_space(panel_style::row_gap());
        HintBanner::show(
            ui,
            BannerVariant::Info,
            Tokens::info(),
            egui::RichText::new(question)
                .color(Tokens::info())
                .size(11.5),
        );
        ui.add_space(panel_style::row_gap());
        ui.horizontal_wrapped(|ui| {
            if ui
                .add(
                    Ib::new("assistant.clarify_reopen").min_size(egui::vec2(0.0, 30.0)),
                )
                .clicked()
            {
                reopen = true;
            }
            if ui
                .add(
                    Ib::new("assistant.clarify_cancel").min_size(egui::vec2(0.0, 30.0)),
                )
                .clicked()
            {
                cancel = true;
            }
        });
    }
    if reopen {
        if let Some(clarification) = app.assistant_panel.clarification.as_mut() {
            clarification.overlay_open = true;
        }
    }
    if cancel {
        app.assistant_panel.clarification = None;
        app.assistant_panel.input.clear();
        panel_input::restore_canvas_focus(ui.ctx(), box_id);
    }
    if let Some(choice) = chosen {
        let _ = panel_input::choose(app, choice);
        panel_input::restore_canvas_focus(ui.ctx(), box_id);
    }
}

/// The instruction preview (B06/B08): each step's difference, the
/// before/after boxes and Apply / Cancel. The original stays untouched
/// until Apply; a stale preview disables Apply and keeps the input.
fn sequence_section(app: &mut App, ui: &mut Ui) {
    if app.assistant_sequence.is_some() {
        body(ui, |ui| comparison::show(app, ui));
    }
}

/// The list of the selected objects, each with its kind and its size,
/// read from a snapshot of the selection (A05), with the button that
/// brings the selection into view. An empty selection is an empty-state
/// card of its own.
fn selection_card(app: &mut App, ui: &mut Ui) {
    let snapshot = crate::assistant::snapshot::SelectionSnapshot::take(app);
    let empty_text = tr("assistant.nothing_selected");
    let locate_key = "assistant.locate_selection";
    body(ui, |ui| {
        permission_card::show(app, ui);
        if snapshot.is_empty() {
            note(
                ui,
                egui::RichText::new(empty_text)
                    .color(Tokens::text_dim())
                    .size(12.0),
            );
        } else {
            egui::Frame::new()
                .fill(Tokens::control_fill())
                .stroke(egui::Stroke::new(1.0, Tokens::border()))
                .corner_radius(8.0)
                .inner_margin(panel_style::card_inset())
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    egui::Grid::new("assistant_objects")
                        .num_columns(3)
                        .spacing([10.0, 4.0])
                        .show(ui, |ui| {
                            for object in &snapshot.objects {
                                ui.label(egui::RichText::new(tr(object.kind.name())).size(12.0));
                                ui.label(
                                    egui::RichText::new(format_size(object.bounds)).size(12.0),
                                );
                                ui.label(
                                    egui::RichText::new(if object.locked {
                                        tr("assistant.locked").to_string()
                                    } else {
                                        String::new()
                                    })
                                    .size(12.0)
                                    .color(Tokens::text_dim()),
                                );
                                ui.end_row();
                            }
                        });
                });
        }
        ui.add_space(panel_style::section_gap());
        let width = ui.available_width();
        let enabled = !app.selection.is_empty();
        let locate = ui.add_enabled(
            enabled,
            crate::ui::btn_icons::Ib::with_text(locate_key, tr(locate_key))
                .min_size(egui::vec2(width, 32.0)),
        );
        super::keyboard_actions::mark(ui, &locate);
        if locate.clicked() {
            app.zoom_to_selection();
        }
    });
}

/// The target guard (A06): why the selection cannot be edited yet, or
/// that every selected object can be edited. Never widens an empty
/// selection to the page and never hides blocked objects.
fn guard_section(app: &App, ui: &mut Ui) {
    use crate::assistant::guard::{check_app, GuardPolicy};

    let report = check_app(app, &GuardPolicy::default());
    let ready = report.can_apply();
    body(ui, |ui| {
        let warn = Tokens::warning();
        if ready {
            HintBanner::show(
                ui,
                BannerVariant::Info,
                Tokens::success(),
                egui::RichText::new(report.headline())
                    .color(Tokens::success())
                    .size(12.0),
            );
        } else {
            HintBanner::show(
                ui,
                BannerVariant::Warning,
                warn,
                egui::RichText::new(report.headline())
                    .color(Tokens::text())
                    .size(12.0),
            );
        }
        let with_issues: Vec<_> = report
            .objects
            .iter()
            .filter(|o| !o.issues.is_empty())
            .collect();
        if !with_issues.is_empty() {
            ui.add_space(panel_style::row_gap());
        }
        for object in with_issues.iter().take(8) {
            let messages: Vec<String> = object.issues.iter().map(|i| i.message()).collect();
            let text = format!("{}: {}", object.label(), messages.join("; "));
            egui::Frame::new()
                .fill(with_alpha(warn, 22))
                .stroke(egui::Stroke::new(1.0, with_alpha(warn, 84)))
                .corner_radius(8.0)
                .inner_margin(panel_style::row_inset())
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = panel_style::section_gap();
                        dot(ui, warn);
                        ui.add(
                            egui::Label::new(
                                egui::RichText::new(text.as_str())
                                    .size(12.0)
                                    .color(Tokens::text()),
                            )
                            .wrap(),
                        );
                    });
                });
            ui.add_space(panel_style::row_gap());
        }
        if with_issues.len() > 8 {
            let more = (with_issues.len() - 8).to_string();
            ui.add_space(panel_style::row_gap());
            hint(
                ui,
                &crate::i18n::trf("assistant.guard_more", &[("n", &more)]),
            );
        }
    });
}

fn move_done_text(display: DisplayFormat, dir: &str, distance: f64, moved: usize) -> String {
    let mm = display.number(&format!("{distance:.2}"));
    let n = display.number(&moved.to_string());
    crate::i18n::trf("assistant.move_done", &[("dir", dir), ("mm", &mm), ("n", &n)])
}

/// The exact move form (A07): a local form that moves the selected
/// objects by a typed distance in mm in one of four directions, through
/// `App::nudge` and one undo step. Negative distances reverse the
/// direction; the target guard (A06) decides whether Move is enabled.
fn move_form(app: &mut App, ui: &mut Ui) {
    use crate::assistant::guard::{check_app, GuardPolicy};
    use crate::assistant::movement::{apply, displacement, parse_distance, MoveDirection};

    body(ui, |ui| {
        let mut input_changed = false;
        egui::Frame::new()
            .fill(Tokens::control_fill())
            .stroke(egui::Stroke::new(1.0, Tokens::border()))
            .corner_radius(10.0)
            .inner_margin(panel_style::compact_inset())
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = egui::Vec2::splat(panel_style::row_gap());
                    for direction in MoveDirection::ALL {
                        let selected = app.assistant_move.direction == direction;
                        if ui
                            .add(
                                egui::Button::selectable(
                                    selected,
                                    egui::RichText::new(tr(direction.name_key())).size(12.5),
                                )
                                .min_size(egui::vec2(0.0, 28.0))
                                .corner_radius(8.0),
                            )
                            .clicked()
                        {
                            app.assistant_move.direction = direction;
                            input_changed = true;
                        }
                    }
                });
            });
        ui.add_space(panel_style::section_gap());
        ui.horizontal(|ui| {
            ui.label(
                egui::RichText::new(tr("assistant.move_distance"))
                    .color(Tokens::text_dim())
                    .size(12.0),
            );
            let field = egui::Frame::new()
                .fill(Tokens::field())
                .stroke(egui::Stroke::new(1.0, Tokens::control_border()))
                .corner_radius(8.0)
                .inner_margin(panel_style::row_inset());
            let distance = ui.add(
                egui::TextEdit::singleline(&mut app.assistant_move.distance_text)
                    .desired_width(76.0)
                    .font(egui::FontId::proportional(14.0))
                    .frame(field)
                    .hint_text("3.00"),
            );
            escape::remember(app, &distance, "assistant.move_distance");
            if distance.changed() {
                input_changed = true;
            }
            ui.label(
                egui::RichText::new("mm")
                    .color(Tokens::text_dim())
                    .size(12.0),
            );
        });
        if input_changed {
            crate::assistant::teaching::exit(app);
            crate::assistant::preview::cancel(app);
        }

        let parsed = parse_distance(&app.assistant_move.distance_text);
        let display = DisplayFormat::current();
        let report = check_app(app, &GuardPolicy::default());
        let direction = app.assistant_move.direction;
        ui.add_space(panel_style::row_gap());
        match parsed {
            Ok(distance) => {
                let (dx, dy) = displacement(direction, distance);
                let dx_text = display.number(&format!("{dx:+.2}"));
                let dy_text = display.number(&format!("{dy:+.2}"));
                let offsets = crate::i18n::trf(
                    "assistant.move_offsets",
                    &[("dx", &dx_text), ("dy", &dy_text)],
                );
                note(
                    ui,
                    egui::RichText::new(offsets)
                        .color(Tokens::text())
                        .size(12.0),
                );
            }
            Err(error) if !app.assistant_move.distance_text.trim().is_empty() => {
                HintBanner::show(
                    ui,
                    BannerVariant::Error,
                    Tokens::error(),
                    egui::RichText::new(tr(error.key()))
                        .color(Tokens::text())
                        .size(12.0),
                );
            }
            Err(_) => {
                hint(ui, &tr("assistant.move_hint"));
            }
        }

        // A direct move or another preview would discard the pending checklist.
        let ready = app.assistant_sequence.is_none() && parsed.is_ok() && report.can_apply();
        if crate::assistant::teaching::show(app, ui, ready) {
            return;
        }
        ui.add_space(panel_style::section_gap());
        let apply_key = "assistant.move_apply";
        let preview_key = "assistant.preview_btn";
        if primary_button(ui, ready, apply_key, tr(apply_key), 36.0).clicked() {
            if let Ok(distance) = parsed {
                if let Some(moved) = apply(app, direction, distance) {
                    let dir = tr(direction.name_key());
                    app.status = move_done_text(display, &dir, distance, moved);
                    crate::assistant::preview::cancel(app);
                    crate::assistant::panel_input::remember_move_applied(
                        app, direction, distance, moved,
                    );
                }
            }
        }
        ui.add_space(panel_style::row_gap());
        let preview = secondary_button(ui, ready, preview_key, tr(preview_key), 32.0);
        escape::remember(app, &preview, preview_key);
        if preview.clicked() {
            if let Ok(distance) = parsed {
                let built = crate::assistant::preview::build(app, direction, distance);
                app.assistant_preview = built.ok();
                crate::assistant::panel_input::remember_move_preview(app);
                if app.assistant_preview.is_some() {
                    // Pointer activation need not give the button keyboard focus.
                    preview.request_focus();
                }
            }
        }
    });
}

/// The precise move has one configurable step and uses the same card.
fn preview_section(app: &mut App, ui: &mut Ui) {
    body(ui, |ui| {
        if app.assistant_preview.is_some() && app.assistant_sequence.is_none() {
            comparison::show(app, ui);
        } else {
            note(
                ui,
                egui::RichText::new(tr("assistant.preview_hint"))
                    .color(Tokens::text_dim())
                    .size(11.5),
            );
        }
    });
}

/// The proof copy section (B09): save the current page as a PDF at a new
/// path. The drawing's own file is never written to; its SHA-256 is
/// shown unchanged after the proof is saved.
fn proof_section(app: &mut App, ui: &mut Ui) {
    use crate::assistant::proof;

    let hint_text = tr("assistant.proof_hint");
    body(ui, |ui| {
        hint(ui, &hint_text);
        ui.add_space(panel_style::section_gap());
        let ready = app.drawing_shown() && !app.doc().pages.is_empty();
        let button_key = "assistant.proof_button";
        if primary_button(ui, ready, button_key, tr(button_key), 34.0).clicked() {
            let dir = app.settings.last_export_dir.clone().or_else(|| {
                app.file
                    .as_deref()
                    .and_then(|p| p.parent())
                    .map(|p| p.to_path_buf())
            });
            let name = proof::suggested_name(app, dir.as_deref());
            let mut dialog = crate::files::Dialog::new()
                .set_title(tr("assistant.proof_dialog_title"))
                .add_filter("PDF", &["pdf"])
                .set_file_name(name);
            if let Some(dir) = dir {
                dialog = dialog.set_directory(dir);
            }
            dialog.save_file(app, move |app, path| {
                let outcome = match proof::save_proof(app, &path) {
                    Ok(saved) => {
                        app.status = proof::saved_message(&saved);
                        proof::ProofOutcome::Saved(saved)
                    }
                    Err(error) => {
                        app.status = error.message();
                        proof::ProofOutcome::Failed(error)
                    }
                };
                app.assistant_proof = Some(outcome);
            });
        }
        let Some(outcome) = app.assistant_proof.as_ref() else {
            return;
        };
        ui.add_space(panel_style::section_gap());
        match outcome {
            proof::ProofOutcome::Saved(saved) => {
                HintBanner::show(
                    ui,
                    BannerVariant::Info,
                    Tokens::success(),
                    egui::RichText::new(proof::saved_message(saved))
                        .color(Tokens::success())
                        .size(12.0),
                );
                if let Some(note_text) = saved.original_note() {
                    ui.add_space(panel_style::row_gap());
                    if saved.original_unchanged() {
                        note(
                            ui,
                            egui::RichText::new(note_text)
                                .color(Tokens::text_dim())
                                .size(11.0),
                        );
                    } else {
                        HintBanner::show(
                            ui,
                            BannerVariant::Warning,
                            Tokens::warning(),
                            egui::RichText::new(note_text)
                                .color(Tokens::text())
                                .size(11.5),
                        );
                    }
                }
            }
            proof::ProofOutcome::Failed(error) => {
                HintBanner::show(
                    ui,
                    BannerVariant::Error,
                    Tokens::error(),
                    egui::RichText::new(error.message())
                        .color(Tokens::text())
                        .size(12.0),
                );
            }
        }
    });
}

/// A box in mm, as the interface writes it: two decimals.
fn format_size(bounds: tracedraw_core::geometry::Rect) -> String {
    format!(
        "{:.2} × {:.2} mm",
        bounds.x1 - bounds.x0,
        bounds.y1 - bounds.y0
    )
}

/// What the context bar shows: the drawing's title, the page number as
/// text, the number of selected objects and the number of locked ones.
fn context(app: &App) -> (String, String, String, String) {
    let title = app.document_tab_title(app.active_doc);
    let page = (app.page_index() + 1).to_string();
    let mut count = 0usize;
    let mut locked = 0usize;
    for id in &app.selection {
        if let Ok((_, shape)) = app.doc().shape(*id) {
            count += 1;
            if shape.locked {
                locked += 1;
            }
        }
    }
    (title, page, count.to_string(), locked.to_string())
}

/// Take the panel out of every docker column and floating window.
pub fn close(app: &mut App) {
    app.close_docker(DockerTab::Assistant);
}

/// Window > Panels lists the tab only while the setting is on.
pub fn listed(app: &App) -> bool {
    enabled(app)
}

/// The Options > General checkbox. Turning the panel off takes it out of
/// the layout at once, so the rest of the interface is as it was.
pub fn option(app: &mut App, ui: &mut Ui) {
    let mut on = app.settings.assistant_panel;
    let changed = ui
        .checkbox(&mut on, tr("options.assistant_panel"))
        .rich_tip(crate::ui::tips::keyed("options.assistant_panel"))
        .changed();
    if changed {
        app.settings.assistant_panel = on;
        if !on {
            close(app);
        } else if app.docker_place(DockerTab::Assistant).is_none() {
            // Switched back on: the panel comes back into sight at once.
            app.open_docker(DockerTab::Assistant);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_panel_is_listed_only_while_the_setting_is_on() {
        let mut app = App::headless();
        app.settings.assistant_panel = true;
        assert!(listed(&app));
        app.settings.assistant_panel = false;
        assert!(!listed(&app));
        assert!(!enabled(&app));
    }
}

#[cfg(test)]
mod open_tests {
    use super::*;
    use crate::app::DockerTab;

    /// The panel opens and closes like any other, and turning the
    /// setting off takes it out of the layout (A04).
    #[test]
    fn the_panel_opens_and_closes_and_leaves_the_setting_off() {
        let mut app = App::headless();
        app.settings.assistant_panel = true;
        app.open_docker(DockerTab::Assistant);
        assert!(
            app.docker_open(DockerTab::Assistant),
            "the panel should open"
        );
        app.close_docker(DockerTab::Assistant);
        assert!(
            !app.docker_open(DockerTab::Assistant),
            "the panel should close"
        );
    }

    /// The setting off keeps the panel out of the layout, whatever a
    /// saved workspace says.
    #[test]
    fn the_setting_off_keeps_the_panel_out_of_a_saved_layout() {
        let mut app = App::headless();
        app.settings.assistant_panel = false;
        let setup = crate::settings::DockerSetup {
            open: vec!["docker.assistant".to_string()],
            front: "docker.assistant".to_string(),
            ..Default::default()
        };
        app.set_docker_setup(&setup);
        assert!(
            !app.docker_open(DockerTab::Assistant),
            "the panel must not open while its setting is off"
        );
    }
}

#[cfg(test)]
mod render_tests {
    use super::*;
    use crate::app::App;
    use tracedraw_core::geometry::Rect;
    use tracedraw_core::ShapeKind;

    /// Every text the panel draws, in a panel `width` wide.
    fn texts(app: &mut App, width: f32) -> Vec<String> {
        texts_in(app, width, &crate::theme::ui_context())
    }

    fn texts_in(app: &mut App, width: f32, ctx: &egui::Context) -> Vec<String> {
        section_texts(app, width, ctx, assistant)
    }

    fn section_texts(
        app: &mut App,
        width: f32,
        ctx: &egui::Context,
        draw: fn(&mut App, &mut Ui),
    ) -> Vec<String> {
        let mut found = Vec::new();
        // Measure the full layout on the settling frame. The panel scrolls in
        // the app, but this helper collects painted text without scrolling.
        let mut height = 2000.0_f32;
        for _ in 0..2 {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(width, height),
                )),
                ..Default::default()
            };
            let mut out = ctx.run_ui(input, |ui| {
                draw(app, ui);
                height = height.max((ui.min_rect().bottom() + ui.spacing().item_spacing.y).ceil());
            });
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
    fn section_texts_reaches_controls_below_the_initial_viewport() {
        let mut app = App::headless();
        let ctx = crate::theme::ui_context();
        let drawn = section_texts(&mut app, 320.0, &ctx, |_, ui| {
            ui.add_space(2400.0);
            ui.label(tr("assistant.preview_cancel"));
        });
        assert!(drawn.iter().any(|t| *t == tr("assistant.preview_cancel")));
    }

    #[test]
    fn stop_is_visible_only_for_a_pending_request() {
        let mut app = App::headless();
        let stop = tr("docker.stop");
        assert!(!texts(&mut app, 320.0).contains(&stop));
        let ctx = crate::assistant::protocol::PlanContext::take(&app, "panel");
        let id = app.assistant_requests.begin(&ctx, app.engine.instance());
        assert!(texts(&mut app, 320.0).contains(&stop));
        assert!(app.assistant_requests.cancel(id));
        assert!(!texts(&mut app, 320.0).contains(&stop));
    }

    /// With nothing chosen the panel says so (A05).
    #[test]
    fn the_panel_says_when_nothing_is_selected() {
        let mut app = App::headless();
        let drawn = texts(&mut app, 320.0);
        assert!(
            drawn.iter().any(|t| *t == tr("assistant.nothing_selected")),
            "{drawn:?}"
        );
    }

    /// With a rectangle chosen the panel names it and gives its size.
    #[test]
    fn the_panel_lists_the_selected_objects() {
        let mut app = App::headless();
        let id = app
            .new_shape(ShapeKind::Rect {
                rect: Rect::new(10.0, 10.0, 40.0, 30.0),
                radius: 0.0,
                corners: None,
            })
            .expect("a shape");
        app.select(vec![id]);
        let drawn = texts(&mut app, 320.0);
        assert!(drawn.iter().any(|t| *t == tr("assistant.locate_selection")));
        assert!(
            drawn.iter().any(|t| *t == tr("assistant.kind_rectangle")),
            "{drawn:?}"
        );
        assert!(
            drawn
                .iter()
                .any(|t| t.contains("30.00") && t.contains("20.00")),
            "{drawn:?}"
        );
    }

    #[test]
    fn u06_drag_warns_only_after_release_and_undo_clears_it() {
        use crate::app::Drag;
        use tracedraw_core::geometry::{Point, Vec2};
        let mut app = App::headless();
        app.settings.assistant_panel = true;
        let rect = Rect::new(10.0, 10.0, 40.0, 30.0);
        let id = app
            .new_shape(ShapeKind::Rect {
                rect,
                radius: 0.0,
                corners: None,
            })
            .expect("rectangle");
        app.select(vec![id]);
        let key = tr("preflight.check.off_page");
        for _ in 0..2 {
            app.drag = Drag::Move {
                start: Point::new(20.0, 20.0),
                last: Point::new(8.0, 20.0),
                total: Vec2::new(-12.0, 0.0),
                start_bounds: app.selection_bounds().expect("selected rectangle"),
                source: None,
                start_geometry: None,
            };
            assert!(!texts(&mut app, 360.0).contains(&key));
            app.end_drag();
            assert!(texts(&mut app, 360.0).contains(&key));
            app.undo();
            assert!(!texts(&mut app, 360.0).contains(&key));
        }
    }

    #[test]
    fn a05_cloud_switch_keeps_panel_context_and_selection_isolated() {
        let mut app = App::headless();
        let rectangle = app
            .new_shape(ShapeKind::Rect {
                rect: Rect::new(10.0, 10.0, 40.0, 30.0),
                radius: 0.0,
                corners: None,
            })
            .expect("document A rectangle");
        app.select(vec![rectangle]);
        let title_a = app.document_tab_title(app.active_doc);

        app.new_document();
        app.add_page();
        app.goto_page(1);
        let ellipse = app
            .new_shape(ShapeKind::Ellipse {
                rect: Rect::new(11.0, 12.0, 41.0, 22.0),
                arc: None,
            })
            .expect("document B ellipse");
        let second_rectangle = app
            .new_shape(ShapeKind::Rect {
                rect: Rect::new(50.0, 60.0, 70.0, 100.0),
                radius: 0.0,
                corners: None,
            })
            .expect("document B rectangle");
        app.select(vec![ellipse, second_rectangle]);
        app.run(tracedraw_core::Command::SetLocked {
            shapes: vec![ellipse],
            locked: true,
        });
        let title_b = app.document_tab_title(app.active_doc);

        let assert_context = |drawn: &[String], key: &str, expected: &str| {
            let label = tr(key);
            let index = drawn
                .iter()
                .position(|text| text == &label)
                .unwrap_or_else(|| panic!("missing {label} in {drawn:?}"));
            assert_eq!(
                drawn.get(index + 1).map(String::as_str),
                Some(expected),
                "{drawn:?}"
            );
        };

        let ctx = crate::theme::ui_context();
        let b = crate::assistant::snapshot::SelectionSnapshot::take(&app);
        for _ in 0..3 {
            app.switch_document(0);
            assert_eq!(b.stale_reason(&app), "assistant.stale_other_drawing");
            let a = texts_in(&mut app, 320.0, &ctx);
            assert_context(&a, "assistant.context_selected", "1");
            assert!(a.iter().any(|text| text == "30.00 × 20.00 mm"));
            assert!(!a.iter().any(|text| text == &tr("assistant.locked")));
            app.select(Vec::new());
            let snapshot = crate::assistant::snapshot::SelectionSnapshot::take(&app);
            assert!(snapshot.is_empty(), "{snapshot:?}");
            let drawn = texts_in(&mut app, 320.0, &ctx);
            assert_context(&drawn, "assistant.context_file", &title_a);
            assert_context(&drawn, "assistant.context_page", "1");
            assert_context(&drawn, "assistant.context_selected", "0");
            assert_context(&drawn, "assistant.context_locked", "0");
            assert!(drawn
                .iter()
                .any(|text| text == &tr("assistant.nothing_selected")));
            assert!(
                !drawn.iter().any(|text| {
                    text == &tr("assistant.kind_rectangle")
                        || text == &tr("assistant.kind_ellipse")
                        || text.contains("30.00 × 20.00 mm")
                        || text.contains("30.00 × 10.00 mm")
                        || text.contains("20.00 × 40.00 mm")
                }),
                "{drawn:?}"
            );

            app.select(vec![rectangle]);
            app.switch_document(1);
            let snapshot = crate::assistant::snapshot::SelectionSnapshot::take(&app);
            assert_eq!(snapshot.objects.len(), 2, "{snapshot:?}");
            assert_eq!(snapshot.objects[0].id, ellipse);
            assert_eq!(
                snapshot.objects[0].kind,
                crate::assistant::snapshot::ObjectKind::Ellipse
            );
            assert_eq!(
                snapshot.objects[0].bounds,
                Rect::new(11.0, 12.0, 41.0, 22.0)
            );
            assert!(snapshot.objects[0].locked);
            assert_eq!(snapshot.objects[1].id, second_rectangle);
            assert_eq!(
                snapshot.objects[1].kind,
                crate::assistant::snapshot::ObjectKind::Rectangle
            );
            assert_eq!(
                snapshot.objects[1].bounds,
                Rect::new(50.0, 60.0, 70.0, 100.0)
            );
            assert!(!snapshot.objects[1].locked);
            let drawn = texts_in(&mut app, 320.0, &ctx);
            assert_context(&drawn, "assistant.context_file", &title_b);
            assert_context(&drawn, "assistant.context_page", "2");
            assert_context(&drawn, "assistant.context_selected", "2");
            assert_context(&drawn, "assistant.context_locked", "1");
            assert!(drawn
                .iter()
                .any(|text| text == &tr("assistant.kind_ellipse")));
            assert!(drawn
                .iter()
                .any(|text| text == &tr("assistant.kind_rectangle")));
            assert!(drawn.iter().any(|text| text == "30.00 × 10.00 mm"));
            assert!(drawn.iter().any(|text| text == "20.00 × 40.00 mm"));
            assert!(drawn.iter().any(|text| text == &tr("assistant.locked")));
        }
    }

    /// The guard section explains an empty selection without suggesting
    /// or applying to the whole page (A06).
    #[test]
    fn the_guard_section_explains_an_empty_selection() {
        let mut app = App::headless();
        // The edit check starts folded: unfold it so the block is drawn.
        app.assistant_panel
            .folded_sections
            .unfold(SectionId::Guard);
        let drawn = texts(&mut app, 320.0);
        assert!(
            drawn
                .iter()
                .any(|t| *t == tr("assistant.guard_empty_selection")),
            "{drawn:?}"
        );
    }

    /// A clean selection is confirmed ready by the guard section (A06).
    #[test]
    fn the_guard_section_confirms_a_clean_selection() {
        let mut app = App::headless();
        // The edit check starts folded: unfold it so the block is drawn.
        app.assistant_panel
            .folded_sections
            .unfold(SectionId::Guard);
        let id = app
            .new_shape(ShapeKind::Rect {
                rect: Rect::new(10.0, 10.0, 40.0, 30.0),
                radius: 0.0,
                corners: None,
            })
            .expect("a shape");
        app.select(vec![id]);
        let drawn = texts(&mut app, 320.0);
        let ready = crate::i18n::trf("assistant.guard_ready_count", &[("n", "1")]);
        assert!(drawn.iter().any(|t| *t == ready), "{drawn:?}");
    }

    /// An object locked after being selected is named with its specific
    /// lock reason rather than a generic permission error (A06).
    #[test]
    fn the_guard_section_gives_the_lock_reason_for_a_locked_object() {
        let mut app = App::headless();
        // The edit check starts folded: unfold it so the block is drawn.
        app.assistant_panel
            .folded_sections
            .unfold(SectionId::Guard);
        let id = app
            .new_shape(ShapeKind::Rect {
                rect: Rect::new(10.0, 10.0, 40.0, 30.0),
                radius: 0.0,
                corners: None,
            })
            .expect("a shape");
        app.select(vec![id]);
        app.run(tracedraw_core::Command::SetLocked {
            shapes: vec![id],
            locked: true,
        });
        let drawn = texts(&mut app, 320.0);
        let reason = tr("assistant.guard_object_locked");
        assert!(
            drawn.iter().any(|t| t.contains(&reason)),
            "missing {reason} in {drawn:?}"
        );
    }

    #[test]
    fn move_messages_follow_the_display_language_without_rewriting_the_input() {
        use crate::assistant::{movement::MoveDirection, panel_input::Notice};
        let mut app = App::headless();
        let ctx = crate::theme::ui_context();
        app.assistant_move.direction = MoveDirection::Right;
        app.assistant_move.distance_text = "1234.5".into();
        app.assistant_panel.notice = Some(Notice::Applied { count: 4321 });
        let revision = app.engine.revision();
        for (language, distance, count) in [
            ("en", "1,234.50", "4,321"),
            ("de", "1.234,50", "4.321"),
            ("zh-CN", "1,234.50", "4,321"),
            ("ja", "1,234.50", "4,321"),
            ("ko", "1,234.50", "4,321"),
        ] {
            crate::i18n::with_thread_language(language, || {
                let offsets = section_texts(&mut app, 520., &ctx, move_form);
                let signed = format!("+{distance} mm");
                assert!(offsets.iter().any(|line| line.contains(&signed)), "{offsets:?}");
                let done = move_done_text(DisplayFormat::current(), "X", -1234.5, 4321);
                assert!(done.contains(&format!("-{distance} mm")) && done.contains(count), "{done}");
                let notice = section_texts(&mut app, 520., &ctx, instruction_section);
                assert!(notice.iter().any(|line| line.contains(count)), "{notice:?}");
            });
        }
        assert_eq!(app.assistant_move.distance_text, "1234.5");
        assert_eq!(app.assistant_move.plan(), Ok((1234.5, 0.)));
        assert_eq!(app.engine.revision(), revision);
    }

    /// The exact move form draws its four directions, distance field and
    /// the computed offsets for the typed distance (A07).
    #[test]
    fn the_move_form_shows_four_directions_and_the_typed_offset() {
        let mut app = App::headless();
        let id = app
            .new_shape(ShapeKind::Rect {
                rect: Rect::new(10.0, 10.0, 40.0, 30.0),
                radius: 0.0,
                corners: None,
            })
            .expect("a shape");
        app.select(vec![id]);
        app.assistant_move.direction = crate::assistant::movement::MoveDirection::Up;
        app.assistant_move.distance_text = "3".to_string();
        let drawn = texts(&mut app, 320.0);
        assert!(
            drawn.iter().any(|t| *t == tr("assistant.move_section")),
            "{drawn:?}"
        );
        for direction in crate::assistant::movement::MoveDirection::ALL {
            assert!(
                drawn.iter().any(|t| *t == tr(direction.name_key())),
                "missing {direction:?} in {drawn:?}"
            );
        }
        assert!(drawn.iter().any(|t| t.contains("+3.00")), "{drawn:?}");
        assert!(
            drawn.iter().any(|t| *t == tr("assistant.move_apply")),
            "{drawn:?}"
        );
    }

    #[test]
    fn u07_shows_three_routes_and_hides_direct_move_in_a_lesson() {
        let mut app = App::headless();
        app.settings.assistant_panel = true;
        let drawn = texts(&mut app, 320.0);
        for key in [
            "assistant.teach_explain",
            "assistant.teach_demo",
            "assistant.teach_prepare",
        ] {
            assert!(drawn.contains(&tr(key)), "{drawn:?}");
        }
        // The preset category can have the same label as the Move button.
        let ctx = crate::theme::ui_context();
        let controls = section_texts(&mut app, 320.0, &ctx, move_form);
        assert!(
            controls.contains(&tr("assistant.move_apply")),
            "{controls:?}"
        );
        app.move_lesson = Some(crate::assistant::teaching::Lesson::Explain);
        let explanation = texts(&mut app, 320.0);
        assert!(explanation.contains(&tr("assistant.teach_steps")));
        let controls = section_texts(&mut app, 320.0, &ctx, move_form);
        assert!(
            controls.contains(&tr("assistant.teach_steps")),
            "{controls:?}"
        );
        assert!(
            !controls.contains(&tr("assistant.move_apply")),
            "{controls:?}"
        );
        close(&mut app);
        assert!(app.move_lesson.is_none());
    }

    /// A bad distance is explained in the move form (A07).
    #[test]
    fn the_move_form_explains_an_invalid_distance() {
        let mut app = App::headless();
        app.assistant_move.distance_text = "abc".to_string();
        let drawn = texts(&mut app, 320.0);
        assert!(
            drawn.iter().any(|t| *t == tr("assistant.move_err_number")),
            "{drawn:?}"
        );
    }

    /// The preview area shows the old and the previewed box of an
    /// isolated move, and drawing it does not touch the drawing (A08).
    #[test]
    fn the_preview_section_shows_before_and_after_boxes_without_moving() {
        let mut app = App::headless();
        let id = app
            .new_shape(ShapeKind::Rect {
                rect: Rect::new(10.0, 10.0, 40.0, 30.0),
                radius: 0.0,
                corners: None,
            })
            .expect("a shape");
        app.select(vec![id]);
        let revision = app.engine.revision();
        let preview = crate::assistant::preview::build(
            &app,
            crate::assistant::movement::MoveDirection::Up,
            3.0,
        )
        .expect("preview");
        app.assistant_preview = Some(preview);

        let drawn = texts(&mut app, 320.0);
        assert!(
            drawn.iter().any(|t| *t == tr("assistant.preview_btn")),
            "{drawn:?}"
        );
        assert!(
            drawn.iter().any(|t| *t == tr("assistant.preview_section")),
            "{drawn:?}"
        );
        let apply_text = crate::i18n::trf("assistant.preview_apply", &[("n", "1")]);
        assert!(
            drawn.iter().any(|t| *t == apply_text),
            "missing {apply_text} in {drawn:?}"
        );
        // After view: the moved box (y 13.00, height 20.00) is named.
        assert!(
            drawn
                .iter()
                .any(|t| t.contains("13.00") && t.contains("20.00")),
            "{drawn:?}"
        );
        // Switching to the before view shows the original box (y 10.00).
        app.assistant_preview.as_mut().expect("preview").show_before = true;
        let drawn = texts(&mut app, 320.0);
        assert!(
            drawn
                .iter()
                .any(|t| t.contains("10.00") && t.contains("20.00")),
            "{drawn:?}"
        );
        assert_eq!(app.engine.revision(), revision);
        let b = app.doc().find_shape(id).expect("shape").bounds();
        assert!(
            (b.y0 - 10.0).abs() < 0.01 && (b.y1 - 30.0).abs() < 0.01,
            "{b:?}"
        );
    }

    /// The proof copy section offers saving the current page as a PDF
    /// (B09), and a saved proof reports the page and the unchanged
    /// original hash.
    #[test]
    fn the_proof_section_offers_a_copy_and_reports_the_unchanged_original() {
        use crate::assistant::proof::{ProofOutcome, SavedProof};
        use std::path::PathBuf;

        let mut app = App::headless();
        // The proof copy starts folded: unfold it so the block is drawn.
        app.assistant_panel
            .folded_sections
            .unfold(SectionId::Proof);
        let drawn = texts(&mut app, 320.0);
        assert!(
            drawn.iter().any(|t| *t == tr("assistant.proof_section")),
            "{drawn:?}"
        );
        assert!(
            drawn.iter().any(|t| *t == tr("assistant.proof_button")),
            "{drawn:?}"
        );
        assert!(
            drawn.iter().any(|t| *t == tr("assistant.proof_hint")),
            "{drawn:?}"
        );

        let saved = SavedProof {
            path: PathBuf::from("C:/out/poster-proof.pdf"),
            page: 2,
            pages: 3,
            bytes: 1234,
            original: Some(PathBuf::from("C:/in/poster.tdraw")),
            before: Some("0123456789abcdef0123456789abcdef".to_string()),
            after: Some("0123456789abcdef0123456789abcdef".to_string()),
        };
        let message = crate::assistant::proof::saved_message(&saved);
        app.assistant_proof = Some(ProofOutcome::Saved(saved));
        let drawn = texts(&mut app, 320.0);
        assert!(drawn.iter().any(|t| *t == message), "{drawn:?}");
        let hash = crate::i18n::trf(
            "assistant.proof_original_unchanged",
            &[("hash", "0123456789ab")],
        );
        assert!(drawn.iter().any(|t| *t == hash), "{drawn:?}");

        // A stale or unreadable original must not get that same reassurance.
        for after in [Some("0123456789ab0000".to_string()), None] {
            let changed = after.is_some();
            if let Some(ProofOutcome::Saved(proof)) = &mut app.assistant_proof {
                proof.after = after;
            }
            let drawn = texts(&mut app, 320.0);
            assert!(!drawn.contains(&hash), "{drawn:?}");
            assert!(!drawn.contains(&tr("assistant.proof_no_original")));
            assert_eq!(drawn.contains(&tr("assistant.stale_changed")), changed);
        }
    }

    /// A refused proof copy is explained in the panel (B09).
    #[test]
    fn the_proof_section_explains_a_refused_copy() {
        use crate::assistant::proof::{ProofError, ProofOutcome};

        let mut app = App::headless();
        // The proof copy starts folded: unfold it so the block is drawn.
        app.assistant_panel
            .folded_sections
            .unfold(SectionId::Proof);
        let error = ProofError::Exists(std::path::PathBuf::from("C:/out/taken.pdf"));
        let message = error.message();
        app.assistant_proof = Some(ProofOutcome::Failed(error));
        let drawn = texts(&mut app, 320.0);
        assert!(drawn.iter().any(|t| *t == message), "{drawn:?}");
    }

    fn key_event(key: egui::Key, modifiers: egui::Modifiers) -> egui::Event {
        egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        }
    }

    /// Run the panel for three frames on one context (a warm-up frame, a
    /// frame that focuses the instruction box and one frame with `events`),
    /// returning the context so focus can be checked afterwards.
    fn panel_frame(app: &mut App, width: f32, events: Vec<egui::Event>) -> egui::Context {
        let ctx = crate::theme::ui_context();
        run_panel_frame(app, &ctx, width, Vec::new());
        ctx.memory_mut(|memory| {
            memory.request_focus(egui::Id::new("assistant_instruction_box"));
        });
        run_panel_frame(app, &ctx, width, Vec::new());
        run_panel_frame(app, &ctx, width, events);
        ctx
    }

    // Keep TextEdit's composition range and key state between IME frames.
    fn run_panel_frame(app: &mut App, ctx: &egui::Context, width: f32, events: Vec<egui::Event>) {
        let raw = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(width, 2000.0),
            )),
            events,
            ..Default::default()
        };
        let mut out = ctx.run_ui(raw, |ui| assistant(app, ui));
        out.textures_delta.clear();
    }

    /// The instruction box draws its section, submit button and the
    /// waiting-for-selection status when nothing is chosen (B08).
    #[test]
    fn the_instruction_box_shows_its_section_submit_and_status() {
        let mut app = App::headless();
        let drawn = texts(&mut app, 320.0);
        assert!(
            drawn.iter().any(|t| *t == tr("assistant.input_section")),
            "{drawn:?}"
        );
        assert!(
            drawn.iter().any(|t| *t == tr("assistant.input_submit")),
            "{drawn:?}"
        );
        assert!(
            drawn
                .iter()
                .any(|t| *t == tr("assistant.status_waiting_selection")),
            "{drawn:?}"
        );
    }

    #[test]
    fn variable_editor_follows_the_template_at_narrow_widths() {
        let mut app = App::headless();
        let ctx = crate::theme::ui_context();
        for width in [180.0, 340.0] {
            app.assistant_panel.input = "{{mm}}".into();
            assert!(!texts_in(&mut app, width, &ctx).contains(&tr("assistant.variables_title")));
            app.assistant_panel.input = "{mm} / {n}".into();
            app.assistant_move.distance_text = "2,5".into();
            app.assistant_panel.variable_count = Some(4);
            let shown = texts_in(&mut app, width, &ctx);
            assert!(shown.contains(&tr("assistant.variables_title")));
            assert!(shown.contains(&"2.5 / 4".into()));
            app.assistant_move.distance_text = "invalid".into();
            assert!(texts_in(&mut app, width, &ctx).contains(&tr("assistant.variable_distance")));
        }
    }

    #[test]
    fn variable_preview_tracks_selection_pages_and_document_switches() {
        let mut app = App::headless();
        let id = app
            .new_shape(ShapeKind::Rect {
                rect: Rect::new(10.0, 10.0, 40.0, 30.0),
                radius: 0.0,
                corners: None,
            })
            .expect("rectangle");
        app.select(vec![id]);
        app.assistant_panel.input = "{selection} | {page}/{pages} | {mm} | {n}".into();
        app.assistant_panel.variable_count = Some(4);
        let ctx = crate::theme::ui_context();
        let rendered = |app: &mut App| texts_in(app, 260.0, &ctx);
        assert!(rendered(&mut app).contains(&"1 | 1/1 | 3 | 4".into()));
        app.select(Vec::new());
        assert!(rendered(&mut app).contains(&"0 | 1/1 | 3 | 4".into()));
        app.new_document();
        app.add_page();
        app.goto_page(1);
        assert!(rendered(&mut app).contains(&"0 | 2/2 | 3 | 4".into()));
        app.switch_document(0);
        assert!(rendered(&mut app).contains(&"0 | 1/1 | 3 | 4".into()));
        assert!(app.assistant_sequence.is_none());
    }

    #[test]
    fn invalid_or_literal_variables_show_the_reason_and_ignore_enter() {
        let mut app = App::headless();
        for (input, key) in [
            ("{oops} 上移 3 毫米", "assistant.variable_unknown"),
            ("{} 上移 3 毫米", "assistant.variable_syntax"),
            ("{{page}} 上移 3 毫米", "assistant.variable_literal"),
        ] {
            app.assistant_panel.input = input.into();
            assert!(texts(&mut app, 260.0).contains(&tr(key)));
            let enter = key_event(egui::Key::Enter, egui::Modifiers::NONE);
            panel_frame(&mut app, 260.0, vec![enter]);
            assert_eq!(app.assistant_panel.input, input);
            assert!(app.assistant_panel.notice.is_none());
            assert!(app.assistant_sequence.is_none());
        }
    }

    #[test]
    fn a_paste_never_submits_a_truncated_template_or_plain_command() {
        use crate::assistant::variables::MAX_TEMPLATE_LEN;
        let mut app = App::headless();
        let id = app
            .new_shape(ShapeKind::Rect {
                rect: Rect::new(10.0, 10.0, 40.0, 30.0),
                radius: 0.0,
                corners: None,
            })
            .expect("rectangle");
        app.select(vec![id]);
        let revision = app.engine.revision();
        let enter = || key_event(egui::Key::Enter, egui::Modifiers::NONE);
        let template = "上移 {mm} 毫米";
        let plain = "上移 3 毫米";
        let boundary = format!(
            "{template}{}",
            " ".repeat(MAX_TEMPLATE_LEN - template.len())
        );
        for input in [
            // The old input box discarded the final unknown placeholder.
            format!("{template:<2000}{{oops}}"),
            format!("{plain:<4096}{{oops}}"),
            format!("{plain:<4096}"),
            format!("{boundary} "),
        ] {
            app.assistant_panel.input.clear();
            let ctx = panel_frame(&mut app, 320.0, vec![egui::Event::Paste(input)]);
            run_panel_frame(&mut app, &ctx, 320.0, vec![enter()]);
            assert!(
                app.assistant_sequence.is_none(),
                "submitted a partial command"
            );
            assert!(!app.assistant_panel.input.is_empty());
            assert!(app.assistant_panel.notice.is_none());
            assert_eq!(app.engine.revision(), revision);
        }
        // A multibyte template at exactly the byte limit is still valid.
        app.assistant_panel.input.clear();
        let ctx = panel_frame(&mut app, 320.0, vec![egui::Event::Paste(boundary.clone())]);
        assert_eq!(app.assistant_panel.input, boundary);
        run_panel_frame(&mut app, &ctx, 320.0, vec![enter()]);
        assert!(app.assistant_sequence.is_some());
        assert_eq!(app.engine.revision(), revision);
    }

    /// A sequence preview lists each step with its difference and offers
    /// Apply and Cancel; the original stays untouched (B06/B08).
    #[test]
    fn the_sequence_preview_lists_steps_and_offers_apply_and_cancel() {
        let mut app = App::headless();
        let id = app
            .new_shape(ShapeKind::Rect {
                rect: Rect::new(10.0, 10.0, 40.0, 30.0),
                radius: 0.0,
                corners: None,
            })
            .expect("a shape");
        app.select(vec![id]);
        app.assistant_panel.input = "上移 3 毫米".to_string();
        assert!(matches!(
            crate::assistant::panel_input::submit(&mut app),
            crate::assistant::panel_input::SubmitOutcome::Previewed { .. }
        ));
        let revision = app.engine.revision();
        let drawn = texts(&mut app, 320.0);
        assert!(
            drawn.iter().any(|t| *t == tr("assistant.sequence_section")),
            "{drawn:?}"
        );
        let step = crate::i18n::trf(
            "assistant.sequence_step_move",
            &[
                ("i", "1"),
                ("dir", &tr("assistant.move_up")),
                ("mm", "3.00"),
                ("n", "1"),
            ],
        );
        assert!(
            drawn.iter().any(|t| *t == step),
            "missing {step} in {drawn:?}"
        );
        let apply_text = crate::i18n::trf("assistant.preview_apply", &[("n", "1")]);
        assert!(drawn.iter().any(|t| *t == apply_text), "{drawn:?}");
        assert!(
            drawn.iter().any(|t| *t == tr("assistant.preview_cancel")),
            "{drawn:?}"
        );
        assert_eq!(app.engine.revision(), revision);
    }

    /// "放大" asks whether the font size or the object size is meant and
    /// leaves the original alone (B08).
    #[test]
    fn the_clarification_overlay_asks_font_or_object_size() {
        let mut app = App::headless();
        let id = app
            .new_shape(ShapeKind::Text {
                spans: vec![tracedraw_core::TextSpan::new("标题", "Arial", 24.0)],
                origin: tracedraw_core::Point::new(30.0, 40.0),
                frame: None,
                align: Default::default(),
                para: Default::default(),
                on_path: None,
            })
            .expect("text");
        app.select(vec![id]);
        let revision = app.engine.revision();
        app.assistant_panel.input = "放大".to_string();
        assert_eq!(
            crate::assistant::panel_input::submit(&mut app),
            crate::assistant::panel_input::SubmitOutcome::NeedsClarification
        );
        let drawn = texts(&mut app, 320.0);
        let question = crate::i18n::trf("assistant.clarify_scale_question", &[("text", "放大")]);
        assert!(
            drawn.iter().any(|t| *t == question),
            "missing {question} in {drawn:?}"
        );
        assert!(
            drawn
                .iter()
                .any(|t| *t == tr("assistant.clarify_font_grow")),
            "{drawn:?}"
        );
        assert!(
            drawn
                .iter()
                .any(|t| *t == tr("assistant.clarify_object_size")),
            "{drawn:?}"
        );
        assert!(
            drawn
                .iter()
                .any(|t| *t == tr("assistant.status_needs_clarification")),
            "{drawn:?}"
        );
        assert_eq!(app.engine.revision(), revision);
        assert!(app.assistant_sequence.is_none());
    }

    /// Enter submits, Shift+Enter only adds a line, and a composing input
    /// method's Enter neither submits nor adds a newline; committing the
    /// candidate and pressing Enter then submits (B08/T08).
    #[test]
    fn enter_submits_shift_enter_adds_a_line_and_ime_enter_does_not_submit() {
        let mut app = App::headless();
        let id = app
            .new_shape(ShapeKind::Rect {
                rect: Rect::new(10.0, 10.0, 40.0, 30.0),
                radius: 0.0,
                corners: None,
            })
            .expect("a shape");
        app.select(vec![id]);
        app.assistant_panel.input = "上移 3 毫米".to_string();
        let _ctx = panel_frame(
            &mut app,
            320.0,
            vec![key_event(egui::Key::Enter, egui::Modifiers::SHIFT)],
        );
        assert_eq!(app.assistant_panel.input, "上移 3 毫米\n");
        assert!(app.assistant_sequence.is_none());

        // A composing Enter: no submit and no newline.
        let mut app = App::headless();
        let id = app
            .new_shape(ShapeKind::Rect {
                rect: Rect::new(10.0, 10.0, 40.0, 30.0),
                radius: 0.0,
                corners: None,
            })
            .expect("a shape");
        app.select(vec![id]);
        let ctx = panel_frame(
            &mut app,
            320.0,
            vec![
                egui::Event::Ime(egui::ImeEvent::Preedit {
                    text: "上移 3 毫米".into(),
                    active_range_chars: None,
                }),
                key_event(egui::Key::Enter, egui::Modifiers::NONE),
            ],
        );
        assert_eq!(app.assistant_panel.input, "上移 3 毫米");
        assert!(!app.assistant_panel.input.contains('\n'));
        assert!(app.assistant_sequence.is_none());
        assert!(app.assistant_panel.notice.is_none());

        // A new frame must keep the composition range from the first one.
        let mut release = key_event(egui::Key::Enter, egui::Modifiers::NONE);
        if let egui::Event::Key { pressed, .. } = &mut release {
            *pressed = false;
        }
        run_panel_frame(&mut app, &ctx, 320.0, vec![release.clone()]);
        let enter = || key_event(egui::Key::Enter, egui::Modifiers::NONE);
        let commit = egui::Event::Ime(egui::ImeEvent::Commit("上移 3 毫米".into()));
        run_panel_frame(&mut app, &ctx, 320.0, vec![commit, enter()]);
        assert!(app.assistant_sequence.is_none());
        assert!(!app.assistant_panel.ime.is_composing());
        assert_eq!(app.assistant_panel.input, "上移 3 毫米");
        run_panel_frame(&mut app, &ctx, 320.0, vec![release]);
        run_panel_frame(&mut app, &ctx, 320.0, vec![enter()]);
        assert!(app.assistant_sequence.is_some(), "Enter submitted");
        assert_eq!(app.assistant_panel.input, "");
    }

    #[test]
    fn cancelling_preedit_removes_only_the_candidate() {
        let mut app = App::headless();
        let preedit = |text: &str| {
            egui::Event::Ime(egui::ImeEvent::Preedit {
                text: text.into(),
                active_range_chars: None,
            })
        };
        let ctx = panel_frame(&mut app, 320.0, vec![preedit("shang")]);
        assert_eq!(app.assistant_panel.input, "shang");
        assert!(app.assistant_panel.ime.is_composing());
        run_panel_frame(&mut app, &ctx, 320.0, vec![preedit("")]);
        assert_eq!(app.assistant_panel.input, "");
        assert!(!app.assistant_panel.ime.is_composing());
        assert!(app.assistant_sequence.is_none());
        assert!(app.assistant_panel.notice.is_none());
    }

    /// Esc closes the clarification overlay first, then cancels the
    /// pending request, and gives the keyboard back to the canvas (B08/T08).
    #[test]
    fn escape_closes_the_overlay_then_cancels_the_request_and_restores_focus() {
        use crate::assistant::protocol::PlanContext;

        let mut app = App::headless();
        let id = app
            .new_shape(ShapeKind::Rect {
                rect: Rect::new(10.0, 10.0, 40.0, 30.0),
                radius: 0.0,
                corners: None,
            })
            .expect("a shape");
        app.select(vec![id]);
        app.assistant_panel.input = "放大".to_string();
        assert_eq!(
            crate::assistant::panel_input::submit(&mut app),
            crate::assistant::panel_input::SubmitOutcome::NeedsClarification
        );
        let plan = PlanContext::take(&app, "s8");
        let instance = app.engine.instance();
        let earlier = app.assistant_requests.begin(&plan, instance);
        let request = app.assistant_requests.begin(&plan, instance);
        assert!(texts(&mut app, 320.0).contains(&tr("docker.stop")));
        assert!(app.assistant_requests.is_pending(request));

        // First Esc: the overlay closes, the clarification and the
        // request stay, and the box keeps the keyboard.
        let _ctx = panel_frame(
            &mut app,
            320.0,
            vec![key_event(egui::Key::Escape, egui::Modifiers::NONE)],
        );
        let clarification = app
            .assistant_panel
            .clarification
            .as_ref()
            .expect("clarification stays");
        assert!(!clarification.overlay_open);
        assert!(app.assistant_requests.is_pending(request));

        // Second Esc: the pending request is cancelled and the canvas gets
        // its shortcuts back.
        let ctx = panel_frame(
            &mut app,
            320.0,
            vec![key_event(egui::Key::Escape, egui::Modifiers::NONE)],
        );
        assert!(!app.assistant_requests.is_pending(request));
        assert!(app.assistant_requests.is_pending(earlier));
        assert_eq!(
            app.assistant_requests.accept(request, &plan, instance),
            Err(crate::assistant::request::RejectReason::Cancelled)
        );
        assert!(!ctx.egui_wants_keyboard_input(), "back to the drawing");
    }

    /// E11: the preset section lists the built-in instructions, saves the
    /// instruction box under a name and category, filters by category and
    /// deletes a saved preset.
    #[test]
    fn the_preset_section_lists_saves_filters_and_deletes_presets() {
        use crate::assistant::presets::{self, BUILTINS};

        let mut app = App::headless();
        let drawn = texts(&mut app, 320.0);
        for key in [
            "preset.section",
            "preset.save",
            "preset.import",
            "preset.export",
            "preset.category_all",
            "preset.empty",
        ] {
            assert!(
                drawn.iter().any(|t| *t == tr(key)),
                "missing {key} in {drawn:?}"
            );
        }
        for builtin in BUILTINS {
            assert!(
                drawn.iter().any(|t| *t == tr(builtin.name_key)),
                "missing {} in {drawn:?}",
                builtin.name_key
            );
            assert!(
                drawn.iter().any(|t| *t == builtin.instruction),
                "missing {} in {drawn:?}",
                builtin.instruction
            );
        }

        // Saving the instruction box as a preset under a name and category.
        app.assistant_panel.input = "右移 5 毫米".into();
        app.assistant_panel.preset_name = "Shift".into();
        app.assistant_panel.preset_category = "Move".into();
        let name = app.assistant_panel.preset_name.clone();
        let category = app.assistant_panel.preset_category.clone();
        let instruction = app.assistant_panel.input.clone();
        let saved = presets::save_custom(
            &mut app.settings.assistant_presets,
            &name,
            &category,
            &instruction,
        );
        assert!(saved.is_ok(), "{saved:?}");
        if let Ok(notice) = saved {
            app.assistant_panel.preset_notice = Some(notice);
        }
        // Only the saved row should supply the name and instruction below.
        app.assistant_panel.preset_name.clear();
        app.assistant_panel.input.clear();
        let drawn = texts(&mut app, 320.0);
        assert!(drawn.iter().any(|t| *t == "Shift"), "{drawn:?}");
        assert!(drawn.iter().any(|t| *t == "右移 5 毫米"), "{drawn:?}");
        assert!(
            drawn.iter().any(|t| *t == tr("preset.notice_saved")),
            "{drawn:?}"
        );

        // Filtering by the Font size category hides the saved Move preset
        // and the Move built-ins, and keeps the font-size built-ins.
        app.assistant_panel.preset_filter = Some(tr("preset.category_text"));
        let drawn = texts(&mut app, 320.0);
        assert!(!drawn.iter().any(|t| *t == "Shift"), "{drawn:?}");
        assert!(!drawn.contains(&instruction), "{drawn:?}");
        assert!(!drawn.contains(&tr("preset.empty")));
        assert!(!drawn.contains(&tr("sprayer.no_matches")));
        assert!(drawn.contains(&tr("preset.import")));
        assert!(
            !drawn
                .iter()
                .any(|t| *t == tr("preset.builtin_move_up_3_mm")),
            "{drawn:?}"
        );
        assert!(
            drawn
                .iter()
                .any(|t| *t == tr("preset.builtin_font_up_20")),
            "{drawn:?}"
        );

        // Back to All: the saved preset is listed again; deleting removes it.
        app.assistant_panel.preset_filter = None;
        assert!(texts(&mut app, 320.0).iter().any(|t| *t == "Shift"));
        let removed = presets::remove_custom(&mut app.settings.assistant_presets, "Shift");
        assert_eq!(removed.as_deref(), Some("Shift"));
        if let Some(name) = removed {
            app.assistant_panel.preset_notice = Some(presets::PresetNotice::Deleted { name });
        }
        let drawn = texts(&mut app, 320.0);
        assert!(!drawn.iter().any(|t| *t == "Shift"), "{drawn:?}");
        assert!(!drawn.contains(&instruction), "{drawn:?}");
        assert!(
            drawn
                .iter()
                .any(|t| *t == crate::i18n::trf("preset.notice_deleted", &[("name", "Shift")])),
            "{drawn:?}"
        );
        assert!(
            drawn.iter().any(|t| *t == tr("preset.empty")),
            "{drawn:?}"
        );
    }

    /// E11: choosing a preset only fills the instruction box; submitting
    /// it still builds a preview and the drawing waits for the user.
    #[test]
    fn choosing_a_preset_fills_the_box_and_keeps_the_preview_confirmation() {
        use crate::assistant::presets::{self, Preset, BUILTINS};

        let mut app = App::headless();
        let id = app
            .new_shape(ShapeKind::Rect {
                rect: Rect::new(10.0, 10.0, 40.0, 30.0),
                radius: 0.0,
                corners: None,
            })
            .expect("a shape");
        app.select(vec![id]);
        let revision = app.engine.revision();
        let saved = Preset {
            name: "Shift".into(),
            category: "Move".into(),
            instruction: "右移 5 毫米".into(),
            pinned: false,
        };
        presets::use_preset(&saved, &mut app.assistant_panel);
        assert_eq!(app.assistant_panel.input, "右移 5 毫米");
        assert!(app.assistant_sequence.is_none());
        assert!(app.assistant_preview.is_none());
        assert_eq!(app.engine.revision(), revision, "nothing is applied yet");

        presets::use_builtin(&BUILTINS[0], &mut app.assistant_panel);
        assert_eq!(app.assistant_panel.input, "上移 3 毫米");
        assert!(app.assistant_sequence.is_none());
        assert_eq!(app.engine.revision(), revision, "nothing is applied yet");

        // Submitting the filled instruction builds a preview only; the
        // original stays as it was until Apply is confirmed.
        let enter = key_event(egui::Key::Enter, egui::Modifiers::NONE);
        let _ctx = panel_frame(&mut app, 320.0, vec![enter]);
        assert!(app.assistant_sequence.is_some());
        assert_eq!(
            app.engine.revision(),
            revision,
            "the preview leaves the drawing untouched"
        );
        let b = app.doc().find_shape(id).expect("shape").bounds();
        assert!(
            (b.y0 - 10.0).abs() < 0.01 && (b.y1 - 30.0).abs() < 0.01,
            "{b:?}"
        );
    }

    /// The heading of one section, with its badge: only that section
    /// is drawn, so the texts belong to it alone.
    fn heading_texts(
        app: &mut App,
        width: f32,
        id: SectionId,
    ) -> Vec<String> {
        let badges = badge_state(app);
        let ctx = crate::theme::ui_context();
        let mut found = Vec::new();
        for _ in 0..2 {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(width, 2000.0),
                )),
                ..Default::default()
            };
            let mut out = ctx.run_ui(input, |ui| {
                let badge = sections::badge_for(id, &badges);
                let title = id.title();
                collapsible_header(ui, &title, &badge, true);
            });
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

    /// E15: a folded section hides its block, and the fold state is
    /// kept on the panel, so it survives the panel being reopened.
    #[test]
    fn a_folded_section_hides_its_block_and_keeps_the_fold() {
        let mut app = App::headless();
        // The edit check starts folded, so its headline is not drawn.
        let folded = texts(&mut app, 320.0);
        assert!(
            !folded.iter().any(|t| *t == tr("assistant.guard_empty_selection")),
            "{folded:?}"
        );
        // Opening it shows the block below the heading.
        app.assistant_panel.toggle_section(SectionId::Guard);
        let opened = texts(&mut app, 320.0);
        assert!(
            opened.iter().any(|t| *t == tr("assistant.guard_empty_selection")),
            "{opened:?}"
        );
        // The heading stays in both cases, so the section can always be
        // folded again.
        assert!(
            opened.iter().any(|t| *t == tr("assistant.guard_section")),
            "{opened:?}"
        );
        // The fold state is kept on the panel, not in a global.
        app.assistant_panel.toggle_section(SectionId::Guard);
        assert!(app.assistant_panel.is_folded(SectionId::Guard));
        assert!(!app.assistant_panel.is_folded(SectionId::Instruction));
    }

    /// E15: every section keeps its heading when it is folded, so the
    /// panel can always be unfolded again.
    #[test]
    fn every_section_keeps_its_heading_when_it_is_folded() {
        let mut app = App::headless();
        for section in SectionId::ALL {
            app.assistant_panel.folded_sections.fold(section);
        }
        let drawn = texts(&mut app, 320.0);
        for section in SectionId::ALL {
            // The instruction preview only appears while a preview is
            // pending, folded or not; it is not drawn here.
            if section == SectionId::Sequence && app.assistant_sequence.is_none() {
                continue;
            }
            let title = section.title();
            assert!(
                drawn.iter().any(|t| *t == title),
                "missing {title} in {drawn:?}"
            );
        }
    }

    /// E15: the badge of the selected objects block follows the
    /// selection.
    #[test]
    fn the_selection_badge_follows_the_selection() {
        let mut app = App::headless();
        // Nothing is selected, so the selection badge says zero.
        let empty = heading_texts(&mut app, 320.0, SectionId::Selection);
        assert!(empty.iter().any(|t| *t == "0"), "{empty:?}");
        // One rectangle is selected, so the badge says one.
        let id = app
            .new_shape(ShapeKind::Rect {
                rect: Rect::new(10.0, 10.0, 40.0, 30.0),
                radius: 0.0,
                corners: None,
            })
            .expect("a shape");
        app.select(vec![id]);
        let drawn = heading_texts(&mut app, 320.0, SectionId::Selection);
        assert!(drawn.iter().any(|t| *t == "1"), "{drawn:?}");
        // The heading and the badge are drawn together.
        assert!(
            drawn.iter().any(|t| *t == tr("assistant.objects")),
            "{drawn:?}"
        );
    }

    /// E15: the badge of the edit check counts the objects that block
    /// the edit.
    #[test]
    fn the_guard_badge_counts_the_blocked_objects() {
        let mut app = App::headless();
        let id = app
            .new_shape(ShapeKind::Rect {
                rect: Rect::new(10.0, 10.0, 40.0, 30.0),
                radius: 0.0,
                corners: None,
            })
            .expect("a shape");
        app.select(vec![id]);
        let ready = heading_texts(&mut app, 320.0, SectionId::Guard);
        assert!(
            ready.iter().any(|t| *t == tr("assistant.badge_ok")),
            "{ready:?}"
        );
        // A locked object blocks the edit, so the badge counts it.
        app.run(tracedraw_core::Command::SetLocked {
            shapes: vec![id],
            locked: true,
        });
        let blocked = heading_texts(&mut app, 320.0, SectionId::Guard);
        assert!(blocked.iter().any(|t| *t == "1"), "{blocked:?}");
    }

    /// E15: the badge of the instruction preview says how many objects
    /// it would move.
    #[test]
    fn the_preview_badge_counts_the_objects_it_would_move() {
        let mut app = App::headless();
        let id = app
            .new_shape(ShapeKind::Rect {
                rect: Rect::new(10.0, 10.0, 40.0, 30.0),
                radius: 0.0,
                corners: None,
            })
            .expect("a shape");
        app.select(vec![id]);
        app.assistant_panel.input = "\u{4e0a}\u{79fb} 3 \u{6beb}\u{7c73}".to_string();
        assert!(matches!(
            crate::assistant::panel_input::submit(&mut app),
            crate::assistant::panel_input::SubmitOutcome::Previewed { .. }
        ));
        let preview = heading_texts(&mut app, 320.0, SectionId::Sequence);
        assert!(preview.iter().any(|t| *t == "1"), "{preview:?}");
    }

    #[test]
    fn the_connection_badge_hides_disabled_and_cancelled_checks() {
        use crate::assistant::capability_check::Capability;

        let mut app = App::headless();
        let label = |app: &App| sections::badge_for(SectionId::Connections, &badge_state(app)).text;
        app.settings.ai_enabled = true;
        let idle = label(&app);
        // Queue IDs only. Reading the badge must never dispatch a probe.
        app.assistant_capabilities.queue_overview([Capability::Text]);
        assert_eq!(label(&app), tr("assistant.badge_busy"));
        assert_eq!(app.assistant_capabilities.next_overview(), Some(Capability::Text));

        // Simulate the switch being off while the slot is still occupied.
        app.settings.ai_enabled = false;
        assert_eq!(label(&app), idle);
        assert!(app.assistant_capabilities.busy());
        app.assistant_capabilities.cancel_queued();
        app.settings.ai_enabled = true;
        assert_eq!(label(&app), idle);
        assert!(!app.assistant_capabilities.busy());
    }

    /// E15: a narrow panel shortens the badge instead of pushing the
    /// section's buttons out of the panel.
    #[test]
    fn a_narrow_panel_does_not_push_the_buttons_out() {
        let mut app = App::headless();
        let narrow = texts(&mut app, 200.0);
        // The submit button of the instruction box is still there.
        assert!(
            narrow.iter().any(|t| *t == tr("assistant.input_submit")),
            "{narrow:?}"
        );
        // The heading of the section is still there too.
        assert!(
            narrow.iter().any(|t| *t == tr("assistant.input_section")),
            "{narrow:?}"
        );
    }

// (merged: E11 preset tests below, kept from main)
    fn buttons(
        ctx: &egui::Context,
        app: &mut App,
        width: f32,
        events: Vec<egui::Event>,
    ) -> Vec<(String, egui::Rect)> {
        ctx.enable_accesskit();
        // One settling frame, so the accessibility tree has every node
        // placed before the frame with the events.
        let settle = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(width, 2000.0),
            )),
            ..Default::default()
        };
        let mut settle_out = ctx.run_ui(settle, |ui| assistant(app, ui));
        settle_out.textures_delta.clear();
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(width, 2000.0),
            )),
            events,
            ..Default::default()
        };
        let mut out = ctx.run_ui(input, |ui| assistant(app, ui));
        out.textures_delta.clear();
        out.platform_output
            .accesskit_update
            .map(|update| {
                update
                    .nodes
                    .iter()
                    .filter_map(|(_, node)| {
                        if node.role() != egui::accesskit::Role::Button {
                            return None;
                        }
                        let bounds = node.bounds()?;
                        Some((
                            node.label().unwrap_or_default().to_string(),
                            egui::Rect::from_min_max(
                                egui::Pos2::new(bounds.x0 as f32, bounds.y0 as f32),
                                egui::Pos2::new(bounds.x1 as f32, bounds.y1 as f32),
                            ),
                        ))
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Press the button with the given text in the panel, and report
    /// whether there was one.
    fn press_button(app: &mut App, width: f32, label: &str) -> bool {
        press_button_in(&crate::theme::ui_context(), app, width, label)
    }

    fn press_button_in(ctx: &egui::Context, app: &mut App, width: f32, label: &str) -> bool {
        let found = buttons(ctx, app, width, Vec::new())
            .into_iter()
            // Accessibility nodes need not arrive in visual row order.
            .filter(|(text, _)| text == label)
            .min_by(|a, b| a.1.top().total_cmp(&b.1.top()));
        let Some((_, rect)) = found else {
            return false;
        };
        let at = rect.center();
        let press = |pressed| egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        buttons(ctx, app, width, vec![egui::Event::PointerMoved(at)]);
        buttons(ctx, app, width, vec![press(true)]);
        buttons(ctx, app, width, vec![press(false)]);
        true
    }

    #[test]
    fn choosing_a_preset_reopens_the_folded_editor_and_waits_for_enter() {
        use crate::assistant::presets::{Preset, BUILTINS};

        for builtin in [true, false] {
            let ctx = crate::theme::ui_context();
            let mut app = App::headless();
            let shape = app
                .new_shape(ShapeKind::Rect {
                    rect: Rect::new(10.0, 10.0, 40.0, 30.0),
                    radius: 0.0,
                    corners: None,
                })
                .unwrap();
            app.select(vec![shape]);
            let revision = app.engine.revision();
            let (label, expected) = if builtin {
                (tr(BUILTINS[0].name_key), BUILTINS[0].instruction)
            } else {
                let instruction = "右移 5 毫米";
                let name = "Poster shift".to_owned();
                app.settings.assistant_presets = vec![Preset {
                    name: name.clone(),
                    category: "Move".into(),
                    instruction: instruction.into(),
                    pinned: false,
                }];
                (name, instruction)
            };
            app.assistant_panel
                .folded_sections
                .fold(SectionId::Instruction);
            app.assistant_panel.preset_name = "Unfinished".into();
            assert!(press_button_in(&ctx, &mut app, 320., &label));

            // A focus request alone can survive one frame without an editor.
            for _ in 0..2 {
                run_panel_frame(&mut app, &ctx, 320., vec![]);
            }
            assert!(!app.assistant_panel.is_folded(SectionId::Instruction));
            let editor = ctx
                .read_response(egui::Id::new("assistant_instruction_box"))
                .expect("instruction box after preset click");
            assert!(editor.has_focus());
            assert!(ctx.content_rect().intersects(editor.rect));
            assert_eq!(app.assistant_panel.input, expected);
            assert_eq!(app.assistant_panel.preset_name, "Unfinished");
            assert!(app.assistant_sequence.is_none());
            assert!(app.assistant_preview.is_none());
            assert_eq!(app.engine.revision(), revision);

            let enter = key_event(egui::Key::Enter, egui::Modifiers::NONE);
            run_panel_frame(&mut app, &ctx, 320., vec![enter]);
            assert!(app.assistant_sequence.is_some());
            assert_eq!(app.engine.revision(), revision);
        }
    }

    #[test]
    fn workflow_buttons_review_then_apply_as_one_undoable_change() {
        let mut app = App::headless();
        let id = app
            .new_shape(ShapeKind::Text {
                spans: vec![tracedraw_core::TextSpan::new("Title", "Arial", 24.0)],
                origin: tracedraw_core::Point::new(30.0, 40.0),
                frame: None,
                align: Default::default(),
                para: Default::default(),
                on_path: None,
            })
            .expect("text");
        app.select(vec![id]);
        app.assistant_panel.folded_sections.fold_all();
        let revision = app.engine.revision();
        let undo = app.engine.undo_len();
        assert!(press_button(
            &mut app,
            340.0,
            &tr("assistant.workflow_preview")
        ));
        let preview = app.assistant_sequence.as_ref().expect("review");
        assert_eq!(preview.len(), 2);
        assert!(preview.is_valid(&app));
        let drawn = texts(&mut app, 340.0);
        for key in ["assistant.sequence_section", "assistant.preview_cancel"] {
            assert!(drawn.iter().any(|text| *text == tr(key)), "{drawn:?}");
        }
        let apply = crate::i18n::trf("assistant.preview_apply", &[("n", "1")]);
        assert!(drawn.contains(&apply));
        assert_eq!(app.engine.revision(), revision);
        assert!(press_button(&mut app, 340.0, &apply));
        assert!(app.assistant_sequence.is_none());
        assert_eq!(app.engine.undo_len(), undo + 1);
        let step = crate::assistant::history::target(&app).expect("card in history");
        assert!(crate::assistant::history::undo(&mut app, step));
        assert_eq!(app.engine.undo_len(), undo);
    }

    #[test]
    fn saving_a_preset_reveals_the_row_and_preserves_a_matching_pin_filter() {
        use crate::assistant::presets::{toggle_pinned, PINNED};

        let mut app = App::headless();
        app.assistant_panel.preset_filter = Some(PINNED.into());
        app.assistant_panel.input = "右移 5 毫米".into();
        app.assistant_panel.preset_name = "  Poster shift  ".into();
        assert!(press_button(&mut app, 320., &tr("preset.save")));
        assert!(app.assistant_panel.preset_filter.is_none());
        let drawn = texts(&mut app, 320.);
        assert!(drawn.contains(&"Poster shift".to_owned()));
        assert!(drawn.contains(&tr("preset.notice_saved")));
        assert!(!drawn.contains(&tr("preset.empty")));

        app.assistant_panel.preset_filter = Some(PINNED.into());
        let drawn = texts(&mut app, 320.);
        assert!(drawn.contains(&tr("sprayer.no_matches")));
        assert!(!drawn.contains(&tr("preset.empty")));
        assert!(drawn.contains(&tr("preset.import")));
        assert!(drawn.contains(&tr("preset.export")));

        let _ = toggle_pinned(&mut app.settings.assistant_presets, "Poster shift");
        app.assistant_panel.preset_name = "Poster shift".into();
        app.assistant_panel.input = "右移 6 毫米".into();
        assert!(press_button(&mut app, 320., &tr("preset.save")));
        assert_eq!(app.assistant_panel.preset_filter.as_deref(), Some(PINNED));
        assert!(texts(&mut app, 320.).contains(&tr("preset.notice_replaced")));
    }

    /// E11: the fields of the name and the category are of the preset
    /// just saved, so they are empty for the next one.
    ///
    /// The save button of the panel is pressed, so the panel's own way
    /// of saving is the one under test.
    #[test]
    fn saving_a_preset_empties_the_name_and_the_category() {
        let mut app = App::headless();
        app.assistant_panel.input = "右移 5 毫米".into();
        app.assistant_panel.preset_name = "Shift".into();
        app.assistant_panel.preset_category = "Move".into();
        assert!(
            press_button(&mut app, 320.0, &tr("preset.save")),
            "the save button is in the panel"
        );
        assert!(
            app.settings.assistant_presets.iter().any(|p| p.name == "Shift"),
            "the preset is saved"
        );
        assert!(
            app.assistant_panel.preset_name.is_empty(),
            "the name field is empty: {:?}",
            app.assistant_panel.preset_name
        );
        assert!(
            app.assistant_panel.preset_category.is_empty(),
            "the category field is empty: {:?}",
            app.assistant_panel.preset_category
        );

        // A preset that cannot be saved leaves the fields as they were.
        // An empty name is refused, so nothing is saved.
        let mut app = App::headless();
        app.assistant_panel.input = "右移 5 毫米".into();
        app.assistant_panel.preset_name = String::new();
        app.assistant_panel.preset_category = "Move".into();
        assert!(
            press_button(&mut app, 320.0, &tr("preset.save")),
            "the save button is in the panel"
        );
        assert!(
            app.settings.assistant_presets.is_empty(),
            "nothing is saved"
        );
        assert_eq!(
            app.assistant_panel.preset_category, "Move",
            "the category is kept"
        );
        assert!(
            app.assistant_panel.preset_notice.is_some(),
            "the panel says why"
        );
    }

    #[test]
    fn renaming_presets_preserves_an_unfinished_instruction_preset() {
        use crate::assistant::presets::save_custom;

        let mut app = App::headless();
        let saved = &mut app.settings.assistant_presets;
        save_custom(saved, "One", "First", "上移 3 毫米").unwrap();
        save_custom(saved, "Two", "Second", "下移 3 毫米").unwrap();
        app.assistant_panel.preset_name = "Poster".into();
        app.assistant_panel.preset_category = "Print".into();
        app.assistant_panel.input = "右移 9 毫米".into();
        let press = |app: &mut App, key: &str| {
            assert!(press_button(app, 320., &tr(key)), "missing {key}");
        };
        let check_draft = |app: &App| {
            assert!(app.assistant_panel.preset_renaming.is_none());
            assert_eq!(app.assistant_panel.preset_name, "Poster");
            assert_eq!(app.assistant_panel.preset_category, "Print");
            assert_eq!(app.assistant_panel.input, "右移 9 毫米");
        };

        press(&mut app, "preset.rename");
        app.assistant_panel.preset_name = "Two".into();
        press(&mut app, "preset.save");
        assert_eq!(app.assistant_panel.preset_renaming.as_deref(), Some("One"));
        app.assistant_panel.preset_filter = Some("Second".into());
        press(&mut app, "preset.rename");
        assert_eq!(app.assistant_panel.preset_renaming.as_deref(), Some("Two"));
        press(&mut app, "dialog.cancel");
        check_draft(&app);

        press(&mut app, "preset.rename");
        app.assistant_panel.preset_name = "Three".into();
        press(&mut app, "preset.save");
        check_draft(&app);
        assert_eq!(app.settings.assistant_presets[0].name, "Three");
        assert_eq!(app.settings.assistant_presets[0].instruction, "上移 3 毫米");
        press(&mut app, "preset.rename");
        press(&mut app, "preset.delete");
        check_draft(&app);
        press(&mut app, "preset.save");
        let saved = &app.settings.assistant_presets;
        assert_eq!(saved.len(), 2);
        assert_eq!(saved[0].name, "Two");
        assert_eq!(saved[0].instruction, "下移 3 毫米");
        assert_eq!(saved[1].name, "Poster");
        assert_eq!(saved[1].category, "Print");
        assert_eq!(saved[1].instruction, "右移 9 毫米");
        assert!(app.assistant_panel.preset_name.is_empty());
        assert!(app.assistant_panel.preset_category.is_empty());
    }

    /// E11: a saved preset can be renamed. The rename button puts the
    /// name into the name field, and Save then renames the preset
    /// instead of adding another one.
    #[test]
    fn renaming_a_preset_changes_its_name_and_keeps_the_rest() {
        use crate::assistant::presets::Preset;

        let mut app = App::headless();
        app.settings.assistant_presets.push(Preset {
            name: "Shift".into(),
            category: "Move".into(),
            instruction: "右移 5 毫米".into(),
            pinned: false,
        });
        assert!(
            press_button(&mut app, 320.0, &tr("preset.rename")),
            "the rename button is in the panel"
        );
        assert_eq!(
            app.assistant_panel.preset_name, "Shift",
            "the name is in the field"
        );
        assert_eq!(
            app.assistant_panel.preset_renaming.as_deref(),
            Some("Shift"),
            "the preset to rename is remembered"
        );

        // The user changes the name and saves.
        app.assistant_panel.preset_name = "Move".into();
        assert!(
            press_button(&mut app, 320.0, &tr("preset.save")),
            "the save button is in the panel"
        );
        assert_eq!(app.settings.assistant_presets.len(), 1, "no preset is added");
        assert_eq!(app.settings.assistant_presets[0].name, "Move", "the new name");
        assert_eq!(
            app.settings.assistant_presets[0].category, "Move",
            "the category is kept"
        );
        assert_eq!(
            app.settings.assistant_presets[0].instruction, "右移 5 毫米",
            "the instruction is kept"
        );
        assert!(
            app.assistant_panel.preset_renaming.is_none(),
            "the rename is over"
        );
        assert!(
            app.assistant_panel.preset_name.is_empty(),
            "the name field is empty: {:?}",
            app.assistant_panel.preset_name
        );

        // A name another preset already has is refused, and both presets
        // stay as they were.
        let mut app = App::headless();
        app.settings.assistant_presets.push(Preset {
            name: "One".into(),
            category: String::new(),
            instruction: "上移 3 毫米".into(),
            pinned: false,
        });
        app.settings.assistant_presets.push(Preset {
            name: "Two".into(),
            category: String::new(),
            instruction: "下移 3 毫米".into(),
            pinned: false,
        });
        assert!(
            press_button(&mut app, 320.0, &tr("preset.rename")),
            "the rename button is in the panel"
        );
        app.assistant_panel.input = "右移 9 毫米".into();
        app.assistant_panel.preset_name = "Two".into();
        assert!(
            press_button(&mut app, 320.0, &tr("preset.save")),
            "the save button is in the panel"
        );
        assert_eq!(app.settings.assistant_presets.len(), 2, "no preset is added");
        assert_eq!(app.settings.assistant_presets[0].name, "One", "kept");
        assert_eq!(app.settings.assistant_presets[1].name, "Two", "kept");
        assert!(
            app.assistant_panel.preset_notice.is_some(),
            "the panel says why"
        );
        // Retrying a rejected rename must not save the instruction over Two.
        assert!(press_button(&mut app, 320., &tr("preset.save")));
        assert_eq!(app.settings.assistant_presets[1].instruction, "下移 3 毫米");
        assert_eq!(app.assistant_panel.preset_renaming.as_deref(), Some("One"));
        app.assistant_panel.preset_name = "Three".into();
        assert!(press_button(&mut app, 320., &tr("preset.save")));
        assert_eq!(app.settings.assistant_presets[0].name, "Three");
        assert_eq!(app.settings.assistant_presets[0].instruction, "上移 3 毫米");
        assert!(app.assistant_panel.preset_renaming.is_none());

        assert!(press_button(&mut app, 320., &tr("preset.rename")));
        assert!(press_button(&mut app, 320., &tr("dialog.cancel")));
        assert!(app.assistant_panel.preset_renaming.is_none());
        assert!(app.assistant_panel.preset_name.is_empty());
        assert_eq!(app.settings.assistant_presets.len(), 2);
        assert_eq!(app.assistant_panel.input, "右移 9 毫米");

        assert!(press_button(&mut app, 320., &tr("preset.rename")));
        assert!(press_button(&mut app, 320., &tr("preset.delete")));
        assert!(app.assistant_panel.preset_renaming.is_none());
        assert!(app.assistant_panel.preset_name.is_empty());
        assert_eq!(app.settings.assistant_presets.len(), 1);
        assert_eq!(app.settings.assistant_presets[0].name, "Two");
    }
}

#[cfg(test)]
#[test]
fn ui_pr371_shots() {
    let guard = |app: &mut App, ui: &mut Ui| {
        let badges = badge_state(app);
        section(app, ui, SectionId::Guard, &badges, true, |app, ui| {
            guard_section(app, ui);
        });
    };
    for width in [180., 340.] {
        let mut app = App::headless();
        let ctx = crate::theme::ui_context();
        App::setup_context(&ctx);
        let mut selected = false;
        let mut frame = |app: &mut App, events| {
            let mut out = ctx.run_ui(egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO, egui::vec2(width, 520.),
                )),
                events,
                ..Default::default()
            }, |ui| {
                guard(app, ui);
                let key = "preset.category_all";
                let chip = TagChip::filter(ui, key, &tr(key), selected);
                if chip.clicked() {
                    selected = !selected;
                }
                ui.data_mut(|d| d.insert_temp(egui::Id::new("filter_chip"), chip.rect));
                HintBanner::plain(ui, BannerVariant::Info, Tokens::info(),
                    &tr("assistant.guard_empty_selection"));
                assert!(ui.min_rect().right() <= width + 1., "{:?}", ui.min_rect());
            });
            out.textures_delta.clear();
        };
        frame(&mut app, vec![]);
        frame(&mut app, vec![]);
        let mut click = |app: &mut App, pos| {
            for pressed in [true, false] {
                frame(app, vec![
                    egui::Event::PointerMoved(pos),
                    egui::Event::PointerButton {
                        pos, button: egui::PointerButton::Primary, pressed,
                        modifiers: Default::default(),
                    },
                ]);
            }
        };
        let chip = ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new("filter_chip"))).unwrap();
        click(&mut app, chip.center());
        let id = egui::Id::new(("assistant_section", SectionId::Guard));
        let header = ctx.read_response(id).unwrap();
        assert!(ctx.content_rect().contains_rect(header.rect));
        assert!(app.assistant_panel.is_folded(SectionId::Guard));
        click(&mut app, header.rect.center());
        assert!(!app.assistant_panel.is_folded(SectionId::Guard));
        click(&mut app, header.rect.center());
        assert!(app.assistant_panel.is_folded(SectionId::Guard));
        assert!(selected);
    }
    if std::env::var_os("FANGCUN_SHOTS").is_some() {
        let mut app = App::headless();
        app.assistant_panel.toggle_section(SectionId::Guard);
        crate::batch_shot::render("371", 320., 525., |ui| {
            guard(&mut app, ui);
            connections_card(&mut app, ui);
        });
    }
}
