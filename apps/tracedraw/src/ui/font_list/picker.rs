//! Quick groups for the character panel. Keep the Font Manager's face keys,
//! the font list's recent history and the actual document family names.
use super::*;
use crate::font_picker::FontPicker;
use crate::ui::btn_icons::{self, Ib};
use std::collections::HashSet;

/// Rank matching names and their English aliases together. Metadata for a
/// long list is filled in over several frames, never by opening every font
/// at once. No file reads are needed just to show an unfiltered catalogue.
pub(super) fn families(
    app: &mut App,
    st: &mut ListState,
    group: Group,
    mut all: Vec<String>,
    current: &str,
) -> Vec<String> {
    let prefs = &app.settings;
    let stars = &prefs.font_manager.favorites;
    let typed = st.typed.as_deref().map(str::trim).filter(|t| !t.is_empty() && *t != current);
    let favourites = !stars.is_empty()
        && (group == Group::Favourites || group == Group::All && typed.is_none());
    let previews = &mut app.font_previews;
    if st.filter.is_empty() && (favourites || typed.is_some()) {
        st.reading |= !previews.warm(all.iter().filter(|name| favourites || !name.is_ascii()));
    }
    if typed.is_some() {
        all = matching_names(&all, typed, current, |f| {
            previews.infos.get(f)?.as_ref()?.english.as_deref()
        });
        // Preserve exact / prefix / substring order as the user types.
        if group == Group::All {
            return all;
        }
    }
    let show_recent = prefs.show_recent_fonts && !prefs.recent_fonts.is_empty();
    if !favourites && !show_recent {
        return if group == Group::All { all } else { Vec::new() };
    }
    let mut starred = Vec::new();
    if favourites {
        let priority: HashMap<_, _> = stars.iter().enumerate().map(|(n, key)| (key, n)).collect();
        for name in &all {
            let Some(info) = previews.infos.get(name).and_then(Option::as_ref) else {
                continue;
            };
            if let Some(n) = info.face_keys.iter().filter_map(|key| priority.get(key)).min() {
                starred.push((*n, name));
            }
        }
        starred.sort_by_key(|(n, _)| *n);
    }
    let starred: Vec<_> = starred.into_iter().map(|(_, f)| f).collect();
    let mut recent = Vec::new();
    if show_recent && group != Group::Favourites {
        let names: HashSet<_> = all.iter().collect();
        for f in prefs.recent_fonts.iter().take(RECENT_MAX) {
            if names.contains(f) && !recent.contains(&f) {
                recent.push(f);
            }
            if recent.len() == prefs.recent_font_count.clamp(1, RECENT_MAX) {
                break;
            }
        }
    }
    FontPicker::grouped(group, &all.iter().collect::<Vec<_>>(), &starred, &recent, |name| {
        tracedraw_text::fonts().has_family(name)
    }).into_iter().cloned().collect()
}

pub(super) fn groups(ui: &mut Ui, st: &mut ListState, group: Group, show_recent: bool) {
    let small = ui.available_width() < 305.0;
    btn_icons::with_icons_only(small, || {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            for (target, label, icon) in [
                (Group::All, "font_list.show_all", "font_manager.sample_family"),
                (Group::Favourites, "font_manager.favorites", "font_manager.favorites"),
                (Group::Recent, "font_list.recent", "tracker.reset"),
            ] {
                if target == Group::Recent && !show_recent {
                    continue;
                }
                let name = tr(label);
                let response = ui.add(Ib::selectable_text(
                    group == target, icon, egui::RichText::new(&name).size(11.5),
                )).rich_tip(&name);
                st.filter_hits.push((name, response.rect));
                if response.clicked() {
                    st.group = Some(target);
                    st.highlight = None;
                    st.pending_row = None;
                    st.hovered = None;
                    st.scroll = true;
                }
            }
        });
    });
}

