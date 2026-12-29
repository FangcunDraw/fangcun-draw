//! Compact access to the active group. The vertical strip still handles drag,
//! context actions and adding or reopening panels.
use super::{click_tab, tab_fill, tab_icon, tab_name};
use crate::app::{App, DockerPlace, DockerTab};
use crate::i18n::tr;
use crate::panel_tabs::{KeyboardOutcome, MAX_TABS, TabBar, TabId, TabKey, TabSpec};
use crate::theme::Tokens;
use crate::ui::tips::RichTip;
use egui::{Id, Key, Rect, Sense, Ui, pos2, vec2};

const HEIGHT: f32 = 29.;
const MORE: f32 = 28.;

fn model(count: usize) -> Option<TabBar> {
    // Localized titles are drawn verbatim. Only stable numeric keys go in
    // the bounded navigation model, so changing language cannot lose a tab.
    let specs = (0..count.min(MAX_TABS))
        .map(|i| TabSpec::new(TabId::new(i as u32), &i.to_string(), false, false))
        .collect::<Result<_, _>>()
        .ok()?;
    TabBar::new(specs).ok()
}

fn step(index: usize, count: usize, key: TabKey) -> Option<usize> {
    // A rolling window keeps columns larger than MAX_TABS navigable.
    let mut bar = model(3)?;
    bar.select(TabId::new(1)).ok()?;
    let KeyboardOutcome::Selection(id) = bar.keyboard(key, 3) else {
        return None;
    };
    (index + count + id.raw() as usize - 1).checked_rem(count)
}

fn tab_id(place: DockerPlace, lower: bool, tab: DockerTab) -> Id {
    // A pinned front can put the clicked tab in both rows in one frame.
    Id::new(("panel_tab_pill", place as u8, lower, tab.key()))
}

fn pill(
    ui: &mut Ui,
    area: Rect,
    id: Id,
    tab: DockerTab,
    active: bool,
    compact: bool,
) -> egui::Response {
    let name = tab_name(tab);
    let response = ui.interact(area, id, Sense::click()).rich_tip(&name);
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel, true, active, &name)
    });
    let painter = ui.painter().with_clip_rect(area.intersect(ui.clip_rect()));
    painter.rect_filled(area, 10., tab_fill(active, response.hovered()));
    if active {
        painter.hline(
            (area.left() + 6.)..=(area.right() - 6.),
            area.bottom() - 1.,
            egui::Stroke::new(2., Tokens::accent()),
        );
    }
    if response.has_focus() {
        painter.rect_stroke(
            area,
            10.,
            egui::Stroke::new(1., Tokens::text()),
            egui::StrokeKind::Inside,
        );
        ui.memory_mut(|m| {
            m.set_focus_lock_filter(
                response.id,
                egui::EventFilter {
                    horizontal_arrows: true,
                    ..Default::default()
                },
            )
        });
    }
    let center = if compact {
        area.center()
    } else {
        pos2(area.left() + 13., area.center().y)
    };
    if let Some(icon) = tab_icon(tab) {
        icon(&painter, Rect::from_center_size(center, vec2(16., 16.)));
    }
    if !compact || tab_icon(tab).is_none() {
        let x = if compact {
            area.left() + 4.
        } else {
            area.left() + 24.
        };
        let label = Rect::from_min_max(pos2(x, area.top()), area.right_bottom() - vec2(3., 0.));
        let color = if active && crate::theme::theme() == crate::theme::Theme::HighContrast {
            crate::theme::on_highlight()
        } else {
            Tokens::text()
        };
        painter
            .with_clip_rect(label.intersect(ui.clip_rect()))
            .text(
                label.left_center(),
                egui::Align2::LEFT_CENTER,
                name,
                egui::FontId::proportional(12.),
                color,
            );
    }
    response
}

