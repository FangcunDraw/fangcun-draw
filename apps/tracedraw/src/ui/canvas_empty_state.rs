//! Dismissible shortcuts for an empty workspace or drawing. File drops
//! continue through the normal application drop handler.
use crate::{
    app::App,
    i18n::tr,
    ui::{btn_icons::Ib, tips::RichTip},
};
use egui::{Id, Rect, Ui};

fn eligible(app: &App) -> bool {
    if app.show_welcome || !matches!(app.dialog, super::dialogs::Dialog::None) {
        return false;
    }
    !app.has_document()
        || (app.tool == crate::tools::Tool::Pick
            && app.selection.is_empty()
            && app.pixel_edit.is_none()
            && !app.editing_text()
            && matches!(app.drag, crate::app::Drag::None)
            && app.page_layers().iter().all(|l| l.shapes.is_empty()))
}

pub(super) fn show(app: &mut App, ui: &mut Ui, canvas: Rect) {
    if canvas.width() < 170. || canvas.height() < 155. || !eligible(app) {
        return;
    }
    let id = Id::new((
        "empty_canvas_shortcuts",
        app.engine.instance(),
        app.has_document(),
    ));
    if ui.data(|d| d.get_temp::<bool>(id)).unwrap_or(false)
        || ui.input(|i| !i.raw.hovered_files.is_empty() || !i.raw.dropped_files.is_empty())
    {
        return;
    }
    egui::Area::new(id.with("card"))
        .pivot(egui::Align2::CENTER_CENTER)
        .fixed_pos(canvas.center())
        .movable(false)
        .constrain_to(canvas)
        .show(ui.ctx(), |ui| {
            egui::Frame::group(ui.style())
                .fill(crate::theme::Tokens::panel())
                .show(ui, |ui| {
                    ui.set_width((canvas.width() - 36.).min(300.));
                    ui.horizontal_wrapped(|ui| {
                        if ui
                            .add(Ib::new("menu.file.new").small())
                            .rich_tip(tr("menu.file.new"))
                            .clicked()
                        {
                            app.request_new_document();
                        }
                        if ui
                            .add(Ib::new("menu.file.open").small())
                            .rich_tip(tr("menu.file.open"))
                            .clicked()
                        {
                            app.open_dialog();
                        }
                        if ui
                            .add(Ib::new("menu.file.import").small())
                            .rich_tip(tr("menu.file.import"))
                            .clicked()
                        {
                            if !app.has_document() {
                                app.new_document();
                            }
                            app.import();
                        }
                        if app.has_document()
                            && ui
                                .add(Ib::new("dialog.close").small())
                                .rich_tip(tr("dialog.close"))
                                .clicked()
                        {
                            ui.data_mut(|d| d.insert_temp(id, true));
                        }
                    });
                    ui.add(egui::Label::new(tr("welcome.canvas_drop_hint")).wrap());
                });
        });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn blank_card_leaves_drawing_tools_and_existing_artwork_alone() {
        let mut app = App::headless();
        app.show_welcome = false;
        assert!(eligible(&app));
        let ctx = crate::theme::ui_context();
        let revision = app.engine.revision();
        for width in [180., 340.] {
            let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
                show(
                    &mut app,
                    ui,
                    Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(width, 300.)),
                );
            });
            out.textures_delta.clear();
        }
        assert_eq!(app.engine.revision(), revision);
        app.new_shape(tracedraw_core::ShapeKind::Rect {
            rect: tracedraw_core::Rect::new(0., 0., 20., 20.),
            radius: 0.,
            corners: None,
        })
        .unwrap();
        app.select(vec![]);
        assert!(!eligible(&app));
        app.close_active_document();
        app.show_welcome = false;
        assert!(eligible(&app));
    }
}
