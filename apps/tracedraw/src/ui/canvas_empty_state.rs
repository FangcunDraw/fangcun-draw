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
    let team_id = id.with("team");
    let room = canvas.height() >= 290. && canvas.width() >= 240.;
    let mut expanded = room
        && ui
            .data(|d| d.get_temp::<bool>(team_id))
            .unwrap_or(app.settings.canvas_team_pending);
    let mut finish = false;
    egui::Area::new(id.with(("card", expanded)))
        .pivot(egui::Align2::CENTER_CENTER)
        .fixed_pos(canvas.center())
        .movable(false)
        .constrain_to(canvas)
        .show(ui.ctx(), |ui| {
            egui::Frame::group(ui.style())
                .fill(crate::theme::Tokens::panel())
                .show(ui, |ui| {
                    ui.set_width((canvas.width() - 40.).min(if expanded { 620. } else { 320. }));
                    if expanded {
                        egui::ScrollArea::vertical()
                            .id_salt(team_id)
                            .max_height((canvas.height() - 190.).min(420.))
                            .auto_shrink([false, true])
                            .show(ui, |ui| introduction(app, ui));
                        ui.add_space(6.);
                        ui.separator();
                    }
                    if room {
                        let label = tr(if expanded {
                            "welcome.team_start"
                        } else {
                            "welcome.team_meet"
                        });
                        if expanded {
                            ui.add_space(6.);
                            ui.vertical_centered(|ui| {
                                let button = egui::Button::new(
                                    egui::RichText::new(label.as_str()).strong().size(17.),
                                )
                                .min_size(egui::vec2(ui.available_width().min(200.), 44.));
                                if ui.add(button).rich_tip(&label).clicked() {
                                    expanded = false;
                                }
                            });
                            ui.add_space(8.);
                        } else if ui.link(label.as_str()).rich_tip(&label).clicked() {
                            expanded = true;
                        }
                    }
                    ui.horizontal_wrapped(|ui| {
                        if ui
                            .add(Ib::new("menu.file.new").small())
                            .rich_tip(tr("menu.file.new"))
                            .clicked()
                        {
                            finish = true;
                            app.request_new_document();
                        }
                        if ui
                            .add(Ib::new("menu.file.open").small())
                            .rich_tip(tr("menu.file.open"))
                            .clicked()
                        {
                            finish = true;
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
                            finish = true;
                            app.import();
                        }
                        if app.has_document()
                            && ui
                                .add(Ib::new("dialog.close").small())
                                .rich_tip(tr("dialog.close"))
                                .clicked()
                        {
                            finish = true;
                            ui.data_mut(|d| d.insert_temp(id, true));
                        }
                    });
                    ui.add(egui::Label::new(tr("welcome.canvas_drop_hint")).wrap());
                });
        });
    if room {
        ui.data_mut(|d| d.insert_temp(team_id, expanded && !finish));
        app.settings.canvas_team_pending = false;
    }
}

fn introduction(app: &mut App, ui: &mut Ui) {
    use super::thanks::{avatar, profile_url, TEAM};
    use egui::RichText;
    ui.add_space(8.);
    ui.vertical_centered(|ui| {
        ui.label(
            RichText::new("F A N G C U N   /   D R A W")
                .size(11.)
                .color(crate::theme::Tokens::text_dim()),
        );
        ui.add_space(4.);
        ui.add(egui::Label::new(RichText::new(tr("welcome.team_title")).strong().size(23.)).wrap());
    });
    let inset = if ui.available_width() >= 440. { 28 } else { 10 };
    egui::Frame::new()
        .inner_margin(egui::Margin::symmetric(inset, 22))
        .show(ui, |ui| {
            ui.add(egui::Label::new(RichText::new(tr("welcome.team_letter")).size(15.)).wrap());
        });
    let columns = ((ui.available_width() / 104.) as usize).clamp(1, TEAM.len());
    for row in TEAM.chunks(columns) {
        ui.columns(row.len(), |cells| {
            for (cell, person) in cells.iter_mut().zip(row) {
                cell.vertical_centered(|ui| {
                    if let Some(tex) = avatar(ui.ctx(), person) {
                        ui.add(egui::Image::new((tex.id(), egui::vec2(64., 64.))));
                    }
                    let url = profile_url(person.login);
                    if ui
                        .link(RichText::new(person.login).size(12.))
                        .on_hover_text(&url)
                        .clicked()
                    {
                        app.open_url(&url);
                    }
                });
            }
        });
        ui.add_space(6.);
    }
    ui.vertical_centered(|ui| {
        ui.label(RichText::new(tr("welcome.thanks_team")).strong());
        ui.add(
            egui::Label::new(
                RichText::new(tr("welcome.team_credit"))
                    .size(12.)
                    .color(crate::theme::Tokens::text_dim()),
            )
            .wrap(),
        );
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn first_canvas_meets_the_team_once_and_leaves_the_drawing_untouched() {
        let mut app = App::headless();
        app.show_welcome = false;
        app.settings.canvas_team_pending =
            crate::settings::Settings::first_run().canvas_team_pending;
        let ctx = crate::theme::ui_context();
        let revision = app.engine.revision();
        let frame = |app: &mut App, width| {
            let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
                show(
                    app,
                    ui,
                    Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(width, 600.)),
                );
            });
            out.textures_delta.clear();
        };
        frame(&mut app, 180.);
        assert!(app.settings.canvas_team_pending);
        frame(&mut app, 800.);
        frame(&mut app, 800.);
        assert!(!app.settings.canvas_team_pending);
        let id = Id::new((
            "empty_canvas_shortcuts",
            app.engine.instance(),
            app.has_document(),
        ))
        .with("team");
        assert_eq!(ctx.data(|d| d.get_temp::<bool>(id)), Some(true));
        ctx.data_mut(|d| d.insert_temp(id, false));
        frame(&mut app, 800.);
        assert_eq!(ctx.data(|d| d.get_temp::<bool>(id)), Some(false));
        assert_eq!(app.engine.revision(), revision);
        assert!(!crate::settings::Settings::default().canvas_team_pending);
    }

    #[test]
    fn team_letter_and_portraits_fit_compact_and_wide_cards() {
        let mut app = App::headless();
        let ctx = crate::theme::ui_context();
        for width in [200., 340., 620.] {
            let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
                ui.set_width(width);
                introduction(&mut app, ui);
                assert!(ui.min_rect().width() <= width + 1.);
            });
            out.textures_delta.clear();
        }
    }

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
