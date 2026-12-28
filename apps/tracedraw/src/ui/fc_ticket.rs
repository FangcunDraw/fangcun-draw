use crate::i18n::{tr, trf};
use crate::ui::btn_icons::Ib;

#[derive(Clone, Default)]
struct Draft {
    order: String,
    material: String,
    due: String,
    notes: String,
    copied_at: Option<f64>,
}

pub(super) fn show(
    ui: &mut egui::Ui,
    copies: u32,
    pages: u32,
    dimensions: &str,
    app: &mut crate::app::App,
    deal: Option<&crate::tracecut_nest::Deal>,
) -> Option<String> {
    // The caller scopes this UI to the current artwork.
    let key = ui.id();
    let mut draft = ui.data(|d| d.get_temp::<Draft>(key)).unwrap_or_default();
    let title = tr("fc_ticket.title");
    let order = tr("fc_ticket.id");
    let material = tr("fc_ticket.material");
    let due = tr("fc_ticket.due");
    let notes = tr("fc_ticket.notes");
    let count = format!("{}: {copies}", tr("fc_ticket.copies"));
    let page_count = trf("fc_ticket.pages", &[("n", &pages.to_string())]);
    let size = format!("{}: {dimensions}", tr("fc_ticket.size"));

    ui.label(count.as_str());
    ui.label(page_count.as_str());
    ui.label(size.as_str());
    if let Some(deal) = deal {
        ui.label(trf(
            "fc_ticket.deal",
            &[("v", &format!("{:.2} {}", deal.total, deal.currency))],
        ));
    }
    ui.horizontal(|ui| {
        ui.label(order.as_str());
        // Reserve u64::MAX as the exhausted state so IDs never repeat.
        let available = draft.order.trim().is_empty() && app.settings.fc_next_order < u64::MAX;
        if ui
            .add_enabled(
                available,
                Ib::with_text("menu.file.new", tr("fc_ticket.auto")),
            )
            .clicked()
        {
            let today = jiff::Zoned::now().date().to_string();
            // The counter counts within one day; the next day starts over.
            let taken = |seq: u32| {
                app.settings
                    .fc_jobs
                    .contains(&super::fc_order::number(&today, seq))
            };
            let seq = super::fc_order::next_seq(
                &today,
                &app.settings.fc_order_day,
                u64::min(app.settings.fc_next_order, u64::from(u32::MAX)) as u32,
                taken,
            );
            if let Some(seq) = seq {
                let (was_next, was_day) = (
                    app.settings.fc_next_order,
                    app.settings.fc_order_day.clone(),
                );
                app.settings.fc_next_order = u64::from(seq) + 1;
                app.settings.fc_order_day = today.clone();
                if app.settings.try_save() {
                    draft.order = super::fc_order::number(&today, seq);
                } else {
                    app.settings.fc_next_order = was_next;
                    app.settings.fc_order_day = was_day;
                    app.status = tr("fc_print.storage");
                }
            }
            draft.copied_at = None;
        }
    });
    if ui.text_edit_singleline(&mut draft.order).changed() {
        draft.copied_at = None;
    }
    if !app.settings.fc_materials.items.is_empty() {
        crate::ui::keynav::ComboBox::from_id_salt("order_stock")
            .named("f.order.library")
            .width(ui.available_width())
            .selected_text(tr("f.order.library"))
            .show_ui(ui, |ui| {
                for item in &app.settings.fc_materials.items {
                    if ui
                        .selectable_value(
                            &mut draft.material,
                            item.name.clone(),
                            item.name.as_str(),
                        )
                        .changed()
                    {
                        draft.copied_at = None;
                    }
                }
            });
    }
    ui.small(tr("fc_due.hint"));
    for (label, value) in [(&material, &mut draft.material), (&due, &mut draft.due)] {
        ui.label(label.as_str());
        if ui.text_edit_singleline(value).changed() {
            draft.copied_at = None;
        }
    }
    ui.label(notes.as_str());
    ui.horizontal_wrapped(|ui| {
        ui.label(tr("fc_ticket.templates"));
        for key in [
            "fc_ticket.laminate",
            "fc_ticket.banner",
            "fc_ticket.board",
            "f.order.cut",
            "fc_ticket.lightbox",
        ] {
            // A ticked template is a whole line of the notes.
            let template = tr(key);
            let mut on = super::fc_order::has_template(&draft.notes, &template);
            if ui.checkbox(&mut on, template.as_str()).changed() {
                draft.notes = super::fc_order::set_template(&draft.notes, &template, on);
                draft.copied_at = None;
            }
        }
    });
    if ui.text_edit_multiline(&mut draft.notes).changed() {
        draft.copied_at = None;
    }

    let text: String = format!(
        "{title}\n{order}: {}\n{material}: {}\n{due}: {}\n{page_count}\n{count}\n{size}\n{notes}: {}",
        draft.order.trim(),
        draft.material.trim(),
        draft.due.trim(),
        draft.notes.trim()
    );
    super::fc_jobs::record(
        app,
        ui,
        &draft.order,
        &text,
        draft.due.trim(),
        copies,
        pages,
        deal,
    );
    let now = ui.input(|i| i.time);
    let button = Ib::with_text("menu.edit.copy", tr("fc_ticket.copy"));
    if ui
        .add_enabled(!draft.order.trim().is_empty(), button)
        .clicked()
    {
        ui.ctx().copy_text(text.clone());
        draft.copied_at = Some(now);
    }
    if let Some(at) = draft.copied_at {
        let remaining = at + 2.0 - now;
        if remaining > 0.0 {
            ui.label(tr("fc_ticket.sent"));
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_secs_f64(remaining));
        } else {
            draft.copied_at = None;
        }
    }
    let export = ui
        .add_enabled(
            !draft.order.trim().is_empty(),
            Ib::with_text("menu.file.export", tr("fc_ticket.json")),
        )
        .clicked();
    if export {
        let ticket = super::fc_order::Ticket {
            number: draft.order.trim().to_owned(),
            material: draft.material.trim().to_owned(),
            due: draft.due.trim().to_owned(),
            copies,
            pages,
            size: dimensions.to_owned(),
            notes: draft.notes.trim().to_owned(),
        };
        super::fc_print::save_text(
            app,
            super::fc_order::to_json(&ticket),
            "JSON",
            "json",
            "production-ticket.json",
        );
    }
    if ui
        .add_enabled(
            !draft.order.trim().is_empty(),
            Ib::with_text("menu.file.export", tr("f.order.text")),
        )
        .clicked()
    {
        super::fc_print::save_text(app, text.clone(), "TXT", "txt", "production-ticket.txt");
    }
    if ui
        .add_enabled(
            !draft.order.trim().is_empty(),
            Ib::with_text("menu.file.print", tr("f.order.preview")),
        )
        .clicked()
    {
        ui.ctx()
            .data_mut(|d| d.insert_temp(preview_key(), text.clone()));
    }
    let print = ui
        .add_enabled(
            !draft.order.trim().is_empty(),
            Ib::with_text("menu.file.print", tr("fc_print.ticket")),
        )
        .clicked();
    ui.data_mut(|d| d.insert_temp(key, draft));
    print.then_some(text)
}

