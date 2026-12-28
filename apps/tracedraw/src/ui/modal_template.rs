//! Shared, keyboard-safe modal chrome for destructive confirmations and names.
use crate::dialog_model::{
    DialogButton as Button, DialogModel, MAX_INPUT_CHARS, MAX_VISIBLE_BODY_LINES, TextInputSpec,
};
use crate::i18n::tr;
use crate::theme::Tokens;
use crate::ui::btn_icons::{B, Ib, draw_b};
use crate::ui::tips::{self, RichTip};
use egui::{Context, Id, Key, Modifiers, RichText, Ui};

const RETURN_FOCUS: &str = "modal_template_return_focus";
const RESUME_FOCUS: &str = "modal_template_resume_focus";

/// egui restricts interaction using the previous pass's modal layer.
/// Registering the invoker in the first pass after dismissal therefore
/// clears its focus. Restore it once after registration, including when a
/// new dialog opens immediately. Never override a different focus target.
fn resume_invoker(ctx: &Context) {
    let Some(id) = ctx.data_mut(|data| {
        data.remove_temp::<Option<Id>>(Id::new(RESUME_FOCUS))
            .flatten()
    }) else {
        return;
    };
    let Some(widget) = ctx.viewport(|v| v.this_pass.widgets.get(id).copied()) else {
        return;
    };
    if !widget.enabled || !widget.sense.is_focusable() || ctx.input(|i| i.pointer.any_pressed()) {
        return;
    }
    ctx.memory_mut(|memory| {
        if memory.focused().is_none()
            && memory.had_focus_last_frame(id)
            && !memory.allows_interaction(widget.layer_id)
        {
            memory.request_focus(id);
        }
    });
}

/// The global Escape handler also comes here, even when the popup has
/// already been removed from App. Keep only the invoker ID, never input.
pub(super) fn restore_focus(ctx: &Context) {
    let Some(previous) = ctx.data_mut(|data| data.remove_temp::<Option<Id>>(Id::new(RETURN_FOCUS)))
    else {
        resume_invoker(ctx);
        return;
    };
    ctx.memory_mut(|memory| {
        if let Some(id) = previous {
            memory.request_focus(id);
        } else if let Some(id) = memory.focused() {
            memory.surrender_focus(id);
        }
    });
}

