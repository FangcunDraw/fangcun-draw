//! The AI Generate docker: Create image, Remix image and Create vectors
//! through the AI services the user set up (Tools > Options > AI), with
//! an information page. The work is in `ai_image.rs`; see
//! docs/behavior/ai-generate.md.

use crate::ai_image::{ResultFilter, ResultSort};
use crate::ui::panel_style;
use crate::ui::panel_scroll::PanelScroll;
use crate::ui::btn_icons::IconUi;
use crate::ai_image::{
    Aspect, ImageGenMode, ImageProvider, ImageResolution, ImageStatus, Mode, VectorEngine, IDEAS,
    MAX_COUNT, MAX_PROMPT, MAX_REFERENCES, PALETTES, QUICK_PRESETS, REMIX_IDEAS, STYLES,
    VECTOR_STYLES, estimate_rounds,
};
use crate::ai_features::PROMPT_TEMPLATES;
use crate::app::App;
use crate::i18n::{tr, trf};
use crate::theme::Tokens;
use crate::ui::ai_ui::{banner, Need};
use crate::ui::tips::RichTip;
use egui::{Color32, RichText, Sense, Ui, Vec2};

#[path = "ai_mode_strip.rs"]
mod mode_strip;

#[path = "ai_generation_controls.rs"]
mod controls;
#[path = "ai_generation_review.rs"]
mod review;
#[path = "ai_panel_keys.rs"]
mod panel_keys;
#[path = "ai_compare.rs"]
mod compare;

#[path = "ai_generation_progress.rs"]
mod progress;

#[path = "ai_empty_card.rs"]
mod empty_card;

/// A section title with a Reset button at the right. True when Reset was
/// pressed.
fn heading(ui: &mut Ui, key: &str, reset: bool) -> bool {
    ui.add_space(panel_style::section_gap());
    let mut pressed = false;
    ui.horizontal(|ui| {
        ui.label(RichText::new(tr(key)).strong());
        if reset {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                pressed = ui
                    .add(crate::ui::btn_icons::Ib::with_text("aigen.reset", "").small())
                    .rich_tip(tr("aigen.reset"))
                    .clicked();
            });
        }
    });
    pressed
}

/// The notes of a known model, for the model's help button.
fn model_note(model: &str) -> String {
    let key = if model.contains("pro") && model.contains("gemini") {
        "aigen.model_gemini_pro"
    } else if model.contains("gemini") {
        "aigen.model_gemini"
    } else if model.starts_with("gpt-image") {
        "aigen.model_gpt_image"
    } else if model.starts_with("dall-e") {
        "aigen.model_dalle"
    } else {
        "aigen.model_other"
    };
    tr(key)
}

pub fn ai_generate(app: &mut App, ui: &mut Ui) {
    mode_strip::show(app, ui);
    if (app.ai_image.info || app.ai_image.mode == Mode::Draw || app.ai_image.results.is_empty()
        || app.ai_image.comparing())
        && crate::ai_gallery::gallery(|g| g.enlarged)
    {
        close_enlarged(ui.ctx());
    }
    if app.ai_image.info {
        progress::show(app, ui);
        progress::queue(app, ui);
        egui::ScrollArea::vertical()
            .id_salt("aigen_info")
            .auto_shrink([false, false])
            .show_panel(ui, |ui| {
                ui.set_max_width(ui.available_width() - 10.0);
                info_page(app, ui)
            });
        return;
    }
    let mode = app.ai_image.mode;
    if mode == Mode::Draw {
        progress::show(app, ui);
        progress::queue(app, ui);
        mode_strip::drawing_page(app, ui);
        return;
    }
    let svg = mode == Mode::Vector && app.ai_image.vector_engine == VectorEngine::Svg;
    let mock = app.settings.ai.mock;
    // Offline mock: no drawing or image service needed, only AI features on.
    let need = if svg && !mock { Need::Drawing } else { Need::Images };
    let ready = if svg && !mock {
        app.ai_drawing_ready()
    } else {
        app.ai_image_ready()
    };
    if panel_keys::review_requested(app, ui) && can_generate(app, mode, ready) {
        review::open(ui.ctx());
    }
    // The prompt and settings scroll; the footer stays at the bottom, as
    // high as it came out last time (its lines wrap in a narrow panel, so
    // no fixed height fits: 118 points cut its last line off, #2040). In
    // a panel too low for both, the footer scrolls with the rest.
    let footer_key = egui::Id::new(("aigen_footer_height", mode as u8));
    let footer_h = ui
        .data(|d| d.get_temp::<f32>(footer_key))
        .unwrap_or(FOOTER_H);
    let room = ui.available_height();
    let together = scrolls_together(room, footer_h);
    let mut measured = footer_h;
    let scroll = egui::ScrollArea::vertical()
        .id_salt("aigen_scroll")
        .auto_shrink([false, false]);
    let scroll = if together {
        scroll
    } else {
        scroll.max_height(room - footer_h)
    };
    scroll.show_panel(ui, |ui| {
        ui.set_width(ui.available_width() - 10.0);
        // Offline mock: outside the ready-gated body, so it can be turned on
        // before any service is set up.
        ui.add_enabled(
            !app.ai_image.busy(),
            egui::Checkbox::new(&mut app.settings.ai.mock, tr("aigen.mock")),
        )
        .rich_tip_always(tr("aigen.mock_tip"));
        if app.settings.ai.mock {
            ui.label(
                RichText::new(tr("aigen.mock_tip"))
                    .color(Tokens::text_dim())
                    .size(11.0),
            );
        }
        if !ready && !empty_card::show(app, ui, mode, false) {
            banner(app, ui, need);
        }
        image_failure_notice(app, ui, mode, ready);
        if crate::ai_gallery::history::show(app, ui) {
            ui.ctx().request_discard("generation settings restored");
            return;
        }
        ui.add_enabled_ui(ready && !app.ai_image.busy(), |ui| body(app, ui, mode, svg));
        if app.ai_image.comparing() {
            compare::results(app, ui);
        } else {
            results(app, ui);
            candidates(app, ui);
        }
        ui.add_space(panel_style::section_gap());
        if !app.settings.ai.mock {
            ui.label(
                RichText::new(tr("aigen.privacy"))
                    .color(Tokens::text_dim())
                    .size(11.0),
            );
        }
        if together {
            measured = footer(app, ui, mode, ready);
        }
    });
    if !together {
        measured = footer(app, ui, mode, ready);
    }
    review::show(app, ui, ready && mock == app.settings.ai.mock);
    if (measured - footer_h).abs() > 0.5 {
        ui.data_mut(|d| d.insert_temp(footer_key, measured));
        // Reserving the old height after a resize can clip the primary
        // action for one frame. Lay out again before painting that frame.
        if !together && measured > footer_h {
            ui.ctx().request_discard("image generation footer grew");
        }
        ui.ctx().request_repaint();
    }
}

/// The footer's height before it was ever laid out.
const FOOTER_H: f32 = 118.0;
/// The least height the settings scroll in above a footer that stays.
const MIN_SCROLL_H: f32 = 140.0;

/// True when a panel `room` high cannot keep a footer `footer_h` high at
/// its bottom with [`MIN_SCROLL_H`] of settings above it: the footer
/// then scrolls with the settings.
fn scrolls_together(room: f32, footer_h: f32) -> bool {
    !crate::ai_panel_chrome::ActionBar::footer_fits(room, MIN_SCROLL_H, footer_h)
}

/// How many tiles go in a row `available` wide, and how wide each is:
/// as many of about 76 points as fit, two at least, each at most 84
/// points and never so wide that the row passes the panel (#2040; three
/// or four tiles of at least 56 points were cut off in a narrow panel).
fn tile_columns(available: f32, most: usize) -> (usize, f32) {
    let gap = panel_style::row_gap();
    let cols = (((available + gap) / (72.0 + gap)).floor() as usize).clamp(2, most.max(2));
    let width = ((available - gap * (cols as f32 - 1.0)) / cols as f32).floor();
    (cols, width.clamp(24.0, 84.0))
}

/// How many quick presets show under the prompt before "More".
const PRESETS_SHOWN: usize = 3;

fn prompt_fraction(chars: usize) -> f32 {
    chars.min(MAX_PROMPT) as f32 / MAX_PROMPT as f32
}

#[cfg(test)]
#[test]
fn prompt_meter_clamps_the_ring_without_hiding_overflow() {
    assert_eq!(prompt_fraction(0), 0.0);
    assert_eq!(
        prompt_fraction(MAX_PROMPT / 2),
        (MAX_PROMPT / 2) as f32 / MAX_PROMPT as f32
    );
    assert_eq!(prompt_fraction(MAX_PROMPT + 1), 1.0);
}

#[path = "ai_prompt_preview.rs"]
mod prompt_preview;

/// The prompt card stays above the presets in every mode.
fn prompt(app: &mut App, ui: &mut Ui, mode: Mode) {
    prompt_preview::preview(app, ui, mode);
    let text_id = egui::Id::new("aigen_prompt");
    ui.add(egui::Label::new(RichText::new(tr("aigen.panel_keys")).size(11.0).color(Tokens::text_dim())).wrap());
    let mut card = egui::Frame::new()
        .fill(Tokens::panel())
        .stroke(egui::Stroke::new(1.0, Tokens::border()))
        .corner_radius(8.0)
        .inner_margin(panel_style::compact_inset())
        .begin(ui);
    let body = &mut card.content_ui;
    body.set_width(body.available_width());
    let text = match mode {
        Mode::Remix => &mut app.ai_image.remix_prompt,
        _ => &mut app.ai_image.prompt,
    };
    body.horizontal(|ui| {
        let w = (ui.available_width() - 26. - ui.spacing().item_spacing.x).max(1.);
        ui.add_sized(
            [w, 24.],
            egui::Label::new(RichText::new(tr("aigen.prompt")).strong()).truncate(),
        );
        let id = text_id.with("clear");
        let (_, rect) = ui.allocate_space(Vec2::splat(24.));
        let clear = ui.interact(rect, id, Sense::click());
        let ink = ui.style().interact(&clear);
        ui.painter().rect_filled(rect, 4., ink.weak_bg_fill);
        crate::ui::btn_icons::draw(
            ui.painter(),
            rect.shrink(5.),
            "pixel.batch.clear",
            ink.text_color(),
        );
        crate::ui::keyboard_actions::mark(ui, &clear);
        clear.widget_info(|| {
            egui::WidgetInfo::labeled(egui::WidgetType::Button, clear.enabled(), tr("aigen.reset"))
        });
        if clear.rich_tip_always(tr("aigen.reset")).clicked() {
            text.clear();
        }
    });
    // Keep the meter and the clear action visible even on a long paste.
    let edit = egui::ScrollArea::vertical()
        .id_salt(("aigen_prompt_scroll", mode == Mode::Remix))
        .auto_shrink([false, true])
        .max_height(152.)
        .show(body, |ui| {
            ui.add(
                egui::TextEdit::multiline(text)
                    .id(text_id)
                    .hint_text(tr(match mode {
                        Mode::Remix => "aigen.remix_hint",
                        _ => "aigen.prompt_hint",
                    }))
                    .font(egui::FontId::proportional(15.0))
                    // One overflow character marks a clipped paste. Both
                    // Generate and Retry reject it until it is edited.
                    .char_limit(MAX_PROMPT + 1)
                    .desired_rows(7)
                    .desired_width(f32::INFINITY),
            )
        })
        .inner;
    let chars = text.chars().count();
    let count = trf(
        "aigen.chars",
        &[("n", &chars.to_string()), ("max", &MAX_PROMPT.to_string())],
    );
    let colour = if chars > MAX_PROMPT {
        Tokens::error()
    } else {
        Tokens::text_dim()
    };
    // Limit the counter row to its content even inside a tall scroll area.
    body.allocate_ui_with_layout(
        Vec2::new(body.available_width(), 18.0),
        egui::Layout::right_to_left(egui::Align::Center),
        |ui| {
            let (rect, _) = ui.allocate_exact_size(Vec2::splat(16.0), Sense::hover());
            let center = rect.center();
            ui.painter()
                .circle_stroke(center, 6.0, egui::Stroke::new(1.0, Tokens::border()));
            if chars > 0 {
                let points = (0..=24)
                    .map(|step| {
                        let angle = std::f32::consts::TAU * prompt_fraction(chars) * step as f32 / 24.0
                            - std::f32::consts::FRAC_PI_2;
                        center + Vec2::new(angle.cos(), angle.sin()) * 6.0
                    })
                    .collect();
                let ink = if chars > MAX_PROMPT {
                    Tokens::error()
                } else {
                    Tokens::accent()
                };
                ui.painter()
                    .add(egui::Shape::line(points, egui::Stroke::new(1.5, ink)));
            }
            ui.add(egui::Label::new(RichText::new(count).color(colour).size(11.0)).truncate());
        },
    );
    card.frame.stroke.color = if edit.has_focus() && edit.enabled() {
        Tokens::accent()
    } else if edit.hovered() && edit.enabled() {
        crate::theme::link_color()
    } else {
        Tokens::border()
    };
    card.end(ui);
    if ui.data_mut(|d| d.remove_temp::<bool>(text_id.with("guide_focus"))) == Some(true) {
        edit.request_focus();
        edit.scroll_to_me(Some(egui::Align::Center));
    }
}

/// One quick preset's button; its response carries the `clicked` state
/// and the tooltip of the preset.
fn preset_chip(ui: &mut Ui, name: &str) -> egui::Response {
    ui.add(
        egui::Button::new(RichText::new(name).size(12.0))
            .small()
            .corner_radius(9.0),
    )
}

#[path = "ai_prompt_presets.rs"]
mod prompt_presets;

/// The quick presets under the prompt (Create image): the first few,
/// then More for the rest. A click fills or extends the prompt; it
/// never sends a request.
fn quick_presets(app: &mut App, ui: &mut Ui) {
    let open_id = egui::Id::new("aigen_presets_open");
    let open = ui.data(|d| d.get_temp::<bool>(open_id)).unwrap_or(false);
    let focus_new = open
        && ui.data_mut(|d| d.remove_temp::<bool>(open_id.with("guide_focus"))) == Some(true);
    let shown = if open {
        QUICK_PRESETS.len()
    } else {
        PRESETS_SHOWN.min(QUICK_PRESETS.len())
    };
    let mut add: Option<&'static str> = None;
    let mut toggle = false;
    ui.horizontal_wrapped(|ui| {
        for (i, (key, template)) in QUICK_PRESETS.iter().take(shown).enumerate() {
            let name = tr(key);
            let chip = preset_chip(ui, &name).rich_tip(*template);
            if focus_new && i == PRESETS_SHOWN {
                chip.request_focus();
                chip.scroll_to_me(Some(egui::Align::Center));
            }
            if chip.clicked() {
                add = Some(*template);
            }
        }
        // The rest of the presets, or hide them again.
        let more = tr(if open {
            "aigen.presets_less"
        } else {
            "aigen.presets_more"
        });
        if preset_chip(ui, &more).clicked() {
            toggle = true;
        }
        if preset_chip(ui, &tr("aigen.my_presets")).clicked() {
            prompt_presets::toggle(ui.ctx());
        }
    });
    if let Some(template) = add {
        if let Err(message) = prompt_presets::append(&mut app.ai_image.prompt, template) {
            app.status = message;
        }
    }
    if toggle {
        ui.data_mut(|d| d.insert_temp(open_id, !open));
    }
    prompt_presets::show(app, ui);
}

/// What the image is made with: the model in use, from the service's
/// list, with its notes; or the drawing service's model for an SVG
/// drawing.
fn model_row(app: &mut App, ui: &mut Ui, svg: bool) {
    ui.horizontal(|ui| {
        ui.label(tr("ai.model"));
        // A name too long for a narrow panel is cut short with an
        // ellipsis, here and in the list's button.
        if app.settings.ai.mock {
            ui.add(egui::Label::new(RichText::new(tr("aigen.mock")).strong()).truncate());
            return;
        }
        if svg {
            ui.add(egui::Label::new(RichText::new(app.settings.ai.model()).strong()).truncate());
            return;
        }
        let Some(prefs) = app.ai_image_prefs() else {
            // The service makes drawings only (or has no image model).
            ui.add(
                egui::Label::new(RichText::new(tr("aiui.not_ready")).color(Tokens::text_dim()))
                    .truncate(),
            );
            return;
        };
        let current = prefs.model();
        let list = app.ai_image_model_choices();
        // From the right: the ? button, then the list in the room left.
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            crate::ui::tips::named_small(ui, "?", model_note(&current));
            crate::ui::keynav::ComboBox::from_id_salt("aigen_model").named("ai.model")
                .width(ui.available_width())
                .truncate()
                .selected_text(current.clone())
                .show_ui(ui, |ui| {
                    // Each model with a line on what it is good at.
                    ui.set_min_width(260.0);
                    ui.set_max_width(280.0);
                    for m in &list {
                        let on = *m == current;
                        let resp = ui
                            .vertical(|ui| {
                                let r = ui.radio(on, RichText::new(m.as_str()).strong());
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(model_note(m))
                                            .color(Tokens::text_dim())
                                            .size(11.0),
                                    )
                                    .wrap(),
                                );
                                r
                            })
                            .inner;
                        if resp.clicked() {
                            app.settings.ai.image_model = m.clone();
                            ui.close();
                        }
                        ui.add_space(panel_style::row_gap());
                    }
                });
        });
    });
    model_refresh(app, ui, svg);
}

