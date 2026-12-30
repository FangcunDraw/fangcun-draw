//! E66. Local suggestions insert text only. Running an instruction is a
//! separate action handled by the usual preview and apply flow.
use super::{tr, App, Tokens, Ui};
use crate::assistant::{
    command_search::MAX_ENTRIES,
    command_suggest::{
        detect_trigger, filter_and_rank, SuggestGroup, SuggestQuery, SuggestState, SuggestTrigger,
        Suggestion, MAX_LABEL_CHARS,
    },
    presets::BUILTINS,
    variables::MAX_TEMPLATE_LEN,
};
use egui::{
    text::{CCursor, CCursorRange},
    Event, Id, Key, Rect, TextEdit,
};

fn candidates(app: &App, query: &SuggestQuery) -> Vec<Suggestion> {
    let mut entries = Vec::new();
    let mut add = |id: &str, label: &str, group, text: &str| {
        if let Ok(item) = Suggestion::new(id, label, group, text) {
            entries.push(item);
        }
    };
    if query.trigger == SuggestTrigger::Slash
        || (query.trigger == SuggestTrigger::Keyword && query.range.start == 0)
    {
        for preset in BUILTINS {
            add(
                preset.id,
                &tr(preset.name_key),
                SuggestGroup::Command,
                preset.instruction,
            );
        }
        for (n, preset) in app
            .settings
            .assistant_presets
            .iter()
            .take(MAX_ENTRIES)
            .enumerate()
        {
            if preset.validate().is_ok() {
                add(
                    &format!("custom_{n}"),
                    &preset.name,
                    SuggestGroup::Command,
                    &preset.instruction,
                );
            }
        }
    }
    if query.trigger != SuggestTrigger::Slash && app.has_document() {
        let layers = app.page_layers();
        // Scan only when the token changes, not on every frame. Use kind
        // names for anonymous shapes and never decode their bitmap data.
        for layer in layers.iter().rev().take(MAX_ENTRIES) {
            let name = &layer.name;
            if name.len() <= MAX_LABEL_CHARS * 4 {
                add(
                    &layer.id.to_string(),
                    name,
                    SuggestGroup::Layer,
                    &format!("@{name}"),
                );
            }
        }
        for shape in layers
            .iter()
            .rev()
            .take(MAX_ENTRIES)
            .flat_map(|layer| layer.shapes.iter().rev())
            .take(MAX_ENTRIES)
        {
            let name = match shape.name.as_deref().map(str::trim) {
                Some(name) if name.len() > MAX_LABEL_CHARS * 4 => continue,
                Some(name) if !name.is_empty() => name.to_owned(),
                _ => format!(
                    "{} #{}",
                    crate::ui::dockers::kind_name(&shape.kind),
                    shape.id.raw()
                ),
            };
            add(
                &shape.id.to_string(),
                &name,
                SuggestGroup::Object,
                &format!("@{name}"),
            );
        }
    }
    // Group order breaks ties only. Enter must prefer an exact match
    // over a prefix in another group.
    filter_and_rank(&entries, query)
}

#[derive(Clone, Default)]
pub(super) struct Menu {
    items: SuggestState,
    query: Option<SuggestQuery>,
    stamp: Option<Id>,
    bounds: Option<Rect>,
    frame: u64,
    suppress: bool,
    moved: bool,
}

fn stamp(app: &App) -> Id {
    Id::new((
        app.engine.instance(),
        app.engine.revision(),
        app.page,
        &app.assistant_panel.input,
    ))
}

