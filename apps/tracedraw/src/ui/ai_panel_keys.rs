//! Local shortcuts only. Generating always goes through the existing review.
use super::{App, Ui, result_cards::card_id};
use crate::assistant::panel_input::ImeTracker;
use egui::{Event, Id, Key, Modifiers};

fn command_only(modifiers: Modifiers) -> bool {
    (modifiers.command || modifiers.ctrl) && !modifiers.shift && !modifiers.alt
}

fn allowed(app: &App, ui: &Ui, label: &str) -> bool {
    ui.is_enabled()
        && app.shortcut_editor.capture.is_none()
        && !crate::ui::keynav::takes_keys(ui.ctx())
        && ui.memory(|m| m.top_modal_layer().is_none())
        && !crate::shortcuts::taken_by_other(&app.settings.shortcuts, label, "aigen.local")
}

fn composing(ime: &mut ImeTracker, events: &[Event]) -> bool {
    ime.observe(events) || events.iter().any(|e| matches!(e, Event::Ime(_)))
}

fn submit_event(event: &Event) -> bool {
    matches!(event, Event::Key {key: Key::Enter, pressed:true, repeat:false, modifiers, ..} if command_only(*modifiers))
}

pub(super) fn review_requested(app: &App, ui: &Ui) -> bool {
    let id = Id::new("aigen_prompt");
    let tracker = id.with("image_ime");
    if !ui.memory(|m| m.has_focus(id)) {
        ui.data_mut(|d| d.remove::<ImeTracker>(tracker));
        return false;
    }
    let mut ime = ui
        .data(|d| d.get_temp::<ImeTracker>(tracker))
        .unwrap_or_default();
    let blocked = ui.input(|i| composing(&mut ime, &i.events));
    ui.data_mut(|d| d.insert_temp(tracker, ime));
    if blocked || !allowed(app, ui, "Ctrl+Enter") {
        return false;
    }
    ui.input_mut(|i| {
        let send = i.events.iter().any(submit_event);
        i.events.retain(|e| !matches!(e, Event::Key { key:Key::Enter, pressed:true, modifiers, .. } if command_only(*modifiers)));
        send
    })
}

pub(super) fn plain(app: &App, ui: &Ui, key: Key, label: &str) -> bool {
    allowed(app, ui, label)
        && !ui.ctx().text_edit_focused()
        && ui.input_mut(|i| {
            !i.events.iter().any(|e| matches!(e, Event::Ime(_)))
                && i.events.iter().any(|event| matches!(event, Event::Key {key: k, pressed: true, modifiers, ..} if *k == key && *modifiers == Modifiers::NONE))
                && i.consume_key(Modifiers::NONE, key)
        })
}

pub(super) fn step(app: &App, ui: &Ui, order: &[usize]) -> Option<usize> {
    let at = order
        .iter()
        .position(|&i| ui.memory(|m| m.has_focus(card_id(i))))?;
    let next = if plain(app, ui, Key::ArrowLeft, "Left") {
        at.checked_sub(1)?
    } else if plain(app, ui, Key::ArrowRight, "Right") {
        at + 1
    } else {
        return None;
    };
    ui.memory_mut(|m| m.move_focus(egui::FocusDirection::None));
    let index = *order.get(next)?;
    ui.memory_mut(|m| m.request_focus(card_id(index)));
    Some(index)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mods(command: bool, ctrl: bool, shift: bool, alt: bool) -> Modifiers {
        Modifiers {
            command,
            ctrl,
            shift,
            alt,
            ..Modifiers::NONE
        }
    }

    #[test]
    fn composition_blocks_shortcuts_through_the_end_event() {
        let mut ime = ImeTracker::default();
        let preedit = |text: &str| {
            Event::Ime(egui::ImeEvent::Preedit {
                text: text.into(),
                active_range_chars: None,
            })
        };
        assert!(composing(&mut ime, &[preedit("zi")]));
        assert!(composing(&mut ime, &[]));
        assert!(composing(&mut ime, &[preedit("")]));
        assert!(!composing(&mut ime, &[]));
    }

    #[test]
    fn accepts_ctrl_or_command_without_extra_modifiers() {
        assert!(command_only(mods(true, false, false, false)));
        assert!(command_only(mods(false, true, false, false)));
    }

    #[test]
    fn rejects_plain_shift_alt_and_missing_command() {
        for m in [
            mods(false, false, false, false),
            mods(true, false, true, false),
            mods(true, false, false, true),
            mods(false, true, true, true),
        ] {
            assert!(!command_only(m));
        }
    }

    #[test]
    fn submit_never_repeats_or_uses_a_release() {
        for (pressed, repeat, expected) in [
            (true, false, true),
            (true, true, false),
            (false, false, false),
        ] {
            let event = Event::Key {
                key: Key::Enter,
                physical_key: None,
                pressed,
                repeat,
                modifiers: Modifiers::COMMAND,
            };
            assert_eq!(submit_event(&event), expected);
        }
    }
}
