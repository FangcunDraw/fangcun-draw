//! E70: shared AI presets. Only the built-in catalogue is used to paint
//! cards. A custom address belongs to its editor, never to a card or tip.
use super::{tr, App, Provider, RichText, Tokens, Ui};
use crate::ai::{AiPrefs, PRESETS};
use crate::ai_image::ImageProvider;
use crate::assistant::capability_check::CapabilityChecks;
use crate::connections::Connection;
use crate::provider_card::ProviderCard;
use egui::{pos2, vec2, Align2, FontId, Rect, Sense, Stroke, StrokeKind};

const GAP: f32 = 6.;
const HEIGHT: f32 = 54.;
const CUSTOM: &str = "aipreset.custom";

struct Preset {
    card: ProviderCard,
    provider: Provider,
    address: &'static str,
    image: Option<ImageProvider>,
}

// These are supported operations, not successful capability checks. No
// credentials, user-defined endpoints or previous probe results are read.
fn presets() -> &'static [Preset] {
    static LIST: std::sync::OnceLock<Vec<Preset>> = std::sync::OnceLock::new();
    LIST.get_or_init(|| {
        PRESETS
            .iter()
            .filter_map(|&(key, provider, address)| {
                let defaults = AiPrefs {
                    provider,
                    endpoint: address.into(),
                    ..Default::default()
                };
                let image = defaults.image_prefs().map(|p| p.provider);
                let template = Connection {
                    name: key.into(),
                    base_url: defaults.endpoint(),
                    model: image.map_or_else(|| defaults.model(), |p| p.default_model().into()),
                    images: image.is_some(),
                    key_ref: String::new(),
                    ..Default::default()
                };
                let card =
                    ProviderCard::build(key, &template.config(), &CapabilityChecks::new()).ok()?;
                Some(Preset {
                    card,
                    provider,
                    address,
                    image,
                })
            })
            .collect()
    })
}

fn current(prefs: &AiPrefs) -> &'static str {
    // Use the same preset match as image_support(). Expanding a bare
    // local URL first would falsely label a custom service as chat-only.
    if let Some(index) = crate::ai::preset_of(prefs) {
        return PRESETS[index].0;
    }
    // The image panel can write the default OpenAI address explicitly.
    if prefs.endpoint().trim_end_matches('/') == prefs.provider.default_endpoint() {
        if let Some((key, _, _)) = PRESETS
            .iter()
            .find(|(_, p, e)| *p == prefs.provider && e.is_empty())
        {
            return key;
        }
    }
    CUSTOM
}

pub(super) fn switch(
    app: &mut App,
    provider: Provider,
    address: &str,
    image: Option<ImageProvider>,
) {
    if app.ai.busy() || app.ai_image.busy() {
        return;
    }
    if let Some(image) = image {
        app.ai_image_set_provider(image);
    } else {
        let prefs = &mut app.settings.ai;
        if let Some(previous) = prefs.image_prefs().filter(|p| p.endpoint.is_empty()) {
            if !previous.model.is_empty() {
                prefs
                    .image_models_by_provider
                    .insert(previous.provider.settings_key().into(), previous.model);
            }
        }
        prefs.image_model.clear();
    }
    let prefs = &mut app.settings.ai;
    prefs.provider = provider;
    prefs.endpoint = address.into();
    // An empty text model selects the adapter's default, if it has one.
    prefs.model.clear();
    app.ai_forget_service();
}

// Original, compact letter marks. Use different marks for similar names.
fn mark(key: &str) -> &'static str {
    match key {
        "aipreset.anthropic" => "A",
        "aipreset.openai" => "O",
        "aipreset.gemini" => "G",
        "aipreset.ollama" => "Ol",
        "aipreset.lm_studio" => "LM",
        "aipreset.llama_cpp" => "L",
        "aipreset.vllm" => "vL",
        "aipreset.opencode" => "OC",
        "aipreset.openrouter" => "OR",
        _ => "+",
    }
}

