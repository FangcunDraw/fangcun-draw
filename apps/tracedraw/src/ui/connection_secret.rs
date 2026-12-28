//! E72. Session keys are never copied into the saved connection settings.
use super::{notice, tr, BannerVariant, Channel, Id, Tokens, Ui};
use crate::assistant::secret_field::{KeyShape, SecretField};
use egui::{Event, TextEdit};

#[derive(Default, Clone, Copy)]
struct View {
    visible: bool,
    warning: Option<&'static str>,
    last_frame: u64,
}

fn action(ui: &mut Ui, id: Id, key: &str, selected: bool) -> bool {
    let (_, rect) = ui.allocate_space(egui::Vec2::splat(28.0));
    let r = ui.interact(rect, id, egui::Sense::click());
    let visuals = ui.style().interact_selectable(&r, selected);
    ui.painter().rect_filled(rect, 5.0, visuals.weak_bg_fill);
    let label = tr(key);
    r.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, r.enabled(), &label));
    let icon = if selected { "conn.key_show" } else { key };
    crate::ui::btn_icons::draw(ui.painter(), rect.shrink(6.0), icon, visuals.text_color());
    if selected {
        ui.painter().line_segment(
            [rect.shrink(6.0).left_top(), rect.shrink(6.0).right_bottom()],
            egui::Stroke::new(1.5, visuals.text_color()),
        );
    }
    r.on_hover_text(label).clicked()
}