pub(super) fn show(
    app: &mut App,
    ui: &mut Ui,
    place: DockerPlace,
    front: DockerTab,
    mut room: Rect,
) -> Rect {
    if place.edge() != DockerPlace::Right || room.height() < HEIGHT + 64. || room.width() < 64. {
        return room;
    }
    let lower = app.docker_in_lower(place, front);
    // The column captures both fronts before drawing the upper row. If it
    // moved a tab down, focus its new pill after registering the lower hit
    // area, so the click outside that area cannot surrender the new focus.
    let moved_here = app.docker_below(place).filter(|t| lower && *t != front);
    let front = moved_here.unwrap_or(front);
    let tabs: Vec<_> = app
        .docker_column(place)
        .0
        .iter()
        .copied()
        .filter(|t| app.docker_in_lower(place, *t) == lower)
        .collect();
    let Some(current) = tabs.iter().position(|t| *t == front) else {
        return room;
    };
    if tabs.len() < 2 {
        return room;
    }
    let Some(bar) = model(tabs.len()) else {
        return room;
    };
    let strip = Rect::from_min_size(room.min, vec2(room.width(), HEIGHT));
    room.min.y += HEIGHT;
    ui.painter().rect_filled(strip, 0., Tokens::tab_strip());
    let width = strip.width() - 4.;
    let compact = app.settings.docker_tabs_icons_only || width < 216.;
    let visible = bar.visible_count(width as u32, if compact { 32 } else { 82 }, MORE as u32);
    let count = visible.visible.max(1);
    let overflow = count < tabs.len();
    let item = ((width - if overflow { MORE } else { 0. }) / count as f32).min(if compact {
        42.
    } else {
        142.
    });
    let start = (current + 1).saturating_sub(count);
    let mut next = None;
    for (k, tab) in tabs.iter().copied().enumerate().skip(start).take(count) {
        let area = Rect::from_min_size(
            strip.min + vec2(2. + item * (k - start) as f32, 2.),
            vec2(item - 2., HEIGHT - 4.),
        );
        let resp = pill(
            ui,
            area,
            tab_id(place, lower, tab),
            tab,
            k == current,
            compact,
        );
        if resp.clicked() || moved_here == Some(tab) {
            resp.request_focus();
            next = Some(tab);
        }
        if resp.has_focus() {
            let key = ui.input_mut(|i| {
                // Modified arrows can belong to a user-defined shortcut.
                let key = i.events.iter().find_map(|event| match event {
                    egui::Event::Key {
                        key,
                        pressed: true,
                        modifiers,
                        ..
                    } if modifiers.is_none() && matches!(key, Key::ArrowLeft | Key::ArrowRight) => {
                        Some(*key)
                    }
                    _ => None,
                })?;
                i.consume_key(egui::Modifiers::NONE, key)
                    .then_some(if key == Key::ArrowRight {
                        TabKey::Right
                    } else {
                        TabKey::Left
                    })
            });
            if let Some(tab) = key
                .and_then(|key| step(k, tabs.len(), key))
                .and_then(|i| tabs.get(i))
            {
                next = Some(*tab);
            }
        }
    }
    if overflow {
        let area = Rect::from_min_size(
            strip.right_top() + vec2(-MORE - 2., 2.),
            vec2(MORE, HEIGHT - 4.),
        );
        let resp = ui
            .interact(
                area,
                Id::new(("panel_tab_more", place as u8, lower)),
                Sense::click(),
            )
            .rich_tip(tr("docker.more_open_tabs"));
        resp.widget_info(|| {
            egui::WidgetInfo::labeled(egui::WidgetType::Button, true, tr("docker.more_open_tabs"))
        });
        if resp.hovered() || resp.has_focus() {
            ui.painter().rect_filled(area, 6., Tokens::tab_active());
        }
        for dx in [-5., 0., 5.] {
            ui.painter()
                .circle_filled(area.center() + vec2(dx, 0.), 1.6, Tokens::text());
        }
        egui::Popup::menu(&resp)
            .style(crate::ui::menus::menu_popup_style)
            .show(|ui| {
                egui::ScrollArea::vertical()
                    .max_height(340.)
                    .show(ui, |ui| {
                        for (i, tab) in tabs.iter().copied().enumerate() {
                            if (start..start + count).contains(&i) {
                                continue;
                            }
                            let name = tab_name(tab);
                            if ui.selectable_label(false, &name).rich_tip(&name).clicked() {
                                next = Some(tab);
                                ui.close();
                            }
                        }
                    });
            });
    }
    if let Some(tab) = next.filter(|t| *t != front) {
        click_tab(app, place, tab);
        // Keep focus here unless the destination row can claim it.
        let target =
            if app.docker_place(tab) == Some(place) && app.docker_in_lower(place, tab) == lower {
                tab
            } else {
                front
            };
        ui.memory_mut(|m| {
            m.request_focus(tab_id(place, lower, target));
            m.move_focus(egui::FocusDirection::None);
        });
        ui.ctx().request_repaint();
    }
    room
}

#[cfg(test)]
mod tests {
    use super::*;
    fn example() -> App {
        let mut app = App::headless();
        app.open_dockers = vec![
            DockerTab::Objects,
            DockerTab::Properties,
            DockerTab::Undo,
            DockerTab::Pages,
            DockerTab::Text,
            DockerTab::Transformations,
        ];
        app.show_dockers = true;
        app.docker_tab = DockerTab::Objects;
        app
    }
    #[test]
    fn modified_arrows_and_a_pinned_front_keep_the_original_focus() {
        let ctx = crate::theme::ui_context();
        let mut app = example();
        let place = DockerPlace::Right;
        let id = tab_id(place, false, DockerTab::Objects);
        app.set_docker_locked(DockerTab::Objects, true);
        let mut frame = |modifiers: Option<egui::Modifiers>| {
            let area = Rect::from_min_size(egui::Pos2::ZERO, vec2(320., 180.));
            let mut input = egui::RawInput {
                screen_rect: Some(area),
                ..Default::default()
            };
            if let Some(modifiers) = modifiers {
                input.events.push(egui::Event::Key {
                    key: Key::ArrowRight,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers,
                });
            }
            let mut out = ctx.run_ui(input, |ui| {
                let front = app.docker_tab;
                show(&mut app, ui, place, front, area);
            });
            out.textures_delta.clear();
            app.docker_below(place)
        };
        frame(None);
        ctx.memory_mut(|m| m.request_focus(id));
        frame(None);
        assert_eq!(frame(Some(egui::Modifiers::SHIFT)), None);
        assert_eq!(
            frame(Some(egui::Modifiers::NONE)),
            Some(DockerTab::Properties)
        );
        assert_eq!(ctx.memory(|m| m.focused()), Some(id));
    }