fn draw(ui: &mut Ui, rect: Rect, preset: Option<&Preset>, active: &str) -> bool {
    let key = preset.map_or(CUSTOM, |p| p.card.id());
    let name = tr(key);
    let selected = key == active;
    let id = ui.make_persistent_id(("ai_preset_card", key));
    let r = ui.interact(rect, id, Sense::click());
    if r.gained_focus() {
        r.scroll_to_me(None);
    }
    let badges = match preset {
        Some(p) if p.image.is_some() => &["aipreset.text", "aipreset.create", "aipreset.edit"][..],
        Some(_) => &["aipreset.text"][..],
        None => &["aipreset.address"][..],
    };
    let labels: Vec<_> = badges.iter().map(|k| tr(k)).collect();
    let info = format!("{} · {}", name, labels.join(" · "));
    r.widget_info(|| {
        egui::WidgetInfo::selected(
            egui::WidgetType::SelectableLabel,
            r.enabled(),
            selected,
            &info,
        )
    });
    if ui.is_rect_visible(rect) {
        let painter = ui.painter().with_clip_rect(ui.clip_rect().intersect(rect));
        let accent = crate::theme::link_color();
        let fill = if selected {
            Tokens::selected_row()
        } else if r.hovered() {
            Tokens::hovered_row()
        } else {
            Tokens::field()
        };
        let border = if selected || r.has_focus() {
            Stroke::new(2., accent)
        } else {
            Stroke::new(1., Tokens::border())
        };
        painter.rect_filled(rect, 7., fill);
        painter.rect_stroke(rect, 7., border, StrokeKind::Inside);
        let ink = if selected && crate::theme::theme() == crate::theme::Theme::HighContrast {
            crate::theme::on_highlight()
        } else {
            Tokens::text()
        };
        if r.has_focus() {
            painter.rect_stroke(
                rect.shrink(3.),
                4.,
                Stroke::new(1., ink),
                StrokeKind::Inside,
            );
        }
        let icon = Rect::from_min_size(rect.min + vec2(7., 5.), vec2(22., 22.));
        painter.rect_filled(icon, 6., Tokens::control_fill());
        painter.text(
            icon.center(),
            Align2::CENTER_CENTER,
            mark(key),
            FontId::proportional(12.),
            accent,
        );
        let title = name.split(['(', '（']).next().unwrap_or(&name).trim_end();
        let galley = egui::WidgetText::from(RichText::new(title).strong().size(12.5)).into_galley(
            ui,
            Some(egui::TextWrapMode::Truncate),
            (rect.width() - 42.).max(1.),
            egui::TextStyle::Body,
        );
        painter.galley(
            pos2(icon.right() + 5., icon.center().y - galley.size().y * 0.5),
            galley,
            ink,
        );
        let mut x = rect.left() + 7.;
        let width = ((rect.width() - 14. + 3.) / labels.len() as f32 - 3.).max(1.);
        for label in &labels {
            let galley = egui::WidgetText::from(RichText::new(label).size(10.5)).into_galley(
                ui,
                Some(egui::TextWrapMode::Truncate),
                (width - 8.).max(1.),
                egui::TextStyle::Small,
            );
            let badge =
                Rect::from_min_size(pos2(x, rect.top() + 30.), vec2(galley.size().x + 8., 17.));
            painter.rect_filled(badge, 5., Tokens::control_fill());
            painter.galley(badge.center() - galley.size() * 0.5, galley, Tokens::text());
            x = badge.right() + 3.;
        }
    }
    let tip = if let Some(p) = preset {
        let public = p.card.summary();
        let mut tip = format!("{info}\n{}", public.host());
        if !public.model().is_empty() {
            tip.push_str(" · ");
            tip.push_str(public.model());
        }
        tip
    } else {
        tr("ai.endpoint_tip")
    };
    r.on_hover_text(tip).clicked()
}