/// The close prompt has three actions. A held Enter must not select Save
/// while a new drawing's prompt is appearing.
pub(super) fn unsaved(
    ctx: &Context,
    prompt: &crate::unsaved_changes_guard::Prompt,
) -> Option<crate::unsaved_changes_guard::Choice> {
    use crate::unsaved_changes_guard::{Choice, PromptKey};
    resume_invoker(ctx);
    let focused = ctx.memory(|m| m.focused());
    let opening = ctx.data_mut(|data| {
        let id = Id::new(RETURN_FOCUS);
        if data.get_temp::<Option<Id>>(id).is_some() {
            return false;
        }
        data.insert_temp(id, focused);
        true
    });
    let (escape, enter, tab) = ctx.input_mut(|i| {
        let escape = i.consume_key(Modifiers::NONE, Key::Escape);
        let ime = i.events.iter().any(|e| matches!(e, egui::Event::Ime(_)));
        let enter = i.consume_key(Modifiers::NONE, Key::Enter) && !ime;
        let tab = if i.consume_key(Modifiers::SHIFT, Key::Tab) {
            Some(true)
        } else if i.consume_key(Modifiers::NONE, Key::Tab) {
            Some(false)
        } else {
            None
        };
        (escape, enter, tab)
    });
    if tab.is_some() {
        ctx.memory_mut(|m| m.move_focus(egui::FocusDirection::None));
    }
    let mut controls = Vec::with_capacity(3);
    let mut clicked = None;
    let modal = egui::Modal::new(Id::new("unsaved_changes_guard"))
        .backdrop_color(egui::Color32::from_black_alpha(100))
        .frame(
            egui::Frame::new()
                .inner_margin(12.)
                .corner_radius(8.)
                .fill(Tokens::panel())
                .stroke(egui::Stroke::new(1., Tokens::border())),
        )
        .show(ctx, |ui| {
            let screen = ui.ctx().content_rect();
            ui.set_width((screen.width() - 44.).clamp(88., 380.));
            egui::ScrollArea::vertical()
                .max_height((screen.height() - 154.).clamp(36., 150.))
                .show(ui, |ui| {
                    ui.add(egui::Label::new(RichText::new(prompt.detail()).strong()).wrap());
                });
            ui.add_space(8.);
            ui.horizontal_wrapped(|ui| {
                for &choice in prompt.choices() {
                    let icon = match choice {
                        Choice::Save => "preset.save",
                        Choice::Discard => "pixel.delete",
                        Choice::Cancel => "pixel.cancel",
                    };
                    let key = choice.label_key();
                    let response = ui.add(Ib::with_text(icon, tr(key)).small())
                        .rich_tip(tips::keyed(key));
                    controls.push((choice, response.id));
                    if response.clicked() {
                        clicked = Some(choice);
                    }
                }
            });
        });
    let current = controls.iter().find(|(_, id)| Some(*id) == focused).map(|(c, _)| *c);
    let action = if escape || modal.backdrop_response.clicked() {
        Some(prompt.escape_choice())
    } else if enter && !opening {
        prompt.key_choice(PromptKey::Enter, current.unwrap_or(prompt.initial_focus()))
    } else {
        clicked
    };
    if action.is_some() {
        restore_focus(ctx);
    } else {
        let target = match (opening, current, tab) {
            (true, _, _) | (_, None, _) => Some(prompt.initial_focus()),
            (_, Some(c), Some(true)) => Some(prompt.focus_prev(c)),
            (_, Some(c), Some(false)) => Some(prompt.focus_next(c)),
            _ => None,
        };
        if let Some((_, id)) = controls.iter().find(|(c, _)| Some(*c) == target) {
            ctx.memory_mut(|m| m.request_focus(*id));
        }
    }
    action
}

pub(super) fn danger(ctx: &Context, title: &str, body: &str, action: &str) -> Option<bool> {
    let model = DialogModel::destructive_confirm(title, body);
    show(ctx, &model, None, action).map(Button::is_primary)
}

pub(super) fn reset_palette(ctx: &Context) -> Option<bool> {
    let model =
        DialogModel::destructive_confirm(&tr("palette.reset"), &tr("palette.reset_question"));
    show(ctx, &model, None, "dialog.reset").map(Button::is_primary)
}

pub(super) fn rename_guide(ctx: &Context, name: &mut String) -> Option<bool> {
    // An empty name deliberately clears the existing label.
    let spec = TextInputSpec::new(&tr("dialog.object_name"), name, MAX_INPUT_CHARS, true);
    let model = DialogModel::text_input(&tr("guides.rename_title"), &tr("modal.guide_hint"), spec);
    show(ctx, &model, Some(name), "dialog.ok").map(Button::is_primary)
}

struct Controls {
    input: Option<Id>,
    primary: Id,
    secondary: Id,
    valid: bool,
    clicked: Option<Button>,
}

impl Controls {
    fn enter(&self, model: &DialogModel, focused: Option<Id>) -> Option<Button> {
        let primary =
            focused == Some(self.primary) || (self.input.is_some() && self.input == focused);
        let role = if primary {
            Button::Primary
        } else {
            model.initial_focus()
        };
        (self.valid || !primary).then(|| model.enter_result(role))
    }

