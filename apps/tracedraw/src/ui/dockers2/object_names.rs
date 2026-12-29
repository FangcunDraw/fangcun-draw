//! Name-only preview, restricted to editable page results.
use crate::{
    app::App,
    i18n::tr,
    ui::{btn_icons::Ib, dialogs::FindReplaceState, tips::RichTip},
};
use egui::Ui;
use tracedraw_core::{Command, ShapeId};

// The text and property searches have their own cursor. Keep only a query
// fingerprint and the last object ID, never a row number that edits can shift.
fn cursor() -> egui::Id {
    egui::Id::new("find_object_cursor")
}

pub(super) fn sync_query(app: &App, ctx: &egui::Context, st: &mut FindReplaceState, entered: bool) {
    let query = egui::Id::new((app.engine.instance(), app.page, &st.find));
    ctx.data_mut(|d| {
        if entered || d.get_temp::<egui::Id>(cursor()) != Some(query) {
            d.insert_temp(cursor(), query);
            d.remove::<ShapeId>(cursor());
            st.results.clear();
        }
    });
}

fn locate(app: &mut App, ctx: &egui::Context, id: ShapeId) {
    ctx.data_mut(|d| d.insert_temp(cursor(), id));
    app.select(vec![id]);
    app.zoom_to_selection();
}

pub(super) fn find(app: &mut App, ctx: &egui::Context, st: &mut FindReplaceState, all: bool) {
    st.results = matches(app, st);
    let previous = ctx.data_mut(|d| {
        let id = d.get_temp::<ShapeId>(cursor());
        d.remove::<ShapeId>(cursor());
        id
    });
    if all {
        app.select(st.results.clone());
        return;
    }
    let next = previous
        .and_then(|id| st.results.iter().position(|&hit| hit == id))
        .and_then(|index| st.results.get(index + 1))
        .or_else(|| st.results.first());
    if let Some(&id) = next {
        locate(app, ctx, id);
    }
}

fn matches(app: &App, st: &FindReplaceState) -> Vec<ShapeId> {
    rows(app, st).into_iter().map(|row| row.0).collect()
}

fn rows(app: &App, st: &FindReplaceState) -> Vec<(ShapeId, String, String)> {
    if st.find.trim().is_empty() {
        return vec![];
    }
    let hits: std::collections::HashSet<_> =
        crate::export::find_shapes(app, &st.find, 1, false, false)
            .into_iter()
            .collect();
    let locked = app.locked_ids();
    let Ok(page) = app.doc().page(app.page) else {
        return vec![];
    };
    page.layers
        .iter()
        .filter(|l| l.visible && !l.locked && !l.guides)
        .flat_map(|l| l.shapes.iter())
        .filter(|s| hits.contains(&s.id) && s.visible && !locked.contains(&s.id))
        .map(|s| {
            (
                s.id,
                crate::ui::dockers::kind_name(&s.kind),
                s.name.clone().unwrap_or_default(),
            )
        })
        .collect()
}
fn apply(app: &mut App, ids: &[ShapeId], name: &str) {
    let name = name.trim();
    if name.is_empty() || ids.is_empty() {
        return;
    }
    let cmds: Vec<_> = ids
        .iter()
        .map(|&shape| Command::SetShapeName {
            shape,
            name: Some(name.to_owned()),
        })
        .collect();
    if let Err(err) = app.engine.run_batch("Rename Objects", &cmds) {
        app.status = err.to_string();
    }
}

const SEPARATOR: f32 = 4.0;

fn result_rows<R>(
    ui: &mut Ui,
    scroll: egui::ScrollArea,
    count: usize,
    replacement: &str,
    draw: impl FnOnce(&mut Ui, std::ops::Range<usize>, Option<f32>) -> R,
) -> R {
    // A replacement preview wraps and collects every change for Replace All.
    if count < 200 || !replacement.is_empty() {
        return scroll.show(ui, |ui| draw(ui, 0..count, None)).inner;
    }
    let height = ui
        .spacing()
        .interact_size
        .y
        .max(ui.text_style_height(&egui::TextStyle::Button) + 8.0)
        .max(28.0);
    if ui.input(|i| i.key_pressed(egui::Key::Tab))
        || ui.memory(|m| m.options.screen_reader || m.focused().is_some())
        || ui.ctx()
            .accesskit_node_builder(egui::accesskit_root_id(), |_| ())
            .is_some()
    {
        // Keep the same scope and row geometry as show_rows when focus changes.
        return scroll
            .show(ui, |ui| ui.scope(|ui| draw(ui, 0..count, Some(height))).inner)
            .inner;
    }
    let row = height + ui.spacing().item_spacing.y + SEPARATOR;
    scroll
        .show_rows(ui, row, count, |ui, range| draw(ui, range, Some(height)))
        .inner
}