/// Custom focuses the existing editable address without replacing user data.
pub(super) fn show(app: &mut App, ui: &mut Ui) -> bool {
    ui.label(RichText::new(tr("aipreset.label")).strong());
    if !app.ai.key.is_empty() || !app.settings.ai.key.is_empty() {
        super::dim(ui, tr("aigen.provider_switch_tip"));
    }
    let items = presets();
    let active = current(&app.settings.ai);
    let width = ui.available_width().clamp(1., 660.);
    let cols = (((width + GAP) / (148. + GAP)) as usize).clamp(1, 4);
    let rows = (items.len() + 1).div_ceil(cols);
    let size = vec2((width + GAP) / cols as f32 - GAP, HEIGHT);
    let (_, area) = ui.allocate_space(vec2(width, rows as f32 * (HEIGHT + GAP) - GAP));
    let mut edit_address = false;
    for i in 0..=items.len() {
        let offset = vec2(
            (i % cols) as f32 * (size.x + GAP),
            (i / cols) as f32 * (size.y + GAP),
        );
        let rect = Rect::from_min_size(area.min + offset, size);
        let item = items.get(i);
        if draw(ui, rect, item, active) {
            if let Some(p) = item {
                if p.card.id() != active {
                    switch(app, p.provider, p.address, p.image);
                }
            } else {
                edit_address = true;
            }
        }
    }
    ui.add_space(GAP);
    edit_address
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ai::AiStatus, ai_image::ImageStatus};
    use egui::{Context, Event, Pos2};

    fn sample() -> App {
        let mut app = App::headless();
        app.settings.ai = AiPrefs::default();
        app.settings.ai_enabled = false;
        app.ai.key.clear();
        app
    }

    fn pick(app: &mut App, key: &str) {
        let p = presets()
            .iter()
            .find(|p| p.card.id() == key)
            .expect("preset");
        switch(app, p.provider, p.address, p.image);
    }

    #[test]
    fn switching_targets_only_the_shared_service_and_forgets_old_secrets() {
        let mut app = sample();
        let independent = app.settings.connections.clone();
        app.ai.key = "example-session".into();
        app.settings.ai.key = "example-remembered".into();
        app.settings.ai.remember_key = true;
        app.ai.models.push("old-model".into());
        app.ai_image.models.push("old-picture-model".into());
        app.ai.status = AiStatus::Listed(1);
        app.ai_image.status = ImageStatus::Listed(1);
        assert_eq!(presets().len(), PRESETS.len());
        for p in presets() {
            assert!(p.card.key_ref().is_empty());
            assert!(!p.card.summary().host().is_empty());
            assert_ne!(p.card.status(), crate::provider_card::CardStatus::Ready);
        }
        pick(&mut app, "aipreset.gemini");
        assert_eq!(
            app.settings.ai.image_model,
            ImageProvider::Gemini.default_model()
        );
        assert!(app.ai.key.is_empty() && app.settings.ai.key.is_empty());
        assert!(!app.settings.ai.remember_key);
        assert!(app.ai.models.is_empty() && app.ai_image.models.is_empty());
        assert_eq!(app.ai.status, AiStatus::Idle);
        assert_eq!(app.ai_image.status, ImageStatus::Idle);
        app.settings.ai.image_model = "my-gemini".into();
        pick(&mut app, "aipreset.ollama");
        assert!(!app.settings.ai.can_make_pictures());
        pick(&mut app, "aipreset.gemini");
        assert_eq!(app.settings.ai.image_model, "my-gemini");
        for (key, provider, address) in PRESETS {
            pick(&mut app, key);
            assert_eq!(current(&app.settings.ai), key);
            assert_eq!(app.settings.ai.provider, provider);
            let expected = if address.is_empty() {
                provider.default_endpoint()
            } else {
                address
            };
            assert_eq!(app.settings.ai.endpoint(), expected);
            assert_eq!(app.settings.ai.model(), provider.default_model());
        }
        app.ai_image_set_provider(ImageProvider::OpenAi);
        assert_eq!(current(&app.settings.ai), "aipreset.openai");
        app.settings.ai.endpoint = "https://service.example/v1".into();
        assert_eq!(current(&app.settings.ai), CUSTOM);
        assert_eq!(app.settings.connections, independent);
        assert!(app.ai.sent.is_empty() && app.ai_image.sent.is_empty());
    }

    #[test]
    fn a_bare_local_address_keeps_its_custom_image_support() {
        let mut prefs = AiPrefs {
            provider: Provider::OpenAiCompatible,
            ..Default::default()
        };
        for address in ["http://localhost:11434", "http://localhost:11434/v1"] {
            prefs.endpoint = address.into();
            assert!(matches!(
                prefs.image_support(),
                crate::ai::ImageSupport::Custom { .. }
            ));
            assert_eq!(current(&prefs), CUSTOM);
        }
        prefs.endpoint = "http://localhost:11434/v1/chat/completions/".into();
        assert_eq!(prefs.image_support(), crate::ai::ImageSupport::None);
        assert_eq!(current(&prefs), "aipreset.ollama");
    }

    #[test]
    fn cancel_restores_the_session_key_only_in_memory_with_the_original_endpoint() {
        let mut app = sample();
        app.ai.key = "session-before".into();
        let snapshot = crate::ui::options::OptionsSnapshot::take(&app);
        pick(&mut app, "aipreset.openrouter");
        app.ai.key = "session-after".into();
        app.ai.models.push("other-provider".into());
        snapshot.restore(&mut app);
        assert_eq!(current(&app.settings.ai), "aipreset.anthropic");
        assert!(app.ai.key == "session-before");
        assert!(app.ai.models.is_empty());
        let json = serde_json::to_string(&app.settings).expect("settings");
        assert!(!json.contains("session-before") && !json.contains("session-after"));
    }

    #[test]
    fn cancelling_a_switch_drops_pending_model_lookups_but_preserves_draw_jobs() {
        let mut app = sample();
        app.set_ai_enabled(true);
        let snapshot = crate::ui::options::OptionsSnapshot::take(&app);
        pick(&mut app, "aipreset.gemini");
        app.ai.key = "temporary-example".into();
        app.ai.fake = Some(|_| {
            Ok(crate::ai::HttpResponse {
                status: 503,
                retry_after: None,
                body: String::new(),
            })
        });
        app.ai_image.fake = app.ai.fake;
        app.ai.fake_wait = std::time::Duration::from_secs(600);
        app.ai_image.fake_wait = app.ai.fake_wait;
        app.ai_fetch_models();
        app.ai_image_fetch_models();
        assert!(app.ai.busy() && app.ai_image.busy());
        snapshot.restore(&mut app);
        assert!(!app.poll_ai() && !app.poll_ai_image());
        assert!(app.ai.models.is_empty() && app.ai_image.models.is_empty());
        assert_eq!(app.ai.status, AiStatus::Idle);
        assert_eq!(app.ai_image.status, ImageStatus::Idle);
        assert_eq!(app.ai.sent.len(), 1);
        assert_eq!(app.ai_image.sent.len(), 1);
        assert!(app.ai.key.is_empty());
        app.ai.key = "drawing-example".into();
        app.ai.request = "a blue box".into();
        app.ai_draw();
        assert!(app.ai.busy());
        app.ai_forget_service();
        assert!(app.ai.busy());
        assert_eq!(app.ai.status, AiStatus::Waiting);
        app.ai_cancel();
    }

    fn frame(ctx: &Context, app: &mut App, width: f32, events: Vec<Event>) -> (Vec<Rect>, bool) {
        let mut rects = vec![];
        let mut custom = false;
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(width, 950.));
        let input = egui::RawInput {
            screen_rect: Some(screen),
            events,
            ..Default::default()
        };
        let mut output = ctx.run_ui(input, |ui| {
            custom = show(app, ui);
            assert!(ui.min_rect().width() <= width + 1.);
            // end_pass swaps egui's widget maps. Read this frame's layout
            // here, especially when the panel width just changed.
            rects = presets()
                .iter()
                .map(|p| p.card.id())
                .chain([CUSTOM])
                .map(|key| {
                    let id = ui.make_persistent_id(("ai_preset_card", key));
                    let rect = ctx.read_response(id).expect("card").rect;
                    assert!(screen.expand(1.).contains_rect(rect), "{width}: {rect:?}");
                    rect
                })
                .collect();
        });
        output.textures_delta.clear();
        (rects, custom)
    }

    #[test]
    fn ui_pr410_shots() {
        let ctx = crate::theme::ui_context();
        let mut app = sample();
        for width in [180., 260., 340., 560.] {
            let (cards, _) = frame(&ctx, &mut app, width, vec![]);
            assert_eq!(cards.len(), PRESETS.len() + 1);
            assert_eq!(cards[0].top() == cards[1].top(), width >= 340.);
            assert!(cards.windows(2).all(|r| !r[0].intersects(r[1])));
        }
        let (cards, _) = frame(&ctx, &mut app, 340., vec![]);
        let gemini = presets()
            .iter()
            .position(|p| p.card.id() == "aipreset.gemini")
            .expect("Gemini");
        let click = |app: &mut App, at: Pos2| {
            let button = |pressed| Event::PointerButton {
                pos: at,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Default::default(),
            };
            frame(&ctx, app, 340., vec![Event::PointerMoved(at), button(true)]);
            frame(&ctx, app, 340., vec![button(false)]).1
        };
        assert!(!click(&mut app, cards[gemini].center()));
        assert_eq!(current(&app.settings.ai), "aipreset.gemini");
        app.settings.ai.model = "my-model".into();
        assert!(!click(&mut app, cards[gemini].center()));
        assert_eq!(app.settings.ai.model(), "my-model");
        assert!(click(&mut app, cards.last().expect("custom").center()));
        assert_eq!(current(&app.settings.ai), "aipreset.gemini");
        assert!(app.ai.sent.is_empty() && app.ai_image.sent.is_empty());
        app.settings.ai.model.clear();
        crate::batch_shot::render("410", 500., 655., |ui| {
            egui::Frame::new().inner_margin(12).show(ui, |ui| {
                ui.heading(tr("aipreset.shared"));
                super::super::connection(&mut app, ui);
            });
        });
    }
}