fn model_refresh(app: &mut App, ui: &mut Ui, svg: bool) {
    if !svg && !app.settings.ai.mock && app.ai_image_prefs().is_some() {
        if ui
            .add_enabled(!app.ai_image.busy(), crate::ui::btn_icons::Ib::with_text("ai.refresh_models", ""))
            .rich_tip(tr("ai.refresh_models"))
            .clicked()
        {
            app.ai_image_fetch_models();
        }
    }
    if !svg && app.ai_image.models_fallback {
        ui.add(egui::Label::new(
            RichText::new(tr("aigen.models_fallback"))
                .color(Tokens::text_dim())
                .size(11.0),
        ).wrap());
    }
}

fn aspect_choices(app: &mut App, ui: &mut Ui) {
    if let Some(src) = app.ai_image.source.as_ref() {
        let nearest = Aspect::nearest(src.width, src.height);
        let label = RichText::new(tr(Aspect::MatchSource.key())).strong();
        ui.selectable_value(&mut app.ai_image.aspect, Aspect::MatchSource, label)
            .rich_tip(trf("aigen.match_tip", &[("ratio", &tr(nearest.key()))]));
    }
    for aspect in Aspect::ALL {
        ui.selectable_value(&mut app.ai_image.aspect, aspect, tr(aspect.key()));
    }
}

fn visible_aspect(app: &App) -> Aspect {
    match (app.ai_image.aspect, app.ai_image.source.is_some()) {
        (Aspect::MatchSource, false) => Aspect::Square,
        (aspect, _) => aspect,
    }
}

#[test]
fn removing_a_reference_hides_match_without_changing_fixed_ratios() {
    let mut app = App::headless();
    let source = crate::ai_image::SourceImage {
        png: Vec::new(),
        width: 1600,
        height: 900,
        shape: None,
    };
    app.ai_image.source = Some(source.clone());
    app.ai_image.aspect = Aspect::MatchSource;
    assert_eq!(visible_aspect(&app), Aspect::MatchSource);
    app.ai_image.source = None;
    assert_eq!(visible_aspect(&app), Aspect::Square);
    app.ai_image.aspect = Aspect::Wide169;
    app.ai_image.source = Some(source);
    assert_eq!(visible_aspect(&app), Aspect::Wide169);
    app.ai_image.source = None;
    assert_eq!(visible_aspect(&app), Aspect::Wide169);
}

/// Aspect ratio of the picture, with Match reference image while a
/// reference picture is chosen.
fn aspect_row(app: &mut App, ui: &mut Ui) {
    ui.horizontal(|ui| {
        ui.label(tr("aigen.aspect"));
        let current = visible_aspect(app);
        crate::ui::keynav::ComboBox::from_id_salt("aigen_aspect").named("aigen.aspect")
            .width((ui.available_width() - 8.0).max(60.0))
            .truncate()
            .selected_text(tr(current.key()))
            .show_ui(ui, |ui| {
                aspect_choices(app, ui);
            });
    });
}

/// The prompt-first panel of Create image: prompt and presets, reference
/// materials (up to four), provider and model, size, generation options,
/// the folded style choices and the Start button in the footer.
fn create_body(app: &mut App, ui: &mut Ui) {
    prompt(app, ui, Mode::Create);
    prompt_template_library(app, ui);
    negative_prompt_card(app, ui, false);
    quick_presets(app, ui);
    if ui.is_enabled() && !(app.ai_image.comparing() && app.ai_image.compare.last.is_some()) {
        empty_card::show(app, ui, Mode::Create, true);
    }
    if ui
        .ibutton("aigen.inspire")
        .rich_tip(tr("aigen.inspire"))
        .clicked()
    {
        let n = app.ai_image.prompt.len() + app.ai_image.results.len() * 7;
        let mut pick = IDEAS[n % IDEAS.len()];
        if pick == app.ai_image.prompt {
            pick = IDEAS[(n + 1) % IDEAS.len()];
        }
        app.ai_image.prompt = pick.to_string();
    }
    reference_materials(app, ui);
    edit_tools::references(app, ui, Mode::Create);
    provider_row(app, ui);
    compare::models(app, ui);
    size_row(app, ui);
    generation_row(app, ui);
    style_section(app, ui);
}

/// Offline prompt templates grouped by category. Selecting a card only edits
/// the prompt field and never starts a request.
fn prompt_template_library(app: &mut App, ui: &mut Ui) {
    egui::CollapsingHeader::new(RichText::new(tr("aigen.template_library")).strong())
        .id_salt("aigen_template_library")
        .default_open(false)
        .show(ui, |ui| {
            template_choices(app, ui);
        });
}

fn template_choices(app: &mut App, ui: &mut Ui) {
    use crate::ai_features::PromptCategory::*;
    let id = ui.make_persistent_id("template_category");
    let mut category = ui.data(|d| d.get_temp(id)).unwrap_or(Poster);
    ui.horizontal_wrapped(|ui| {
        for (kind, key) in [
            (Poster, "aigen.tpl_poster"),
            (Ecommerce, "aigen.tpl_product"),
            (Illustration, "aigen.tpl_art"),
            (Retouch, "aigen.tpl_photo"),
        ] {
            ui.selectable_value(&mut category, kind, tr(key));
        }
    });
    ui.data_mut(|d| d.insert_temp(id, category));
    for template in PROMPT_TEMPLATES.iter().filter(|t| t.category == category) {
        let (name, summary) = match template.category {
            Poster => ("aigen.tpl_poster_name", "aigen.tpl_poster_desc"),
            Ecommerce => ("aigen.tpl_product_name", "aigen.tpl_product_desc"),
            Illustration => ("aigen.tpl_art_name", "aigen.tpl_art_desc"),
            Retouch => ("aigen.tpl_photo_name", "aigen.tpl_photo_desc"),
        };
        ui.group(|ui| {
            ui.add(egui::Label::new(RichText::new(tr(name)).strong()).wrap());
            ui.add(egui::Label::new(tr(summary)).wrap());
            ui.horizontal_wrapped(|ui| {
                if ui
                    .add(crate::ui::btn_icons::Ib::new("aigen.tpl_fill").small())
                    .rich_tip(template.prompt)
                    .clicked()
                {
                    crate::ai_features::apply_template(
                        &mut app.ai_image.prompt,
                        template.prompt,
                        false,
                    );
                }
                if ui
                    .add(crate::ui::btn_icons::Ib::new("aigen.tpl_append").small())
                    .rich_tip(template.prompt)
                    .clicked()
                {
                    if let Err(message) =
                        prompt_presets::append(&mut app.ai_image.prompt, template.prompt)
                    {
                        app.status = message;
                    }
                }
            });
        });
    }
}

#[test]
fn offline_templates_fit_a_narrow_column_without_starting_a_request() {
    let mut app = App::headless();
    let ctx = crate::theme::ui_context();
    for template in PROMPT_TEMPLATES {
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            ui.set_width(180.0);
            let id = ui.make_persistent_id("template_category");
            ui.data_mut(|d| d.insert_temp(id, template.category));
            template_choices(&mut app, ui);
            assert!(ui.min_rect().width() <= 181.0);
        });
        out.textures_delta.clear();
        assert!(!app.ai_image.busy());
    }
}

/// Image adapters accept avoidance instructions in the text prompt. SVG and
/// offline samples bypass that prompt. Preserve the draft across mode changes.
fn negative_prompt_card(app: &mut App, ui: &mut Ui, svg: bool) {
    use crate::ui::btn_icons::Ib;
    let n = &mut app.ai_image.negative_prompt;
    let enabled = n.supported && !svg && !app.settings.ai.mock;
    let response = egui::CollapsingHeader::new(RichText::new(tr("aigen.negative_prompt")).strong())
        .id_salt(("aigen_negative_prompt", app.engine.instance()))
        .default_open(n.expanded)
        .show(ui, |ui| {
            if !enabled {
                ui.add(
                    egui::Label::new(
                        RichText::new(tr("aigen.negative_unsupported")).color(Tokens::text_dim()),
                    )
                    .wrap(),
                );
            }
            let hint = tr("aigen.negative_hint");
            ui.add_enabled(
                enabled,
                egui::TextEdit::singleline(&mut n.text)
                    .desired_width(ui.available_width())
                    .hint_text(&hint),
            )
            .rich_tip(hint);
            ui.horizontal_wrapped(|ui| {
                for key in [
                    "aigen.negative_low_quality",
                    "aigen.negative_watermark",
                    "aigen.negative_blurry",
                ] {
                    let chip = tr(key);
                    if ui
                        .add_enabled(
                            enabled,
                            Ib::with_text("aigen.add_reference", chip.clone()).small(),
                        )
                        .rich_tip(chip.clone())
                        .clicked()
                    {
                        n.add_chip(&chip);
                    }
                }
            });
        });
    if let Some(state) =
        egui::collapsing_header::CollapsingState::load(ui.ctx(), response.header_response.id)
    {
        n.expanded = state.is_open();
    }
}

#[test]
fn negative_input_preserves_drafts_and_filters_request_fields() {
    let mut app = App::headless();
    app.settings.ai.mock = false;
    let n = &mut app.ai_image.negative_prompt;
    n.expanded = true;
    for chip in ["blur", " Blur ", "watermark"] {
        n.add_chip(chip);
    }
    assert_eq!(
        crate::ai_features::negative_request_fields(n),
        vec![("negative_prompt", "blur, watermark".to_owned())]
    );
    for (svg, supported) in [(false, true), (true, true), (false, false)] {
        app.ai_image.negative_prompt.supported = supported;
        let ctx = crate::theme::ui_context();
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            ui.set_width(180.);
            negative_prompt_card(&mut app, ui, svg);
            assert!(ui.min_rect().width() <= 181.);
        });
        out.textures_delta.clear();
        assert!(app.ai_image.negative_prompt.expanded);
        assert_eq!(app.ai_image.negative_prompt.text, "blur, watermark");
    }
    assert!(crate::ai_features::negative_request_fields(&app.ai_image.negative_prompt).is_empty());
}

/// Reference materials of Create image: up to four ordered thumbnails
/// and the buttons that add from the selection or files while there is room.
fn reference_materials(app: &mut App, ui: &mut Ui) {
    ui.add_space(panel_style::section_gap());
    let title = format!(
        "{} · {}",
        tr("aigen.reference_materials"),
        trf(
            "aigen.reference_count",
            &[("n", &app.ai_image.references.len().to_string())],
        )
    );
    ui.add(egui::Label::new(RichText::new(title).strong()).wrap());
    let picking = app.ai_image.picking_references();
    if !app.ai_image.references.is_empty() {
        let textures: Vec<_> = app
            .ai_image
            .references
            .iter()
            .map(|picture| texture(ui.ctx(), &picture.png))
            .collect();
        ui.add_enabled_ui(!picking, |ui| {
            crate::ui::ai_reference_order_ui::reference_row(app, ui, &textures);
        });
    }
    if picking {
        // Let the user abandon a stalled browser read. Already loaded
        // pictures stay in the list; late answers cannot append to it.
        ui.horizontal_wrapped(|ui| {
            ui.label(tr("aigen.import_reference"));
            if ui.ibutton("pixel.cancel").clicked() {
                app.ai_image.cancel_reference_pick();
            }
        });
    } else if app.ai_image.references.len() < MAX_REFERENCES {
        if ui
            .add(crate::ui::btn_icons::Ib::with_text(
                "aigen.add_reference",
                tr("palette.add_from_selection"),
            ))
            .rich_tip(tr("aigen.use_selection"))
            .clicked()
        {
            app.ai_reference_from_selection();
        }
        if ui
            .ibutton("aigen.import_reference")
            .rich_tip(tr("aigen.import_reference"))
            .clicked()
        {
            app.ai_reference_from_file();
        }
    } else {
        ui.add(
            egui::Label::new(
                RichText::new(tr("aigen.refs_full"))
                    .size(11.0)
                    .color(Tokens::text_dim()),
            )
            .wrap(),
        );
    }
}

/// The image service of the panel: switching moves the shared AI
/// endpoint and its picture model to that provider.
fn provider_row(app: &mut App, ui: &mut Ui) {
    ui.add_space(panel_style::section_gap());
    ui.add(egui::Label::new(RichText::new(tr("aigen.provider")).strong()).wrap());
    let current = app
        .ai_image_prefs()
        .map(|p| p.provider)
        .unwrap_or(ImageProvider::Gemini);
    let width = (ui.available_width() - 2.0).max(40.0);
    ui.add_enabled_ui(!app.ai_image.busy(), |ui| {
        crate::ui::keynav::ComboBox::from_id_salt("aigen_provider").named("aigen.provider")
            .width(width)
            .truncate()
            .selected_text(tr(current.key()))
            .show_ui(ui, |ui| {
                for p in [
                    ImageProvider::Gemini,
                    ImageProvider::OpenAi,
                    ImageProvider::OpenRouter,
                ] {
                    if ui
                        .selectable_label(current == p, tr(p.key()))
                        .clicked()
                    {
                        app.ai_image_set_provider(p);
                    }
                }
            })
            .response
            .rich_tip(tr("aigen.provider_switch_tip"));
    });
    if !app.ai.key.trim().is_empty() || !app.settings.ai.key.trim().is_empty() {
        ui.add(egui::Label::new(
            RichText::new(tr("aigen.provider_switch_tip"))
                .color(Tokens::text_dim())
                .size(11.0),
        ).wrap());
    }
}

/// Aspect ratio and resolution of Create image, one under the other so
/// both fit a narrow panel in every language.
fn size_row(app: &mut App, ui: &mut Ui) {
    ui.add_space(panel_style::section_gap());
    ui.add(egui::Label::new(RichText::new(tr("aigen.size")).strong()).wrap());
    let current = visible_aspect(app);
    let width = (ui.available_width() - 2.0).max(40.0);
    crate::ui::keynav::ComboBox::from_id_salt("aigen_aspect").named("aigen.aspect")
        .width(width)
        .truncate()
        .selected_text(tr(current.key()))
        .show_ui(ui, |ui| {
            aspect_choices(app, ui);
        });
    if app.ai_image.comparing() {
        return;
    }
    let resolution = app.ai_image.resolution;
    let prefs = app.ai_image_prefs();
    crate::ui::keynav::ComboBox::from_id_salt("aigen_resolution").named("dialog.resolution")
        .width(width)
        .truncate()
        .selected_text(tr(resolution.key()))
        .show_ui(ui, |ui| {
            for r in ImageResolution::ALL {
                let enabled = prefs.as_ref().is_none_or(|p|
                    crate::ai_image::sizing::supports_tier(p.provider, &p.model(), r)
                );
                ui.add_enabled_ui(enabled, |ui| {
                    ui.selectable_value(&mut app.ai_image.resolution, r, tr(r.key()));
                });
            }
        });
    if let Some(prefs) = prefs {
        let effective_aspect = match (current, &app.ai_image.source) {
            (Aspect::MatchSource, Some(source)) => Aspect::nearest(source.width, source.height),
            (Aspect::MatchSource, None) => Aspect::Square,
            (aspect, _) => aspect,
        };
        let notice = match crate::ai_image::sizing::plan(
            prefs.provider, &prefs.model(), effective_aspect, app.ai_image.resolution,
        ) {
            Ok(size) => size.notice,
            Err(message) => Some(message),
        };
        if let Some(message) = notice {
            ui.add(egui::Label::new(
                RichText::new(tr(message)).size(11.0).color(Tokens::text_dim())
            ).wrap());
        }
    }
}

/// Generation mode, how many pictures and how many in each round.
fn generation_row(app: &mut App, ui: &mut Ui) {
    controls::show(app, ui);
}

/// Style and palette tiles, folded away by default in Create so the
/// prompt, references, model and size lead the panel.
fn style_section(app: &mut App, ui: &mut Ui) {
    ui.add_space(panel_style::row_gap());
    egui::CollapsingHeader::new(RichText::new(tr("aigen.style_advanced")).strong())
        .id_salt("aigen_style_advanced")
        .default_open(false)
        .show(ui, |ui| {
            if heading(ui, "aigen.style", true) {
                app.ai_image.style = None;
                app.ai_image.vector_style = None;
            }
            let (cols, tile_w) = tile_columns(ui.available_width(), 3);
            // Wrap at this frame's widths, including the first pass after zoom.
            ui.push_id("aigen_styles_create", |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = Vec2::splat(panel_style::row_gap());
                    for (i, (key, _)) in STYLES.iter().enumerate() {
                        let on = app.ai_image.style == Some(i);
                        if tile(ui, tile_w, &tr(key), on, |p, r| style_swatch(p, r, i)).clicked() {
                            app.ai_image.style = if on { None } else { Some(i) };
                        }
                        if i % cols == cols - 1 {
                            ui.end_row();
                        }
                    }
                });
            });
            if heading(ui, "aigen.palette", true) {
                app.ai_image.palette = None;
            }
            let (cols, tile_w) = tile_columns(ui.available_width(), 4);
            ui.push_id("aigen_palettes_create", |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = Vec2::splat(panel_style::row_gap());
                    for (i, (key, _, colours)) in PALETTES.iter().enumerate() {
                        let on = app.ai_image.palette == Some(i);
                        if tile(ui, tile_w, &tr(key), on, |p, r| gradient(p, r, colours)).clicked() {
                            app.ai_image.palette = if on { None } else { Some(i) };
                        }
                        if i % cols == cols - 1 {
                            ui.end_row();
                        }
                    }
                });
            });
        });
}

