//! Tab and Shift+Tab move the keyboard focus inside the window that has
//! it (#1258), for every window and area: the floating panels, the Font
//! Manager, the palette windows, the effect picker, macro forms, the
//! dialogs and the rest. egui hands the focus on in the order the widgets
//! were drawn over the whole screen, so from a window's last control (or
//! with nothing focused) it went to the next window drawn, or round to
//! the menu bar, drawn first, whose File menu then took the keys.
//!
//! Here, at the end of a frame with a Tab, the place the focus should go
//! is worked out from the widgets of the focused widget's own layer:
//! the next (Shift+Tab: the previous) control in visual row order, and
//! past the last (Shift+Tab: before the first) its first (last) input
//! box, or its first (last) control when it has none. With nothing
//! focused, Tab goes to the first input box of the window on top (Shift+
//! Tab to its last). The main window counts as one window without its
//! menu bar: Tab never lands there, and with nothing focused and no
//! window open it enters Get Started or stays with the drawing (Tab
//! steps through objects). The next frame puts the focus there before
//! anything is drawn, as egui's own move (Shift+Tab or past the end)
//! lands only then. A control that keeps Tab for itself (a code editor
//! typing a tab) keeps the focus; with a menu or a list open nothing
//! changes. See `docs/behavior/shortcuts.md`, Modal dialogs.

use egui::{Context, Id, LayerId, Order, Rect};

/// Where a Tab of the last frame sends the focus.
#[derive(Clone, Copy, Debug)]
struct Pending {
    /// The focused widget when the Tab came.
    from: Option<Id>,
    /// The widget to focus; `None`: no widget (the drawing keeps Tab).
    to: Option<Id>,
    /// The layer the focus moves in.
    layer: LayerId,
}

fn pending_id() -> Id {
    Id::new("tab_focus_pending")
}

fn start_id() -> Id {
    Id::new("tab_focus_start")
}

fn menu_bar_id() -> Id {
    Id::new("tab_focus_menu_bar")
}

fn welcome_id() -> Id {
    Id::new("tab_focus_welcome")
}

/// The Get Started page shares the background layer with the drawing.
/// Keep its first and last enabled actions for this frame only.
pub(super) fn set_welcome_actions(ctx: &Context, actions: &[egui::Response]) {
    let mut enabled = actions.iter().filter(|r| r.enabled());
    if let Some(first) = enabled.next() {
        let last = enabled.next_back().unwrap_or(first);
        ctx.data_mut(|d| d.insert_temp(welcome_id(), (first.id, last.id)));
    }
}

/// Takes over a move egui still hands to the next widget drawn.
fn sink_id() -> Id {
    Id::new("tab_focus_sink")
}

/// The menu bar's place this frame: its controls are left out of the
/// main window's Tab order.
pub fn set_menu_bar(ctx: &Context, rect: Rect) {
    ctx.data_mut(|d| d.insert_temp(menu_bar_id(), rect));
}

/// Before anything of the frame is drawn: the focus goes where the last
/// frame's Tab sends it, unless the focused control kept the Tab (the
/// focus is still where it was); then the focus the frame starts with is
/// kept for [`end`].
pub fn begin(ctx: &Context) {
    let pending = ctx.data_mut(|d| {
        d.remove::<(Id, Id)>(welcome_id());
        let p = d.get_temp::<Pending>(pending_id());
        d.remove::<Pending>(pending_id());
        p
    });
    if let Some(p) = pending {
        let now = ctx.memory(|m| m.focused());
        // From nothing focused the Tab always moves; from a control
        // only when it let the Tab go (egui moved the focus on).
        let moved = p.from.is_none() || now != p.from;
        if moved && !egui::Popup::is_any_open(ctx) {
            ctx.memory_mut(|m| {
                m.interested_in_focus(sink_id(), p.layer);
                match p.to {
                    Some(id) => m.request_focus(id),
                    None => {
                        if let Some(f) = m.focused() {
                            m.surrender_focus(f);
                        }
                    }
                }
            });
        }
    }
    let focused = ctx.memory(|m| m.focused());
    ctx.data_mut(|d| d.insert_temp(start_id(), focused));
}

/// Forward (false) or backward (true) navigation. On macOS Ctrl can be
/// held without Command, so shift_only() would also match Ctrl+Shift+Tab.
pub(crate) fn navigation_tab(event: &egui::Event) -> Option<bool> {
    let egui::Event::Key {
        key: egui::Key::Tab,
        pressed: true,
        modifiers,
        ..
    } = event else {
        return None;
    };
    match *modifiers {
        egui::Modifiers::NONE => Some(false),
        egui::Modifiers::SHIFT => Some(true),
        _ => None,
    }
}

