//! Active-page trim size and document-wide bleed in Document Options.
use crate::app::{App, Units};
use crate::i18n::tr;
use crate::ui::{
    dialogs,
    field::NumField,
    keynav::ComboBox,
    panel_style,
    tips::{pair, RichTip},
};
use egui::Ui;
use tracedraw_core::{geometry::Size, Command};

fn converted(units: Units, value: f64, minimum: f64) -> Option<f64> {
    let mm = units.to_mm(value);
    mm.is_finite().then_some(mm.max(minimum))
}

fn dimension(
    ui: &mut Ui,
    units: Units,
    label: &str,
    tip: &str,
    mm: f64,
    minimum: f64,
) -> Option<f64> {
    // Escape can close Options before NumField sees the focus loss. A
    // draft left behind must not commit when the card next opens.
    let edit = ui.make_persistent_id(("page_spec_edit", label));
    let pass = ui.ctx().cumulative_pass_nr();
    ui.data_mut(|data| {
        if let Some((last, field)) = data.get_temp::<(u64, egui::Id)>(edit) {
            data.remove::<(u64, egui::Id)>(edit);
            if last + 1 < pass {
                data.remove::<String>(field);
                data.remove::<String>(field.with("shown"));
            }
        }
    });
    let mut value = units.from_mm(mm);
    let caption = ui.label(tr(label));
    let response = ui
        .add_sized(
            [ui.available_width().min(150.0), 22.0],
            NumField::new(&mut value)
                .unit_mm(units.mm())
                .speed(0.1)
                .max_decimals(6)
                .suffix(format!(" {}", units.short())),
        )
        .labelled_by(caption.id)
        .rich_tip(pair(label, tip));
    if response.has_focus() {
        ui.data_mut(|data| data.insert_temp(edit, (pass, response.id)));
    }
    #[cfg(test)]
    ui.data_mut(|d| d.insert_temp(egui::Id::new(("page_spec_field", label)), response.id));
    response
        .changed()
        .then(|| converted(units, value, minimum))
        .flatten()
}

fn resize(app: &mut App, size: Size) {
    if size != app.page_size() {
        app.resize_pages_about_centre(&[app.page], size, "Page Size");
    }
}

fn set_bleed(app: &mut App, bleed: f64) {
    if bleed != app.doc().metadata.bleed {
        let mut metadata = app.doc().metadata.clone();
        metadata.bleed = bleed;
        app.run(Command::SetMetadata { metadata });
    }
}

pub(super) fn card(app: &mut App, ui: &mut Ui) {
    panel_style::panel_card().show(ui, |ui| {
        panel_style::section_title(ui, &tr("options.trim_spec"));
        let mut size = app.page_size();
        let saved = &app.settings.page_sizes;
        let current = dialogs::paper_name(size, saved).unwrap_or_else(|| tr("options.custom_size"));
        let caption = ui.label(tr("options.size"));
        ComboBox::from_id_salt("trim_preset")
            .selected_text(current.clone())
            .width(ui.available_width().min(230.0))
            .truncate()
            .show_ui(ui, |ui| {
                if let Some((_, paper)) = dialogs::paper_preset_menu(ui, &current, saved) {
                    size = dialogs::paper_in_draft_orientation(paper, size);
                }
            })
            .response
            .labelled_by(caption.id)
            .rich_tip(pair("options.size", "options.size_tip"));
        if let Some(w) = dimension(
            ui,
            app.units,
            "dialog.width",
            "dialog.page_width_desc",
            size.width,
            1.0,
        ) {
            size.width = w;
        }
        if let Some(h) = dimension(
            ui,
            app.units,
            "dialog.height",
            "dialog.page_height_desc",
            size.height,
            1.0,
        ) {
            size.height = h;
        }
        resize(app, size);
        ui.checkbox(&mut app.show_page_border, tr("options.show_page_border"))
            .rich_tip(pair(
                "options.show_page_border",
                "options.show_page_border_tip",
            ));
        ui.separator();
        if let Some(b) = dimension(
            ui,
            app.units,
            "options.bleed",
            "options.bleed_tip",
            app.doc().metadata.bleed,
            0.0,
        ) {
            set_bleed(app, b);
        }
        ui.checkbox(&mut app.show_bleed, tr("options.show_bleed"))
            .rich_tip(pair("options.show_bleed", "options.show_bleed_tip"));
    });
}