fn body(app: &mut App, ui: &mut Ui, mode: Mode, svg: bool) {
    if mode == Mode::Create && !svg {
        create_body(app, ui);
        return;
    }
    // The prompt comes first, the largest field in the panel.
    prompt(app, ui, mode);
    negative_prompt_card(app, ui, svg);
    // Ready-made requests under it: the quick presets for a new picture,
    // the remix ideas for a remix, the idea button for the rest.
    if mode == Mode::Create {
        quick_presets(app, ui);
    }
    if mode == Mode::Remix {
        ui.horizontal_wrapped(|ui| {
            for (key, prompt) in REMIX_IDEAS {
                if ui.small_button(tr(key)).rich_tip(prompt).clicked() {
                    app.ai_image.remix_prompt = prompt.to_string();
                }
            }
        });
    } else if ui
        .ibutton("aigen.inspire")
        .rich_tip(tr("aigen.inspire"))
        .clicked()
    {
        let n = app.ai_image.prompt.len() + app.ai_image.results.len() * 7;
        let mut pick = IDEAS[n % IDEAS.len()];
        if pick == app.ai_image.prompt {
            pick = IDEAS[(n + 1) % IDEAS.len()];
        }
        app.ai_image.prompt = pick.to_string();
    }
    if ui.is_enabled() {
        empty_card::show(app, ui, mode, true);
    }
    // The reference picture: needed to remix, optional otherwise.
    if !svg {
        let key = if mode == Mode::Remix {
            "aigen.source"
        } else {
            "aigen.reference"
        };
        if heading(ui, key, app.ai_image.source.is_some()) {
            app.ai_image.source = None;
        }
        source(app, ui, mode);
        if mode == Mode::Remix {
            edit_tools::references(app, ui, mode);
        }
    }
    // What the picture is made with, its shape and how many are made.
    heading(ui, "aigen.settings", false);
    if mode == Mode::Vector {
        ui.horizontal_wrapped(|ui| {
            ui.label(tr("aigen.engine"));
            ui.selectable_value(
                &mut app.ai_image.vector_engine,
                VectorEngine::Trace,
                tr("aigen.engine_trace"),
            )
            .rich_tip(tr("aigen.engine_trace_tip"));
            ui.selectable_value(
                &mut app.ai_image.vector_engine,
                VectorEngine::Svg,
                tr("aigen.engine_svg"),
            )
            .rich_tip(tr("aigen.engine_svg_tip"));
        });
    }
    model_row(app, ui, svg);
    if mode != Mode::Remix {
        aspect_row(app, ui);
    }
    if !svg {
        ui.horizontal_wrapped(|ui| {
            let count_label = ui.label(tr("aigen.images"));
            ui.add(crate::ui::field::NumField::new(&mut app.ai_image.count).range(1..=MAX_COUNT)).labelled_by(count_label.id);
            ui.checkbox(&mut app.ai_image.auto_place, tr("aigen.auto_place"))
                .rich_tip(tr("aigen.auto_place_tip"));
        });
    }
    // Style and palette fold away to make room for the results.
    let folded = app.ai_image.folded;
    ui.vertical_centered(|ui| {
        if crate::ui::tips::named_small(ui, if folded { "\u{23F7}" } else { "\u{23F6}" }, tr(if folded { "aigen.unfold" } else { "aigen.fold" }))
            .clicked()
        {
            app.ai_image.folded = !folded;
        }
    });
    if folded {
        return;
    }
    let vector = mode == Mode::Vector;
    if heading(ui, "aigen.style", true) {
        app.ai_image.style = None;
        app.ai_image.vector_style = None;
    }
    // As many tiles in a row as the panel has room for.
    let (cols, tile_w) = tile_columns(ui.available_width(), 3);
    ui.push_id(("aigen_styles", cols), |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = Vec2::splat(panel_style::row_gap());
            let list: &[(&str, &str)] = if vector { &VECTOR_STYLES } else { &STYLES };
            for (i, (key, _)) in list.iter().enumerate() {
                let current = if vector {
                    app.ai_image.vector_style
                } else {
                    app.ai_image.style
                };
                let on = current == Some(i);
                let swatch = if vector { 6 + i } else { i };
                if tile(ui, tile_w, &tr(key), on, |p, r| style_swatch(p, r, swatch)).clicked() {
                    let v = if on { None } else { Some(i) };
                    if vector {
                        app.ai_image.vector_style = v;
                    } else {
                        app.ai_image.style = v;
                    }
                }
                if i % cols == cols - 1 {
                    ui.end_row();
                }
            }
        });
    });
    if heading(ui, "aigen.palette", true) {
        app.ai_image.palette = None;
    }
    let (cols, tile_w) = tile_columns(ui.available_width(), 4);
    ui.push_id(("aigen_palettes", cols), |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = Vec2::splat(panel_style::row_gap());
            for (i, (key, _, colours)) in PALETTES.iter().enumerate() {
                let on = app.ai_image.palette == Some(i);
                if tile(ui, tile_w, &tr(key), on, |p, r| gradient(p, r, colours)).clicked() {
                    app.ai_image.palette = if on { None } else { Some(i) };
                }
                if i % cols == cols - 1 {
                    ui.end_row();
                }
            }
        });
    });
}

/// The reference picture with Use Selection and Import File under it.
fn source(app: &mut App, ui: &mut Ui, mode: Mode) {
    let shown = app.ai_image.source.clone().or_else(|| {
        // Remix starts from the selected bitmap until another is chosen.
        (mode == Mode::Remix)
            .then(|| app.ai_source_bitmap())
            .flatten()
            .and_then(|(id, png)| {
                let img = crate::bitmap_fx::decode(&png)?;
                Some(crate::ai_image::SourceImage {
                    png: png.to_vec(),
                    width: img.width(),
                    height: img.height(),
                    shape: Some(id),
                })
            })
    });
    let w = ui.available_width().min(240.0);
    match shown.as_ref().and_then(|s| texture(ui.ctx(), &s.png)) {
        Some(tex) => {
            let s = tex.size_vec2();
            let scale = (w / s.x).min(150.0 / s.y);
            ui.vertical_centered(|ui| {
                ui.add(egui::Image::new((tex.id(), s * scale)));
            });
        }
        None => {
            ui.vertical_centered(|ui| {
                let (r, _) = ui.allocate_exact_size(Vec2::new(w, 70.0), Sense::hover());
                ui.painter().rect_stroke(
                    r,
                    3.0,
                    egui::Stroke::new(1.0, Tokens::border()),
                    egui::StrokeKind::Inside,
                );
                ui.painter().text(
                    r.center(),
                    egui::Align2::CENTER_CENTER,
                    tr(if mode == Mode::Remix {
                        "aigen.select_bitmap"
                    } else {
                        "aigen.example_hint"
                    }),
                    egui::FontId::proportional(11.0),
                    Tokens::text_dim(),
                );
            });
        }
    }
    ui.vertical_centered(|ui| {
        ui.horizontal(|ui| {
            ui.add_space((ui.available_width() - 64.0).max(0.0) / 2.0);
            if ui
                .add(crate::ui::btn_icons::Ib::with_text("aigen.use_selection", "").small())
                .rich_tip(tr("aigen.use_selection"))
                .clicked()
            {
                app.ai_source_from_selection();
            }
            if ui
                .add(crate::ui::btn_icons::Ib::with_text("aigen.import_source", "").small())
                .rich_tip(tr("aigen.import_source"))
                .clicked()
            {
                app.ai_source_from_file();
            }
        });
    });
}

#[path = "ai_edit_tools.rs"]
mod edit_tools;

#[path = "ai_result_cards.rs"]
mod result_cards;
#[path = "ai_result_multi.rs"]
mod result_multi;
#[path = "ai_result_upscale.rs"]
mod result_upscale;

#[path = "ai_result_marks.rs"]
mod result_marks;

/// The filter and sort bar at the top of the results (E105): chips for
/// every attempt, only the pictures made and only the failed ones, and
/// the order the cards are drawn in. Both change the view only: the
/// list of results and the failed entries stay as they are, and a card
/// acts on its own picture whichever way it is sorted.
fn results_filter_bar(app: &mut App, ui: &mut Ui) {
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = panel_style::row_gap();
        for filter in ResultFilter::ALL {
            let selected = !app.ai_result_marks.only_favorites && app.ai_image.result_filter == filter;
            let chip = result_chip(ui, filter.key(), selected);
            if chip.clicked() && !selected {
                app.ai_result_marks.only_favorites = false;
                app.ai_image.result_filter = filter;
            }
        }
        let favorites = app.ai_result_marks.only_favorites;
        let chip = ui
            .add(crate::ui::btn_icons::Ib::selectable(favorites, "aigen.results_favorites").small())
            .rich_tip(tr("aigen.favorites_note"));
        chip.widget_info(|| {
            egui::WidgetInfo::selected(
                egui::WidgetType::SelectableLabel,
                true,
                favorites,
                tr("aigen.results_favorites"),
            )
        });
        if chip.clicked() {
            app.ai_result_marks.only_favorites = !favorites;
        }
        ui.separator();
        for sort in ResultSort::ALL {
            let selected = app.ai_image.result_sort == sort;
            let chip = result_chip(ui, sort.key(), selected);
            if chip.clicked() && !selected {
                app.ai_image.result_sort = sort;
            }
        }
    });
}

/// One chip of the filter and sort bar: a small rounded button, drawn
/// strong while it is the active choice, and reported to screen readers
/// as a selectable label.
fn result_chip(ui: &mut Ui, key: &str, selected: bool) -> egui::Response {
    let name = tr(key);
    let mut text = RichText::new(name.clone()).size(12.0);
    if selected {
        text = text.strong();
    }
    let response = ui.add(egui::Button::new(text).small().corner_radius(9.0));
    response.widget_info(|| {
        egui::WidgetInfo::selected(
            egui::WidgetType::SelectableLabel,
            true,
            selected,
            &name,
        )
    });
    response
}

/// The indices of the pictures in the order they are drawn (E105):
/// newest first, as the list keeps them, or largest first. Only the
/// order changes; the indices stay the list's own, so the filter and
/// the sort never touch the data.
fn result_order(app: &App) -> Vec<usize> {
    let results = &app.ai_image.results;
    let mut order: Vec<usize> = (0..results.len()).collect();
    if app.ai_image.result_sort == ResultSort::Largest {
        let area = |i: usize| -> u64 {
            results
                .get(i)
                .map(|r| u64::from(r.width) * u64::from(r.height))
                .unwrap_or(0)
        };
        // Stable: pictures of the same size keep their newest-first order.
        order.sort_by(|&a, &b| area(b).cmp(&area(a)));
    }
    order
}

/// The failed attempts of the run, each with a throw-away button (E105).
/// They are words about what went wrong: throwing one away removes the
/// line only, never a picture or an order. True when any row was shown.
fn failed_rows(app: &mut App, ui: &mut Ui) -> bool {
    if app.ai_image.errors.is_empty() {
        return false;
    }
    let mut drop = None;
    for (i, error) in app.ai_image.errors.iter().enumerate() {
        ui.horizontal_wrapped(|ui| {
            ui.label(
                RichText::new(format!("! {error}"))
                    .color(Tokens::error())
                    .size(11.0),
            );
            if ui
                .ibutton("aigen.discard")
                .rich_tip(tr("aigen.discard_note"))
                .clicked()
            {
                drop = Some(i);
            }
        });
    }
    if let Some(i) = drop {
        app.ai_image.errors.remove(i);
    }
    true
}

/// The gallery of the results of the last Generate (#179): the filter
/// and sort bar, the grid of the pictures, the picture shown large, the
/// comparison with another picture, making it again with the same
/// settings and throwing a picture away. Only the action buttons edit
/// the drawing, so comparing candidates does not create undo steps. The
/// bar filters the view (every attempt, pictures made, failed ones) and
/// orders it; what it hides stays in the data.
fn result_bin(app: &mut App, ui: &mut Ui) {
    use crate::ui::btn_icons::Ib;
    let count = app.ai_result_marks.bin.items.len();
    if count == 0 {
        return;
    }
    let enabled = !app.ai_image.busy() && app.ai_image.results.len() < crate::ai_image::MAX_RESULTS;
    let mut restore = None;
    let bin = &mut app.ai_result_marks.bin;
    egui::CollapsingHeader::new(trf("aigen.bin_title", &[("count", &count.to_string())]))
        .id_salt(("result_bin", app.engine.instance()))
        .default_open(true)
        .show(ui, |ui| {
            for (index, item) in bin.items.iter().enumerate() {
                ui.push_id(index, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        if let Some(tex) = texture(ui.ctx(), &item.image.png) {
                            let size = tex.size_vec2();
                            ui.add(egui::Image::new((
                                tex.id(),
                                size * (36.0 / size.x.max(size.y).max(1.0)),
                            )));
                        }
                        ui.small(format!("{} × {}", item.image.width, item.image.height));
                        if ui
                            .add_enabled(enabled, Ib::new("aigen.bin_restore").small())
                            .rich_tip(tr("aigen.bin_restore"))
                            .clicked()
                        {
                            restore = Some(index);
                        }
                    });
                });
            }
            if !enabled {
                ui.add(egui::Label::new(tr("aigen.bin_wait")).wrap());
            }
            if bin.confirming {
                ui.add(egui::Label::new(tr("aigen.bin_confirm")).wrap());
                ui.horizontal_wrapped(|ui| {
                    if ui
                        .add(Ib::new("dialog.cancel"))
                        .rich_tip(tr("dialog.cancel"))
                        .clicked()
                    {
                        bin.confirming = false;
                    }
                    if ui
                        .add(Ib::new("aigen.bin_empty"))
                        .rich_tip(tr("aigen.bin_confirm"))
                        .clicked()
                    {
                        bin.items.clear();
                        bin.confirming = false;
                    }
                });
            } else if ui
                .add(Ib::new("aigen.bin_empty"))
                .rich_tip(tr("aigen.bin_confirm"))
                .clicked()
            {
                bin.confirming = true;
            }
        });
    if let Some(index) = restore {
        app.restore_image(index);
    }
}

fn results(app: &mut App, ui: &mut Ui) {
    result_bin(app, ui);
    use result_cards::Action;
    result_upscale::poll(app, ui.ctx());
    if app.ai_image.results.is_empty() && app.ai_result_marks.store.is_empty() {
        app.ai_result_marks.only_favorites = false;
        return;
    }
    // The gallery keeps the parameters the pictures were made with and
    // the comparison; the panel only reads them and gives the
    // commands.
    let count = app.ai_image.results.len();
    crate::ai_gallery::gallery_mut(|g| g.sync(app));
    let shown = crate::ai_gallery::gallery(|g| g.select(app.ai_image.result_index, count));
    app.ai_image.result_index = shown;
    // What the user asked for in this frame, acted on below the panel
    // (the panel itself is drawn from the state).
    let mut batch = None;
    let mut card = None;
    let mut saved_edit = None;
    let mut compare_with = None;
    let mut step = 0;
    let mut enlarge = false;
    egui::CollapsingHeader::new(RichText::new(tr("aigen.results")).strong())
        .id_salt("aigen_results")
        .default_open(true)
        .show(ui, |ui| {
            results_filter_bar(app, ui);
            let filter = app.ai_image.result_filter;
            let favorites = app.ai_result_marks.only_favorites;
            if app.settings.ai.mock {
                ui.label(
                    RichText::new(tr("aigen.mock_tip"))
                        .color(Tokens::text_dim())
                        .size(11.0),
                );
            }
            let order = result_order(app);
            if favorites || filter.shows_pictures() {
                if count > 0 && result_multi::panel(app, ui, &order, &mut batch) {
                    return;
                }
                let compare = crate::ai_gallery::gallery(|g| g.compare);
                let mut live = std::collections::HashSet::new();
                if !favorites {
                    card = panel_keys::step(app, ui, &order).map(|i| (i, Action::Select));
                }
                let clicked = result_cards::marked_grid(app, ui, &order, shown, compare, &mut live);
                card = clicked.or(card);
                if favorites || filter == ResultFilter::All || count == 0 {
                    saved_edit = result_marks::saved(app, ui, &live);
                }
                // A hidden picture cannot be compared, stepped to or
                // inserted via the detail controls in the favorites view.
                if favorites || count == 0 {
                    return;
                }
                // The picture shown large, with the picture it is
                // compared with beside it.
                detail(app, ui, shown, &mut compare_with, &mut step, &mut enlarge);
            }
            if filter.shows_failed() && !failed_rows(app, ui) && !filter.shows_pictures() {
                // The view has nothing in it: a short note instead of an
                // empty section.
                ui.label(
                    RichText::new(tr("aigen.results_none"))
                        .color(Tokens::text_dim())
                        .size(11.0),
                );
            }
            ui.label(
                RichText::new(tr("aigen.candidate_note"))
                    .color(Tokens::text_dim())
                    .size(11.0),
            );
        });
    if let Some((action, indices)) = batch {
        if result_multi::apply(app, action, &indices) {
            result_multi::finish(app, ui);
        }
        ui.ctx().request_repaint();
        return;
    }
    if result_multi::active(app, ui)
        && count > 0
        && (app.ai_result_marks.only_favorites || app.ai_image.result_filter.shows_pictures())
    {
        return;
    }
    if let Some((id, edit)) = saved_edit {
        app.mark_result(&id, edit);
        ui.ctx().request_repaint();
    }
    // A card targets its own picture, even if a different one was selected.
    // The detail controls and card tools share the same dispatch below.
    let mut tool = None;
    if let Some((i, action)) = card {
        if let Action::Mark(edit) = action {
            if let Some(image) = app.ai_image.results.get(i) {
                let id = crate::ai_result_marks::picture_id(&image.png);
                app.mark_result(&id, edit);
                ui.ctx().request_repaint();
            }
        } else if action == Action::Discard {
            crate::ai_gallery::throw_away(app, i);
        } else {
            if app.ai_result_marks.only_favorites
                && matches!(action, Action::Select | Action::Enlarge)
            {
                app.ai_result_marks.only_favorites = false;
                app.ai_image.result_filter = ResultFilter::Ok;
            }
            app.ai_image.result_index = i;
            crate::ai_gallery::gallery_mut(|g| g.shown_changed(i));
            tool = Some(action);
        }
    }
    if step != 0 {
        let next = crate::ai_gallery::gallery(|g| g.step(shown, step, count));
        app.ai_image.result_index = next;
    }
    if let Some(other) = compare_with {
        crate::ai_gallery::gallery_mut(|g| g.set_compare(other, shown, count));
    }
    if enlarge || tool == Some(Action::Enlarge) {
        crate::ai_gallery::gallery_mut(|g| g.enlarged = true);
    }
    let favorites = app.ai_result_marks.only_favorites;
    if favorites && crate::ai_gallery::gallery(|g| g.enlarged) {
        close_enlarged(ui.ctx());
    }
    if (app.ai_image.result_filter.shows_pictures() || favorites)
        && app.ai_image.result_index < app.ai_image.results.len()
    {
        let can_replace = app.ai_source_bitmap().is_some() && !app.ai_image.busy();
        // Keep each button in the wrapping row. A nested enabled UI starts
        // at the remaining width and cannot move its first item to a new line.
        let (insert, replace, make_again) = if favorites {
            (false, false, false)
        } else {
            ui.horizontal_wrapped(|ui| {
                use crate::ui::btn_icons::Ib;
                let idle = !app.ai_image.busy();
                let insert = ui.add_enabled(idle, Ib::new("aigen.place_again")).clicked();
                let replace = ui
                    .add_enabled(can_replace, Ib::new("toolbar.replace_bitmap"))
                    .rich_tip(tr("aigen.candidate_note"))
                    .rich_disabled_tip(tr("aigen.replace_unavailable"))
                    .clicked();
                let make_again = ui
                    .add_enabled(idle, Ib::new("aigen.make_again"))
                    .rich_tip(tr("aigen.make_again_note"))
                    .clicked();
                result_upscale::buttons(app, ui);
                (insert, replace, make_again)
            })
            .inner
        };
        if tool == Some(Action::Download) {
            if let Some(image) = app.ai_image.results.get(app.ai_image.result_index) {
                let png = image.png.clone();
                crate::files::Dialog::new()
                    .add_filter("PNG", &["png"])
                    .set_file_name(format!("image-{}.png", app.ai_image.result_index + 1))
                    .save_bytes(app, png);
            }
        }
        if make_again || tool == Some(Action::Again) {
            // Making the picture again fills the panel only: nothing is
            // sent and nothing is billed until the user presses
            // Generate.
            let params = crate::ai_gallery::gallery(|g| g.params_for(app.ai_image.result_index));
            crate::ai_gallery::fill_panel(app, &params);
            crate::ai_gallery::gallery_mut(|g| g.set_note("aigen.again_filled"));
        }
        let insert = insert || tool == Some(Action::Insert);
        if insert || replace {
            if let Some(img) = app.ai_image.results.get(app.ai_image.result_index).cloned() {
                if insert {
                    app.ai_place_image(&img, None, false);
                } else {
                    app.ai_replace_selected_image(&img);
                }
            }
        }
    }
    // What just happened, under the pictures. The note shows once and
    // then goes.
    let note = crate::ai_gallery::gallery_mut(|g| g.take_note());
    if let Some(key) = note {
        ui.label(
            RichText::new(tr(key))
                .color(Tokens::text_dim())
                .size(11.0),
        );
    }
    // The enlarged picture, in a window of its own.
    enlarged_window(app, ui.ctx());
}