pub(super) fn preview_key() -> egui::Id {
    egui::Id::new("production_ticket_preview")
}

/// The ticket is a separate drawing, leaving the source page count intact.
pub(super) fn sheet(text: &str) -> Result<tracedraw_core::Document, String> {
    use tracedraw_core::{
        geometry::{Point, Size},
        Color, Command, Engine, Fill, Shape, ShapeKind, TextSpan,
    };
    let mut engine = Engine::new(crate::app::App::localized_document(
        tr("fc_ticket.title"),
        Size::new(210.0, 297.0),
    ));
    let layer = engine
        .document()
        .pages
        .first()
        .and_then(|p| p.layers.first())
        .map(|l| l.id)
        .ok_or_else(|| tr("fc_ticket.title"))?;
    let (title, body) = text.split_once('\n').unwrap_or((text, ""));
    for (s, y, h, size) in [(title, 18.0, 18.0, 19.0), (body, 40.0, 239.0, 11.0)] {
        let mut shape = Shape::new(
            engine.new_shape_id(),
            ShapeKind::Text {
                spans: vec![TextSpan::new(s, "Arial", size)],
                origin: Point::new(18.0, y),
                frame: Some(Size::new(174.0, h)),
                align: Default::default(),
                para: Default::default(),
                on_path: None,
            },
        );
        shape.fill = Fill::Solid(Color::BLACK);
        shape.stroke = None;
        engine
            .run(&Command::AddShape { layer, shape })
            .map_err(|e| e.to_string())?;
    }
    Ok(engine.document().clone())
}

#[cfg(test)]
mod tests {
    #[test]
    fn preview_has_a_title_and_a_body_on_one_a4_page() {
        let doc = super::sheet("Order\nFC-001\nBoard").unwrap();
        assert_eq!(doc.pages.len(), 1);
        assert_eq!(doc.pages[0].size.width, 210.0);
        assert_eq!(doc.pages[0].layers[0].shapes.len(), 2);
    }
}