pub(super) fn begin(
    app: &mut App,
    ui: &mut Ui,
    id: Id,
    composing: bool,
    clarification: bool,
) -> Menu {
    let mut menu = ui
        .data_mut(|d| d.remove_temp::<Menu>(id.with("suggest")))
        .unwrap_or_default();
    let frame = ui.ctx().cumulative_frame_nr();
    if menu.stamp != Some(stamp(app)) || frame > menu.frame.saturating_add(1) || clarification {
        menu = Menu::default();
    }
    menu.frame = frame;
    menu.moved = false;
    let ime = composing || ui.input(|i| i.events.iter().any(|e| matches!(e, Event::Ime(_))));
    // The preedit may replace the old token. Discard its byte range and
    // candidates before the composition, including on a commit-only frame.
    if ime {
        menu = Menu {
            frame,
            ..Menu::default()
        };
    }
    menu.items.set_composing(ime);
    let focused = ui.memory(|m| m.has_focus(id));
    if menu.bounds.is_none()
        || !menu.items.is_open()
        || ime
        || (!focused && !app.assistant_panel.was_focused)
    {
        return menu;
    }
    let mut picked = None;
    let mut dismissed = false;
    ui.input_mut(|input| {
        // TextEdit runs after this handler. If the token or cursor can
        // change, swallow Enter and let show() recompute the range first.
        let editing = input.events.iter().any(|event| match event {
            Event::Text(_)
            | Event::Paste(_)
            | Event::Cut
            | Event::PointerButton { pressed: true, .. } => true,
            Event::Key {
                key,
                pressed: true,
                modifiers,
                ..
            } => {
                !modifiers.is_none()
                    || matches!(
                        key,
                        Key::Backspace
                            | Key::Delete
                            | Key::Tab
                            | Key::ArrowLeft
                            | Key::ArrowRight
                            | Key::Home
                            | Key::End
                            | Key::PageUp
                            | Key::PageDown
                    )
            }
            _ => false,
        });
        input.events.retain(|event| {
            let Event::Key {
                key: k,
                pressed: true,
                modifiers,
                repeat,
                ..
            } = event
            else {
                return true;
            };
            if !modifiers.is_none()
                || (!focused && *k != Key::Escape)
                || !matches!(k, Key::ArrowDown | Key::ArrowUp | Key::Enter | Key::Escape)
            {
                return true;
            }
            // Process navigation in delivery order and commit at most once.
            if picked.is_some() || dismissed {
                return false;
            }
            match k {
                Key::ArrowDown => menu.items.move_down(),
                Key::ArrowUp => menu.items.move_up(),
                Key::Escape if !repeat => dismissed = true,
                Key::Enter if !repeat && !editing => picked = menu.items.confirm(),
                _ => return false,
            }
            menu.moved = true;
            false
        });
    });
    if dismissed {
        // Escape can cause egui to surrender focus before the widgets run.
        menu.items.close();
        menu.suppress = true;
        ui.memory_mut(|m| m.request_focus(id));
    } else if let Some(item) = picked {
        menu.insert(ui, id, app, item);
    }
    menu
}

impl Menu {
    fn insert(&mut self, ui: &Ui, id: Id, app: &mut App, item: Suggestion) {
        let Some(query) = &self.query else {
            return;
        };
        let input = &mut app.assistant_panel.input;
        let Some(before) = input.get(..query.range.start) else {
            return;
        };
        if input.get(query.range.clone()).is_none()
            || input.len() - query.range.len() + item.replacement.len() > MAX_TEMPLATE_LEN
        {
            return;
        }
        let pos = before.chars().count() + item.replacement.chars().count();
        input.replace_range(query.range.clone(), &item.replacement);
        let mut state = TextEdit::load_state(ui.ctx(), id).unwrap_or_default();
        state
            .cursor
            .set_char_range(Some(CCursorRange::one(CCursor::new(pos))));
        state.store(ui.ctx(), id);
        ui.memory_mut(|m| m.request_focus(id));
        ui.ctx().request_repaint();
        self.items.close();
        self.suppress = true;
    }

    pub(super) fn show(
        mut self,
        app: &mut App,
        ui: &mut Ui,
        response: &egui::Response,
        cursor: Option<CCursorRange>,
    ) {
        let id = response.id;
        let pointing = self.bounds.is_some_and(|rect| {
            ui.input(|i| {
                i.pointer
                    .interact_pos()
                    .is_some_and(|pos| rect.contains(pos))
            })
        });
        if app
            .assistant_panel
            .clarification
            .as_ref()
            .is_some_and(|c| c.overlay_open)
            || !ui.is_rect_visible(response.rect)
            || !response.enabled()
            || (!response.has_focus() && !pointing)
        {
            return;
        }
        if !self.items.is_composing() && response.has_focus() {
            let input = &app.assistant_panel.input;
            let query = cursor.and_then(|c| c.single()).and_then(|c| {
                let byte = input
                    .char_indices()
                    .nth(c.index.0)
                    .map_or(input.len(), |(idx, _)| idx);
                detect_trigger(input, byte)
            });
            if response.changed() {
                self.suppress = false;
            }
            if !self.suppress && (query != self.query || response.changed()) {
                self.items
                    .set_candidates(query.as_ref().map_or_else(Vec::new, |q| candidates(app, q)));
                self.moved = true;
            }
            self.query = query;
        }
        self.bounds = None;
        if self.items.is_open() && !self.items.is_composing() {
            let (bounds, picked) = self.overlay(ui, id, response.rect);
            self.bounds = bounds;
            if let Some(item) = picked {
                self.insert(ui, id, app, item);
            }
        }
        self.stamp = Some(stamp(app));
        ui.data_mut(|d| d.insert_temp(id.with("suggest"), self));
    }

