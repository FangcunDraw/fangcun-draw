use super::{tr, App, RichTip, TagChip, Ui};
use crate::assistant::presets::{self, Preset, PINNED};
use crate::ui::btn_icons::Ib;

#[derive(Clone)]
struct Drag(Preset);

pub(super) fn actions(ui: &mut Ui, preset: &Preset) -> bool {
    let grip = ui
        .add(egui::Label::new("::").sense(egui::Sense::drag()))
        .rich_tip(tr("preset.drag_hint"));
    if grip.drag_started() {
        grip.dnd_set_drag_payload(Drag(preset.clone()));
        ui.ctx().request_repaint();
    }
    let key = if preset.pinned {
        "preset.unpin"
    } else {
        "preset.pin"
    };
    ui.add(Ib::selectable_text(preset.pinned, "sessions.pin", tr(key)).small())
        .rich_tip(tr(key))
        .clicked()
}

pub(super) fn show(app: &mut App, ui: &mut Ui, categories: &[String], filter: Option<&str>) {
    let selected = &mut app.assistant_panel.preset_filter;
    let narrow = ui.available_width() < 260.;
    let dragging = egui::DragAndDrop::payload::<Drag>(ui.ctx()).is_some();
    let mut change = None;
    if narrow && !dragging {
        let title = match filter {
            None => tr("preset.category_all"),
            Some(PINNED) => tr("sessions.pinned"),
            Some(category) => category.to_owned(),
        };
        crate::ui::keynav::ComboBox::from_id_salt("command_category")
            .named("preset.category_hint")
            .width(ui.available_width())
            .truncate()
            .selected_text(title)
            .show_ui(ui, |ui| {
                ui.selectable_value(selected, None, tr("preset.category_all"));
                ui.selectable_value(selected, Some(PINNED.into()), tr("sessions.pinned"));
                for category in categories {
                    ui.selectable_value(selected, Some(category.clone()), category.as_str());
                }
            })
            .response
            .rich_tip(tr("preset.category_hint"));
    } else {
        ui.horizontal_wrapped(|ui| {
            if TagChip::filter(
                ui,
                "preset.category_all",
                &tr("preset.category_all"),
                filter.is_none(),
            )
            .clicked()
            {
                *selected = None;
            }
            if TagChip::filter(
                ui,
                "sessions.pinned",
                &tr("sessions.pinned"),
                filter == Some(PINNED),
            )
            .clicked()
            {
                *selected = Some(PINNED.into());
            }
            for category in categories {
                let target = TagChip::filter(
                    ui,
                    "preset.category_hint",
                    category,
                    filter == Some(category.as_str()),
                );
                if target.clicked() {
                    *selected = Some(category.clone());
                }
                if target.dnd_hover_payload::<Drag>().is_some() {
                    ui.painter().line_segment(
                        [target.rect.left_bottom(), target.rect.right_bottom()],
                        egui::Stroke::new(2., crate::theme::link_color()),
                    );
                }
                if let Some(drag) = target.dnd_release_payload::<Drag>() {
                    change = presets::move_command(
                        &mut app.settings.assistant_presets,
                        &drag.0,
                        category,
                    );
                }
            }
        });
    }
    if let Some(change) = change {
        app.assistant_panel.preset_move_undo = Some(change);
        app.save_settings();
    }
    if app.assistant_panel.preset_move_undo.is_some()
        && ui
            .add(Ib::with_text("menu.edit.undo", tr("preset.undo")).small())
            .rich_tip(tr("preset.undo"))
            .clicked()
    {
        if let Some(change) = app.assistant_panel.preset_move_undo.take() {
            if presets::undo_move(&mut app.settings.assistant_presets, change) {
                app.save_settings();
            }
        }
    }
}

#[test]
fn category_picker_stays_inside_a_narrow_panel() {
    let mut app = App::headless();
    let ctx = crate::theme::ui_context();
    let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
        ui.set_width(180.);
        show(&mut app, ui, &["Example".into()], None);
        assert!(ui.min_rect().width() <= 181.);
    });
    out.textures_delta.clear();
}