/// A family star adds every face by its PostScript key, falling back to
/// family|style for a face with no PostScript name. Imported aliases also
/// count as starred, exactly like the existing collection filter.
pub(super) fn star(
    app: &mut App,
    ui: &mut Ui,
    rect: Rect,
    family: &str,
    info: &FamilyInfo,
) -> bool {
    let keys = &info.face_keys;
    let saved = &mut app.settings.font_manager.favorites;
    let on = keys.iter().any(|key| saved.contains(key));
    let tip = tr(if on { "font_manager.remove_favorite" } else { "font_manager.add_favorite" });
    let r = ui.interact(rect, ui.make_persistent_id(("family_star", family)), Sense::click())
        .rich_tip(&tip);
    r.widget_info(|| egui::WidgetInfo::selected(
        egui::WidgetType::Checkbox, r.enabled(), on, format!("{tip} {family}"),
    ));
    let mut painter = ui.painter_at(rect);
    if !on && !r.hovered() && !r.has_focus() {
        painter.multiply_opacity(0.36);
    }
    btn_icons::draw(&painter, rect.shrink(2.0), "font_manager.favorites", Tokens::icon());
    if r.clicked() {
        if on {
            saved.retain(|key| !keys.contains(key));
        } else {
            let has_postscript = keys.iter().any(|key| !key.contains('|'));
            saved.extend(keys.iter().filter(|key| !has_postscript || !key.contains('|')).cloned());
        }
    }
    r.clicked() || r.hovered()
}

#[cfg(test)]
mod tests {
    use super::*;
    use tracedraw_core::geometry::Point;

    const PANEL: &str = "docker_text_font";

    const FAMILIES: [(&str, &str); 2] = [("方寸黑", "Atlas Sans"), ("方寸宋", "Atlas Serif")];

    fn fixture() -> App {
        let mut app = App::headless();
        app.font_families = FAMILIES.map(|(name, _)| name.to_owned()).into();
        let previews = &mut app.font_previews;
        previews.refresh();
        for (family, alias) in FAMILIES {
            previews.fixture_infos.insert(family.into(), Some(FamilyInfo {
                english: Some(alias.into()),
                face_keys: vec![format!("{alias}-Regular"), format!("{family}|Regular")],
                ..Default::default()
            }));
        }
        previews.infos.clone_from(&previews.fixture_infos);
        app.settings.font_filter_open = false;
        app.settings.show_recent_fonts = true;
        app.settings.recent_fonts.clear();
        app.settings.font_manager.favorites.clear();
        app
    }

    #[test]
    fn picker_matches_both_names_and_keeps_the_full_catalogue() {
        let mut app = fixture();
        app.settings.font_english_names = false;
        app.settings.recent_fonts = vec!["方寸黑".into(), "方寸宋".into()];
        app.settings.font_manager.favorites.push("Atlas Serif-Regular".into());
        let mut st = ListState::default();
        let all = app.font_families.clone();
        assert_eq!(families(&mut app, &mut st, Group::All, all.clone(), ""), ["方寸宋","方寸黑"]);
        assert_eq!(families(&mut app, &mut st, Group::Recent, all.clone(), ""), ["方寸黑","方寸宋"]);
        assert_eq!(families(&mut app, &mut st, Group::Favourites, all.clone(), ""), ["方寸宋"]);
        for query in ["atLAS sEr", "寸宋"] {
            st.typed = Some(query.into());
            assert_eq!(families(&mut app, &mut st, Group::All, all.clone(), ""), ["方寸宋"]);
        }
        st.typed = Some("family 1234".into());
        app.settings.font_manager.favorites.clear();
        let catalogue = (0..1500).map(|i| format!("Family {i}")).collect();
        assert_eq!(families(&mut app, &mut st, Group::All, catalogue, ""), ["Family 1234"]);
    }