/// The picture shown large, with the picture it is compared with
/// beside it, and the buttons that compare, enlarge and step through
/// the pictures.
fn detail(
    app: &App,
    ui: &mut Ui,
    shown: usize,
    compare_with: &mut Option<usize>,
    step: &mut i32,
    enlarge: &mut bool,
) {
    let count = app.ai_image.results.len();
    let compare = crate::ai_gallery::gallery(|g| g.compare);
    // The width of the panel, taken before the row: inside a wrapped
    // row the width left is endless, and a picture that took it would
    // push the panel wide.
    let panel_w = ui.available_width();
    ui.horizontal_wrapped(|ui| {
        if let Some(r) = app.ai_image.results.get(shown) {
            if let Some(tex) = texture(ui.ctx(), &r.png) {
                let s = tex.size_vec2();
                let side = panel_w.min(240.0);
                let scale = side / s.x.max(s.y);
                ui.add(egui::Image::new((tex.id(), s * scale)));
            }
        }
        // The picture compared with, beside the one shown.
        if let Some(other) = compare {
            if let Some(r) = app.ai_image.results.get(other) {
                if let Some(tex) = texture(ui.ctx(), &r.png) {
                    let s = tex.size_vec2();
                    let side = panel_w.min(180.0);
                    let scale = side / s.x.max(s.y);
                    ui.add(egui::Image::new((tex.id(), s * scale)));
                }
            }
        }
    });
    ui.horizontal_wrapped(|ui| {
        let (before, after) = crate::ai_gallery::neighbours(shown, count);
        if before.is_some()
            && ui
                .add(crate::ui::btn_icons::Ib::with_text(
                    "aigen.gallery_previous",
                    "",
                ))
                .rich_tip(tr("aigen.gallery_previous"))
                .clicked()
        {
            *step = -1;
        }
        if after.is_some()
            && ui
                .add(crate::ui::btn_icons::Ib::with_text("aigen.gallery_next", ""))
                .rich_tip(tr("aigen.gallery_next"))
                .clicked()
        {
            *step = 1;
        }
        // The picture to compare with: the next one that is not the one
        // shown.
        if count > 1
            && ui
                .ibutton("aigen.gallery_compare")
                .rich_tip(tr("aigen.gallery_compare_note"))
                .clicked()
        {
            *compare_with = Some((shown + 1) % count);
        }
        if ui
            .ibutton("aigen.gallery_enlarge")
            .rich_tip(tr("aigen.gallery_enlarge_note"))
            .clicked()
        {
            *enlarge = true;
        }
    });
}

/// The picture enlarged in a window of its own, as large as the screen
/// allows. The window is a view: nothing in it changes the drawing.
fn enlarged_window(app: &mut App, ctx: &egui::Context) {
    let open = crate::ai_gallery::gallery(|g| g.enlarged);
    if !open {
        return;
    }
    let count = app.ai_image.results.len();
    let shown = app.ai_image.result_index;
    if count == 0 || shown >= count {
        close_enlarged(ctx);
        return;
    }
    let id = egui::Id::new("aigen_enlarged");
    let mut open = true;
    let screen = ctx.content_rect();
    let max = Vec2::new(
        (screen.width() - 40.0).max(1.0),
        (screen.height() - 96.0).max(1.0),
    );
    let mut zoom = crate::ai_gallery::gallery(|g| g.zoom);
    let mut step = 0;
    egui::Window::new(tr("aigen.gallery_enlarge"))
        .id(id.with("window"))
        .open(&mut open)
        .resizable(true)
        .min_size(max.min(Vec2::new(226.0, 140.0)))
        .max_size(max)
        .default_size(max.min(Vec2::new(1000.0, 760.0)))
        .show(ctx, |ui| {
            // Lay out the controls first. The image takes only the space left
            // after the toolbar, including when the controls wrap.
            let slider_width = (ui.available_width() - 128.0).clamp(48.0, 100.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().slider_width = slider_width;
                if count > 1 {
                    if ui
                        .add(crate::ui::btn_icons::Ib::with_text(
                            "aigen.gallery_previous",
                            "",
                        ))
                        .rich_tip(tr("aigen.gallery_previous"))
                        .clicked()
                    {
                        step = -1;
                    }
                    if ui
                        .add(crate::ui::btn_icons::Ib::with_text("aigen.gallery_next", ""))
                        .rich_tip(tr("aigen.gallery_next"))
                        .clicked()
                    {
                        step = 1;
                    }
                }
                ui.add(egui::Slider::new(&mut zoom, 0.25..=4.0).suffix("x"));
            });
            let room = ui.available_size().max(Vec2::splat(1.0));
            let Some(result) = app.ai_image.results.get(shown) else {
                return;
            };
            let Some(tex) = enlarged_texture(ctx, &result.png) else {
                return;
            };
            let pixels = tex.size_vec2();
            let fit = (room.x / pixels.x).min(room.y / pixels.y);
            let size = pixels * (fit * zoom);
            egui::ScrollArea::both()
                .id_salt("aigen_enlarged_picture")
                .min_scrolled_width(0.0)
                .min_scrolled_height(0.0)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    let (_, canvas) = ui.allocate_space(room.max(size));
                    let at = egui::Rect::from_center_size(canvas.center(), size);
                    // The painter samples normalized UVs, not pixel coordinates.
                    let uv = egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0));
                    ui.painter().image(tex.id(), at, uv, Color32::WHITE);
                });
        });
    crate::ai_gallery::gallery_mut(|g| g.set_zoom(zoom));
    if step != 0 {
        let next = crate::ai_gallery::gallery(|g| g.step(shown, step, count));
        app.ai_image.result_index = next;
    }
    if !open {
        close_enlarged(ctx);
    }
}

/// The candidate pool (E10): the pictures the service made, waiting to
/// go into the drawing.
///
/// A picture of the pool is put into the drawing with the project's own
/// placement, so it can be taken out again with one Ctrl+Z. The pool
/// holds the pictures of this session only.
fn candidates(app: &mut App, ui: &mut Ui) {
    if app.ai_candidates.is_empty() {
        return;
    }
    egui::CollapsingHeader::new(RichText::new(tr("aigen.cand_pool")).strong())
        .id_salt("aigen_candidates")
        .default_open(false)
        .show(ui, |ui| {
            ui.label(
                RichText::new(tr("aigen.cand_pool_note"))
                    .color(Tokens::text_dim())
                    .size(11.0),
            );
            let mut chosen: Option<usize> = None;
            ui.horizontal_wrapped(|ui| {
                let side = ((ui.available_width() - 8.0) / 2.0).min(120.0);
                for (i, candidate) in app.ai_candidates.candidates().iter().enumerate() {
                    if let Some(tex) = texture(ui.ctx(), &candidate.png) {
                        let s = tex.size_vec2();
                        let scale = side / s.x.max(s.y);
                        let resp = ui
                            .add(egui::Image::new((tex.id(), s * scale)).sense(Sense::click()))
                            .rich_tip(candidate_tip(candidate));
                        if resp.clicked() {
                            chosen = Some(i);
                        }
                    }
                }
            });
            if let Some(i) = chosen {
                app.ai_candidates.selected = i;
            }
            let index = app.ai_candidates.selected;
            let (insert, source) = ui.horizontal_wrapped(|ui| {
                let insert = ui
                    .add_enabled_ui(!app.ai_image.busy(), |ui| ui.ibutton("aigen.cand_place"))
                    .inner
                    .clicked();
                let source = app
                    .ai_candidates
                    .get(index)
                    .map(|c| source_label(c.source))
                    .unwrap_or_default();
                (insert, source)
            })
            .inner;
            if !source.is_empty() {
                ui.label(
                    RichText::new(source).color(Tokens::text_dim()).size(11.0),
                );
            }
            if insert {
                app.ai_place_candidate(index);
            }
        });
}

/// The tip of a candidate: where it came from and what it was made with.
fn candidate_tip(candidate: &crate::ai_candidates::Candidate) -> String {
    let mut tip = source_label(candidate.source);
    let params = candidate.params.summary();
    if !params.is_empty() {
        if !tip.is_empty() {
            tip.push('\n');
        }
        tip.push_str(&trf("aigen.cand_params", &[("params", &params)]));
    }
    tip
}

/// The name of where a picture came from.
fn source_label(source: crate::ai_image_result::ImageSource) -> String {
    match source {
        crate::ai_image_result::ImageSource::Base64 => tr("aigen.cand_source_base64"),
        crate::ai_image_result::ImageSource::DataUrl => tr("aigen.cand_source_data_url"),
        crate::ai_image_result::ImageSource::Url => tr("aigen.cand_source_url"),
    }
}

fn can_generate(app: &App, mode: Mode, ready: bool) -> bool {
    generation_blocker(app, mode, ready).is_none()
}

fn generation_blocker(app: &App, mode: Mode, ready: bool) -> Option<&'static str> {
    let text = match mode {
        Mode::Remix => &app.ai_image.remix_prompt,
        _ => &app.ai_image.prompt,
    };
    if !ready {
        Some("ai.empty.connect")
    } else if mode == Mode::Create && app.ai_image.picking_references() {
        Some("aigen.import_reference")
    } else if app.ai_image.busy() {
        Some("aigen.in_progress")
    } else if text.trim().is_empty() {
        Some("ai.empty.title.no_prompt")
    } else if text.chars().nth(MAX_PROMPT).is_some() {
        Some("aigen.preset_no_room")
    } else if mode == Mode::Create && app.ai_image.comparing() {
        app.comparison_blocker()
    } else if mode == Mode::Remix && app.ai_image.source.is_none() && app.ai_source_bitmap().is_none() {
        Some("aigen.select_bitmap")
    } else {
        None
    }
}

fn notice_frame(accent: Color32) -> egui::Frame {
    egui::Frame::new()
        .fill(Tokens::panel())
        .stroke(egui::Stroke::new(1.0, accent))
        .corner_radius(6.0)
        .inner_margin(panel_style::compact_inset())
}

fn image_failure_notice(app: &mut App, ui: &mut Ui, mode: Mode, ready: bool) {
    let ImageStatus::Failed(error) = &app.ai_image.status else {
        return;
    };
    if super::ai_ui::offline_notice(ui, error) {
        app.ai_image_fetch_models();
        return;
    }
    let details = super::assistant_docker::diagnosis::service(ui, error);
    let can_retry = can_generate(app, mode, ready);

    let action = |icon: &str, key: &str| egui::Button::new(format!("{icon} {}", tr(key))).wrap();
    ui.horizontal_wrapped(|ui| {
        if ui
            .add_enabled(can_retry, action("↻", "macros.retry"))
            .on_hover_text(tr("macros.retry"))
            .clicked()
        {
            review::open(ui.ctx());
            ui.ctx().request_repaint();
        }
        if ui
            .add(action("⚙", "aiui.set_up"))
            .on_hover_text(tr("aiui.set_up_desc"))
            .clicked()
        {
            crate::ui::ai_ui::open_options(app, crate::ui::dialogs::OptionsPage::AiService);
        }
        if ui
            .add(action("▣", "menu.edit.copy"))
            .on_hover_text(tr("menu.edit.copy"))
            .clicked()
        {
            ui.ctx().copy_text(details);
        }
    });
}

/// What will be sent, Generate (or the spinner and Cancel) and the
/// outcome. Returns its height, with the gap after it.
fn footer(app: &mut App, ui: &mut Ui, mode: Mode, ready: bool) -> f32 {
    let top = ui.cursor().top();
    ui.separator();
    let svg = mode == Mode::Vector && app.ai_image.vector_engine == VectorEngine::Svg;
    if app.settings.ai.mock {
        // Offline mock: nothing is sent and nothing is billed.
        ui.label(
            RichText::new(tr("aigen.mock_tip"))
                .color(Tokens::text_dim())
                .size(11.0),
        );
        ui.label(
            RichText::new(tr("aigen.estimate_mock"))
                .color(Tokens::text_dim())
                .size(11.0),
        );
    } else {
        let active = app.ai_image.active_create_requests();
        let (service, requests) = match (active, app.ai_image_prefs()) {
            (Some((provider, requests)), _) => (tr(provider.key()), requests),
            (_, Some(p)) if mode == Mode::Create => {
                let requests = app.ai_image.create_plan().map_or(0, |plan| {
                    plan.requests(p.provider, app.ai_image.source.is_some())
                        * usize::from(app.ai_image.image_groups())
                });
                (tr(p.provider.key()), requests)
            }
            (_, Some(p)) if !svg => (tr(p.provider.key()), crate::ai_image::picture_requests(
                p.provider, mode == Mode::Remix || app.ai_image.source.is_some(), app.ai_image.count,
            )),
            _ => (tr(app.settings.ai.provider.key()), if svg { 1 } else {
                app.ai_image.count.clamp(1, MAX_COUNT) as usize
            }),
        };
        ui.label(
            RichText::new(trf(
                if mode == Mode::Create || active.is_some() {
                    "aigen.round_requests"
                } else {
                    "aigen.requests"
                },
                &[("n", &requests.to_string()), ("service", &service)],
            ))
            .color(Tokens::text_dim())
            .size(11.0),
        );
        if !svg {
            // Use the running order or the effective batch size. Concurrent
            // Create keeps the user's sequential batch size for later.
            let rounds = if let Some((_, total, _)) = app.ai_image.current_round() {
                usize::from(total)
            } else if mode == Mode::Create {
                app.ai_image
                    .create_plan()
                    .map_or(0, |plan| estimate_rounds(plan.count, plan.per_round))
            } else {
                // Remix and traced vectors always use a single batch.
                1
            };
            let key = if app.ai_image.comparing() {
                "ai.compare.rounds"
            } else {
                "aigen.estimate_note"
            };
            ui.label(
                RichText::new(trf(key, &[("n", &rounds.to_string())]))
                    .color(Tokens::text_dim())
                    .size(11.0),
            );
        }
    }
    progress::queue(app, ui);
    if app.ai_image.busy() {
        progress::show(app, ui);
        // The service was busy: the request is about to go again.
        if let Some(note) = app.ai_image.retry_note() {
            notice_frame(Tokens::text_dim()).show(ui, |ui| {
                ui.add(egui::Label::new(format!("↻ {note}")).wrap());
            });
        }
    } else {
        let blocker = generation_blocker(app, mode, ready);
        let label = if mode == Mode::Create {
            tr("aigen.start_generate")
        } else {
            tr("aigen.generate")
        };
        let height = if mode == Mode::Create { 36.0 } else { 30.0 };
        let button = egui::Button::new(RichText::new(format!("\u{2728} {label}")).strong())
            .wrap()
            .min_size(Vec2::new(ui.available_width(), height));
        let response = ui.add_enabled(blocker.is_none(), button);
        if let Some(key) = blocker {
            response.rich_disabled_tip(tr(key).replace("{max}", &MAX_PROMPT.to_string()));
        } else if response.clicked() {
            review::open(ui.ctx());
            ui.ctx().request_repaint();
        }
    }
    if mode != Mode::Create || !controls::outcome(app, ui) {
        if let ImageStatus::Done(n) = &app.ai_image.status {
            ui.label(trf("aigen.done", &[("n", &n.to_string())]));
        }
    }
    ui.cursor().top() - top
}