    fn next(&self, focused: Option<Id>, backward: bool) -> Id {
        let order = [
            self.input,
            self.valid.then_some(self.primary),
            Some(self.secondary),
        ];
        let ids: Vec<_> = order.into_iter().flatten().collect();
        let current = ids
            .iter()
            .position(|id| Some(*id) == focused)
            .unwrap_or_default();
        let next = if backward {
            current + ids.len() - 1
        } else {
            current + 1
        };
        ids.get(next % ids.len()).copied().unwrap_or(self.secondary)
    }
}

fn contents(ui: &mut Ui, model: &DialogModel, input: Option<&mut String>, action: &str) -> Controls {
    let danger = model.is_danger(Button::Primary);
    let screen = ui.ctx().content_rect();
    let width = (screen.width() - 44.).clamp(88., 380.);
    ui.set_width(width);
    ui.spacing_mut().item_spacing.y = 6.;
    let mut clicked = None;
    ui.horizontal(|ui| {
        let (rect, _) = ui.allocate_exact_size(egui::vec2(20., 20.), egui::Sense::hover());
        if danger {
            ui.painter()
                .circle_filled(rect.center(), 10., ui.visuals().error_fg_color);
            ui.painter().text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                "!",
                egui::FontId::proportional(15.),
                Tokens::panel(),
            );
        } else {
            draw_b(ui.painter(), rect, B::Rename, crate::theme::link_color());
        }
        let available = (ui.available_width() - 36.).max(1.);
        ui.add_sized(
            [available, 23.],
            egui::Label::new(
                RichText::new(model.title())
                    .size(14.)
                    .strong()
                    .color(Tokens::text()),
            )
            .truncate(),
        )
        .on_hover_text(model.title());
        if ui
            .add(Ib::with_text("pixel.cancel", "").small().frame(false))
            .rich_tip(tips::keyed("dialog.cancel"))
            .clicked()
        {
            clicked = Some(model.escape_result());
        }
    });
    ui.separator();
    let mut field = None;
    let mut valid = true;
    let line_height = ui.text_style_height(&egui::TextStyle::Body);
    let visible = model.body_scroll(MAX_VISIBLE_BODY_LINES).visible_lines() as f32;
    let reserved = if width < 170. { 158. } else { 130. };
    egui::ScrollArea::vertical()
        .id_salt("message")
        .max_height((screen.height() - reserved).clamp(line_height, line_height * visible))
        .min_scrolled_height(0.)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.add(egui::Label::new(model.body()).wrap());
            if let (Some(spec), Some(value)) = (model.input(), input) {
                let label = ui.label(spec.label());
                let response = ui
                    .add(egui::TextEdit::singleline(value).desired_width(ui.available_width()))
                    .labelled_by(label.id)
                    .rich_tip(tips::pair("dialog.object_name", "modal.guide_hint"));
                field = Some(response.id);
                valid = model.validate_input(value).is_ok();
                if !valid {
                    ui.colored_label(ui.visuals().error_fg_color, tr("modal.invalid_name"));
                }
            }
        });
    ui.separator();
    let (primary, secondary) = ui
        .horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 5.;
            let (icon, title, hint) = if action == "menu.edit.delete" {
                ("menu.edit.delete", action, "danger.delete_tip")
            } else if action == "dialog.replace" {
                ("dialog.replace", action, "dialog.replace_incomplete_cdr")
            } else if danger {
                ("docker.reset_panel", "dialog.reset", "palette.reset_desc")
            } else {
                ("docker.apply", "dialog.ok", "dialog.ok_desc")
            };
            let ink = if danger {
                ui.visuals().error_fg_color
            } else {
                crate::theme::link_color()
            };
            let action = ui
                .add_enabled(
                    valid,
                    Ib::with_text(icon, RichText::new(tr(title)).strong().color(ink)).small(),
                )
                .rich_tip_always(tips::pair(
                    title,
                    if valid { hint } else { "modal.invalid_name" },
                ));
            if action.clicked() {
                clicked = Some(Button::Primary);
            }
            let cancel = ui
                .add(Ib::with_text("pixel.cancel", tr("dialog.cancel")).small())
                .rich_tip(tips::keyed("dialog.cancel"));
            if cancel.clicked() {
                clicked = Some(Button::Secondary);
            }
            (action.id, cancel.id)
        })
        .inner;
    Controls {
        input: field,
        primary,
        secondary,
        valid,
        clicked,
    }
}