pub(super) fn show(ui: &mut Ui, channel: Channel, value: &mut String) -> bool {
    let id = Id::new(("conn.session_secret", channel));
    let frame = ui.ctx().cumulative_frame_nr();
    let mut view = ui.data(|d| d.get_temp::<View>(id)).unwrap_or_default();
    let mut field = SecretField::new();
    if !value.is_empty() {
        let _ = field.set_value(value);
    }
    // Closing and reopening the manager always hides both keys.
    field.set_visible(view.visible && frame <= view.last_frame.saturating_add(1));
    let mut edited = value.clone();
    let mut pasted = None;
    let focused = ui.memory(|m| m.has_focus(id));
    if focused && ui.is_enabled() {
        // A single-line TextEdit would turn pasted newlines into spaces.
        ui.input_mut(|input| {
            input.events.retain(|event| {
                if let Event::Paste(text) = event {
                    pasted = Some(text.clone());
                    false
                } else {
                    true
                }
            });
        });
    }
    let label = ui.label(
        egui::RichText::new(tr("conn.key_session"))
            .size(11.0)
            .color(Tokens::text_dim()),
    );
    // Keep clipboard copying and accessibility events masked even in reveal mode.
    let mut layout = |ui: &Ui, buffer: &dyn egui::TextBuffer, _: f32| {
        let text = if buffer.as_str().is_empty() {
            String::new()
        } else {
            field.masked_text()
        };
        ui.painter().layout_no_wrap(
            text,
            egui::TextStyle::Body.resolve(ui.style()),
            Tokens::text(),
        )
    };
    let mut input = TextEdit::singleline(&mut edited)
        .id(id)
        .password(true)
        .hint_text(tr("conn.key_session_hint"))
        .desired_width(f32::INFINITY);
    // Editing needs a one-to-one cursor mapping. Otherwise use the fixed mask.
    if !focused {
        input = input.layouter(&mut layout);
    }
    let response = ui.add(input).labelled_by(label.id);
    let mut clear = false;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        let toggle = if field.is_visible() {
            "conn.key_hide"
        } else {
            "conn.key_show"
        };
        if action(ui, id.with("show"), toggle, field.is_visible()) {
            field.toggle_visible();
        }
        if action(ui, id.with("paste"), "conn.key_paste", false) {
            pasted = crate::clipboard::system_text();
            if pasted.is_none() {
                response.request_focus();
                view.warning = Some("conn.key_use_paste");
            }
        }
        clear = action(ui, id.with("clear"), "conn.key_clear", false);
    });
    let mut changed = false;
    if clear || pasted.is_some() || response.changed() {
        let result = if clear || (pasted.is_none() && edited.is_empty()) {
            field.clear();
            edited.clear();
            Ok(())
        } else if let Some(text) = &pasted {
            edited = text.trim().to_owned();
            field.paste(text)
        } else {
            field.set_value(&edited)
        };
        if edited.is_empty() || pasted.is_some() || result.is_err() {
            // A cleared or replaced key must not resurface with Undo.
            TextEdit::store_state(ui.ctx(), id, Default::default());
        }
        view.warning = result.err().map(|_| "conn.key_invalid");
        if view.warning.is_none() && edited.trim() != value.as_str() {
            *value = edited.trim().to_owned();
            changed = true;
        }
    }
    // Never give plaintext to the TextEdit galley: AccessKit mirrors its
    // glyphs even for a password widget. Only this preview paints the value.
    if let Some(secret) = field.revealed() {
        egui::ScrollArea::vertical()
            .id_salt(id.with("preview"))
            .max_height(74.0)
            .min_scrolled_height(1.0)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                let width = ui.available_width().max(1.0);
                let line = ui.painter().layout(
                    secret.to_owned(),
                    egui::FontId::monospace(12.0),
                    Tokens::text(),
                    width,
                );
                let (_, rect) = ui.allocate_space(egui::vec2(width, line.size().y));
                ui.painter().galley(rect.min, line, Tokens::text());
            });
    }
    view.visible = field.is_visible();
    view.last_frame = frame;
    ui.data_mut(|d| d.insert_temp(id, view));
    ui.label(
        egui::RichText::new(tr("conn.key_local"))
            .size(11.0)
            .color(Tokens::text_dim()),
    );
    if let Some(key) = view.warning {
        notice(ui, &tr(key), BannerVariant::Error);
    } else if field.has_value() {
        let (key, ink) = match field.shape_hint() {
            KeyShape::LooksLikeKey => ("conn.key_likely", Tokens::info()),
            KeyShape::TooShort => ("conn.key_short", Tokens::warning()),
            _ => ("conn.key_unknown", Tokens::warning()),
        };
        ui.label(egui::RichText::new(tr(key)).size(11.0).color(ink));
    }
    ui.add_space(5.0);
    changed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ui_pr329_shots() {
        let mut sample = "sk-fictitious-session".to_owned();
        if std::env::var_os("FANGCUN_SHOTS").is_some() {
            crate::batch_shot::render("329", 300., 180., |ui| {
                super::super::card().show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(egui::RichText::new(tr("conn.text")).strong());
                    show(ui, Channel::Text, &mut sample);
                });
            });
        }
        let id = Id::new(("conn.session_secret", Channel::Text));
        for width in [128., 180., 320.] {
            let ctx = crate::theme::ui_context();
            ctx.enable_accesskit();
            let frame = |value: &mut String, events: Vec<Event>| {
                let mut changed = false;
                let mut out = ctx.run_ui(
                    egui::RawInput {
                        screen_rect: Some(egui::Rect::from_min_size(
                            egui::Pos2::ZERO,
                            egui::vec2(width, 330.),
                        )),
                        events,
                        ..Default::default()
                    },
                    |ui| {
                        changed |= show(ui, Channel::Text, value);
                        assert!(ui.min_rect().right() <= width + 1.);
                    },
                );
                out.textures_delta.clear();
                let tree = out.platform_output.accesskit_update.as_ref().unwrap();
                assert!(tree.nodes.iter().all(|(_, node)| {
                    !node.value().unwrap_or_default().contains("sk-fictitious")
                        && !node.label().unwrap_or_default().contains("sk-fictitious")
                }));
                let visible = out.shapes.iter().any(|s| matches!(&s.shape, egui::Shape::Text(t) if t.galley.text().contains("sk-fictitious")));
                (changed, visible)
            };
            let mut value = String::new();
            frame(&mut value, vec![]);
            ctx.memory_mut(|m| m.request_focus(id));
            assert_eq!(
                frame(&mut value, vec![Event::Text(sample.clone())]),
                (true, false)
            );
            assert_eq!(value, sample);
            assert_eq!(
                frame(&mut value, vec![Event::Paste("x\ny".into())]),
                (false, false)
            );
            assert_eq!(value, sample);
            let click = |value: &mut String, button: &str| {
                let pos = ctx.read_response(id.with(button)).unwrap().rect.center();
                let mut changed = false;
                for pressed in [true, false] {
                    changed |= frame(
                        value,
                        vec![
                            Event::PointerMoved(pos),
                            Event::PointerButton {
                                pos,
                                button: egui::PointerButton::Primary,
                                pressed,
                                modifiers: egui::Modifiers::NONE,
                            },
                        ],
                    )
                    .0;
                }
                changed
            };
            assert!(!click(&mut value, "show"));
            assert_eq!(frame(&mut value, vec![]), (false, true));
            assert!(!click(&mut value, "show"));
            assert_eq!(frame(&mut value, vec![]), (false, false));
            assert_eq!(value, sample);
            assert!(click(&mut value, "clear"));
            assert!(value.is_empty());
            ctx.memory_mut(|m| m.request_focus(id));
            assert_eq!(
                frame(&mut value, vec![Event::Paste(format!(" {sample} "))]),
                (true, false)
            );
            assert_eq!(value, sample);
        }
    }
}