fn name_key(app: &App) -> egui::Id {
    egui::Id::new(("object_new_name", app.engine.instance(), app.page))
}

pub(super) fn show(app: &mut App, ui: &mut Ui, st: &mut FindReplaceState) {
    egui::CollapsingHeader::new(tr("docker.rename_matches")).show(ui, |ui| {
        let key = name_key(app);
        let mut name = ui.data(|d| d.get_temp::<String>(key)).unwrap_or_default();
        ui.add(egui::Label::new(tr("docker.rename_hint")).wrap());
        if ui
            .add(
                egui::TextEdit::singleline(&mut name)
                    .id(key.with("editor"))
                    .char_limit(256)
                    .desired_width(ui.available_width())
                    .hint_text(tr("dialog.replace_with")),
            )
            .changed()
        {
            ui.data_mut(|d| d.insert_temp(key, name.clone()));
        }
        let items = rows(app, st);
        st.results = items.iter().map(|r| r.0).collect();
        let selected: std::collections::HashSet<_> = app.selection.iter().copied().collect();
        let replacement = name.trim();
        // A release belongs to the preview on which the press began. Undo
        // and tab switches may leave buttons in exactly the same places.
        let preview = egui::IdSalt::new((
            app.engine.instance(),
            app.page,
            app.engine.revision(),
            crate::i18n::shown_language(), // Object types match their displayed names.
            &st.find,
            replacement,
        ));
        let mut changes = Vec::new();
        let mut target = None;
        let scroll = egui::ScrollArea::vertical()
            .id_salt(key.with("matches"))
            .max_height(230.);
        result_rows(
            ui,
            scroll,
            items.len(),
            replacement,
            |ui, range, height| {
                for (index, (id, kind, old)) in
                    items.iter().enumerate().take(range.end).skip(range.start)
                {
                    ui.push_id((preview, *id), |ui| {
                        let label = format!("{} · {kind} · {old}", index + 1);
                        let button = egui::Button::selectable(selected.contains(id), label.as_str());
                        let response = if let Some(h) = height {
                            let (_, rect) = ui.allocate_space(egui::vec2(ui.available_width(), h));
                            ui.place(rect, button.truncate())
                        } else {
                            ui.add(button)
                        };
                        if response.rich_tip(&label).clicked() {
                            locate(app, ui.ctx(), *id);
                        }
                        if !replacement.is_empty() && old != replacement {
                            changes.push(*id);
                            ui.add(
                                egui::Label::new(format!(
                                    "{} {}",
                                    tr("dialog.replace_with"),
                                    replacement
                                ))
                                .wrap(),
                            );
                            if ui
                                .add(Ib::new("dialog.replace").small())
                                .rich_tip(tr("dialog.replace"))
                                .clicked()
                            {
                                target = Some(*id);
                            }
                        }
                        if height.is_some() {
                            ui.add(egui::Separator::default().spacing(SEPARATOR));
                        } else {
                            ui.separator();
                        }
                    });
                }
            },
        );
        if let Some(id) = target {
            apply(app, &[id], &name);
        } else if !changes.is_empty()
            && ui
                .push_id(preview, |ui| {
                    ui.add(Ib::new("dialog.replace_all"))
                        .rich_tip(tr("dialog.replace_all"))
                        .clicked()
                })
                .inner
        {
            apply(app, &changes, &name);
        }
    });
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_results_keep_global_indexes_and_visit_every_replacement() {
        let ctx = crate::theme::ui_context();
        let frame = |first: usize, replacement: &str, reader: bool| {
            let mut visited = 0..0;
            let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
                ui.memory_mut(|m| m.options.screen_reader = reader);
                ui.spacing_mut().interact_size.y = 48.;
                ui.spacing_mut().item_spacing.y = 3.;
                let pitch = 48. + SEPARATOR + 2. * 3.;
                let scroll = egui::ScrollArea::vertical()
                    .max_height(230.)
                    .vertical_scroll_offset(first as f32 * pitch);
                visited = result_rows(ui, scroll, 10_000, replacement, |_, range, height| {
                    assert_eq!(height.is_some(), replacement.is_empty());
                    range
                });
            });
            out.textures_delta.clear();
            visited
        };
        for first in [0, 4_321, 9_999] {
            let visible = frame(first, "", false);
            assert!(visible.contains(&first));
            assert!(visible.len() < 10);
        }
        assert_eq!(frame(4_321, "Poster", false), 0..10_000);
        assert_eq!(frame(4_321, "", true), 0..10_000);
        ctx.enable_accesskit();
        assert_eq!(frame(4_321, "", false), 0..10_000);
    }

    #[test]
    fn object_navigation_starts_at_the_first_match_and_follows_the_clicked_row() {
        let ctx = egui::Context::default();
        let mut app = App::headless();
        app.canvas_rect = egui::Rect::from_min_size(egui::pos2(50., 80.), egui::vec2(800., 600.));
        for x in [0., 50., 100.] {
            let id = app
                .new_shape(tracedraw_core::ShapeKind::Rect {
                    rect: tracedraw_core::Rect::new(x, 0., x + 10., 10.),
                    radius: 0.,
                    corners: None,
                })
                .unwrap();
            apply(&mut app, &[id], "Poster");
        }
        let mut st = FindReplaceState {
            kind: 1,
            find: "Post".into(),
            cursor: 7,
            ..Default::default()
        };
        let ids = matches(&app, &st);
        assert_eq!(ids.len(), 3);
        let revision = app.engine.revision();
        let next = |app: &mut App, st: &mut FindReplaceState, expected: ShapeId| {
            sync_query(app, &ctx, st, false);
            find(app, &ctx, st, false);
            assert_eq!(app.selection, [expected]);
            let center = app.view.to_screen(app.selection_bounds().unwrap().center());
            assert!(center.distance(app.canvas_rect.center()) < 0.1);
        };
        for &id in ids.iter().chain(ids.first()) {
            next(&mut app, &mut st, id);
        }
        // Clicking the second preview row moves the starting point.
        locate(&mut app, &ctx, ids[1]);
        next(&mut app, &mut st, ids[2]);
        find(&mut app, &ctx, &mut st, true);
        assert_eq!(app.selection, ids);
        next(&mut app, &mut st, ids[0]);
        // A different query can have exactly the same result set.
        st.find = "Poster".into();
        next(&mut app, &mut st, ids[0]);
        assert_eq!(st.cursor, 7, "the text search cursor is independent");
        assert_eq!(app.engine.revision(), revision);

        // Remap the clicked object by ID when an earlier match disappears.
        locate(&mut app, &ctx, ids[1]);
        apply(&mut app, &ids[..1], "Renamed");
        next(&mut app, &mut st, ids[2]);
        apply(&mut app, &ids[2..], "Renamed");
        next(&mut app, &mut st, ids[1]);
        apply(&mut app, &ids[1..2], "Renamed");
        find(&mut app, &ctx, &mut st, false);
        assert!(st.results.is_empty());
        assert!(ctx.data(|d| d.get_temp::<ShapeId>(cursor())).is_none());
    }

    #[test]
    fn a_replace_press_cannot_follow_a_changed_preview() {
        crate::i18n::with_thread_language("en", check_replace_previews);
    }

    fn check_replace_previews() {
        use egui::{accesskit::Role, pos2, Event};

        #[derive(Clone, Copy, Debug)]
        enum Change {
            Undo,
            Lock,
            Page,
            Drawing,
        }

        for change in [Change::Undo, Change::Lock, Change::Page, Change::Drawing] {
            let ctx = crate::theme::ui_context();
            App::setup_context(&ctx);
            ctx.enable_accesskit();
            let mut app = App::headless();
            app.find_state.kind = 1;
            app.find_state.find = "Poster".into();
            let poster = |app: &mut App| {
                ctx.data_mut(|d| d.insert_temp(name_key(app), "Final".to_owned()));
                app.new_shape_styled(
                    tracedraw_core::ShapeKind::Rect {
                        rect: tracedraw_core::Rect::new(0., 0., 10., 10.),
                        radius: 0.,
                        corners: None,
                    },
                    |s| s.name = Some("Poster".into()),
                )
                .unwrap()
            };
            let first = poster(&mut app);
            let target = match change {
                Change::Undo => {
                    apply(&mut app, &[first], "Poster A");
                    first
                }
                Change::Lock => poster(&mut app),
                Change::Page => {
                    app.add_page();
                    let id = poster(&mut app);
                    app.goto_page(0);
                    id
                }
                Change::Drawing => {
                    app.new_document();
                    let id = poster(&mut app);
                    app.switch_document(0);
                    id
                }
            };
            let frame = |app: &mut App, events| {
                let input = egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(360., 900.),
                    )),
                    events,
                    ..Default::default()
                };
                let mut out = ctx.run_ui(input, |ui| super::super::find_replace(app, ui));
                out.textures_delta.clear();
                out.platform_output
            };
            let button = |app: &mut App, key: &str| {
                frame(app, vec![]);
                let label = tr(key);
                let tree = frame(app, vec![]).accesskit_update.unwrap();
                let b = tree
                    .nodes
                    .iter()
                    .find_map(|(_, node)| {
                        (node.role() == Role::Button && node.label().unwrap_or_default() == label)
                            .then(|| node.bounds())
                            .flatten()
                    })
                    .expect(key);
                pos2(((b.x0 + b.x1) * 0.5) as f32, ((b.y0 + b.y1) * 0.5) as f32)
            };
            let pointer = |app: &mut App, pos, pressed| {
                let button = Event::PointerButton {
                    pos,
                    pressed,
                    button: egui::PointerButton::Primary,
                    modifiers: egui::Modifiers::NONE,
                };
                frame(app, vec![Event::PointerMoved(pos), button]);
            };
            let header = button(&mut app, "docker.rename_matches");
            pointer(&mut app, header, true);
            pointer(&mut app, header, false);
            let key = if matches!(change, Change::Undo) {
                "dialog.replace"
            } else {
                "dialog.replace_all"
            };
            let old = button(&mut app, key);
            pointer(&mut app, old, true);
            match change {
                Change::Undo => {
                    app.undo();
                    assert_eq!(app.engine.redo_label(), Some("Rename Objects"));
                }
                Change::Lock => {
                    app.select(vec![first]);
                    app.set_locked(true);
                }
                Change::Page => app.goto_page(1),
                Change::Drawing => app.switch_document(1),
            }
            let before = serde_json::to_vec(app.doc()).unwrap();
            let steps = app.engine.undo_len();
            let redo = app.engine.redo_label();
            let revision = app.engine.revision();
            pointer(&mut app, old, false);
            assert_eq!(app.engine.revision(), revision, "{change:?}");
            assert_eq!(app.engine.undo_len(), steps, "{change:?}");
            assert_eq!(app.engine.redo_label(), redo);
            assert_eq!(serde_json::to_vec(app.doc()).unwrap(), before);

            // A new click still applies to the visible, editable result in one step.
            let fresh = button(&mut app, key);
            pointer(&mut app, fresh, true);
            pointer(&mut app, fresh, false);
            assert_eq!(app.engine.undo_len(), steps + 1);
            assert_eq!(app.doc().find_shape(target).unwrap().name.as_deref(), Some("Final"));
            if matches!(change, Change::Lock) {
                assert_eq!(app.doc().find_shape(first).unwrap().name.as_deref(), Some("Poster"));
            }
            app.undo();
            assert_eq!(serde_json::to_vec(app.doc()).unwrap(), before);
        }
    }

    #[test]
    fn name_and_type_results_preview_without_mutation_and_undo_together() {
        let mut app = App::headless();
        let mut ids = vec![];
        for x in [0., 30.] {
            let shape = app
                .new_shape(tracedraw_core::ShapeKind::Rect {
                    rect: tracedraw_core::Rect::new(x, 0., x + 10., 10.),
                    radius: 0.,
                    corners: None,
                })
                .unwrap();
            app.run(Command::SetShapeName {
                shape,
                name: Some("Poster".into()),
            });
            ids.push(shape);
        }
        let saved = serde_json::to_vec(app.doc()).unwrap();
        let mut st = FindReplaceState {
            find: "Poster".into(),
            kind: 1,
            ..Default::default()
        };
        // Text-only switches are hidden in object mode.
        st.match_case = true;
        st.whole_word = true;
        st.find = "post".into();
        let hits = matches(&app, &st);
        assert_eq!(hits.len(), 2);
        assert!(ids.iter().all(|id| hits.contains(id)));
        st.find = "  ".into();
        assert!(matches(&app, &st).is_empty());
        st.find = "Poster".into();
        let found = rows(&app, &st);
        assert_eq!(found.len(), 2);
        st.find = found[0].1.clone();
        assert_eq!(rows(&app, &st).len(), 2);
        assert_eq!(serde_json::to_vec(app.doc()).unwrap(), saved);
        apply(&mut app, &ids, "New");
        for id in &ids {
            assert_eq!(
                app.doc().find_shape(*id).unwrap().name.as_deref(),
                Some("New")
            );
        }
        app.undo();
        assert_eq!(serde_json::to_vec(app.doc()).unwrap(), saved);
        apply(&mut app, &ids[..1], "Single");
        assert_eq!(
            app.doc().find_shape(ids[1]).unwrap().name.as_deref(),
            Some("Poster")
        );
    }
}