/// Read raw events because a key handler may have taken the Tab already.
fn tab_pressed(ctx: &Context) -> Option<bool> {
    ctx.input(|i| i.raw.events.iter().rev().find_map(navigation_tab))
}

/// The next widget in a layer's Tab order (`back`: the previous one),
/// going round to the first input box (the last) past the end. `inputs`
/// says which of `list` are input boxes. `from` is not in `list`: the
/// first (last) input box.
fn step(list: &[Id], inputs: &[bool], from: Option<Id>, back: bool) -> Option<Id> {
    let first_input = || {
        list.iter()
            .zip(inputs)
            .find(|(_, b)| **b)
            .map(|(id, _)| *id)
            .or(list.first().copied())
    };
    let last_input = || {
        list.iter()
            .zip(inputs)
            .rfind(|(_, b)| **b)
            .map(|(id, _)| *id)
            .or(list.last().copied())
    };
    let Some(i) = from.and_then(|f| list.iter().position(|id| *id == f)) else {
        return if back { last_input() } else { first_input() };
    };
    if back {
        if i == 0 {
            last_input()
        } else {
            list.get(i - 1).copied()
        }
    } else if i + 1 < list.len() {
        list.get(i + 1).copied()
    } else {
        first_input()
    }
}

/// Trailing actions are often allocated first. Reorder contiguous controls
/// on the same baseline only, preserving the order of separate columns.
fn visual_rows(items: &mut [(Id, Rect)], rtl: bool) {
    let mut rest = items;
    while let Some((_, first)) = rest.first() {
        let y = first.center().y;
        let count = rest.iter().take_while(|(_, r)| (r.center().y - y).abs() <= 2.0).count().max(1);
        let (row, next) = rest.split_at_mut(count);
        row.sort_by(|(_, a), (_, b)| {
            let order = a.center().x.total_cmp(&b.center().x);
            if rtl { order.reverse() } else { order }
        });
        rest = next;
    }
}

/// Draw inside the actual hit area so a scroll viewport clips the ring too.
/// The two contrasting edges stay visible on dark and light surfaces.
fn keyboard_ring(ctx: &Context, tab: bool) {
    let key = Id::new("panel_keyboard_navigation");
    if tab || ctx.input(|i| i.pointer.any_pressed()) {
        ctx.data_mut(|d| d.insert_temp(key, tab));
    }
    let Some(id) = ctx.memory(|m| m.focused()) else { return };
    if !ctx.data(|d| d.get_temp::<bool>(key).unwrap_or_default()) {
        return;
    }
    let Some(response) = ctx.read_response(id) else { return };
    let rect = response.interact_rect;
    if !response.enabled() || rect.width().min(rect.height()) < 6.0 {
        return;
    }
    let painter = ctx.layer_painter(response.layer_id).with_clip_rect(rect);
    for (inset, color) in [(0., egui::Color32::BLACK), (1., egui::Color32::WHITE)] {
        painter.rect_stroke(rect.shrink(inset), 2., (1., color), egui::StrokeKind::Inside);
    }
}