    #[test]
    fn pinned_click_moves_once_and_arrows_follow_the_lower_tab() {
        let ctx = crate::theme::ui_context();
        let mut app = example();
        let place = DockerPlace::Right;
        app.stack_docker(DockerTab::Undo, place);
        app.set_docker_locked(DockerTab::Objects, true);
        let frame = |app: &mut App, events| {
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(420., 760.))),
                events,
                ..Default::default()
            };
            let mut out = ctx.run_ui(input, |ui| super::super::dockers(app, ui, place));
            out.textures_delta.clear();
        };
        frame(&mut app, vec![]);
        frame(&mut app, vec![]);
        let upper = tab_id(place, false, DockerTab::Properties);
        let lower = tab_id(place, true, DockerTab::Properties);
        let pos = ctx.read_response(upper).expect("upper tab").rect.center();
        for pressed in [true, false] {
            frame(
                &mut app,
                vec![
                    egui::Event::PointerMoved(pos),
                    egui::Event::PointerButton {
                        pos,
                        pressed,
                        button: egui::PointerButton::Primary,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
            );
        }
        assert!(app.show_dockers);
        assert_eq!(app.docker_tab, DockerTab::Objects);
        assert_eq!(app.docker_below(place), Some(DockerTab::Properties));
        assert_eq!(ctx.memory(|m| m.focused()), Some(lower));
        frame(&mut app, vec![]);
        assert!(ctx.read_response(lower).expect("lower tab").rect.top() > pos.y);
        assert_eq!(ctx.memory(|m| m.focused()), Some(lower));
        frame(
            &mut app,
            vec![egui::Event::Key {
                key: Key::ArrowRight,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
        );
        assert!(app.show_dockers);
        assert_eq!(app.docker_tab, DockerTab::Objects);
        assert_eq!(app.docker_below(place), Some(DockerTab::Undo));
        assert_eq!(
            ctx.memory(|m| m.focused()),
            Some(tab_id(place, true, DockerTab::Undo))
        );
    }

    #[test]
    fn ui_pr372_shots() {
        let ctx = crate::theme::ui_context();
        let mut app = example();
        let place = DockerPlace::Right;
        let mut frame = |width: f32, key: Option<Key>| {
            let area = Rect::from_min_size(egui::Pos2::ZERO, vec2(width, 145.));
            let mut input = egui::RawInput {
                screen_rect: Some(area),
                ..Default::default()
            };
            if let Some(key) = key {
                input.events.push(egui::Event::Key {
                    key,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: Default::default(),
                });
            }
            let mut out = ctx.run_ui(input, |ui| {
                let front = app.docker_tab;
                let body = show(&mut app, ui, place, front, area);
                assert_eq!(body.top(), HEIGHT);
                assert_eq!(body.width(), width);
            });
            out.textures_delta.clear();
            let id = tab_id(place, false, app.docker_tab);
            if key.is_some() {
                assert_eq!(ctx.memory(|m| m.focused()), Some(id));
            }
            if key.is_none() {
                assert!(area.contains_rect(ctx.read_response(id).expect("active tab").rect));
            }
            app.docker_tab
        };
        frame(180., None);
        ctx.memory_mut(|m| m.request_focus(tab_id(place, false, DockerTab::Objects)));
        frame(180., None);
        assert_eq!(frame(180., Some(Key::ArrowRight)), DockerTab::Properties);
        assert_eq!(frame(180., Some(Key::ArrowRight)), DockerTab::Undo);
        assert_eq!(frame(180., Some(Key::ArrowLeft)), DockerTab::Properties);
        assert_eq!(frame(560., None), DockerTab::Properties);
        assert_eq!(frame(320., Some(Key::ArrowLeft)), DockerTab::Objects);
        assert_eq!(
            frame(180., Some(Key::ArrowLeft)),
            DockerTab::Transformations
        );
        assert_eq!(frame(180., None), DockerTab::Transformations);
        assert_eq!(step(14, 15, TabKey::Right), Some(0));
        let mut sample = example();
        crate::batch_shot::render("372", 340., 380., |ui| {
            super::super::dockers(&mut sample, ui, place);
        });
    }
}