    fn draw(app: &mut App, ui: &mut Ui, open: bool) -> egui::Id {
        let id = ui.make_persistent_id(("font_list", PANEL));
        if open {
            egui::Popup::open_id(ui.ctx(), id.with("popup"));
            ui.memory_mut(|m| m.request_focus(id.with("field")));
        }
        if text_font_list(app, ui, PANEL, ui.available_width()) {
            app.apply_text_style();
        }
        id
    }

    // At the end of run_ui, egui swaps the completed popup into prev_pass.
    fn star_center(ctx: &egui::Context, popup: egui::Id, index: usize) -> Option<egui::Pos2> {
        let layer = egui::LayerId::new(egui::Order::Foreground, popup);
        ctx.viewport(|v| {
            v.prev_pass.widgets.get_layer(layer)
                .filter(|w| w.sense.senses_click() && w.rect.size() == Vec2::splat(20.0))
                .nth(index)
                .map(|w| w.rect.center())
        })
    }

    fn selected_font(app: &App, id: tracedraw_core::ShapeId) -> String {
        let shape = app.doc().find_shape(id).expect("text selection");
        let tracedraw_core::ShapeKind::Text { spans, .. } = &shape.kind else {
            panic!("text");
        };
        spans[0].font_family.clone()
    }

    fn enter_without_changing_family(current: &str, star_second: bool) {
        let mut app = fixture();
        app.start_text(Point::new(10., 15.), None);
        app.text_insert("Local sample");
        app.finish_text();
        let id = *app.selection.first().expect("text");
        app.text_font = current.into();
        app.apply_text_style();
        assert_eq!(selected_font(&app, id), current);
        let history = app.engine.undo_len();
        let ctx = crate::theme::ui_context();
        App::setup_context(&ctx);
        let frame = |app: &mut App, open, events| {
            let mut host = egui::Id::NULL;
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(320., 720.))),
                events,
                ..Default::default()
            };
            let mut out = ctx.run_ui(input, |ui| host = draw(app, ui, open));
            out.textures_delta.clear();
            host
        };
        let host = frame(&mut app, true, vec![]);
        for _ in 0..3 {
            frame(&mut app, false, vec![]);
        }
        let highlighted = || ctx.data(|d| d.get_temp::<ListState>(host)).unwrap().highlight;
        if star_second {
            assert_eq!(highlighted(), Some(1));
            let pos = star_center(&ctx, host.with("popup"), 1).expect("second family star");
            frame(&mut app, false, vec![egui::Event::PointerMoved(pos)]);
            for pressed in [true, false] {
                frame(&mut app, false, vec![egui::Event::PointerButton {
                    pos, pressed, button: egui::PointerButton::Primary,
                    modifiers: Default::default(),
                }]);
            }
            frame(&mut app, false, vec![egui::Event::PointerGone]);
            assert_eq!(app.settings.font_manager.favorites, ["Atlas Serif-Regular"]);
            assert_eq!(highlighted(), Some(0));
        } else {
            assert_eq!(highlighted(), None);
        }
        frame(&mut app, false, vec![egui::Event::Key {
            key: Key::Enter, physical_key: None, pressed: true, repeat: false,
            modifiers: Default::default(),
        }]);
        assert_eq!(selected_font(&app, id), current);
        if star_second {
            assert_eq!(app.settings.recent_fonts.first().map(String::as_str), Some(current));
        } else {
            assert!(app.settings.recent_fonts.is_empty());
            assert_eq!(app.engine.undo_len(), history);
        }
    }

    #[test]
    fn enter_does_not_replace_an_unlisted_document_font() {
        enter_without_changing_family("Missing local family", false);
    }

    #[test]
    fn enter_follows_the_starred_family_after_reordering() {
        enter_without_changing_family("方寸宋", true);
    }

    #[test]
    fn ui_pr396_shots() {
        let check = |width| {
            let mut app = fixture();
            app.start_text(Point::new(10., 15.), None);
            app.text_insert("Local sample");
            app.finish_text();
            let id = *app.selection.first().expect("text");
            let original = selected_font(&app, id);
            let history = app.engine.history_labels().0.len();
            let fallback = tracedraw_text::fonts().chosen_substitute("方寸宋");
            let ctx = crate::theme::ui_context();
            App::setup_context(&ctx);
            let frame = |app: &mut App, open, events| {
                let mut host = egui::Id::NULL;
                let mut out = ctx.run_ui(egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(width, 720.))),
                    events,
                    ..Default::default()
                }, |ui| {
                    host = draw(app, ui, open);
                    assert!(ui.min_rect().right() <= width + 1., "{:?}", ui.min_rect());
                });
                out.textures_delta.clear();
                host
            };
            let host = frame(&mut app, true, vec![]);
            let popup = host.with("popup");
            // Reproduce a catalogue change without touching global fonts.
            app.font_previews.generation = app.font_previews.generation.wrapping_sub(1);
            for _ in 0..3 {
                frame(&mut app, false, vec![]);
            }
            let bounds = ctx.memory(|m| m.area_rect(popup)).expect("font popup");
            assert!(bounds.width() <= width, "{bounds:?} vs {width}");
            let star = star_center(&ctx, popup, 0).expect("first family star");
            let click = |app: &mut App, pos| {
                frame(app, false, vec![egui::Event::PointerMoved(pos)]);
                for pressed in [true, false] {
                    frame(app, false, vec![egui::Event::PointerButton {
                        pos, button: egui::PointerButton::Primary, pressed,
                        modifiers: Default::default(),
                    }]);
                }
                frame(app, false, vec![egui::Event::PointerGone]);
            };
            click(&mut app, star);
            assert_eq!(app.settings.font_manager.favorites, ["Atlas Sans-Regular"]);
            assert!(egui::Popup::is_id_open(&ctx, popup));
            assert_eq!(app.engine.history_labels().0.len(), history);
            let state = || ctx.data(|d| d.get_temp::<ListState>(host)).unwrap();
            for (label, target) in [("font_manager.favorites", Group::Favourites), ("font_list.show_all", Group::All)] {
                let button = state().filter_hits.iter().find(|(l, _)| *l == tr(label)).unwrap().1;
                click(&mut app, button.center());
                assert_eq!(state().group, Some(target));
            }
            // A keyboard search and navigation only preview until Enter.
            frame(&mut app, false, vec![egui::Event::Text("ATlas".into())]);
            let key = |app: &mut App, key| {
                frame(app, false, vec![egui::Event::Key {
                    key, physical_key: None, pressed: true, repeat: false,
                    modifiers: Default::default(),
                }]);
            };
            key(&mut app, Key::ArrowDown);
            assert_eq!(state().highlight, Some(1));
            key(&mut app, Key::ArrowUp);
            assert_eq!(state().highlight, Some(0));
            key(&mut app, Key::ArrowDown);
            key(&mut app, Key::Enter);
            assert_eq!(selected_font(&app, id), "方寸宋");
            assert_eq!(app.settings.recent_fonts.first().map(String::as_str), Some("方寸宋"));
            assert_eq!(tracedraw_text::fonts().chosen_substitute("方寸宋"), fallback);
            assert_eq!(app.engine.history_labels().0.len(), history + 1);
            app.undo();
            assert_eq!(selected_font(&app, id), original);
        };
        for language in ["en", "zh-CN"] {
            crate::i18n::with_thread_language(language, || {
                for width in [180., 320.] {
                    check(width);
                }
            });
        }
        if std::env::var_os("FANGCUN_SHOTS").is_some() {
            let mut app = App::headless();
            app.settings.font_filter_open = false;
            app.settings.show_recent_fonts = true;
            if let Some(first) = app.font_families.first().cloned() {
                app.text_font = first.clone();
                if let Some(info) = app.font_previews.info(&first) {
                    app.settings.font_manager.favorites.extend(info.face_keys.first().cloned());
                }
            }
            crate::batch_shot::render("396", 354., 590., |ui| {
                draw(&mut app, ui, true);
            });
        }
    }
}