#[cfg(test)]
mod tests {
    use super::super::{document_controls, OptionsSnapshot};
    use super::*;

    #[test]
    fn cancel_at_the_undo_limit_restores_trim_bleed_saved_state_and_redo() {
        let mut app = App::headless();
        let initial = app.doc().metadata.bleed;
        let size = app.page_size();
        set_bleed(&mut app, initial + 1.);
        set_bleed(&mut app, initial + 2.);
        app.engine.undo().unwrap();
        app.settings.undo_levels = 1;
        app.apply_runtime_settings();
        app.engine.mark_saved();
        let previous = app.engine.last_step_id();
        let history = app.engine.history_labels();
        assert_eq!((history.0.len(), history.1.len()), (1, 1));

        app.options_snapshot = Some(OptionsSnapshot::take(&app));
        assert!(document_controls(&mut app, |_| {}));
        assert!(!app.engine.in_preview());
        let trim = Size::new(size.width + 20., size.height);
        assert!(document_controls(&mut app, |app| resize(app, trim)));
        assert!(document_controls(&mut app, |app| set_bleed(app, initial + 3.)));
        assert_eq!(app.page_size(), trim);
        assert_eq!(app.doc().metadata.bleed, initial + 3.);
        app.options_snapshot.take().unwrap().restore(&mut app);

        assert!(!app.engine.in_preview());
        assert!(!app.engine.is_dirty());
        assert_eq!(app.page_size(), size);
        assert_eq!(app.doc().metadata.bleed, initial + 1.);
        assert_eq!(app.engine.last_step_id(), previous);
        assert_eq!(app.engine.history_labels(), history);
        app.engine.redo().unwrap();
        assert_eq!(app.doc().metadata.bleed, initial + 2.);
        assert_eq!(app.page_size(), size);
    }

    #[test]
    fn cancelling_a_parked_drawing_leaves_the_active_units_and_history_alone() {
        let mut app = App::headless();
        let first = app.active_doc;
        app.units = Units::Inches;
        let bleed = app.doc().metadata.bleed;
        app.options_snapshot = Some(OptionsSnapshot::take(&app));
        app.units = Units::Meters;
        assert!(document_controls(&mut app, |app| set_bleed(app, bleed + 3.)));
        let pending = app.options_snapshot.take().unwrap();

        app.new_document();
        app.units = Units::Points;
        set_bleed(&mut app, bleed + 5.);
        let revision = app.engine.revision();
        let step = app.engine.last_step_id();
        pending.restore(&mut app);
        assert_eq!(app.units, Units::Points);
        assert_eq!(app.doc().metadata.bleed, bleed + 5.);
        assert_eq!(app.engine.revision(), revision);
        assert_eq!(app.engine.last_step_id(), step);
        app.switch_document(first);
        assert_eq!(app.units, Units::Inches);
        assert_eq!(app.doc().metadata.bleed, bleed);
        assert!(!app.engine.in_preview());
    }

    #[test]
    fn undoing_a_preview_then_cancelling_allows_the_next_page_edit() {
        let mut app = App::headless();
        let bleed = app.doc().metadata.bleed;
        set_bleed(&mut app, bleed + 1.);
        app.engine.undo().unwrap();
        let original = app.engine.history_labels();

        app.options_snapshot = Some(OptionsSnapshot::take(&app));
        assert!(document_controls(&mut app, |app| set_bleed(app, bleed + 2.)));
        app.engine.undo().unwrap();
        assert_eq!(app.doc().metadata.bleed, bleed);
        app.options_snapshot.take().unwrap().restore(&mut app);
        assert!(!app.engine.in_preview());
        assert_eq!(app.engine.history_labels(), original);
        app.engine.redo().unwrap();
        assert_eq!(app.doc().metadata.bleed, bleed + 1.);

        app.options_snapshot = Some(OptionsSnapshot::take(&app));
        assert!(document_controls(&mut app, |app| set_bleed(app, bleed + 3.)));
        app.options_snapshot.take().unwrap().keep_document(&mut app);
        assert!(!app.engine.in_preview());
        assert_eq!(app.doc().metadata.bleed, bleed + 3.);
        app.engine.undo().unwrap();
        assert_eq!(app.doc().metadata.bleed, bleed + 1.);
    }

