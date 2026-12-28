use super::{tr, App, Mode, RichTip, Ui, PALETTES, STYLES, VECTOR_STYLES};
use crate::ui::btn_icons::Ib;

pub(super) fn preview(app: &mut App, ui: &mut Ui, mode: Mode) {
    let vector = mode == Mode::Vector;
    let state = &mut app.ai_image;
    let style = if vector {
        state.vector_style.and_then(|i| VECTOR_STYLES.get(i))
    } else {
        state.style.and_then(|i| STYLES.get(i))
    };
    let palette = state.palette.and_then(|i| PALETTES.get(i));
    if style.is_none() && palette.is_none() {
        return;
    }
    ui.horizontal_wrapped(|ui| {
        if let Some((key, _)) = style {
            if ui
                .add(Ib::with_text("aigen.discard", tr(key)).small())
                .rich_tip(tr("docker.remove"))
                .clicked()
            {
                if vector {
                    state.vector_style = None;
                } else {
                    state.style = None;
                }
            }
        }
        if let Some((key, _, _)) = palette {
            if ui
                .add(Ib::with_text("aigen.discard", tr(key)).small())
                .rich_tip(tr("docker.remove"))
                .clicked()
            {
                state.palette = None;
            }
        }
    });
    let full = app.panel_prompt(mode);
    let summary = full.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut short: String = summary.chars().take(140).collect();
    if short.len() < summary.len() {
        short.push('…');
    }
    ui.add(egui::Label::new(egui::RichText::new(short).small()).wrap())
        .on_hover_text(full);
}

#[test]
fn preview_uses_the_actual_request_and_wraps() {
    let mut app = App::headless();
    app.ai_image.prompt = "  poster  ".into();
    app.ai_image.remix_prompt = "photo".into();
    app.ai_image.style = Some(0);
    app.ai_image.palette = Some(0);
    app.ai_image.negative_prompt.text = "blur".into();
    for (mode, words) in [(Mode::Create, "poster"), (Mode::Remix, "photo")] {
        let mut expected = crate::ai_image::compose_prompt(words, Some(0), Some(0), false);
        expected.push_str("\n\nAvoid: blur");
        assert_eq!(app.panel_prompt(mode), expected);
        let ctx = crate::theme::ui_context();
        for width in [180.0, 240.0, 340.0] {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(width, 600.0),
                )),
                ..Default::default()
            };
            let mut out = ctx.run_ui(input, |ui| {
                preview(&mut app, ui, mode);
                assert!(ui.min_rect().width() <= width + 0.5);
            });
            out.textures_delta.clear();
        }
    }
}

#[test]
fn vector_preview_uses_the_selected_engine() {
    let mut app = App::headless();
    app.ai_image.prompt = "  poster  ".into();
    app.ai_image.style = Some(1);
    app.ai_image.vector_style = Some(2);
    app.ai_image.palette = Some(3);
    app.ai_image.vector_engine = super::VectorEngine::Trace;
    let base = crate::ai_image::compose_prompt("poster", None, Some(3), true);
    let style = VECTOR_STYLES[2].1;
    assert_eq!(
        app.panel_prompt(Mode::Vector),
        format!(
            "{base}

Style: {style}"
        )
    );
    app.ai_image.vector_engine = super::VectorEngine::Svg;
    let colours = PALETTES[3].1;
    assert!(app.panel_prompt(Mode::Vector).starts_with(&format!(
        "Draw: poster
Style: {style}
Colours: {colours}
Aspect ratio: "
    )));
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{vec2, Context, Event, Pos2, Rect};
    fn frame(ctx: &Context, app: &mut App, width: f32, events: Vec<Event>) -> egui::FullOutput {
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(width, 960.))),
            events,
            ..Default::default()
        };
        let mut out = ctx.run_ui(input, |ui| {
            preview(app, ui, Mode::Create);
            assert!(ui.min_rect().right() <= width + 0.5, "{:?}", ui.min_rect());
        });
        out.textures_delta.clear();
        out
    }

    fn click(ctx: &Context, app: &mut App, label: &str) {
        frame(ctx, app, 180., vec![]);
        let out = frame(ctx, app, 180., vec![]);
        let tree = out.platform_output.accesskit_update.unwrap();
        let bounds = tree
            .nodes
            .iter()
            .find_map(|(_, n)| (n.label() == Some(label)).then(|| n.bounds()).flatten())
            .unwrap_or_else(|| panic!("missing button {label}"));
        let pos = Pos2::new(
            (bounds.x0 + bounds.x1) as f32 / 2.,
            (bounds.y0 + bounds.y1) as f32 / 2.,
        );
        frame(ctx, app, 180., vec![Event::PointerMoved(pos)]);
        for pressed in [true, false] {
            frame(
                ctx,
                app,
                180.,
                vec![Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                }],
            );
        }
    }

    #[test]
    fn remove_each_choice_without_editing_the_prompt() {
        crate::i18n::with_thread_language("en", || {
            let mut app = App::headless();
            let ctx = crate::theme::ui_context();
            ctx.enable_accesskit();
            app.ai_image.prompt = "poster".into();
            app.ai_image.style = Some(1);
            app.ai_image.palette = Some(2);
            click(&ctx, &mut app, &tr(STYLES[1].0));
            assert_eq!(app.ai_image.style, None);
            assert_eq!(app.ai_image.palette, Some(2));
            click(&ctx, &mut app, &tr(PALETTES[2].0));
            assert_eq!(app.ai_image.palette, None);
            assert_eq!(app.ai_image.prompt, "poster");
            assert_eq!(app.panel_prompt(Mode::Create), "poster");
        });
    }
}
