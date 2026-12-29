//! Two models of the current image service, sharing one approved prompt.
use super::{load_gallery_texture, model_refresh, model_row, tr, trf, App, ImageResolution, Ui};
use crate::ai_image::comparison::{Choice, Preview};
use crate::ai_model_compare::Side;
use crate::theme::Tokens;
use crate::ui::btn_icons::Ib;
use crate::ui::keynav::ComboBox;
use crate::ui::tips::RichTip;
use egui::{Button, Color32, Label, Rect, RichText, Sense, Vec2};

pub(super) fn models(app: &mut App, ui: &mut Ui) {
    let switch = ui.scope(|ui| {
        ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Wrap);
        ui.add(Ib::with_text("aigen.gallery_compare", tr("ai.compare.mode"))
            .selected(app.ai_image.comparing()))
    }).inner;
    if switch.rich_tip(tr("ai.compare.preview")).clicked() {
        app.ai_image.toggle_comparison();
    }
    if !app.ai_image.comparing() {
        model_row(app, ui, false);
        return;
    }
    app.sync_comparison();
    for side in Side::ALL {
        ui.push_id(side.id(), |ui| {
            let label = tr(side.label_key());
            if app.settings.ai.mock {
                ui.add(Label::new(format!("{label} · {}", tr("aigen.mock"))).wrap());
                return;
            }
            let Some(prefs) = app.ai_image_prefs() else { return };
            let mut selected = None;
            let current = match side {
                Side::A => &app.ai_image.compare.a,
                Side::B => &app.ai_image.compare.b,
            };
            let width = (ui.available_width() - 2.0).max(40.0);
            let name = if current.model.is_empty() {
                tr("aiui.not_ready")
            } else {
                current.model.clone()
            };
            ui.strong(format!("{label} · {}", tr("ai.model")));
            ComboBox::from_id_salt("model")
                .named(side.label_key())
                .width(width)
                .truncate()
                .selected_text(name)
                .show_ui(ui, |ui| {
                    ui.set_max_width(width);
                    for model in app.comparison_models() {
                        if ui.add(Button::new(model.as_str()).selected(current.model == model).wrap()).clicked() {
                            selected = Some(model);
                            ui.close();
                        }
                    }
                });
            let choice = match side {
                Side::A => &mut app.ai_image.compare.a,
                Side::B => &mut app.ai_image.compare.b,
            };
            if let Some(model) = selected {
                choice.model = model;
            }
            ComboBox::from_id_salt("resolution")
                .named("aigen.resolution")
                .width(width)
                .truncate()
                .selected_text(tr(choice.resolution.key()))
                .show_ui(ui, |ui| {
                    for tier in ImageResolution::ALL {
                        let supported = crate::ai_image::sizing::supports_tier(
                            prefs.provider, &choice.model, tier,
                        );
                        ui.add_enabled_ui(supported, |ui| {
                            ui.selectable_value(&mut choice.resolution, tier, tr(tier.key()));
                        });
                    }
                });
        });
    }
    model_refresh(app, ui, false);
    if let Some(key) = app.comparison_blocker() {
        ui.add(Label::new(RichText::new(tr(key)).color(Tokens::error())).wrap());
    }
}

pub(super) fn review(app: &App, ui: &mut Ui) {
    let description = |side: Side, choice: &Choice| {
        let label = tr(side.label_key());
        if app.settings.ai.mock {
            format!("{label} · {}", tr("aigen.mock"))
        } else {
            format!("{label} · {} · {}", choice.model, tr(choice.resolution.key()))
        }
    };
    ui.add(Label::new(description(Side::A, &app.ai_image.compare.a)).wrap());
    ui.add(Label::new(description(Side::B, &app.ai_image.compare.b)).wrap());
    if !app.settings.ai.mock {
        if let (Some(prefs), Some(plan)) = (app.ai_image_prefs(), app.ai_image.create_plan()) {
            let total = plan.requests(prefs.provider, app.ai_image.source.is_some()) * 2;
            ui.add(Label::new(trf("aigen.round_requests", &[
                ("n", &total.to_string()), ("service", &tr(prefs.provider.key())),
            ])).wrap());
        }
    }
    ui.add(Label::new(tr("ai.compare.preview")).wrap());
}