    fn overlay(&self, ui: &Ui, id: Id, edit: Rect) -> (Option<Rect>, Option<Suggestion>) {
        let screen = ui.ctx().content_rect().shrink(3.0);
        let width = edit.width().min(screen.width());
        let below = screen.bottom() - edit.bottom() - 4.0;
        let above = edit.top() - screen.top() - 4.0;
        let up = below < 100.0 && above > below;
        let height = if up { above } else { below }.min(280.0);
        if width < 48.0 || height < 48.0 {
            // Never put an invisible keyboard target on top of the editor.
            return (None, None);
        }
        let x = edit.left().min(screen.right() - width).max(screen.left());
        let y = if up {
            edit.top() - 4.0 - height
        } else {
            edit.bottom() + 4.0
        };
        let size = egui::vec2(width, height);
        let popup = egui::Frame::popup(ui.style())
            .fill(Tokens::panel())
            .inner_margin(6);
        let inner = size - popup.total_margin().sum();
        let mut picked = None;
        let area = egui::Area::new(id.with("suggestions"))
            .order(egui::Order::Foreground)
            // Area otherwise constrains the position using the previous
            // frame's size, which can move a tall menu over a resized editor.
            .fixed_pos(egui::pos2(x, y))
            .default_size(size)
            .constrain(false)
            .movable(false)
            .fade_in(false)
            .show(ui.ctx(), |ui| {
                ui.set_max_size(size);
                popup.show(ui, |ui| {
                    ui.set_width(inner.x);
                    egui::ScrollArea::vertical()
                        .auto_shrink([false, !up])
                        .max_height(inner.y)
                        .min_scrolled_height(1.0)
                        .show(ui, |ui| {
                            let mut group = None;
                            for (index, item) in self.items.candidates().iter().enumerate() {
                                if group != Some(item.group) {
                                    group = Some(item.group);
                                    let key = match item.group {
                                        SuggestGroup::Command => "assistant.suggest_commands",
                                        SuggestGroup::Object => "assistant.suggest_objects",
                                        SuggestGroup::Layer => "assistant.suggest_layers",
                                    };
                                    ui.label(
                                        egui::RichText::new(tr(key))
                                            .size(11.0)
                                            .strong()
                                            .color(crate::theme::link_color()),
                                    );
                                }
                                let selected = self.items.selected() == Some(index);
                                let entry = ui
                                    .add_sized(
                                        [ui.available_width(), 24.0],
                                        egui::Button::selectable(selected, item.label.as_str())
                                            .truncate(),
                                    )
                                    .on_hover_text(item.replacement.as_str());
                                if selected && self.moved {
                                    entry.scroll_to_me(None);
                                }
                                if entry.clicked() {
                                    picked = Some(item.clone());
                                }
                            }
                            ui.add(
                                egui::Label::new(
                                    egui::RichText::new(tr("assistant.suggest_keys"))
                                        .size(10.5)
                                        .color(Tokens::text_dim()),
                                )
                                .wrap(),
                            );
                        });
                });
            });
        (Some(area.response.rect), picked)
    }
}

#[cfg(test)]
mod tests {
    use super::super::instruction_section;
    use super::*;

    fn press(key: Key) -> Event {
        Event::Key {
            key,
            pressed: true,
            physical_key: None,
            modifiers: egui::Modifiers::NONE,
            repeat: false,
        }
    }