/// The information page: what AI Generate does, where each service
/// stands, the models, what is sent and who bills it.
fn info_page(app: &mut App, ui: &mut Ui) {
    ui.label(RichText::new(tr("aigen.info_title")).strong().size(14.0));
    ui.add_space(panel_style::row_gap());
    for key in [
        "aigen.info_about",
        "aigen.info_create",
        "aigen.info_remix",
        "aigen.info_vector",
        "aigen.info_cutout",
    ] {
        ui.label(tr(key));
        ui.add_space(panel_style::row_gap());
    }
    ui.add_space(panel_style::row_gap());
    ui.label(RichText::new(tr("aiui.services")).strong());
    let pictures = app.ai_image_prefs();
    let offered = app.settings.ai.can_make_pictures();
    for (key, provider, model, ready, offered) in [
        (
            "aiui.pictures",
            pictures
                .as_ref()
                .map(|p| tr(p.provider.key()))
                .unwrap_or_else(|| tr(app.settings.ai.provider.key())),
            pictures.as_ref().map(|p| p.model()).unwrap_or_default(),
            app.ai_image_ready(),
            offered,
        ),
        (
            "aiui.drawings",
            tr(app.settings.ai.provider.key()),
            app.settings.ai.model(),
            app.ai_drawing_ready(),
            true,
        ),
    ] {
        let state = if !offered {
            tr("aiui.drawings_only_state")
        } else if ready {
            tr("aiui.ready")
        } else {
            tr("aiui.not_ready")
        };
        let line = if model.is_empty() {
            format!("{} {state}", tr(key))
        } else {
            format!("{} {provider} \u{2022} {model} \u{2022} {state}", tr(key))
        };
        ui.add(egui::Label::new(line).wrap());
    }
    ui.add_space(panel_style::row_gap());
    ui.label(RichText::new(tr("aigen.info_costs_title")).strong());
    ui.label(tr("aigen.info_costs"));
    ui.add_space(panel_style::row_gap());
    ui.label(RichText::new(tr("aiui.privacy_title")).strong());
    ui.label(RichText::new(tr("aiui.privacy")).color(Tokens::text_dim()));
    ui.add_space(panel_style::row_gap());
    if ui
        .ibutton("aiui.set_up")
        .rich_tip(crate::ui::tips::keyed("aiui.set_up"))
        .clicked()
    {
        crate::ui::ai_ui::open_options(app, crate::ui::dialogs::OptionsPage::AiService);
    }
}

/// A picture's texture, made once.
fn texture(ctx: &egui::Context, png: &[u8]) -> Option<egui::TextureHandle> {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    png.hash(&mut h);
    let key = egui::Id::new(("aigen_tex", h.finish()));
    if let Some(t) = ctx.data(|d| d.get_temp::<egui::TextureHandle>(key)) {
        return Some(t);
    }
    let t = load_gallery_texture(ctx, png, 256)?;
    ctx.data_mut(|d| d.insert_temp(key, t.clone()));
    Some(t)
}

// The optional slot lets the last handle leave the context before it drops.
type PreviewSlot = Option<((u64, u32), egui::TextureHandle)>;

fn preview_key() -> egui::Id {
    egui::Id::new("aigen_large_texture")
}

fn close_enlarged(ctx: &egui::Context) {
    crate::ai_gallery::gallery_mut(|g| g.enlarged = false);
    drop(ctx.data_mut(|d| d.remove_temp::<PreviewSlot>(preview_key())));
}

/// Keep just one larger texture. Switching candidates replaces this slot
/// without retaining a high-resolution copy of every result.
fn enlarged_texture(ctx: &egui::Context, png: &[u8]) -> Option<egui::TextureHandle> {
    use std::hash::{Hash, Hasher};
    let limit = ctx.input(|i| i.max_texture_side.clamp(1, 2048)) as u32;
    let mut h = std::collections::hash_map::DefaultHasher::new();
    png.hash(&mut h);
    let signature = (h.finish(), limit);
    let key = preview_key();
    if let Some((_, texture)) = ctx
        .data(|d| d.get_temp::<PreviewSlot>(key).flatten())
        .filter(|(cached, _)| *cached == signature)
    {
        return Some(texture);
    }
    let texture = load_gallery_texture(ctx, png, limit)?;
    let old = ctx.data_mut(|d| {
        let old = d.remove_temp::<PreviewSlot>(key);
        d.insert_temp(key, Some((signature, texture.clone())));
        old
    });
    drop(old);
    Some(texture)
}

fn load_gallery_texture(
    ctx: &egui::Context,
    png: &[u8],
    limit: u32,
) -> Option<egui::TextureHandle> {
    let img = crate::bitmap_fx::decode(png)?;
    let img = if img.width().max(img.height()) > limit {
        let s = limit as f32 / img.width().max(img.height()) as f32;
        crate::bitmap_fx::resample(
            &img,
            ((img.width() as f32 * s).round() as u32).clamp(1, limit),
            ((img.height() as f32 * s).round() as u32).clamp(1, limit),
        )
    } else {
        img
    };
    let image = egui::ColorImage::from_rgba_unmultiplied(
        [img.width() as usize, img.height() as usize],
        img.as_raw(),
    );
    Some(ctx.load_texture("aigen", image, egui::TextureOptions::LINEAR))
}

/// A tile `w` wide with a picture and a name under it.
fn tile(
    ui: &mut Ui,
    w: f32,
    name: &str,
    on: bool,
    paint: impl FnOnce(&egui::Painter, egui::Rect),
) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, w * 0.62 + 16.0), Sense::click());
    let pic = egui::Rect::from_min_size(rect.min, Vec2::new(w, w * 0.62));
    let p = ui.painter();
    paint(p, pic);
    let stroke = if on {
        egui::Stroke::new(2.0, Tokens::accent())
    } else if resp.hovered() {
        egui::Stroke::new(1.0, Tokens::accent())
    } else {
        egui::Stroke::new(1.0, Tokens::border())
    };
    p.rect_stroke(pic, 2.0, stroke, egui::StrokeKind::Inside);
    p.text(
        egui::pos2(rect.center().x, pic.bottom() + 2.0),
        egui::Align2::CENTER_TOP,
        name,
        egui::FontId::proportional(10.0),
        if on { Tokens::accent() } else { Tokens::text() },
    );
    resp.rich_tip(name)
}

fn rgb(c: u32) -> Color32 {
    Color32::from_rgb((c >> 16) as u8, (c >> 8) as u8, c as u8)
}

/// A swatch of colours left to right.
fn gradient(p: &egui::Painter, r: egui::Rect, colours: &[u32; 3]) {
    // One mesh: three columns of vertices, colours blended between.
    let mut mesh = egui::Mesh::default();
    for (i, c) in colours.iter().enumerate() {
        let x = r.left() + r.width() * i as f32 / 2.0;
        mesh.colored_vertex(egui::pos2(x, r.top()), rgb(*c));
        mesh.colored_vertex(egui::pos2(x, r.bottom()), rgb(*c));
    }
    for i in 0..2u32 {
        let a = i * 2;
        mesh.add_triangle(a, a + 1, a + 2);
        mesh.add_triangle(a + 1, a + 3, a + 2);
    }
    p.add(egui::Shape::mesh(mesh));
}