    #[test]
    fn options_leave_another_preview_and_later_edits_alone() {
        let mut app = App::headless();
        let bleed = app.doc().metadata.bleed;
        app.engine.begin_preview();
        set_bleed(&mut app, bleed + 2.);
        app.options_snapshot = Some(OptionsSnapshot::take(&app));
        assert!(!document_controls(&mut app, |app| set_bleed(app, bleed + 4.)));
        app.options_snapshot.take().unwrap().restore(&mut app);
        assert!(app.engine.in_preview());
        assert_eq!(app.doc().metadata.bleed, bleed + 2.);
        app.engine.withdraw_preview();
        assert_eq!(app.doc().metadata.bleed, bleed);

        // A different tool started a fresh preview before the dialog closed.
        app.options_snapshot = Some(OptionsSnapshot::take(&app));
        assert!(document_controls(&mut app, |app| set_bleed(app, bleed + 1.)));
        app.engine.withdraw_preview();
        app.engine.begin_preview();
        set_bleed(&mut app, bleed + 4.);
        app.options_snapshot.take().unwrap().restore(&mut app);
        assert!(app.engine.in_preview());
        assert_eq!(app.doc().metadata.bleed, bleed + 4.);
        app.engine.withdraw_preview();

        // Keeping one preview and opening another need not change revision.
        app.options_snapshot = Some(OptionsSnapshot::take(&app));
        assert!(document_controls(&mut app, |app| set_bleed(app, bleed + 1.)));
        let revision = app.engine.revision();
        app.engine.keep_preview();
        app.engine.begin_preview();
        assert_eq!(app.engine.revision(), revision);
        assert!(!document_controls(&mut app, |app| set_bleed(app, bleed + 4.)));
        app.options_snapshot.take().unwrap().restore(&mut app);
        assert!(app.engine.in_preview());
        app.engine.withdraw_preview();
        assert_eq!(app.doc().metadata.bleed, bleed + 1.);

        app.options_snapshot = Some(OptionsSnapshot::take(&app));
        assert!(document_controls(&mut app, |app| set_bleed(app, bleed + 2.)));
        let later = Size::new(app.page_size().width + 20., app.page_size().height);
        resize(&mut app, later);
        app.options_snapshot.take().unwrap().restore(&mut app);
        assert_eq!(app.page_size(), later);
        assert!(!app.engine.in_preview());
    }

    #[test]
    fn print_units_and_independent_undo_steps() {
        assert_eq!(converted(Units::Inches, 1.0, 1.0), Some(25.4));
        assert_eq!(converted(Units::Millimeters, -1.0, 1.0), Some(1.0));
        assert_eq!(converted(Units::Millimeters, -1.0, 0.0), Some(0.0));
        assert_eq!(converted(Units::Inches, f64::INFINITY, 0.0), None);
        let mut app = App::headless();
        let old = app.page_size();
        let bleed = app.doc().metadata.bleed;
        let size = Size::new(101.6, 152.4);
        assert_ne!(old, size);
        assert_eq!(
            dialogs::paper_name(Size::new(210.0, 297.0), &[]).as_deref(),
            Some("A4")
        );
        resize(&mut app, size);
        let new_bleed = converted(Units::Centimeters, 0.35, 0.0).unwrap();
        assert!((new_bleed - 3.5).abs() < 1e-9);
        set_bleed(&mut app, new_bleed);
        assert_eq!(app.doc().metadata.bleed, new_bleed);
        app.undo();
        assert_eq!(app.doc().metadata.bleed, bleed);
        assert_eq!(app.page_size(), size);
        app.undo();
        assert_eq!(app.page_size(), old);
    }

