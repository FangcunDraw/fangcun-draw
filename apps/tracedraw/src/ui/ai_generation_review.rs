//! Only a confirmed, still valid review may dispatch a panel order.
use super::{can_generate, tr, App, Aspect, Mode, Ui, VectorEngine, MAX_COUNT};

fn id() -> egui::Id {
    egui::Id::new("ai_generation_review")
}

pub(super) fn open(ctx: &egui::Context) {
    ctx.data_mut(|d| d.insert_temp(id(), true));
}

fn finish(ctx: &egui::Context, app: &mut App, ready: bool, confirmed: bool) {
    let pending = ctx
        .data_mut(|d| d.remove_temp::<bool>(id()))
        .unwrap_or(false);
    if pending && confirmed && can_generate(app, app.ai_image.mode, ready) {
        app.generate_from_panel();
    }
    ctx.request_repaint();
}

fn cost_key(mock: bool) -> &'static str {
    if mock {
        "aigen.estimate_mock"
    } else {
        "aigen.cost_unknown"
    }
}

pub(super) fn show(app: &mut App, ui: &Ui, ready: bool) {
    let ctx = ui.ctx();
    if !ctx.data(|d| d.get_temp::<bool>(id())).unwrap_or(false) {
        return;
    }
    let image = &app.ai_image;
    let remix = image.mode == Mode::Remix;
    let svg = image.mode == Mode::Vector && image.vector_engine == VectorEngine::Svg;
    let count = if svg {
        1
    } else {
        image.count.clamp(1, MAX_COUNT) * image.image_groups()
    };
    let aspect = match (image.aspect, &image.source) {
        _ if remix => Aspect::MatchSource,
        (Aspect::MatchSource, Some(src)) => Aspect::nearest(src.width, src.height),
        (Aspect::MatchSource, None) => Aspect::Square,
        (a, _) => a,
    };
    let prompt = if remix {
        &image.remix_prompt
    } else {
        &image.prompt
    };
    let mut confirm = false;
    let mut cancel = false;
    let modal = egui::Modal::new(id()).show(ctx, |ui| {
        let screen = ctx.content_rect();
        ui.set_width((screen.width() - 48.0).clamp(100.0, 380.0));
        ui.heading(tr("aigen.review_order"));
        egui::ScrollArea::vertical()
            .max_height(screen.height() * 0.5)
            .show(ui, |ui| {
                ui.strong(tr("aigen.prompt"));
                ui.add(egui::Label::new(prompt.trim()).wrap());
                ui.separator();
                ui.label(format!("{}: {}", tr("aigen.aspect"), tr(aspect.key())));
                ui.label(format!("{}: {count}", tr("aigen.images")));
                if image.comparing() {
                    super::compare::review(app, ui);
                }
                ui.add(egui::Label::new(tr(cost_key(app.settings.ai.mock))).wrap());
            });
        ui.horizontal_wrapped(|ui| {
            cancel = ui.button(tr("dialog.cancel")).clicked();
            confirm = ui
                .add_enabled(
                    can_generate(app, image.mode, ready),
                    crate::ui::btn_icons::Ib::with_text("ai.draw", tr("aigen.generate")),
                )
                .clicked();
        });
    });
    if cancel || modal.should_close() {
        finish(ctx, app, ready, false);
    } else if confirm {
        finish(ctx, app, ready, true);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn comparison_needs_explicit_confirmation_and_rechecks_both_models() {
        let ctx = crate::theme::ui_context();
        let mut app = App::headless();
        app.settings.ai_enabled = true;
        app.settings.ai.mock = false;
        app.ai_image_set_provider(crate::ai_image::ImageProvider::OpenAi);
        app.ai.key = "fake".into();
        app.ai_image.fake = Some(|_| {
            Ok(crate::net::HttpResponse {
                status: 400,
                body: "{}".into(),
                retry_after: None,
            })
        });
        app.ai_image.prompt = "Example".into();
        app.ai_image.toggle_comparison();
        app.sync_comparison();
        let mut summary = ctx.run_ui(egui::RawInput::default(), |ui| {
            super::super::compare::review(&app, ui);
        });
        summary.textures_delta.clear();
        let service = tr(crate::ai_image::ImageProvider::OpenAi.key());
        let planned = crate::i18n::trf("aigen.round_requests", &[("n", "2"), ("service", &service)]);
        for text in [&app.ai_image.compare.a.model, &app.ai_image.compare.b.model, &planned] {
            assert!(summary.shapes.iter().any(|shape| {
                matches!(&shape.shape, egui::Shape::Text(t) if t.galley.text().contains(text.as_str()))
            }), "missing review text: {text}");
        }
        open(&ctx);
        finish(&ctx, &mut app, true, false);
        finish(&ctx, &mut app, true, true);
        assert!(app.ai_image.sent.is_empty());
        open(&ctx);
        let second = app.ai_image.compare.b.model.clone();
        app.ai_image.compare.b.model = app.ai_image.compare.a.model.clone();
        finish(&ctx, &mut app, true, true);
        assert!(app.ai_image.sent.is_empty());
        app.ai_image.compare.b.model = second;
        open(&ctx);
        finish(&ctx, &mut app, true, true);
        finish(&ctx, &mut app, true, true);
        assert_eq!(app.ai_image.sent.len(), 2);
    }

    #[test]
    fn review_consumes_one_decision_and_never_sends_on_cancel() {
        let mut app = App::headless();
        app.settings.ai_enabled = true;
        app.settings.ai.mock = false;
        app.ai_image_set_provider(crate::ai_image::ImageProvider::OpenAi);
        app.ai.key = "fake".into();
        app.ai_image.fake = Some(|_| {
            Ok(crate::net::HttpResponse {
                status: 400,
                body: "{}".into(),
                retry_after: None,
            })
        });
        app.ai_image.mode = Mode::Create;
        app.ai_image.prompt = "Fictional shop sign".into();
        app.ai_image.count = 1;
        let ctx = egui::Context::default();
        assert_eq!(cost_key(false), "aigen.cost_unknown");
        assert_eq!(cost_key(true), "aigen.estimate_mock");
        for (ready, confirmed) in [(false, true), (true, false)] {
            open(&ctx);
            finish(&ctx, &mut app, ready, confirmed);
            finish(&ctx, &mut app, true, true);
            assert!(app.ai_image.sent.is_empty() && !app.ai_image.busy());
        }
        open(&ctx);
        open(&ctx);
        finish(&ctx, &mut app, true, true);
        finish(&ctx, &mut app, true, true);
        assert_eq!(app.ai_image.sent.len(), 1);
    }
}
