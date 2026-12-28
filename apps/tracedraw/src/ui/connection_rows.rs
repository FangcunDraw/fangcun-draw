//! E71. Display only localised outcomes and bounded diagnostics, never raw replies.
use super::{
    accent_ink, capability_declared, capability_reason, card, error_ink, notice, ok_ink,
    paint_chevron, tile, tr, trf, App, BannerVariant, CheckCapability as Cap, Id, Outcome,
    PillStatus, StatusPill, Tokens, Ui,
};
use crate::assistant::capability_check::Failure;
use crate::connection_result::{
    CheckRow, CheckStatus, ConnectionResultView as Results, ResultFilter,
};
use crate::ui::btn_icons::{draw_b, Ib, B};
use egui::RichText;

fn row(app: &App, cap: Cap) -> CheckRow {
    let panel = &app.assistant_capabilities;
    let outcome = panel.outcome(cap);
    let elapsed = panel.elapsed_ms(cap);
    if panel.running() == Some(cap) {
        return CheckRow::pending(cap).with_detail(&tr("conn.cap_checking"));
    }
    if !capability_declared(app, cap) || matches!(outcome, Outcome::Unsupported(_)) {
        return CheckRow::not_declared(cap).with_detail(&tr("conn.cap_deferred"));
    }
    match outcome {
        Outcome::Passed { text, tools, .. } => {
            let yn = |yes| tr(if yes { "dialog.yes" } else { "dialog.no" });
            CheckRow::success(cap, elapsed).with_detail(&trf(
                "conn.cap_payload",
                &[("text", &yn(*text)), ("tools", &yn(*tools))],
            ))
        }
        Outcome::Failed(failure) => {
            let detail = match failure {
                Failure::Http { status } => {
                    trf("conn.cap_http", &[("status", &status.to_string())])
                }
                Failure::RateLimited {
                    retry_after_secs: Some(s),
                } => trf("conn.cap_retry_after", &[("s", &s.to_string())]),
                Failure::Config(_) => tr("conn.cap_deferred"),
                _ => tr("conn.cap_isolated"),
            };
            let reason = capability_reason(outcome, false)
                .map(tr)
                .unwrap_or_default();
            CheckRow::failure(cap, elapsed, &reason).with_detail(&detail)
        }
        _ => CheckRow::pending(cap).with_detail(&tr("conn.cap_deferred")),
    }
}

fn filter(ui: &mut Ui, view: &mut Results) {
    use ResultFilter::*;
    let counts = view.counts();
    let caption = |f| {
        let (key, count) = match f {
            All => ("conn.cap_filter_all", counts.total()),
            Success => ("conn.cap_state_passed", counts.success()),
            Failure => ("conn.cap_state_failed", counts.failure()),
            Undeclared => ("conn.cap_filter_none", counts.not_declared()),
        };
        format!("{} ({count})", tr(key))
    };
    crate::ui::keynav::ComboBox::from_id_salt("cap_results_filter")
        .width(ui.available_width())
        .truncate()
        .selected_text(caption(view.filter()))
        .show_ui(ui, |ui| {
            for f in [All, Success, Failure, Undeclared] {
                if ui
                    .selectable_label(view.filter() == f, caption(f))
                    .clicked()
                {
                    view.set_filter(f);
                }
            }
        })
        .response
        .on_hover_text(tr("docker.filter"));
}