    #[test]
    fn converted_lengths_cover_print_units_and_reject_non_finite() {
        let is_mm = |v: Option<f64>, mm: f64| matches!(v, Some(x) if (x - mm).abs() < 1e-9);
        // Point (1/72 in) and pica (1/6 in) are the print units the trim and
        // bleed fields let people type, and neither was covered before.
        assert!(is_mm(converted(Units::Points, 72.0, 0.0), 25.4));
        assert!(is_mm(converted(Units::Picas, 6.0, 0.0), 25.4));
        // Metric units past millimetres and centimetres convert as well.
        assert!(is_mm(converted(Units::Meters, 0.21, 0.0), 210.0));
        // The minimum is applied after conversion, still in millimetres.
        assert!(is_mm(converted(Units::Points, 0.1, 1.0), 1.0));
        // Non-finite input is rejected instead of being clamped to the minimum.
        assert_eq!(converted(Units::Points, f64::NAN, 0.0), None);
        assert_eq!(converted(Units::Meters, f64::NEG_INFINITY, 0.0), None);
    }

    #[test]
    fn typed_dimensions_use_explicit_units_and_undo_on_the_active_page() {
        let ctx = crate::theme::ui_context();
        let mut app = App::headless();
        app.add_page();
        let original = app.page_size();
        let bleed = app.doc().metadata.bleed;
        let edit = |app: &mut App, units, label: &str, text: &str| {
            app.units = units;
            dialogs::tests::type_page_length(&ctx, label, text, |ui| card(app, ui));
        };
        edit(&mut app, Units::Millimeters, "dialog.width", "2 in");
        let width = Size::new(50.8, original.height);
        assert_eq!(app.page_size(), width);
        edit(&mut app, Units::Centimeters, "dialog.height", "125 mm");
        let trim = Size::new(50.8, 125.0);
        assert_eq!(app.page_size(), trim);
        assert_eq!(app.doc().pages[0].size, original);
        edit(&mut app, Units::Inches, "options.bleed", "3.25 mm");
        assert!((app.doc().metadata.bleed - 3.25).abs() < 1e-9);
        app.undo();
        assert_eq!(app.doc().metadata.bleed, bleed);
        assert_eq!(app.page_size(), trim);
        app.undo();
        assert_eq!(app.page_size(), width);
        app.undo();
        assert_eq!(app.page_size(), original);
        assert_eq!(app.doc().pages.len(), 2);
    }