/// After everything of the frame is drawn: with a Tab pressed, the place
/// the next frame puts the focus.
pub fn end(ctx: &Context) {
    let pressed = tab_pressed(ctx);
    keyboard_ring(ctx, pressed.is_some());
    let Some(back) = pressed else {
        return;
    };
    if egui::Popup::is_any_open(ctx) {
        return;
    }
    let start: Option<Id> = ctx.data(|d| d.get_temp(start_id())).flatten();
    let menu_bar: Option<Rect> = ctx.data(|d| d.get_temp(menu_bar_id()));
    let in_menu_bar = |layer: LayerId, r: Rect| {
        layer == LayerId::background() && menu_bar.is_some_and(|m| m.contains_rect(r))
    };
    let visible: Vec<LayerId> = ctx.memory(|m| {
        let areas = m.areas();
        m.layer_ids()
            .filter(|l| areas.is_visible(l))
            .collect::<Vec<_>>()
    });
    let rtl = crate::i18n::is_rtl();
    let found = ctx.viewport(|v| {
        let widgets = &v.this_pass.widgets;
        let focusable = |layer: LayerId| -> Vec<Id> {
            let mut items: Vec<_> = widgets
                .get_layer(layer)
                .filter(|w| w.enabled && w.sense.is_focusable())
                .filter(|w| !in_menu_bar(layer, w.rect))
                .map(|w| (w.id, w.rect))
                .collect();
            visual_rows(&mut items, rtl);
            items.into_iter().map(|(id, _)| id).collect()
        };
        match start {
            Some(s) => {
                let w = widgets.get(s).or_else(|| v.prev_pass.widgets.get(s))?;
                // The menu bar keeps its own keys.
                if in_menu_bar(w.layer_id, w.rect) {
                    return None;
                }
                Some((w.layer_id, focusable(w.layer_id)))
            }
            None => {
                // The selection bar is part of the drawing. It should not
                // take Tab from the canvas just because a shape is selected.
                let selection_bar = super::selection_bar::area_id();
                let top = [Order::Foreground, Order::Middle]
                    .into_iter()
                    .find_map(|o| {
                        visible
                            .iter()
                            .rev()
                            .filter(|l| l.order == o && l.id != selection_bar)
                            .filter(|l| !super::notifications::is_area(l.id))
                            .map(|l| (*l, focusable(*l)))
                            .find(|(_, ids)| !ids.is_empty())
                    });
                Some(top.unwrap_or((LayerId::background(), Vec::new())))
            }
        }
    });
    let Some((layer, list)) = found else {
        return;
    };
    let to = if start.is_none() && layer == LayerId::background() {
        // An open window takes priority. Otherwise the drawing keeps
        // Tab unless the Get Started page is visible in its place.
        ctx.data(|d| d.get_temp::<(Id, Id)>(welcome_id()))
            .map(|(first, last)| if back { last } else { first })
    } else {
        let inputs: Vec<bool> = list
            .iter()
            .map(|id| egui::TextEdit::load_state(ctx, *id).is_some())
            .collect();
        match step(&list, &inputs, start, back) {
            Some(id) => Some(id),
            None => return,
        }
    };
    ctx.data_mut(|d| {
        d.insert_temp(
            pending_id(),
            Pending {
                from: start,
                to,
                layer,
            },
        )
    });
    ctx.request_repaint();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tab_goes_round_to_the_first_input_box() {
        let ids: Vec<Id> = (0..4).map(|i| Id::new(("w", i))).collect();
        // A button, two boxes, a button.
        let inputs = [false, true, true, false];
        assert_eq!(step(&ids, &inputs, Some(ids[0]), false), Some(ids[1]));
        assert_eq!(step(&ids, &inputs, Some(ids[3]), false), Some(ids[1]));
        assert_eq!(step(&ids, &inputs, Some(ids[1]), true), Some(ids[0]));
        assert_eq!(step(&ids, &inputs, Some(ids[0]), true), Some(ids[2]));
        assert_eq!(step(&ids, &inputs, None, false), Some(ids[1]));
        assert_eq!(step(&ids, &inputs, None, true), Some(ids[2]));
        // No box: the first and last controls.
        let none = [false; 4];
        assert_eq!(step(&ids, &none, Some(ids[3]), false), Some(ids[0]));
        assert_eq!(step(&ids, &none, Some(ids[0]), true), Some(ids[3]));
        assert_eq!(step(&[], &[], None, false), None);
    }
}

#[test]
fn tab_and_reverse_tab_follow_visual_actions() {
    let make = |x, y| (Id::new((x, y)), Rect::from_center_size(
        egui::pos2(x as f32, y as f32), egui::vec2(20., 20.)));
    let mut row = [make(150, 12), make(120, 12), make(90, 13), make(20, 40)];
    for rtl in [false, true] {
        visual_rows(&mut row, rtl);
        let ids = row.map(|(id, _)| id);
        assert_eq!(ids[0], if rtl { make(150, 12).0 } else { make(90, 13).0 });
        assert_eq!(ids[3], make(20, 40).0);
        for pair in ids.windows(2) {
            assert_eq!(step(&ids, &[false; 4], Some(pair[0]), false), Some(pair[1]));
            assert_eq!(step(&ids, &[false; 4], Some(pair[1]), true), Some(pair[0]));
        }
    }
}

#[test]
fn panel_keyboard_ring_shots() {
    crate::batch_shot::render("492", 180., 84., |ui| {
        ui.horizontal(|ui| {
            ui.button(crate::i18n::tr("dialog.cancel")).request_focus();
            let _ = ui.button(crate::i18n::tr("dialog.ok"));
        });
        keyboard_ring(ui.ctx(), true);
    });
}