fn show(ctx: &Context, model: &DialogModel, input: Option<&mut String>, action: &str) -> Option<Button> {
    resume_invoker(ctx);
    let focused = ctx.memory(|memory| memory.focused());
    let opening = ctx.data_mut(|data| {
        let id = Id::new(RETURN_FOCUS);
        if data.get_temp::<Option<Id>>(id).is_some() {
            false
        } else {
            data.insert_temp(id, focused);
            true
        }
    });
    let (escape, enter, tab) = ctx.input_mut(|i| {
        let escape = i.consume_key(Modifiers::NONE, Key::Escape);
        let enter = !i
            .events
            .iter()
            .any(|event| matches!(event, egui::Event::Ime(_)))
            && i.consume_key(Modifiers::NONE, Key::Enter);
        let tab = if i.consume_key(Modifiers::SHIFT, Key::Tab) {
            Some(true)
        } else if i.consume_key(Modifiers::NONE, Key::Tab) {
            Some(false)
        } else {
            None
        };
        (escape, enter, tab)
    });
    if tab.is_some() {
        ctx.memory_mut(|memory| memory.move_focus(egui::FocusDirection::None));
    }
    let modal = egui::Modal::new(Id::new(("modal_template", model.kind().id())))
        .backdrop_color(egui::Color32::from_black_alpha(100))
        .frame(
            egui::Frame::new()
                .inner_margin(12.)
                .corner_radius(8.)
                .fill(Tokens::panel())
                .stroke(egui::Stroke::new(1., Tokens::border())),
        )
        .show(ctx, |ui| contents(ui, model, input, action));
    let controls = modal.inner;
    let action = if escape {
        Some(model.escape_result())
    } else if modal.backdrop_response.clicked() {
        model.mask_click_result()
    } else if enter && !opening {
        controls.enter(model, focused)
    } else {
        controls.clicked
    };
    if action.is_some() {
        restore_focus(ctx);
        if let Some(id) = ctx.memory(|memory| memory.focused()) {
            ctx.data_mut(|data| data.insert_temp(Id::new(RESUME_FOCUS), Some(id)));
            ctx.request_repaint();
        }
    } else {
        let target = if opening || modal.backdrop_response.clicked() {
            Some(controls.secondary)
        } else if let Some(backward) = tab {
            Some(controls.next(focused, backward))
        } else if ctx.memory(|memory| memory.focused()).is_none() {
            Some(controls.secondary)
        } else {
            None
        };
        if let Some(target) = target {
            ctx.memory_mut(|memory| memory.request_focus(target));
            if Some(target) == controls.input {
                if let Some(response) = ctx.read_response(target) {
                    response.scroll_to_me(None);
                }
            }
        }
    }
    action
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::App;
    use crate::ui::dialogs::{self, Dialog};
    use egui::{Event, Pos2};
    use tracedraw_core::{Color, Command, document::Guide};

    fn frame(ctx: &Context, app: &mut App, events: Vec<Event>) {
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                Pos2::ZERO,
                egui::vec2(390., 300.),
            )),
            events,
            ..Default::default()
        };
        let mut out = ctx.run_ui(input, |ui| {
            // A real focusable invoker stays underneath the modal.
            let _ = ui.interact(ui.max_rect(), Id::new("invoker"), egui::Sense::click());
            dialogs::show(app, ui.ctx());
        });
        out.textures_delta.clear();
    }

    fn key(key: Key) -> Vec<Event> {
        vec![Event::Key {
            key,
            pressed: true,
            physical_key: None,
            modifiers: Modifiers::NONE,
            repeat: false,
        }]
    }

    fn open(ctx: &Context, app: &mut App, dialog: Dialog) {
        ctx.memory_mut(|memory| memory.request_focus(Id::new("invoker")));
        app.dialog = dialog;
        for _ in 0..3 {
            frame(ctx, app, vec![]);
        }
        let focus = ctx.memory(|memory| memory.focused());
        assert!(focus.is_some() && focus != Some(Id::new("invoker")));
    }

    #[test]
    fn close_prompt_enter_defaults_to_cancel_and_escape_stops_quitting() {
        let mut app = App::headless();
        app.engine.mark_unsaved();
        let ctx = crate::theme::ui_context();
        app.request_exit();
        for _ in 0..3 {
            frame(&ctx, &mut app, vec![]);
        }
        frame(&ctx, &mut app, key(Key::Enter));
        assert!(app.engine.is_dirty() && app.has_document());
        assert!(!app.quit_now && !app.closing_all && !app.quit_after_closing);
        assert!(matches!(app.dialog, Dialog::None));
        app.request_exit();
        frame(&ctx, &mut app, vec![]);
        let input = egui::RawInput { events: key(Key::Escape), ..Default::default() };
        let mut out = ctx.run_ui(input, |ui| {
            app.keyboard(ui.ctx());
            dialogs::show(&mut app, ui.ctx());
        });
        out.textures_delta.clear();
        assert!(app.engine.is_dirty() && !app.quit_now && !app.quit_after_closing);
        assert!(app.pending_close.is_none() && !app.closing_all);
    }

    #[test]
    fn close_prompt_tab_twice_then_enter_explicitly_discards() {
        let mut app = App::headless();
        app.engine.mark_unsaved();
        let ctx = crate::theme::ui_context();
        app.close_document();
        for _ in 0..3 {
            frame(&ctx, &mut app, vec![]);
        }
        frame(&ctx, &mut app, key(Key::Tab));
        frame(&ctx, &mut app, key(Key::Tab));
        frame(&ctx, &mut app, key(Key::Enter));
        assert!(!app.has_document() && !app.quit_now);
        assert!(app.pending_close.is_none());
    }

    fn mask_click(ctx: &Context, app: &mut App) {
        let pos = Pos2::new(3., 3.);
        for pressed in [true, false] {
            frame(
                ctx,
                app,
                vec![
                    Event::PointerMoved(pos),
                    Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: Modifiers::NONE,
                    },
                ],
            );
        }
    }

    #[test]
    fn modal_palette_needs_explicit_confirmation_and_restores_focus() {
        let ctx = crate::theme::ui_context();
        let mut app = App::headless();
        app.run(Command::SetDocumentPalette {
            colors: vec![Color::BLACK],
        });
        open(&ctx, &mut app, Dialog::ConfirmResetPalette);
        mask_click(&ctx, &mut app);
        assert!(matches!(app.dialog, Dialog::ConfirmResetPalette));
        frame(&ctx, &mut app, key(Key::Enter));
        assert!(matches!(app.dialog, Dialog::None));
        assert_eq!(app.doc().palette, vec![Color::BLACK]);
        assert!(ctx.memory(|memory| memory.has_focus(Id::new("invoker"))));

        open(&ctx, &mut app, Dialog::ConfirmResetPalette);
        frame(&ctx, &mut app, key(Key::Tab));
        frame(&ctx, &mut app, key(Key::Enter));
        assert!(matches!(app.dialog, Dialog::None));
        assert!(app.doc().palette.is_empty());
        app.undo();
        assert_eq!(app.doc().palette, vec![Color::BLACK]);
    }

    #[test]
    fn modal_guide_edit_escape_mask_and_enter_share_the_existing_undo_path() {
        let ctx = crate::theme::ui_context();
        let mut app = App::headless();
        app.add_guide(Guide::vertical(30.));
        let rename = || Dialog::RenameGuide {
            index: 0,
            name: String::new(),
        };
        open(&ctx, &mut app, rename());
        mask_click(&ctx, &mut app);
        assert!(matches!(app.dialog, Dialog::None));
        assert!(ctx.memory(|memory| memory.has_focus(Id::new("invoker"))));

        open(&ctx, &mut app, rename());
        frame(&ctx, &mut app, key(Key::Tab));
        frame(&ctx, &mut app, vec![Event::Text("Draft".into())]);
        frame(&ctx, &mut app, key(Key::Escape));
        assert!(matches!(app.dialog, Dialog::None));
        assert!(ctx.memory(|memory| memory.has_focus(Id::new("invoker"))));
        // Focus must survive the first normal frame after the modal goes away.
        frame(&ctx, &mut app, vec![]);
        assert!(ctx.memory(|memory| memory.has_focus(Id::new("invoker"))));
        assert_eq!(app.page_guides()[0].name, None);

        open(&ctx, &mut app, rename());
        frame(&ctx, &mut app, key(Key::Tab));
        frame(&ctx, &mut app, vec![Event::Text(" Fold ".into())]);
        frame(&ctx, &mut app, key(Key::Enter));
        assert!(matches!(app.dialog, Dialog::None));
        assert_eq!(app.page_guides()[0].name.as_deref(), Some("Fold"));
        app.undo();
        assert_eq!(app.page_guides()[0].name, None);

        open(&ctx, &mut app, rename());
        // Simulate the application's global Escape route before dialogs::show.
        app.dialog = Dialog::None;
        frame(&ctx, &mut app, vec![]);
        assert!(ctx.memory(|memory| memory.has_focus(Id::new("invoker"))));
    }

    #[test]
    fn ui_pr379_shots() {
        for language in ["en", "zh-CN"] {
            crate::i18n::with_thread_language(language, || {
                for width in [180., 260., 340.] {
                    for danger in [false, true] {
                        let ctx = crate::theme::ui_context();
                        let mut name = String::new();
                        let mut labels = Vec::new();
                        for _ in 0..3 {
                            let mut out = ctx.run_ui(
                                egui::RawInput {
                                    screen_rect: Some(egui::Rect::from_min_size(
                                        Pos2::ZERO,
                                        egui::vec2(width, 236.),
                                    )),
                                    ..Default::default()
                                },
                                |ui| {
                                    let result = if danger {
                                        reset_palette(ui.ctx())
                                    } else {
                                        rename_guide(ui.ctx(), &mut name)
                                    };
                                    assert!(result.is_none());
                                },
                            );
                            out.textures_delta.clear();
                            labels.clear();
                            for s in out.shapes {
                                if let egui::Shape::Text(text) = s.shape {
                                    labels.push((
                                        text.galley.text().to_owned(),
                                        text.visual_bounding_rect(),
                                    ));
                                }
                            }
                        }
                        let key = if danger { "dialog.reset" } else { "dialog.ok" };
                        let at = |key: &str| {
                            labels
                                .iter()
                                .find(|(text, _)| *text == tr(key))
                                .unwrap_or_else(|| panic!("missing {key} in {labels:?}"))
                                .1
                        };
                        let primary = at(key);
                        let cancel = at("dialog.cancel");
                        for rect in [primary, cancel] {
                            assert!(
                                rect.min.x >= -1.
                                    && rect.max.x <= width + 1.
                                    && rect.bottom() <= 237.,
                                "{rect:?}"
                            );
                        }
                        assert!(
                            primary.center().x < cancel.center().x
                                || primary.bottom() < cancel.top()
                        );
                    }
                }
            });
        }
        if std::env::var_os("FANGCUN_SHOTS").is_some() {
            crate::batch_shot::render("379", 340., 245., |ui| {
                assert!(reset_palette(ui.ctx()).is_none());
            });
        }
    }
}