fn render_row(
    ui: &mut Ui,
    row: &CheckRow,
    open: bool,
    running: bool,
    can_start: bool,
    again: bool,
) -> (bool, bool) {
    let cap = row.capability();
    let status = row.status();
    let (icon, key, ink) = match status {
        CheckStatus::Pending if running => (B::Refresh, "conn.cap_checking", accent_ink()),
        CheckStatus::Pending => (B::Hyphen, "conn.cap_state_unchecked", Tokens::text_dim()),
        CheckStatus::NotDeclared => (B::Minus, "conn.cap_filter_none", Tokens::text_dim()),
        CheckStatus::Failure => (B::Cross, "conn.cap_state_failed", error_ink()),
        CheckStatus::Success => (B::Check, "conn.cap_state_passed", ok_ink()),
    };
    let mut pressed = false;
    let mut toggle = false;
    tile().show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing.x = 4.0;
        ui.horizontal_wrapped(|ui| {
            let (_, rect) = ui.allocate_space(egui::Vec2::splat(22.0));
            let response = ui.interact(rect, Id::new(("cap_details", cap)), egui::Sense::click());
            let tip = tr(if open {
                "conn.cap_hide_detail"
            } else {
                "conn.cap_show_detail"
            });
            response.widget_info(|| {
                egui::WidgetInfo::labeled(egui::WidgetType::Button, response.enabled(), &tip)
            });
            if response.has_focus() || response.hovered() {
                ui.painter().rect_filled(rect, 4.0, Tokens::tool_hover());
            }
            paint_chevron(
                ui.painter(),
                rect,
                if open { 1.0 } else { 0.0 },
                accent_ink(),
            );
            toggle = response.on_hover_text(tip).clicked();
            ui.label(
                RichText::new(tr(cap.key()))
                    .strong()
                    .size(12.0)
                    .color(Tokens::text()),
            );
            if let Some(ms) = row.elapsed_ms() {
                let elapsed = crate::ui::time_text::duration_secs_text(ms as f64 / 1000.);
                ui.label(RichText::new(elapsed).size(11.0).color(Tokens::text_dim()));
            }
        });
        ui.horizontal_wrapped(|ui| {
            let (rect, _) = ui.allocate_exact_size(egui::Vec2::splat(14.0), egui::Sense::hover());
            draw_b(ui.painter(), rect, icon, ink);
            ui.label(RichText::new(tr(key)).size(11.0).strong().color(ink));
            if status != CheckStatus::NotDeclared {
                let button = if again {
                    "conn.cap_again"
                } else {
                    "conn.cap_run"
                };
                pressed = ui
                    .add_enabled(can_start, Ib::new(button).small())
                    .on_hover_text(tr(button))
                    .clicked();
            }
        });
        if status == CheckStatus::NotDeclared {
            notice(
                ui,
                &tr("conn.cap_unsupported_not_declared"),
                BannerVariant::Note,
            );
        }
        if let Some(reason) = row.reason() {
            notice(ui, reason, BannerVariant::Error);
        }
        if open {
            if let Some(detail) = row.detail() {
                notice(ui, detail, BannerVariant::Info);
            }
        }
    });
    (toggle, pressed)
}