    #[test]
    fn escaping_an_uncommitted_bleed_does_not_edit_the_next_drawing() {
        use egui::{Event, Id, Key, Modifiers};

        let ctx = crate::theme::ui_context();
        let frame = |app: &mut App, events| {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1400., 900.),
                )),
                events,
                ..Default::default()
            };
            let mut out = ctx.run_ui(input, |ui| {
                app.keyboard(ui.ctx());
                dialogs::show(app, ui.ctx());
            });
            out.textures_delta.clear();
        };
        let mut app = App::headless();
        app.add_page();
        let first = app.engine.instance();
        let bleed = app.doc().metadata.bleed;
        app.options_page = dialogs::OptionsPage::Bleed;
        app.dialog = dialogs::Dialog::Options;
        frame(&mut app, vec![]);
        frame(&mut app, vec![]);
        let key = Id::new(("page_spec_field", "options.bleed"));
        let field: Id = ctx.data(|data| data.get_temp(key)).unwrap();
        ctx.memory_mut(|m| m.request_focus(field));
        frame(&mut app, vec![]);
        frame(&mut app, vec![Event::Text("7".into())]);
        assert_eq!(
            ctx.data(|data| data.get_temp::<String>(field)).as_deref(),
            Some("7")
        );
        assert_eq!(app.doc().metadata.bleed, bleed);
        let escape = |pressed| Event::Key {
            key: Key::Escape,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers: Modifiers::NONE,
        };
        frame(&mut app, vec![escape(true)]);
        assert!(matches!(app.dialog, dialogs::Dialog::None));
        assert!(app.options_snapshot.is_none());
        assert_eq!(app.doc().metadata.bleed, bleed);
        frame(&mut app, vec![escape(false)]);

        // Require the same field to be drawn again, not a stale test id.
        ctx.data_mut(|data| data.remove::<Id>(key));
        app.new_document();
        assert_ne!(app.engine.instance(), first);
        app.units = Units::Centimeters;
        set_bleed(&mut app, 3.);
        let revision = app.engine.revision();
        app.dialog = dialogs::Dialog::Options;
        frame(&mut app, vec![]);
        frame(&mut app, vec![]);
        assert_eq!(ctx.data(|data| data.get_temp::<Id>(key)), Some(field));
        assert_eq!(app.doc().metadata.bleed, 3.);
        assert_eq!(app.engine.revision(), revision);
    }

    #[test]
    fn trim_presets_keep_orientation_and_reselection_adds_no_undo_step() {
        use crate::ui::dialogs::tests::click;
        use egui::{accesskit::Role, output::OutputEvent};

        let ctx = crate::theme::ui_context();
        ctx.enable_accesskit();
        let choose = |app: &mut App, name: &str| {
            let mut frame = |events| {
                let input = egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(340.0, 700.0),
                    )),
                    events,
                    ..Default::default()
                };
                let mut out = ctx.run_ui(input, |ui| card(app, ui));
                out.textures_delta.clear();
                out.platform_output
            };
            let tree = frame(vec![]).accesskit_update.unwrap();
            let (combo, current) = tree
                .nodes
                .iter()
                .find(|(_, n)| n.role() == Role::ComboBox && !n.is_disabled())
                .expect("trim preset list");
            assert_eq!(current.value(), Some("Wide stock"));
            frame(vec![click(*combo)]);
            let rows = frame(vec![]).accesskit_update.unwrap();
            let (row, _) = rows
                .nodes
                .iter()
                .find(|(_, n)| {
                    n.role() == Role::Button && n.label() == Some(name) && !n.is_disabled()
                })
                .expect("trim preset");
            let selected = frame(vec![click(*row)]);
            // A missed click would also leave the current size and history intact.
            assert!(selected.events.iter().any(|event| {
                matches!(event, OutputEvent::Clicked(info) if info.label.as_deref() == Some(name))
            }));
            egui::Popup::close_all(&ctx);
        };

        let mut app = App::headless();
        app.add_page();
        let other = app.doc().pages[0].size;
        set_bleed(&mut app, 3.25);
        let bleed = app.doc().metadata.bleed;
        // The menu recognises a saved size in either orientation.
        app.settings.page_sizes = vec![crate::settings::PageSizePreset {
            name: "Wide stock".into(),
            width_mm: 355.6,
            height_mm: 215.9,
        }];
        for (before, letter) in [
            (Size::new(215.9, 355.6), Size::new(215.9, 279.4)),
            (Size::new(355.6, 215.9), Size::new(279.4, 215.9)),
        ] {
            resize(&mut app, before);
            let revision = app.engine.revision();
            let undo = app.engine.undo_len();
            choose(&mut app, "Wide stock");
            assert_eq!(app.page_size(), before);
            assert_eq!(app.engine.revision(), revision);
            assert_eq!(app.engine.undo_len(), undo);
            choose(&mut app, "Letter");
            assert_eq!(app.page_size(), letter);
            assert_eq!(app.doc().pages[0].size, other);
            assert_eq!(app.doc().metadata.bleed, bleed);
            assert_eq!(app.engine.undo_len(), undo + 1);
            app.undo();
            assert_eq!(app.page_size(), before);
            assert_eq!(app.engine.undo_len(), undo);
        }
    }

    #[test]
    fn narrow_card_renders_without_editing() {
        let ctx = egui::Context::default();
        crate::theme::install_fonts_bundled(&ctx);
        let mut app = App::headless();
        let revision = app.engine.revision();
        for width in [180.0, 240.0, 340.0] {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(width, 700.0),
                )),
                ..Default::default()
            };
            let mut out = ctx.run_ui(input, |ui| {
                card(&mut app, ui);
                assert!(ui.min_rect().width() <= width + 1.0);
            });
            out.textures_delta.clear();
            assert!(!out.shapes.is_empty());
            assert_eq!(app.engine.revision(), revision);
        }
    }
}