fn thumbnail(ui: &mut Ui, preview: &mut Preview) {
    let edge = ui.available_width().clamp(1.0, 192.0);
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(edge), Sense::hover());
    if !ui.is_rect_visible(rect) {
        return;
    }
    if preview.texture.is_none() {
        preview.texture = load_gallery_texture(ui.ctx(), &preview.image.png, 256);
    }
    let Some(texture) = &preview.texture else { return };
    let size = texture.size_vec2();
    let scaled = size * (edge / size.x.max(size.y).max(1.0));
    ui.painter().rect_filled(rect, 4.0, Tokens::control_fill());
    ui.painter().image(
        texture.id(),
        Rect::from_center_size(rect.center(), scaled),
        Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0)),
        Color32::WHITE,
    );
    let badge = crate::ui::e117_result_badge::Badge::new(ui, rect, &preview.image);
    badge.paint(ui);
    response.rich_tip(badge.tip);
}

/// Keep each pair of thumbnails on the same row even when only one of
/// the two model names wraps, or a model supplied fewer files.
pub(super) fn results(app: &mut App, ui: &mut Ui) {
    if app.ai_image.compare.last.is_none() {
        return;
    }
    let busy = app.ai_image.busy();
    let ready = Side::ALL.map(|side| app.can_continue_comparison(side));
    let Some(run) = &mut app.ai_image.compare.last else { return };
    if !busy {
        for (side, usable) in Side::ALL.into_iter().zip(ready) {
            run.session.set_ready(side, usable);
        }
    }
    ui.separator();
    ui.strong(tr("ai.compare.mode"));
    ui.add(Label::new(run.session.prompt()).truncate());
    ui.add(Label::new(tr(if run.different_sizes {
        "ai.compare.different"
    } else {
        "ai.compare.same"
    })).wrap());
    ui.columns(2, |columns| {
        for (ui, side) in columns.iter_mut().zip(Side::ALL) {
            let state = run.session.side(side);
            let model = if run.mock { tr("aigen.mock") } else { state.model().to_owned() };
            ui.add(Label::new(RichText::new(format!("{} · {model}", tr(side.label_key()))).strong()).wrap());
            let ratio = state.param("aigen.aspect").unwrap_or_default();
            let size = state.param("aigen.resolution").unwrap_or_default();
            ui.add(Label::new(format!("{ratio} · {size}")).wrap());
        }
    });
    let rows = Side::ALL.into_iter().map(|s| run.session.side(s).result_count()).max().unwrap_or(0);
    for index in 0..rows {
        ui.columns(2, |columns| {
            for (ui, side) in columns.iter_mut().zip(Side::ALL) {
                if let Some(picture) = run.group_mut(side).pictures.get_mut(index) {
                    thumbnail(ui, picture);
                }
            }
        });
    }
    let mut chosen = None;
    ui.columns(2, |columns| {
        for ((ui, side), enabled) in columns.iter_mut().zip(Side::ALL).zip(ready) {
            if !enabled && !busy {
                let key = if run.session.side(side).results().is_empty() {
                    "ai.compare.missing"
                } else {
                    "ai.compare.unavailable"
                };
                ui.add(Label::new(tr(key)).wrap());
            }
            let name = trf("ai.compare.use", &[("side", &tr(side.label_key()))]);
            ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Wrap);
            let button = Ib::with_text("docker.apply", name.clone())
                .small()
                .selected(run.session.chosen() == Some(side));
            let tip = if enabled {
                let model = if run.mock { tr("aigen.mock") } else { run.session.side(side).model().to_owned() };
                format!("{name} · {model}")
            } else if busy {
                tr("ai.compare.preview")
            } else if run.session.side(side).results().is_empty() {
                tr("ai.compare.missing")
            } else {
                tr("ai.compare.unavailable")
            };
            if ui.add_enabled(enabled, button).rich_tip(tip.as_str()).rich_disabled_tip(tip.as_str()).clicked() {
                chosen = Some(side);
            }
        }
    });
    if let Some(side) = chosen {
        app.continue_comparison(side);
    }
}