pub(super) fn show(app: &App, ui: &mut Ui) -> Option<Cap> {
    let panel = &app.assistant_capabilities;
    let id = Id::new("conn.cap_results");
    let mut view = ui.data(|d| d.get_temp::<Results>(id)).unwrap_or_default();
    let rows = Cap::ALL.into_iter().map(|cap| row(app, cap)).collect();
    view.refresh(rows).ok()?;
    let mut start = None;
    ui.add_space(8.0);
    card().show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal_wrapped(|ui| {
            ui.label(
                RichText::new(tr("conn.cap_title"))
                    .strong()
                    .size(13.0)
                    .color(accent_ink()),
            );
            let passed = view.counts().success();
            let (status, ink) = if passed == Cap::ALL.len() {
                (PillStatus::Ok, ok_ink())
            } else {
                (PillStatus::Off, Tokens::text_dim())
            };
            let text = format!("{passed}/{}", Cap::ALL.len());
            StatusPill::show(ui, status, &text, ink, false);
        });
        for key in ["conn.cap_hint", "conn.cap_note"] {
            ui.label(RichText::new(tr(key)).color(Tokens::text_dim()).size(11.0));
        }
        filter(ui, &mut view);
        if view.is_empty(view.filter()) {
            notice(ui, &tr("conn.cap_no_match"), BannerVariant::Note);
        }
        let can_start = app.ai_features_on() && !panel.busy();
        let mut toggle = None;
        for row in view.rows(view.filter()) {
            let cap = row.capability();
            ui.add_space(5.0);
            let (expand, run) = ui
                .push_id(cap, |ui| {
                    render_row(
                        ui,
                        row,
                        view.is_expanded(cap),
                        panel.running() == Some(cap),
                        can_start,
                        !panel.outcome(cap).unchecked(),
                    )
                })
                .inner;
            if expand {
                toggle = Some(cap);
            }
            if run && can_start && start.is_none() {
                start = Some(cap);
            }
        }
        if let Some(cap) = toggle {
            view.toggle_expanded(cap);
        }
    });
    ui.data_mut(|data| data.insert_temp(id, view));
    start
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::assistant::{capability_check::CapabilityChecks, capability_panel::CapabilityPanel};

    #[test]
    fn ui_pr338_shots() {
        let mut app = App::headless();
        app.settings.connections.text.text = true;
        app.settings.connections.image.images = true;
        let mut checks = CapabilityChecks::new();
        checks.record(Cap::Text, Outcome::Failed(Failure::Timeout));
        checks.record(
            Cap::Image,
            Outcome::Passed {
                text: false,
                tools: true,
                model: Some("private-service-reply".into()),
            },
        );
        app.assistant_capabilities = CapabilityPanel::with_checks(checks.clone());
        let id = Id::new("conn.cap_results");
        let ctx = crate::theme::ui_context();
        let frame = |app: &App, width: f32| {
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(width, 1500.),
                    )),
                    ..Default::default()
                },
                |ui| {
                    assert!(show(app, ui).is_none());
                    assert!(
                        ui.min_rect().right() <= width + 1.,
                        "width={width} bounds={:?}",
                        ui.min_rect()
                    );
                },
            );
            output.textures_delta.clear();
            output
                .shapes
                .iter()
                .filter_map(|s| match &s.shape {
                    egui::Shape::Text(t) => Some(t.galley.text().to_owned()),
                    _ => None,
                })
                .collect::<Vec<String>>()
                .join("\n")
        };
        for width in [180., 220., 320.] {
            let shown = frame(&app, width);
            assert!(shown.contains(&tr("conn.cap_err_timeout")));
            assert!(!shown.contains("private-service-reply"));
        }
        let mut view = ctx.data(|d| d.get_temp::<Results>(id)).unwrap();
        view.set_filter(ResultFilter::Failure);
        view.set_expanded(Cap::Text, true);
        ctx.data_mut(|d| d.insert_temp(id, view));
        let shown = frame(&app, 180.);
        assert!(shown.contains(&tr("conn.cap_isolated")));
        assert!(!shown.contains(&tr(Cap::Image.key())));
        checks.record(
            Cap::Text,
            Outcome::Passed {
                text: true,
                tools: false,
                model: None,
            },
        );
        app.assistant_capabilities = CapabilityPanel::with_checks(checks);
        let shown = frame(&app, 180.);
        assert!(shown.contains(&tr("conn.cap_no_match")));
        assert!(!shown.contains(&tr("conn.cap_err_timeout")));
        let view = ctx.data(|d| d.get_temp::<Results>(id)).unwrap();
        assert!(view.is_expanded(Cap::Text));
        assert_eq!(view.filter(), ResultFilter::Failure);

        if std::env::var_os("FANGCUN_SHOTS").is_some() {
            let mut example = Results::from_rows(vec![
                CheckRow::success(Cap::Text, Some(127)),
                CheckRow::not_declared(Cap::Vision),
                CheckRow::failure(Cap::Image, Some(913), &tr("conn.cap_err_unauthorized"))
                    .with_detail(&trf("conn.cap_http", &[("status", "401")])),
                CheckRow::not_declared(Cap::Upscale),
            ])
            .unwrap();
            crate::batch_shot::render("338", 320., 492., |ui| {
                card().show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(
                        RichText::new(tr("conn.cap_title"))
                            .strong()
                            .color(accent_ink()),
                    );
                    filter(ui, &mut example);
                    for row in example.rows(example.filter()) {
                        ui.add_space(5.0);
                        render_row(ui, row, row.capability() == Cap::Image, false, true, true);
                    }
                });
            });
        }
    }
}