    #[test]
    fn ui_pr333_shots() {
        let mut app = App::headless();
        let id = Id::new("assistant_instruction_box");
        let ctx = crate::theme::ui_context();
        let draw = |app: &mut App, events: Vec<Event>, offset: f32| {
            let mut edit = Rect::NOTHING;
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(180., 280.),
                    )),
                    events,
                    ..Default::default()
                },
                |ui| {
                    ui.add_space(offset);
                    instruction_section(app, ui);
                    // Read the outer widget rect in this pass. After run_ui,
                    // egui swaps the pass buffers and read_response can return
                    // the previous, taller editor with its wrapped hint.
                    edit = ui.ctx().read_response(id).unwrap().rect;
                },
            );
            output.textures_delta.clear();
            let menu = ctx
                .data(|d| d.get_temp::<Menu>(id.with("suggest")))
                .unwrap_or_default();
            if let Some(popup) = menu.bounds {
                assert_eq!(
                    ctx.memory(|m| m.area_rect(id.with("suggestions"))),
                    Some(popup)
                );
                assert!(
                    ctx.content_rect().contains_rect(popup),
                    "popup={popup:?} edit={edit:?}"
                );
                // Allow pixel snapping of the four-point gap, never overlap.
                if offset == 174. {
                    assert!(
                        popup.bottom() <= edit.top() - 3.,
                        "popup={popup:?} edit={edit:?}"
                    );
                } else {
                    assert!(
                        popup.top() >= edit.bottom() + 3.,
                        "popup={popup:?} edit={edit:?}"
                    );
                }
            }
            menu
        };
        let frame = |app: &mut App, events| draw(app, events, 0.);
        frame(&mut app, vec![]);
        ctx.memory_mut(|m| m.request_focus(id));
        frame(&mut app, vec![]);
        frame(&mut app, vec![Event::Text("/".into())]);
        let menu = frame(&mut app, vec![]);
        assert_eq!(menu.items.selected(), Some(0));
        assert!(menu.bounds.is_some());
        // Move the box while the menu is open, without a settling frame.
        for offset in [60., 174., 0.] {
            assert!(draw(&mut app, vec![], offset).bounds.is_some());
        }
        let mut menu = frame(&mut app, vec![press(Key::ArrowDown)]);
        assert_eq!(menu.items.selected(), Some(1));
        let replacement = menu.items.confirm().unwrap().replacement;
        frame(&mut app, vec![press(Key::Enter)]);
        assert_eq!(app.assistant_panel.input, replacement);
        assert!(app.assistant_sequence.is_none());
        assert!(app.assistant_panel.notice.is_none());
        frame(&mut app, vec![Event::Text(" @".into())]);
        assert!(frame(&mut app, vec![]).items.is_open());
        let old = app.assistant_panel.input.clone();
        let closed = frame(&mut app, vec![press(Key::Escape)]);
        assert!(!closed.items.is_open());
        assert_eq!(app.assistant_panel.input, old);
        assert!(ctx.memory(|m| m.has_focus(id)));
        assert!(!frame(&mut app, vec![]).items.is_open());

        if std::env::var_os("FANGCUN_SHOTS").is_some() {
            let mut demo = App::headless();
            demo.assistant_panel.input = "/".into();
            crate::batch_shot::render("333", 300., 310., |ui| {
                ui.memory_mut(|m| m.request_focus(id));
                super::super::card(ui, |ui| {
                    ui.label(egui::RichText::new(tr("assistant.input_section")).strong());
                    instruction_section(&mut demo, ui);
                });
            });
        }
    }

    fn focused_frame(ctx: &egui::Context, app: &mut App, events: Vec<Event>) -> Menu {
        let id = Id::new("assistant_instruction_box");
        let mut output = ctx.run_ui(
            egui::RawInput {
                events,
                ..Default::default()
            },
            |ui| {
                ui.memory_mut(|m| m.request_focus(id));
                instruction_section(app, ui);
            },
        );
        output.textures_delta.clear();
        ctx.data(|d| d.get_temp::<Menu>(id.with("suggest")))
            .unwrap_or_default()
    }

    #[test]
    fn same_frame_enter_follows_navigation_but_waits_for_text_edits() {
        let mut app = App::headless();
        for (events, edited) in [
            (vec![press(Key::ArrowDown), press(Key::Enter)], None),
            (vec![Event::Text("x".into()), press(Key::Enter)], Some("/x")),
            (
                vec![Event::Paste("新".into()), press(Key::Enter)],
                Some("/新"),
            ),
            (vec![press(Key::Backspace), press(Key::Enter)], Some("")),
        ] {
            let ctx = crate::theme::ui_context();
            app.assistant_panel.input = "/".into();
            focused_frame(&ctx, &mut app, vec![]);
            let open = focused_frame(&ctx, &mut app, vec![]);
            assert_eq!(open.items.selected(), Some(0));
            assert!(open.bounds.is_some());
            let next = focused_frame(&ctx, &mut app, events);
            if let Some(text) = edited {
                assert_eq!(app.assistant_panel.input, text);
                assert_eq!(next.query, detect_trigger(text, text.len()));
            } else {
                assert_eq!(
                    app.assistant_panel.input,
                    open.items.candidates()[1].replacement
                );
                assert!(!next.items.is_open());
            }
            assert!(app.assistant_sequence.is_none());
            assert!(app.assistant_preview.is_none());
            assert!(app.assistant_panel.notice.is_none());
        }
    }

    #[test]
    fn exact_layer_name_precedes_command_and_object_prefixes_on_enter() {
        let mut app = App::headless();
        app.run(tracedraw_core::Command::RenameLayer {
            layer: app.active_layer().unwrap(),
            name: "标题".into(),
        });
        app.new_shape_styled(
            tracedraw_core::ShapeKind::Rect {
                rect: tracedraw_core::geometry::Rect::new(1., 1., 3., 3.),
                radius: 0.,
                corners: None,
            },
            |shape| shape.name = Some("标题框".into()),
        )
        .unwrap();
        crate::assistant::presets::save_custom(
            &mut app.settings.assistant_presets,
            "标题上移",
            "",
            "上移 3 毫米",
        )
        .unwrap();
        let revision = app.engine.revision();
        let selection = app.selection.clone();
        for (input, navigation, expected) in [
            ("标题", None, "@标题"),
            ("@标题", None, "@标题"),
            ("标题", Some(Key::ArrowDown), "上移 3 毫米"),
            ("标题", Some(Key::ArrowUp), "@标题框"),
        ] {
            let ctx = crate::theme::ui_context();
            app.assistant_panel.input = input.into();
            focused_frame(&ctx, &mut app, vec![]);
            let open = focused_frame(&ctx, &mut app, vec![]);
            assert!(open.bounds.is_some());
            assert_eq!(open.items.selected(), Some(0));
            assert_eq!(open.items.candidates()[0].group, SuggestGroup::Layer);
            let mut events = Vec::new();
            if let Some(key) = navigation {
                events.push(press(key));
            }
            events.push(press(Key::Enter));
            let next = focused_frame(&ctx, &mut app, events);
            assert_eq!(app.assistant_panel.input, expected);
            assert!(!next.items.is_open());
            assert!(app.assistant_sequence.is_none());
            assert!(app.assistant_preview.is_none());
            assert_eq!(app.engine.revision(), revision);
            assert_eq!(app.selection, selection);
        }
    }

    #[test]
    fn references_include_page_objects_and_layers_and_never_submit_during_ime() {
        let mut app = App::headless();
        app.new_shape(tracedraw_core::ShapeKind::Rect {
            rect: tracedraw_core::geometry::Rect::new(1., 1., 3., 3.),
            radius: 0.,
            corners: None,
        })
        .unwrap();
        let items = candidates(&app, &detect_trigger("@", 1).unwrap());
        for group in [SuggestGroup::Layer, SuggestGroup::Object] {
            assert!(items
                .iter()
                .any(|s| s.group == group && s.replacement.starts_with('@')));
        }
        let id = Id::new("assistant_instruction_box");
        let ctx = crate::theme::ui_context();
        app.assistant_panel.input = "/".into();
        let draw = |app: &mut App, events| focused_frame(&ctx, app, events);
        draw(&mut app, vec![]);
        assert!(draw(&mut app, vec![]).items.is_open());
        let composing = draw(
            &mut app,
            vec![
                Event::Ime(egui::ImeEvent::Preedit {
                    text: "shang".into(),
                    active_range_chars: None,
                }),
                press(Key::Enter),
            ],
        );
        assert!(app.assistant_panel.ime.is_composing());
        assert!(app.assistant_panel.input.starts_with('/'));
        assert!(app.assistant_panel.notice.is_none());
        assert!(composing.items.candidates().is_empty());
        assert!(composing.query.is_none());
        let commit = draw(
            &mut app,
            vec![
                Event::Ime(egui::ImeEvent::Commit("新".into())),
                press(Key::Enter),
            ],
        );
        assert!(!app.assistant_panel.ime.is_composing());
        assert_eq!(app.assistant_panel.input, "/新");
        assert!(app.assistant_panel.notice.is_none());
        assert!(!commit.items.is_open());
        assert!(commit.query.is_none());
        // No idle frame between Commit and the next Enter. The suggestion
        // layer must leave that key for the normal instruction handler.
        let mut next = ctx.run_ui(
            egui::RawInput {
                events: vec![press(Key::Enter)],
                ..Default::default()
            },
            |ui| {
                ui.memory_mut(|m| m.request_focus(id));
                let menu = begin(&mut app, ui, id, false, false);
                assert!(!menu.items.is_open());
                assert!(ui.input(|input| input.key_pressed(Key::Enter)));
            },
        );
        next.textures_delta.clear();
        assert_eq!(app.assistant_panel.input, "/新");
        let refreshed = draw(&mut app, vec![]);
        assert_eq!(refreshed.query.unwrap().query, "新");
        assert!(!refreshed.items.is_open());
    }
}