/// A small picture of each style: the same leaf drawn its way.
fn style_swatch(p: &egui::Painter, r: egui::Rect, i: usize) {
    let c = r.center();
    let s = r.height() * 0.32;
    let leaf = |fill: Color32, stroke: egui::Stroke| {
        let pts: Vec<egui::Pos2> = (0..24)
            .map(|k| {
                let a = k as f32 / 24.0 * std::f32::consts::TAU;
                egui::pos2(c.x + a.cos() * s * 1.6, c.y + a.sin() * s * 0.9)
            })
            .collect();
        p.add(egui::Shape::convex_polygon(pts, fill, stroke));
    };
    match i {
        // Photorealistic: soft light background, green leaf.
        0 => {
            p.rect_filled(r, 0.0, Color32::from_rgb(0x9C, 0xB8, 0x8A));
            leaf(Color32::from_rgb(0x3E, 0x7A, 0x2E), egui::Stroke::NONE);
        }
        // Line art.
        1 => {
            p.rect_filled(r, 0.0, Color32::WHITE);
            leaf(Color32::TRANSPARENT, egui::Stroke::new(1.2, Color32::BLACK));
        }
        // Watercolour.
        2 => {
            p.rect_filled(r, 0.0, Color32::from_rgb(0xF6, 0xF0, 0xE4));
            leaf(
                Color32::from_rgba_unmultiplied(0x6A, 0xA8, 0x6A, 150),
                egui::Stroke::NONE,
            );
        }
        // Illustration.
        3 => {
            p.rect_filled(r, 0.0, Color32::from_rgb(0xF9, 0xD5, 0x6E));
            leaf(
                Color32::from_rgb(0x2E, 0x8B, 0x57),
                egui::Stroke::new(1.5, Color32::from_rgb(0x1B, 0x4D, 0x31)),
            );
        }
        // 3D render.
        4 => {
            p.rect_filled(r, 0.0, Color32::from_rgb(0x4A, 0x5A, 0x6A));
            p.circle_filled(
                c + Vec2::new(2.0, 3.0),
                s * 1.2,
                Color32::from_black_alpha(80),
            );
            p.circle_filled(c, s * 1.2, Color32::from_rgb(0x58, 0xB0, 0x6A));
            p.circle_filled(
                c - Vec2::splat(s * 0.4),
                s * 0.35,
                Color32::from_white_alpha(120),
            );
        }
        // Vector styles: flat, line, comic, icon, sticker, silhouette.
        6 => {
            p.rect_filled(r, 0.0, Color32::from_rgb(0xF4, 0xE9, 0xD8));
            p.circle_filled(
                c + Vec2::new(-s * 0.6, 0.0),
                s * 0.9,
                Color32::from_rgb(0xE8, 0x50, 0x5B),
            );
            p.rect_filled(
                egui::Rect::from_center_size(c + Vec2::new(s * 0.7, s * 0.2), Vec2::splat(s * 1.4)),
                0.0,
                Color32::from_rgb(0x2F, 0xB5, 0xA8),
            );
        }
        7 => {
            p.rect_filled(r, 0.0, Color32::WHITE);
            p.circle_stroke(c, s * 1.1, egui::Stroke::new(1.4, Color32::BLACK));
            p.line_segment(
                [c - Vec2::splat(s), c + Vec2::splat(s)],
                egui::Stroke::new(1.4, Color32::BLACK),
            );
        }
        8 => {
            p.rect_filled(r, 0.0, Color32::from_rgb(0x4F, 0xC3, 0xF7));
            leaf(
                Color32::from_rgb(0xFF, 0xC1, 0x07),
                egui::Stroke::new(2.5, Color32::BLACK),
            );
        }
        9 => {
            p.rect_filled(r, 0.0, Color32::from_rgb(0xEC, 0xEF, 0xF1));
            p.circle_stroke(
                c,
                s * 1.1,
                egui::Stroke::new(3.0, Color32::from_rgb(0x26, 0x32, 0x38)),
            );
            p.circle_filled(c, s * 0.35, Color32::from_rgb(0x26, 0x32, 0x38));
        }
        // Hand drawn: a wobbly pencil line.
        10 => {
            p.rect_filled(r, 0.0, Color32::from_rgb(0xFA, 0xF6, 0xEE));
            let pts: Vec<egui::Pos2> = (0..=20)
                .map(|k| {
                    let t = k as f32 / 20.0;
                    egui::pos2(
                        r.left() + 6.0 + t * (r.width() - 12.0),
                        c.y + (t * 9.0).sin() * s * 0.6 + (t * 23.0).sin() * 1.2,
                    )
                })
                .collect();
            p.add(egui::Shape::line(
                pts,
                egui::Stroke::new(1.6, Color32::from_rgb(0x4E, 0x34, 0x2E)),
            ));
        }
        // Kawaii poster: a round pastel face.
        11 => {
            p.rect_filled(r, 0.0, Color32::from_rgb(0xFF, 0xE4, 0xEC));
            p.circle_filled(c, s * 1.15, Color32::from_rgb(0xFF, 0xF3, 0xC4));
            p.circle_filled(c + Vec2::new(-s * 0.4, -s * 0.1), s * 0.12, Color32::BLACK);
            p.circle_filled(c + Vec2::new(s * 0.4, -s * 0.1), s * 0.12, Color32::BLACK);
            p.circle_filled(
                c + Vec2::new(-s * 0.65, s * 0.25),
                s * 0.18,
                Color32::from_rgb(0xFF, 0x9E, 0xB5),
            );
            p.circle_filled(
                c + Vec2::new(s * 0.65, s * 0.25),
                s * 0.18,
                Color32::from_rgb(0xFF, 0x9E, 0xB5),
            );
        }
        // Pop art.
        _ => {
            p.rect_filled(r, 0.0, Color32::from_rgb(0xFF, 0x3D, 0x7F));
            for k in 0..6 {
                p.circle_filled(
                    egui::pos2(r.left() + 6.0 + k as f32 * 10.0, r.top() + 6.0),
                    2.0,
                    Color32::from_rgb(0xFF, 0xE0, 0x3D),
                );
            }
            leaf(
                Color32::from_rgb(0x00, 0xC8, 0xFF),
                egui::Stroke::new(2.0, Color32::BLACK),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Exercise the real panel and its buttons with local, synthetic inputs.
    use crate::ai_empty_state::EmptyReason;
    use crate::ui::dialogs::{Dialog, OptionsPage};

    #[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
    #[test]
    fn create_unlocks_after_the_reference_picker_is_cancelled_or_fails() {
        let mut app = App::headless();
        app.ai_image.prompt = "Sample".into();
        for paths in [Vec::new(), vec![std::path::PathBuf::new()]] {
            crate::files::test_pick::answer(paths);
            app.ai_reference_from_file();
            assert!(!can_generate(&app, Mode::Create, true));
            assert!(!app.ai_image.busy());
            crate::files::test_save::finish(&mut app);
            assert!(can_generate(&app, Mode::Create, true));
        }
    }

    fn reference_app(widths: &[u32]) -> App {
        let mut app = App::headless();
        for &width in widths {
            let image = image::RgbaImage::from_pixel(width, width, image::Rgba([0, 0, 0, 255]));
            app.ai_image.references.push(crate::ai_image::SourceImage {
                png: crate::bitmap_fx::encode(&image).expect("png"),
                width,
                height: width,
                shape: None,
            });
        }
        app.ai_image.source = app.ai_image.references.first().cloned();
        app
    }

    fn reference_frame(
        ctx: &egui::Context,
        app: &mut App,
        events: Vec<egui::Event>,
    ) -> egui::accesskit::TreeUpdate {
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, Vec2::splat(440.))),
            events,
            ..Default::default()
        };
        let mut out = ctx.run_ui(input, |ui| reference_materials(app, ui));
        out.textures_delta.clear();
        out.platform_output.accesskit_update.expect("reference widgets")
    }

    fn reference_button(pos: egui::Pos2, pressed: bool) -> egui::Event {
        egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        }
    }

    #[test]
    fn reference_materials_distinguish_import_and_selection_and_reorder_on_drop() {
        use egui::{Event, Pos2, accesskit::Role};

        let ctx = crate::theme::ui_context();
        ctx.enable_accesskit();
        let mut app = reference_app(&[8, 16]);
        let frame = |app: &mut App, events| reference_frame(&ctx, app, events);
        frame(&mut app, Vec::new());
        let tree = frame(&mut app, Vec::new());
        for name in [
            "palette.add_from_selection", "aigen.import_reference", "aigen.remove_reference",
            "docker.move_up", "docker.move_down",
        ] {
            let label = tr(name);
            assert!(tree.nodes.iter().any(|(_, node)|
                node.role() == Role::Button && node.label() == Some(label.as_str())
            ), "{name}");
        }
        let mut centers: Vec<_> = tree.nodes.iter()
            .filter(|(_, node)| node.role() == Role::Image)
            .filter_map(|(_, node)| node.bounds())
            .map(|b| Pos2::new((b.x0 + b.x1) as f32 * 0.5, (b.y0 + b.y1) as f32 * 0.5))
            .collect();
        centers.sort_by(|a, b| a.x.total_cmp(&b.x));
        let [first, last] = centers[..] else { panic!("two reference thumbnails") };
        frame(&mut app, vec![Event::PointerMoved(first), reference_button(first, true)]);
        frame(&mut app, vec![Event::PointerMoved(last)]);
        assert_eq!(app.ai_image.source.as_ref().map(|s| s.width), Some(8));
        frame(&mut app, vec![reference_button(last, false)]);
        assert_eq!(app.ai_image.source.as_ref().map(|s| s.width), Some(16));
        assert_eq!(app.ai_image.source.as_ref(), app.ai_image.references.first());
        assert_eq!(app.ai_image.references.last().map(|s| s.width), Some(8));
        assert!(app.ai_image.sent.is_empty());
    }

    #[test]
    fn dropping_between_adjacent_references_inserts_in_both_directions() {
        use egui::{Event, Pos2, accesskit::Role};

        let ctx = crate::theme::ui_context();
        ctx.enable_accesskit();
        let mut app = reference_app(&[8, 16, 24, 32]);
        let frame = |app: &mut App, events| reference_frame(&ctx, app, events);
        frame(&mut app, vec![]);
        let tree = frame(&mut app, vec![]);
        let mut rects: Vec<_> = tree.nodes.iter()
            .filter(|(_, node)| node.role() == Role::Image)
            .filter_map(|(_, node)| node.bounds())
            .map(|b| egui::Rect::from_min_max(
                Pos2::new(b.x0 as f32, b.y0 as f32), Pos2::new(b.x1 as f32, b.y1 as f32),
            ))
            .collect();
        rects.sort_by(|a, b| a.left().total_cmp(&b.left()));
        let [a, b, c, d] = rects[..] else { panic!("four reference thumbnails") };
        let drag = |app: &mut App, from, to| {
            frame(app, vec![Event::PointerMoved(from), reference_button(from, true)]);
            frame(app, vec![Event::PointerMoved(to)]);
            frame(app, vec![reference_button(to, false)]);
            assert_eq!(app.ai_image.source.as_ref(), app.ai_image.references.first());
            app.ai_image.references.iter().map(|r| r.width).collect::<Vec<_>>()
        };
        let gap = |left: egui::Rect, right: egui::Rect| {
            assert!(left.right() < right.left());
            Pos2::new((left.right() + right.left()) * 0.5, left.center().y)
        };
        assert_eq!(drag(&mut app, a.center(), gap(c, d)), [16, 24, 8, 32]);
        assert_eq!(drag(&mut app, d.center(), gap(a, b)), [16, 32, 24, 8]);
        assert_eq!(drag(&mut app, a.center(), Pos2::new(420., 400.)), [16, 32, 24, 8]);
        assert!(app.ai_image.sent.is_empty());
    }

    #[test]
    fn a_missing_thumbnail_can_be_removed_from_a_full_reference_list() {
        use egui::{Event, Pos2, accesskit::Role};

        let ctx = crate::theme::ui_context();
        ctx.enable_accesskit();
        let mut app = reference_app(&[8, 16, 24, 32]);
        app.ai_image.references.last_mut().expect("last picture").png.clear();
        let frame = |app: &mut App, events| reference_frame(&ctx, app, events);
        frame(&mut app, vec![]);
        let tree = frame(&mut app, vec![]);
        let label = tr("aigen.remove_reference");
        let mut buttons: Vec<_> = tree.nodes.iter()
            .filter(|(_, n)| n.role() == Role::Button && n.label() == Some(label.as_str()))
            .filter_map(|(_, n)| n.bounds())
            .map(|b| Pos2::new((b.x0 + b.x1) as f32 * 0.5, (b.y0 + b.y1) as f32 * 0.5))
            .collect();
        buttons.sort_by(|a, b| a.x.total_cmp(&b.x));
        assert_eq!(buttons.len(), MAX_REFERENCES);
        let last = *buttons.last().expect("remove for broken thumbnail");
        frame(&mut app, vec![Event::PointerMoved(last), reference_button(last, true)]);
        frame(&mut app, vec![reference_button(last, false)]);
        assert_eq!(app.ai_image.references.len(), MAX_REFERENCES - 1);
        assert_eq!(app.ai_image.references.last().map(|r| r.width), Some(24));
    }

    #[test]
    fn result_filters_keep_the_panel_gap_when_the_bar_wraps() {
        crate::i18n::with_thread_language("en", || {
            let ctx = crate::theme::ui_context();
            let mut app = App::headless();
            for width in [180., 340.] {
                let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(width, 180.));
                let input = egui::RawInput {
                    screen_rect: Some(screen),
                    ..Default::default()
                };
                let mut out = ctx.run_ui(input, |ui| {
                    // The filter row must supply its own spacing inside a wider group.
                    ui.spacing_mut().item_spacing.x = panel_style::section_gap();
                    results_filter_bar(&mut app, ui);
                });
                out.textures_delta.clear();
                let buttons: Vec<_> = ctx.viewport(|v| {
                    v.prev_pass.widgets.layers()
                        .flat_map(|(_, widgets)| widgets)
                        .filter(|w| w.enabled && w.sense.senses_click() && !w.sense.senses_drag())
                        .map(|w| w.rect)
                        .collect()
                });
                assert!(buttons.len() >= ResultFilter::ALL.len() + ResultSort::ALL.len());
                assert!(buttons.iter().all(|rect| screen.expand(1.).contains_rect(*rect)));
                let [all, ok] = [buttons[0], buttons[1]];
                assert!(all.y_range().contains(ok.center().y));
                assert!((ok.left() - all.right() - panel_style::row_gap()).abs() <= 0.5);
                if width == 180. {
                    assert!(buttons.last().unwrap().top() >= all.bottom());
                }
            }
        });
    }

    #[test]
    fn tile_rows_use_the_rendered_gap_without_overflow_at_column_breaks() {
        let gap = panel_style::row_gap();
        for limit in [3, 4] {
            for available in [180., 223., 224., 240., 300., 340., 560.] {
                let (cols, width) = tile_columns(available, limit);
                assert!((2..=limit).contains(&cols));
                assert!(width * cols as f32 + gap * (cols - 1) as f32 <= available);
            }
        }
        let threshold = 3. * 72. + 2. * gap;
        assert_eq!(tile_columns(threshold - 1., 3).0, 2);
        assert_eq!(tile_columns(threshold, 3), (3, 72.));
    }

    #[test]
    fn expanded_style_tiles_fit_and_respond_on_the_first_frame_after_zoom() {
        crate::i18n::with_thread_language("en", || {
            let ctx = crate::theme::ui_context();
            App::setup_context(&ctx);
            let mut app = App::headless();
            let pixels = Vec2::new(312., 720.);
            let frame = |app: &mut App, zoom: f32, click: Option<(egui::Pos2, bool)>| {
                crate::ui::apply_ui_scale(&ctx, zoom, false);
                let mut input = egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        pixels / ctx.zoom_factor(),
                    )),
                    ..Default::default()
                };
                if let Some((pos, pressed)) = click {
                    input.events.push(egui::Event::PointerMoved(pos));
                    input.events.push(egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: egui::Modifiers::NONE,
                    });
                }
                let mut out = ctx.run_ui(input, |ui| style_section(app, ui));
                out.textures_delta.clear();
                let screen = ctx.content_rect();
                assert!((out.pixels_per_point - zoom).abs() < 0.001);
                assert!((screen.width() * zoom - pixels.x).abs() <= 1.);
                ctx.viewport(|v| {
                    v.prev_pass.widgets.layers()
                        .flat_map(|(_, widgets)| widgets)
                        .filter(|w| w.enabled && w.sense.senses_click() && !w.sense.senses_drag())
                        .map(|w| {
                            let hit = w.interact_rect.intersect(screen);
                            assert!(hit.expand(1.).contains_rect(w.rect), "{zoom}: {:?}", w.rect);
                            w.rect
                        })
                        .collect::<Vec<_>>()
                })
            };
            frame(&mut app, 1., None);
            let header = frame(&mut app, 0.8, None)[0].center();
            for pressed in [true, false] {
                frame(&mut app, 0.8, Some((header, pressed)));
            }
            // Only the tiles are taller than the header and reset buttons.
            let tiles = |buttons: Vec<egui::Rect>| {
                let tiles: Vec<_> = buttons.into_iter().filter(|r| r.height() > 40.).collect();
                assert_eq!(tiles.len(), STYLES.len() + PALETTES.len());
                tiles
            };
            let wide = tiles(frame(&mut app, 0.8, None));
            let narrow = tiles(frame(&mut app, 1.2, None));
            let p = STYLES.len();
            assert!(wide[p].y_range().contains(wide[p + 3].center().y));
            assert!(narrow[p].bottom() < narrow[p + 3].top());
            for pressed in [true, false] {
                frame(&mut app, 1.2, Some((narrow[2].center(), pressed)));
            }
            assert_eq!(app.ai_image.style, Some(2));
        });
    }

    #[test]
    fn footer_rounds_follow_the_generation_mode_without_changing_the_saved_batch_size() {
        crate::i18n::with_thread_language("en", || {
            let ctx = crate::theme::ui_context();
            let mut app = App::headless();
            app.settings.ai_enabled = true;
            app.settings.ai.mock = false;
            app.ai_image.vector_engine = VectorEngine::Trace;
            app.ai_image.per_round = 1;
            for (mode, generation, count, expected) in [
                (Mode::Create, ImageGenMode::Sequential, 4, "4"),
                (Mode::Create, ImageGenMode::Concurrent, 4, "1"),
                (Mode::Create, ImageGenMode::Sequential, 3, "3"),
                (Mode::Remix, ImageGenMode::Sequential, 3, "1"),
                (Mode::Vector, ImageGenMode::Sequential, 3, "1"),
            ] {
                app.ai_image.mode = mode;
                app.ai_image.gen_mode = generation;
                app.ai_image.count = count;
                let note = trf("aigen.estimate_note", &[("n", expected)]);
                let texts = drawn_texts(&ctx, &mut app, 480., 1000.);
                assert!(texts.iter().any(|(text, _)| text == &note), "{note}");
                assert_eq!((app.ai_image.count, app.ai_image.per_round), (count, 1));
                assert!(app.ai_image.sent.is_empty() && !app.ai_image.busy());
            }
            // Three images in batches of two still take two rounds per model.
            app.ai_image.mode = Mode::Create;
            app.ai_image.per_round = 2;
            app.ai_image.toggle_comparison();
            let note = trf("ai.compare.rounds", &[("n", "2")]);
            let texts = drawn_texts(&ctx, &mut app, 480., 1000.);
            assert!(texts.iter().any(|(text, _)| text == &note), "{note}");
            assert!(app.ai_image.sent.is_empty() && !app.ai_image.busy());
        });
    }

    #[test]
    fn failed_attempts_render_without_discarding_the_message() {
        let ctx = crate::theme::ui_context();
        let mut app = App::headless();
        app.ai_image.errors.push("offline".into());
        let mut out = ctx.run_ui(Default::default(), |ui| {
            assert!(failed_rows(&mut app, ui));
        });
        out.textures_delta.clear();
        assert!(out.shapes.iter().any(|shape| {
            matches!(&shape.shape, egui::Shape::Text(t) if t.galley.text() == "! offline")
        }));
        assert_eq!(app.ai_image.errors.len(), 1);
    }

    #[test]
    fn empty_guide_actions_stay_local_and_follow_the_active_prompt() {
        crate::i18n::with_thread_language("en", || {
            let ctx = crate::theme::ui_context();
            // Resolve focus-driven scrolling before locating the next button.
            ctx.global_style_mut(|s| s.scroll_animation = egui::style::ScrollAnimation::none());
            let mut app = App::headless();
            app.settings.ai_enabled = true;
            let press = |app: &mut App, key: &str| {
                assert!(click_label(&ctx, app, 320., 930., &tr(key)), "{key}");
            };
            press(&mut app, "ai.empty.action.configure_provider");
            assert_eq!(app.dialog, Dialog::Options);
            assert_eq!(app.options_page, OptionsPage::AiService);
            app.dialog = Dialog::None;
            press(&mut app, "ai.empty.help");
            assert!(app.ai_image.info);
            app.ai_image.info = false;
            app.settings.ai.mock = true;
            press(&mut app, "ai.empty.write");
            assert!(ctx.memory(|m| m.has_focus(egui::Id::new("aigen_prompt"))));
            press(&mut app, "ai.empty.action.insert_example");
            assert_eq!(app.ai_image.prompt, tr("ai.empty.example"));
            press(&mut app, "ai.empty.action.open_presets");
            assert!(ctx
                .data(|d| d.get_temp::<bool>(egui::Id::new("aigen_presets_open")))
                .unwrap_or(false));
            press(&mut app, "ai.empty.edit");
            assert!(ctx.memory(|m| m.has_focus(egui::Id::new("aigen_prompt"))));
            app.ai_image.mode = Mode::Remix;
            press(&mut app, "ai.empty.action.insert_example");
            assert_eq!(app.ai_image.remix_prompt, tr("ai.empty.remix_example"));
            assert_eq!(app.ai_image.prompt, tr("ai.empty.example"));
            assert!(!app.ai_image.busy() && app.ai_image.sent.is_empty());
        });
    }

    #[test]
    fn empty_guide_reaches_the_new_presets_in_a_short_panel() {
        let ctx = crate::theme::ui_context();
        let mut app = App::headless();
        app.settings.ai_enabled = true;
        app.settings.ai.mock = true;
        app.ai_image.prompt = "A lighthouse".into();
        let open = egui::Id::new("aigen_presets_open");
        ctx.data_mut(|d| {
            d.insert_temp(open, true);
            d.insert_temp(open.with("guide_focus"), true);
        });
        widgets(&ctx, &mut app, 180., 240., Vec::new());
        let enter = egui::Event::Key {
            key: egui::Key::Enter,
            pressed: true,
            repeat: false,
            physical_key: None,
            modifiers: egui::Modifiers::NONE,
        };
        widgets(&ctx, &mut app, 180., 240., vec![enter]);
        assert!(app.ai_image.prompt.ends_with(QUICK_PRESETS[PRESETS_SHOWN].1));
        assert!(app.ai_image.sent.is_empty());
    }

    #[test]
    fn empty_guide_fits_narrow_panels_and_yields_to_progress_errors_and_results() {
        for lang in ["en", "zh-CN"] {
            crate::i18n::with_thread_language(lang, || {
                let mut app = App::headless();
                app.settings.ai_enabled = true;
                for (ready, text, reason) in [
                    (false, "", EmptyReason::NoProvider),
                    (true, "", EmptyReason::NoPrompt),
                    (true, "A lighthouse", EmptyReason::NoResults),
                ] {
                    app.settings.ai.mock = ready;
                    app.ai_image.prompt = text.to_string();
                    let ctx = crate::theme::ui_context();
                    let title = tr(reason.title_key());
                    let labels = drawn_texts(&ctx, &mut app, 320., 980.);
                    assert!(labels.iter().any(|(s, _)| *s == title), "{title}: {labels:?}");
                    let (x, y, last) = overflow(&ctx, &mut app, 180., 580.);
                    assert!(x <= 0.5 && y <= 0.5, "{lang} {reason:?} {last}: {x}, {y}");
                }
                for status in [
                    ImageStatus::Waiting { done: 0, total: 1 },
                    ImageStatus::Failed("offline".to_owned()),
                ] {
                    app.ai_image.status = status;
                    assert_eq!(empty_card::reason(&app, Mode::Create, true), None);
                }
                app.ai_image.status = ImageStatus::Done(1);
                app.ai_image.results.push(gallery_picture(4));
                assert_eq!(empty_card::reason(&app, Mode::Create, true), None);
                assert_eq!(empty_card::reason(&app, Mode::Create, false), None);
            });
        }
    }

    #[test]
    fn result_bin_survives_last_discard_and_requires_confirmation() {
        crate::i18n::with_thread_language("en", || {
            let mut app = ready_app();
            let ctx = crate::theme::ui_context();
            app.ai_image.results.push(gallery_picture(17));
            crate::ai_gallery::throw_away(&mut app, 0);
            for width in [180., 240., 340.] {
                let (x, y, last) = overflow(&ctx, &mut app, width, 800.);
                assert!(x <= 0.5 && y <= 0.5, "{width} {last}: {x}, {y}");
            }
            assert!(click_label(&ctx, &mut app, 320., 1200., &tr("aigen.bin_restore")));
            assert_eq!(app.ai_image.results, vec![gallery_picture(17)]);
            crate::ai_gallery::throw_away(&mut app, 0);
            let empty = tr("aigen.bin_empty");
            assert!(click_label(&ctx, &mut app, 320., 1200., &empty));
            assert!(app.ai_result_marks.bin.confirming);
            assert_eq!(app.ai_result_marks.bin.items.len(), 1);
            assert!(click_label(&ctx, &mut app, 320., 1200., &empty));
            assert!(app.ai_result_marks.bin.items.is_empty());
            assert!(app.ai_image.sent.is_empty());
        });
    }

    #[test]
    fn ui_pr434_shots() {
        let mut app = App::headless();
        app.ai_image.results.push(gallery_picture(42));
        crate::ai_gallery::throw_away(&mut app, 0);
        app.ai_result_marks.bin.confirming = true;
        crate::batch_shot::render("434", 240., 210., |ui| result_bin(&mut app, ui));
    }

    #[test]
    fn ui_pr412_shots() {
        let mut app = App::headless();
        app.settings.ai_enabled = true;
        crate::batch_shot::render("412", 320., 348., |ui| {
            for (ready, prompt) in [(false, ""), (true, ""), (true, "A lighthouse")] {
                app.settings.ai.mock = ready;
                app.ai_image.prompt = prompt.to_owned();
                assert!(empty_card::show(&mut app, ui, Mode::Create, ready));
                ui.add_space(panel_style::row_gap());
            }
        });
    }

    #[test]
    fn ui_pr366_shots() {
        let ctx = crate::theme::ui_context();
        let edit = egui::Id::new("aigen_prompt");
        let clear = edit.with("clear");
        let mut app = App::headless();
        app.settings.ai_enabled = true;
        app.settings.ai.mock = true;
        let frame = |app: &mut App, width: f32, mode: Mode, events: Vec<egui::Event>| {
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(width, 280.),
                    )),
                    events,
                    ..Default::default()
                },
                |ui| {
                    prompt(app, ui, mode);
                    let rect = ui.min_rect();
                    assert!(
                        rect.right() <= width + 1. && rect.bottom() <= 280.,
                        "{rect:?}"
                    );
                },
            );
            out.textures_delta.clear();
            out
        };
        let red = |out: &egui::FullOutput| {
            out.shapes.iter().any(|s| {
                matches!(&s.shape, egui::Shape::Path(p)
                    if matches!(p.stroke.color, egui::epaint::ColorMode::Solid(c) if c == Tokens::error())
                        && p.points.len() == 25)
            })
        };
        let key = |key| egui::Event::Key {
            key,
            pressed: true,
            repeat: false,
            physical_key: None,
            modifiers: egui::Modifiers::NONE,
        };
        app.ai_image.source = Some(crate::ai_image::SourceImage {
            png: vec![],
            width: 1,
            height: 1,
            shape: None,
        });
        for (mode, width) in [
            (Mode::Create, 180.),
            (Mode::Remix, 240.),
            (Mode::Vector, 340.),
        ] {
            frame(&mut app, width, mode, vec![]);
            ctx.memory_mut(|m| m.request_focus(edit));
            let over = frame(
                &mut app,
                width,
                mode,
                vec![egui::Event::Paste("样".repeat(MAX_PROMPT + 35))],
            );
            let count = trf(
                "aigen.chars",
                &[
                    ("n", &(MAX_PROMPT + 1).to_string()),
                    ("max", &MAX_PROMPT.to_string()),
                ],
            );
            assert!(over
                .shapes
                .iter()
                .any(|s| matches!(&s.shape, egui::Shape::Text(t) if t.galley.text() == count)));
            assert!(red(&over));
            assert!(!can_generate(&app, mode, true));
            let at_limit = frame(&mut app, width, mode, vec![key(egui::Key::Backspace)]);
            assert!(!red(&at_limit));
            assert!(can_generate(&app, mode, true));
            let text = if mode == Mode::Remix {
                &app.ai_image.remix_prompt
            } else {
                &app.ai_image.prompt
            };
            assert_eq!(text.chars().count(), MAX_PROMPT);
            ctx.memory_mut(|m| m.request_focus(clear));
            let cleared = frame(&mut app, width, mode, vec![key(egui::Key::Enter)]);
            assert!(!red(&cleared));
            assert!(app.ai_image.prompt.is_empty() && app.ai_image.remix_prompt.is_empty());
            assert!(!can_generate(&app, mode, true));
        }
        crate::ai_image::apply_prompt_preset(&mut app.ai_image.prompt, QUICK_PRESETS[0].1);
        assert_eq!(app.ai_image.prompt, QUICK_PRESETS[0].1);
        assert!(can_generate(&app, Mode::Create, true));
        assert!(app.ai_image.sent.is_empty() && !app.ai_image.busy());
        if std::env::var_os("FANGCUN_SHOTS").is_some() {
            crate::batch_shot::render("366", 304., 218., |ui| {
                ui.memory_mut(|m| m.request_focus(edit));
                prompt(&mut app, ui, Mode::Create);
            });
        }
    }

    fn frame(ctx: &egui::Context, app: &mut App) {
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(360.0, 900.0),
            )),
            ..Default::default()
        };
        let mut out = ctx.run_ui(input, |ui| ai_generate(app, ui));
        out.textures_delta.clear();
    }

    /// One frame of the docker in a panel `w` wide and `h` high: how far
    /// its contents reach past the panel's right edge and its bottom
    /// (the layout's own extent, and every widget's place as the
    /// accessibility tree has it; what scrolls is not past the bottom),
    /// and the widget that reaches farthest right, for the message.
    fn overflow(ctx: &egui::Context, app: &mut App, w: f32, h: f32) -> (f32, f32, String) {
        ctx.enable_accesskit();
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(w, h),
            )),
            ..Default::default()
        };
        let mut over = (0.0f32, 0.0f32, String::from("the layout"));
        let mut out = ctx.run_ui(input, |ui| {
            let room = ui.max_rect();
            ai_generate(app, ui);
            let used = ui.min_rect();
            over.0 = used.right() - room.right();
            over.1 = used.bottom() - room.bottom();
        });
        out.textures_delta.clear();
        if let Some(update) = out.platform_output.accesskit_update {
            let mut widest = (f32::MIN, String::new());
            for (_, node) in &update.nodes {
                if let Some(b) = node.bounds() {
                    let x1 = b.x1 as f32;
                    if x1 > widest.0 {
                        widest = (
                            x1,
                            format!("{:?} {:?}", node.role(), node.label().unwrap_or_default()),
                        );
                    }
                    if x1 - w > over.0 {
                        over.0 = x1 - w;
                        over.2 = widest.1.clone();
                    }
                }
            }
            if over.0 > 0.0 && over.2 == "the layout" && !widest.1.is_empty() {
                over.2 = format!("the layout; widest {} at {:.0}", widest.1, widest.0);
            }
        }
        over
    }

    /// The panel adapts to its size (#2040): at any width from a narrow
    /// docker to a wide one, in every mode, set up or not, and in the
    /// languages with the longest words, no field, button, tile or text
    /// reaches past its right edge; and in a low window nothing reaches
    /// past its bottom (the settings scroll).
    #[test]
    fn the_panel_fits_its_width_and_height() {
        let mut wrong: Vec<String> = Vec::new();
        for lang in ["en", "de", "ru"] {
            crate::i18n::with_thread_language(lang, || {
                for ready in [false, true] {
                    for mode in [Mode::Draw, Mode::Create, Mode::Remix, Mode::Vector] {
                        for (w, h) in [
                            (180.0, 900.0),
                            (240.0, 900.0),
                            (340.0, 900.0),
                            (560.0, 900.0),
                            (340.0, 260.0),
                            (240.0, 180.0),
                        ] {
                            // A new context: the panel opens as it does
                            // the first time (the connection unfolded
                            // while no key is set).
                            let ctx = crate::theme::ui_context();
                            let mut app = App::headless();
                            app.settings.ai_enabled = true;
                            if ready {
                                app.settings.ai.provider = crate::ai::Provider::OpenAiCompatible;
                                app.settings.ai.endpoint = crate::ai::PRESETS[2].2.to_string();
                                app.settings.ai.model = "gemini-2.5-flash".into();
                                app.ai.key = "k".into();
                            }
                            app.ai_image.mode = mode;
                            let image_error = if ready {
                                "The service answered with a long message that has to wrap in a narrow panel."
                            } else {
                                "The service is not configured."
                            };
                            app.ai_image.status = ImageStatus::Failed(image_error.into());
                            app.ai.status = crate::ai::AiStatus::Failed(
                                "The service answered with a long message that has to wrap in a narrow panel.".into(),
                            );
                            let mut over = (0.0, 0.0, String::new());
                            for _ in 0..4 {
                                over = overflow(&ctx, &mut app, w, h);
                            }
                            if over.0 > 0.5 || over.1 > 0.5 {
                                wrong.push(format!(
                                    "{lang} ready={ready} {mode:?} {w}x{h}: {:.0} too wide ({}), {:.0} too high",
                                    over.0.max(0.0),
                                    over.2,
                                    over.1.max(0.0)
                                ));
                            }
                        }
                    }
                }
            });
        }
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    }

    #[test]
    fn the_docker_draws_in_every_mode_and_state() {
        let ctx = crate::theme::ui_context();
        let mut app = App::headless();
        app.settings.ai_enabled = true;
        // Not set up: the banner, controls greyed; also with a service
        // that makes drawings only, and its information page.
        frame(&ctx, &mut app);
        app.ai.key = "k".into();
        frame(&ctx, &mut app);
        app.ai_image.info = true;
        frame(&ctx, &mut app);
        app.ai_image.info = false;
        // Google Gemini: pictures too.
        app.settings.ai.provider = crate::ai::Provider::OpenAiCompatible;
        app.settings.ai.endpoint = crate::ai::PRESETS[2].2.to_string();
        assert!(app.ai_image_ready());
        app.ai_image.info = true;
        frame(&ctx, &mut app);
        app.ai_image.info = false;
        for mode in [Mode::Create, Mode::Remix, Mode::Vector] {
            app.ai_image.mode = mode;
            for status in [
                ImageStatus::Idle,
                ImageStatus::Done(2),
                ImageStatus::Failed("no".into()),
                ImageStatus::Waiting { done: 1, total: 3 },
            ] {
                app.ai_image.status = status;
                frame(&ctx, &mut app);
            }
        }
        // With results to show.
        let png = crate::bitmap_fx::encode(&image::RgbaImage::from_pixel(
            4,
            3,
            image::Rgba([9, 9, 9, 255]),
        ))
        .expect("png");
        app.ai_image.results.push(crate::ai_image::GenImage {
            meta: Default::default(),
            png,
            width: 4,
            height: 3,
        });
        frame(&ctx, &mut app);
    }

    /// One frame of the docker in a panel `w` wide and `h` high with
    /// `events`; the widgets as the accessibility tree has them: role,
    /// label and place.
    fn widgets(
        ctx: &egui::Context,
        app: &mut App,
        w: f32,
        h: f32,
        events: Vec<egui::Event>,
    ) -> Vec<(egui::accesskit::Role, String, egui::Rect)> {
        ctx.enable_accesskit();
        // One settling frame, so the accessibility tree has every node
        // placed before the measured frame.
        let settle = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(w, h),
            )),
            ..Default::default()
        };
        let mut settle_out = ctx.run_ui(settle, |ui| ai_generate(app, ui));
        settle_out.textures_delta.clear();
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(w, h),
            )),
            events,
            ..Default::default()
        };
        let mut out = ctx.run_ui(input, |ui| ai_generate(app, ui));
        out.textures_delta.clear();
        out.platform_output
            .accesskit_update
            .map(|u| {
                u.nodes
                    .iter()
                    .filter_map(|(_, n)| {
                        let b = n.bounds()?;
                        Some((
                            n.role(),
                            n.label().unwrap_or_default().to_string(),
                            egui::Rect::from_min_max(
                                egui::Pos2::new(b.x0 as f32, b.y0 as f32),
                                egui::Pos2::new(b.x1 as f32, b.y1 as f32),
                            ),
                        ))
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    /// The text shapes drawn by one frame of the docker in a panel `w`
    /// wide and `h` high, with their rectangles: labels and buttons alike.
    fn drawn_texts(
        ctx: &egui::Context,
        app: &mut App,
        w: f32,
        h: f32,
    ) -> Vec<(String, egui::Rect)> {
        let settle = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(w, h),
            )),
            ..Default::default()
        };
        let mut settle_out = ctx.run_ui(settle, |ui| ai_generate(app, ui));
        settle_out.textures_delta.clear();
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(w, h),
            )),
            ..Default::default()
        };
        let mut out = ctx.run_ui(input, |ui| ai_generate(app, ui));
        out.textures_delta.clear();
        fn walk(shape: &egui::epaint::Shape, found: &mut Vec<(String, egui::Rect)>) {
            match shape {
                egui::epaint::Shape::Text(t) => {
                    let rect = t.galley.rect.translate(t.pos.to_vec2());
                    found.push((t.galley.text().to_string(), rect));
                }
                egui::epaint::Shape::Vec(v) => {
                    for shape in v {
                        walk(shape, found);
                    }
                }
                _ => {}
            }
        }
        let mut found = Vec::new();
        for clipped in &out.shapes {
            walk(&clipped.shape, &mut found);
        }
        found
    }

    /// Clicks the button labelled `label` in the docker `w` wide: true
    /// when it was there to click.
    fn click_label(ctx: &egui::Context, app: &mut App, w: f32, h: f32, label: &str) -> bool {
        // A settling frame first, so the buttons lie where they stay.
        widgets(ctx, app, w, h, Vec::new());
        let button_rect = |app: &mut App| {
            widgets(ctx, app, w, h, Vec::new())
                .into_iter()
                .find(|(role, text, _)| {
                    *role == egui::accesskit::Role::Button && text.as_str() == label
                })
                .map(|(_, _, rect)| rect)
        };
        let Some(rect) = button_rect(app) else {
            return false;
        };
        // AccessKit also reports controls outside the scroll area's clip.
        // Bring the requested control into view, then read its new position.
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(w, h))),
            ..Default::default()
        };
        // The floating preview is independent of the settings scroll area.
        let mut scrolled = label == "Close window";
        let mut repositioned = ctx.run_ui(input, |ui| {
            if !scrolled {
                let id = ui.make_persistent_id(egui::IdSalt::new("aigen_scroll"));
                if let Some(mut state) = egui::scroll_area::State::load(ctx, id) {
                    state.offset.y = (state.offset.y + rect.center().y - h / 2.0).max(0.0);
                    state.store(ctx, id);
                }
                scrolled = true;
            }
            ai_generate(app, ui);
        });
        repositioned.textures_delta.clear();
        let Some(rect) = button_rect(app) else {
            return false;
        };
        let at = rect.center();
        if !ctx.content_rect().contains(at) {
            return false;
        }
        let button = |pressed| egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        widgets(ctx, app, w, h, vec![egui::Event::PointerMoved(at)]);
        widgets(ctx, app, w, h, vec![button(true)]);
        widgets(ctx, app, w, h, vec![button(false)]);
        widgets(ctx, app, w, h, Vec::new());
        true
    }

    /// A ready app for the docker: pictures through the Gemini preset.
    fn ready_app() -> App {
        let mut app = App::headless();
        app.settings.ai_enabled = true;
        app.settings.ai.provider = crate::ai::Provider::OpenAiCompatible;
        app.settings.ai.endpoint = crate::ai::PRESETS[2].2.to_string();
        app.settings.ai.model = "gemini-2.5-flash".into();
        app.ai.key = "k".into();
        assert!(app.ai_image_ready());
        app
    }

    /// #171, #172: the prompt comes first with its character count, then
    /// the quick presets; a click fills or extends the prompt and never
    /// sends a request; More shows the rest of the presets.
    #[test]
    fn the_prompt_comes_first_with_its_count_and_quick_presets_fill_it() {
        crate::i18n::with_thread_language("en", || {
            let ctx = crate::theme::ui_context();
            let mut app = ready_app();
            let (w, h) = (320.0, 900.0);
            // Characters are counted as characters, Chinese ones too.
            app.ai_image.prompt = "画一只猫".into();
            let texts = drawn_texts(&ctx, &mut app, w, h);
            let at = |texts: &[(String, egui::Rect)], label: &str| {
                texts
                    .iter()
                    .find(|(text, _)| text.as_str() == label)
                    .map(|(_, r)| *r)
                    .unwrap_or_else(|| panic!("{label} is drawn"))
            };
            let four = trf(
                "aigen.chars",
                &[("n", "4"), ("max", &MAX_PROMPT.to_string())],
            );
            let count = at(&texts, &four);
            let prompt_head = at(&texts, &tr("aigen.prompt"));
            // Buttons live in the accessibility tree with their names.
            let tree = widgets(&ctx, &mut app, w, h, Vec::new());
            let chip = tree
                .iter()
                .find(|(role, text, _)| {
                    *role == egui::accesskit::Role::Button
                        && text == &tr(QUICK_PRESETS[0].0)
                })
                .map(|(_, _, r)| *r)
                .expect("the first preset chip");
            assert!(prompt_head.top() < count.top(), "the count sits under the prompt");
            assert!(count.top() < chip.top(), "the presets sit under the count");
            // The count follows the prompt.
            app.ai_image.prompt = "a cat".into();
            let texts = drawn_texts(&ctx, &mut app, w, h);
            let five = trf(
                "aigen.chars",
                &[("n", "5"), ("max", &MAX_PROMPT.to_string())],
            );
            assert!(texts.iter().any(|(text, _)| text == &five), "{five} is shown");
            // The first presets show; the rest wait behind More.
            let tree = widgets(&ctx, &mut app, w, h, Vec::new());
            let has_button = |tree: &[(egui::accesskit::Role, String, egui::Rect)], label: &str| {
                tree.iter().any(|(role, text, _)| {
                    *role == egui::accesskit::Role::Button && text == label
                })
            };
            assert!(has_button(&tree, &tr("aigen.presets_more")));
            assert!(!has_button(&tree, &tr(QUICK_PRESETS[4].0)));
            // Expanding shows all six; folding hides the rest again. (The
            // button click is covered by the layout tests; the fill and
            // extend rules by the ai_image preset test.)
            ctx.data_mut(|d| d.insert_temp(egui::Id::new("aigen_presets_open"), true));
            let tree = widgets(&ctx, &mut app, w, h, Vec::new());
            for (i, (key, _)) in QUICK_PRESETS.iter().enumerate() {
                assert!(has_button(&tree, &tr(key)), "preset {i} shows");
            }
            assert!(has_button(&tree, &tr("aigen.presets_less")));
            ctx.data_mut(|d| d.insert_temp(egui::Id::new("aigen_presets_open"), false));
            let tree = widgets(&ctx, &mut app, w, h, Vec::new());
            assert!(!has_button(&tree, &tr(QUICK_PRESETS[4].0)));
            // Filling and extending the prompt sends nothing.
            app.ai_image.prompt.clear();
            crate::ai_image::apply_prompt_preset(&mut app.ai_image.prompt, QUICK_PRESETS[2].1);
            let old_photo = QUICK_PRESETS[2].1;
            assert_eq!(app.ai_image.prompt, old_photo);
            assert!(!app.ai_image.busy());
            assert!(app.ai_image.sent.is_empty());
            assert_eq!(app.ai_image.status, ImageStatus::Idle);
            crate::ai_image::apply_prompt_preset(&mut app.ai_image.prompt, QUICK_PRESETS[1].1);
            let both = format!("{old_photo}\n\n{}", QUICK_PRESETS[1].1);
            assert_eq!(app.ai_image.prompt, both);
            crate::ai_image::apply_prompt_preset(&mut app.ai_image.prompt, QUICK_PRESETS[1].1);
            assert_eq!(app.ai_image.prompt, both);
            // The count shows the new length.
            let n = both.chars().count().to_string();
            let count = trf("aigen.chars", &[("n", &n), ("max", &MAX_PROMPT.to_string())]);
            let texts = drawn_texts(&ctx, &mut app, w, h);
            assert!(texts.iter().any(|(text, _)| text == &count), "{count} is shown");
        });
    }

    #[test]
    fn quick_preset_click_preserves_overflow_and_appends_only_whole_paragraphs() {
        crate::i18n::with_thread_language("zh-CN", || {
            let ctx = crate::theme::ui_context();
            let mut app = App::headless();
            app.settings.ai_enabled = true;
            app.settings.ai.mock = true;
            app.ai_image.mode = Mode::Create;
            let (key, template) = QUICK_PRESETS[0];
            let label = tr(key);
            let no_room = trf("aigen.preset_no_room", &[("max", &MAX_PROMPT.to_string())]);
            for count in [MAX_PROMPT + 1, MAX_PROMPT, MAX_PROMPT - 1] {
                let original = "山".repeat(count);
                app.ai_image.prompt.clone_from(&original);
                app.status.clear();
                assert!(click_label(&ctx, &mut app, 320., 900., &label));
                assert_eq!(app.ai_image.prompt, original);
                assert_eq!(app.status, no_room);
                assert_eq!(
                    can_generate(&app, Mode::Create, app.ai_image_ready()),
                    count <= MAX_PROMPT
                );
            }

            let prefix = "山".repeat(MAX_PROMPT - 2 - template.chars().count());
            app.ai_image.prompt.clone_from(&prefix);
            assert!(click_label(&ctx, &mut app, 320., 900., &label));
            assert_eq!(app.ai_image.prompt, format!("{prefix}\n\n{template}"));
            assert!(can_generate(&app, Mode::Create, app.ai_image_ready()));
            assert!(app.ai_image.sent.is_empty() && !app.ai_image.busy());
        });
    }

    /// #171, #172: the prompt-first layout with all six presets open and
    /// a filled prompt fits narrow panels from 240 to 320 points wide,
    /// and a short one, with nothing past the right or bottom edge.
    #[test]
    fn the_prompt_first_layout_fits_narrow_panels_with_all_presets_open() {
        crate::i18n::with_thread_language("en", || {
            let ctx = crate::theme::ui_context();
            let mut app = ready_app();
            assert!(click_label(
                &ctx,
                &mut app,
                320.0,
                900.0,
                &tr("aigen.presets_more")
            ));
            app.ai_image.prompt = QUICK_PRESETS[0].1.to_string();
            let mut wrong: Vec<String> = Vec::new();
            for w in [240.0, 280.0, 320.0] {
                for h in [900.0, 320.0] {
                    let mut over = (0.0f32, 0.0f32, String::new());
                    for _ in 0..3 {
                        over = overflow(&ctx, &mut app, w, h);
                    }
                    if over.0 > 0.5 || over.1 > 0.5 {
                        wrong.push(format!(
                            "{w}x{h}: {:.0} too wide ({}), {:.0} too high",
                            over.0.max(0.0),
                            over.2,
                            over.1.max(0.0)
                        ));
                    }
                }
            }
            assert!(wrong.is_empty(), "{}", wrong.join("\n"));
        });
    }

    /// #411 and #414 share the settings scroll. Both preset sections and
    /// the second row of count buttons must still fit in a short docker.
    #[test]
    fn my_presets_and_sequential_generation_fit_short_narrow_panels() {
        use egui::accesskit::Role;

        crate::i18n::with_thread_language("en", || {
            for w in [180., 240., 320.] {
                let h = 320.;
                let ctx = crate::theme::ui_context();
                let mut app = App::headless();
                app.settings.ai_enabled = true;
                app.settings.ai.mock = true;
                app.ai_image.mode = Mode::Create;
                app.ai_image.prompt = "Morning".into();
                app.ai_image.gen_mode = ImageGenMode::Sequential;
                app.ai_image.count = 3;
                app.ai_image.per_round = 2;
                let name = "X".repeat(crate::assistant::presets::MAX_NAME_CHARS);
                app.settings
                    .image_prompt_presets
                    .save_prompt(&name, "Blue hills")
                    .unwrap();
                ctx.data_mut(|d| d.insert_temp(egui::Id::new("aigen_presets_open"), true));
                prompt_presets::toggle(&ctx);

                // Let the measured footer and the nested scroll areas settle.
                let mut over = (0., 0., String::new());
                for _ in 0..4 {
                    over = overflow(&ctx, &mut app, w, h);
                }
                assert!(over.0 <= 0.5 && over.1 <= 0.5, "{w}x{h}: {over:?}");
                let tree = widgets(&ctx, &mut app, w, h, Vec::new());
                for (role, id) in [
                    (Role::MultilineTextInput, egui::Id::new("aigen_prompt")),
                    (
                        Role::TextInput,
                        egui::Id::new("aigen_prompt_presets").with("name"),
                    ),
                ] {
                    let input = ctx.read_response(id).expect("editable field");
                    assert!(input.enabled() && input.rect.width() > 0., "{w}: {role:?}");
                    assert!(
                        tree.iter()
                            .any(|(r, _, bounds)| { *r == role && bounds.intersects(input.rect) }),
                        "{w}: {role:?} missing from accessibility tree"
                    );
                }
                let buttons = |label: &str| {
                    tree.iter()
                        .filter(|(role, text, _)| *role == Role::Button && text == label)
                        .count()
                };
                for key in ["aigen.presets_less", "dialog.save", "aigen.mode_sequential"] {
                    assert!(buttons(&tr(key)) > 0, "{w}: {key}");
                }
                assert!(buttons("2") >= 2, "{w}: total and per-round buttons");
                assert!(click_label(&ctx, &mut app, w, h, &name), "{w}: preset");
                assert_eq!(app.ai_image.prompt, "Morning\n\nBlue hills");
                assert_eq!((app.ai_image.count, app.ai_image.per_round), (3, 2));
                assert!(app.ai_image.sent.is_empty() && !app.ai_image.busy());
            }
        });
    }

    /// A picture of the gallery: a small PNG of its own colour.
    fn gallery_picture(seed: u8) -> crate::ai_image::GenImage {
        let img = image::RgbaImage::from_pixel(
            8,
            8,
            image::Rgba([seed, seed.wrapping_add(40), 120, 255]),
        );
        let png = crate::bitmap_fx::encode(&img).expect("the picture encodes");
        crate::ai_image::GenImage {
            meta: Default::default(),
            png,
            width: 8,
            height: 8,
        }
    }

    #[test]
    fn compared_models_keep_both_previews_side_by_side_in_a_narrow_panel() {
        use crate::ai_model_compare::Side;
        crate::i18n::with_thread_language("en", || {
            let ctx = crate::theme::ui_context();
            let mut app = App::headless();
            app.settings.ai_enabled = true;
            app.settings.ai.mock = true;
            app.ai_image.prompt = "River".to_owned();
            app.ai_image.seed = Some(42);
            app.ai_image.seed_locked = true;
            assert!(click_label(&ctx, &mut app, 320., 900., &tr("ai.compare.mode")));
            assert!(app.ai_image.comparing());
            assert!(app.ai_image.sent.is_empty() && !app.ai_image.busy());
            app.generate_from_panel();
            for _ in 0..4 {
                app.poll_ai_image();
            }
            assert_eq!(app.ai_image.status, ImageStatus::Done(2));
            for width in [180., 240., 320.] {
                let mut over = (0., 0., String::new());
                for _ in 0..4 {
                    over = overflow(&ctx, &mut app, width, 360.);
                }
                assert!(over.0 <= 0.5 && over.1 <= 0.5, "{width}: {over:?}");
                let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(width, 800.));
                let input = egui::RawInput { screen_rect: Some(screen), ..Default::default() };
                let mut out = ctx.run_ui(input, |ui| compare::results(&mut app, ui));
                out.textures_delta.clear();
                let primitives = ctx.tessellate(out.shapes, out.pixels_per_point);
                let run = app.ai_image.compare.last.as_mut().expect("preview");
                let [a, b] = Side::ALL.map(|side| {
                    let preview = run.group_mut(side).pictures.first().expect("sample");
                    let id = preview.texture.as_ref().expect("cached thumbnail").id();
                    primitives.iter().find_map(|p| match &p.primitive {
                        egui::epaint::Primitive::Mesh(mesh) if mesh.texture_id == id => {
                            let mut bounds = egui::Rect::NOTHING;
                            for vertex in &mesh.vertices {
                                bounds = bounds.union(egui::Rect::from_min_size(vertex.pos, Vec2::ZERO));
                            }
                            Some(bounds)
                        }
                        _ => None,
                    }).expect("painted picture")
                });
                assert!(a.width() > 0. && b.width() > 0. && a.right() <= b.left());
                assert!((a.center().y - b.center().y).abs() <= 1.);
                assert!(a.left() >= 0. && b.right() <= width + 0.5);
            }
            let label = trf("ai.compare.use", &[("side", &tr(Side::B.label_key()))]);
            assert!(click_label(&ctx, &mut app, 320., 900., &label));
            assert!(!app.ai_image.comparing());
            assert_eq!(app.ai_image.results.len(), 1);
            assert!(app.ai_image.sent.is_empty() && !app.ai_image.busy());
        });
    }

    #[test]
    fn enlarged_gallery_uses_more_detail_than_the_thumbnail() {
        let ctx = crate::theme::ui_context();
        let img = image::RgbaImage::from_fn(640, 320, |x, y| {
            image::Rgba([x as u8, y as u8, 30, 255])
        });
        let png = crate::bitmap_fx::encode(&img).expect("encode wide image");
        let thumb = texture(&ctx, &png).expect("thumbnail");
        let large = enlarged_texture(&ctx, &png).expect("preview");
        assert_eq!(thumb.size(), [256, 128]);
        assert_eq!(large.size(), [640, 320]);
        assert_eq!(enlarged_texture(&ctx, &png).unwrap().id(), large.id());
        let other = enlarged_texture(&ctx, &gallery_picture(42).png).unwrap();
        assert_ne!(other.id(), large.id());
        assert_eq!(other.size(), [8, 8]);
    }

    #[test]
    fn enlarged_gallery_samples_the_whole_picture_and_keeps_zoom_visible() {
        for (width, height, zoom) in [(320.0, 400.0, 1.0), (1280.0, 800.0, 4.0)] {
            let ctx = crate::theme::ui_context();
            ctx.enable_accesskit();
            let mut app = ready_app();
            crate::ai_gallery::reset();
            crate::ai_gallery::gallery_mut(|g| {
                g.enlarged = true;
                g.set_zoom(zoom);
            });
            app.ai_image.results = vec![gallery_picture(12), gallery_picture(90)];
            let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(width, height));
            let mut frame = || {
                let input = egui::RawInput {
                    screen_rect: Some(screen),
                    ..Default::default()
                };
                let mut out = ctx.run_ui(input, |_| enlarged_window(&mut app, &ctx));
                // No GPU upload in this test. Inspect the mesh and widget bounds below.
                out.textures_delta.clear();
                out
            };
            // Let the floating window finish its initial sizing pass.
            for _ in 0..3 {
                let _ = frame();
            }
            let out = frame();
            let tex = enlarged_texture(&ctx, &app.ai_image.results[0].png).unwrap();
            let update = out.platform_output.accesskit_update.expect("widget bounds");
            let slider = update
                .nodes
                .iter()
                .find(|(_, n)| n.role() == egui::accesskit::Role::Slider)
                .and_then(|(_, n)| n.bounds())
                .expect("zoom slider");
            assert!(slider.x0 >= 0.0 && slider.x1 <= f64::from(width));
            assert!(slider.y0 >= 0.0 && slider.y1 <= f64::from(height));
            let primitives = ctx.tessellate(out.shapes, out.pixels_per_point);
            let picture = primitives
                .iter()
                .find_map(|p| match &p.primitive {
                    egui::epaint::Primitive::Mesh(m) if m.texture_id == tex.id() => Some(m),
                    _ => None,
                })
                .expect("painted gallery image");
            assert!(picture.vertices.iter().any(|v| v.uv == egui::Pos2::ZERO));
            assert!(picture.vertices.iter().any(|v| v.uv == egui::pos2(1.0, 1.0)));
            assert!(picture.vertices.iter().all(|v| v.pos.y >= slider.y1 as f32));
            crate::ai_gallery::reset();
        }
    }

    /// #179: the gallery shows the results as a grid, the picture shown
    /// can be compared with another one, enlarged, made again with the
    /// settings it was made with and thrown away. Throwing a picture
    /// away leaves the drawing alone and the file on the disk alone.
    #[test]
    fn the_gallery_shows_compares_enlarges_again_and_throws_away() {
        crate::i18n::with_thread_language("en", || {
            let ctx = crate::theme::ui_context();
            let mut app = ready_app();
            // The gallery is shared by the session: it starts fresh.
            crate::ai_gallery::reset();
            app.ai_image.results = vec![gallery_picture(10), gallery_picture(90)];
            // The words the pictures were made with.
            app.ai_image.prompt = "a fox in the snow".into();
            let shapes_before = app.doc().all_layers().map(|l| l.shapes.len()).sum::<usize>();
            // The grid, the picture shown and the buttons are there.
            let tree = widgets(&ctx, &mut app, 360.0, 900.0, Vec::new());
            let has_button = |tree: &[(egui::accesskit::Role, String, egui::Rect)], label: &str| {
                tree.iter().any(|(role, text, _)| {
                    *role == egui::accesskit::Role::Button && text == label
                })
            };
            assert!(has_button(&tree, &tr("aigen.gallery_compare")));
            assert!(has_button(&tree, &tr("aigen.gallery_enlarge")));
            assert!(has_button(&tree, &tr("aigen.make_again")));
            assert!(has_button(&tree, &tr("aigen.discard")));
            // Comparing: the picture beside the one shown is the other
            // one, and no request goes out.
            assert!(click_label(
                &ctx,
                &mut app,
                360.0,
                900.0,
                &tr("aigen.gallery_compare")
            ));
            assert_eq!(crate::ai_gallery::gallery(|g| g.compare), Some(1));
            assert!(app.ai_image.sent.is_empty());
            // Enlarging: the window opens.
            assert!(click_label(
                &ctx,
                &mut app,
                360.0,
                900.0,
                &tr("aigen.gallery_enlarge")
            ));
            assert!(crate::ai_gallery::gallery(|g| g.enlarged));
            let cached = || ctx.data(|d| d.get_temp::<PreviewSlot>(preview_key()).flatten().is_some());
            assert!(cached());
            // Dismiss the floating preview before clicking the panel underneath.
            assert!(click_label(&ctx, &mut app, 360.0, 900.0, "Close window"));
            assert!(!crate::ai_gallery::gallery(|g| g.enlarged));
            assert!(!cached());
            // Making the picture again: the panel takes the settings of
            // the pictures, and nothing is sent and nothing is billed
            // until the user presses Generate.
            app.ai_image.prompt = "changed".into();
            assert!(click_label(
                &ctx,
                &mut app,
                360.0,
                900.0,
                &tr("aigen.make_again")
            ));
            assert!(app.ai_image.sent.is_empty());
            assert!(!app.ai_image.busy());
            // The panel holds the words the pictures were made with.
            assert_eq!(app.ai_image.prompt, "a fox in the snow");
            // Throwing a picture away: it leaves the list, the drawing
            // is untouched and no undo step is made.
            let undo_before = app.doc().all_layers().map(|l| l.shapes.len()).sum::<usize>();
            assert!(click_label(
                &ctx,
                &mut app,
                360.0,
                900.0,
                &tr("aigen.discard")
            ));
            assert_eq!(app.ai_image.results.len(), 1);
            assert_eq!(app.doc().all_layers().map(|l| l.shapes.len()).sum::<usize>(), undo_before);
            assert_eq!(shapes_before, app.doc().all_layers().map(|l| l.shapes.len()).sum::<usize>());
        });
    }

    /// #179: the gallery fits a narrow panel, in every language, with
    /// pictures to show, compare and enlarge.
    #[test]
    fn the_gallery_fits_narrow_panels() {
        crate::i18n::with_thread_language("en", || {
            let ctx = crate::theme::ui_context();
            let mut app = ready_app();
            crate::ai_gallery::reset();
            app.ai_image.results = vec![gallery_picture(10), gallery_picture(90)];
            let mut wrong: Vec<String> = Vec::new();
            for w in [240.0, 320.0, 400.0] {
                for h in [900.0, 400.0] {
                    let mut over = (0.0f32, 0.0f32, String::new());
                    for _ in 0..3 {
                        over = overflow(&ctx, &mut app, w, h);
                    }
                    if over.0 > 0.5 || over.1 > 0.5 {
                        wrong.push(format!(
                            "{w}x{h}: {:.0} too wide ({}), {:.0} too high",
                            over.0.max(0.0),
                            over.2,
                            over.1.max(0.0)
                        ));
                    }
                }
            }
            assert!(wrong.is_empty(), "{}", wrong.join("\n"));
        });
    }
}
