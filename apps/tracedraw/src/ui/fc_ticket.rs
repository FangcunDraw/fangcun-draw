use crate::i18n::tr;
use crate::ui::btn_icons::Ib;

#[derive(Clone, Default)]
struct Draft {
    order: String,
    material: String,
    due: String,
    notes: String,
    copied_at: Option<f64>,
}

pub(super) fn show(ui: &mut egui::Ui, copies: u32, dimensions: &str) {
    // The caller scopes this UI to the current artwork.
    let key = ui.id();
    let mut draft = ui.data(|d| d.get_temp::<Draft>(key)).unwrap_or_default();
    let title = tr("fc_ticket.title");
    let order = tr("fc_ticket.id");
    let material = tr("fc_ticket.material");
    let due = tr("fc_ticket.due");
    let notes = tr("fc_ticket.notes");
    let count = format!("{}: {copies}", tr("fc_ticket.copies"));
    let size = format!("{}: {dimensions}", tr("fc_ticket.size"));

    ui.label(count.as_str());
    ui.label(size.as_str());
    for (label, value) in [
        (&order, &mut draft.order),
        (&material, &mut draft.material),
        (&due, &mut draft.due),
    ] {
        ui.label(label.as_str());
        if ui.text_edit_singleline(value).changed() {
            draft.copied_at = None;
        }
    }
    ui.label(notes.as_str());
    if ui.text_edit_multiline(&mut draft.notes).changed() {
        draft.copied_at = None;
    }

    let now = ui.input(|i| i.time);
    let button = Ib::with_text("menu.edit.copy", tr("fc_ticket.copy"));
    if ui
        .add_enabled(!draft.order.trim().is_empty(), button)
        .clicked()
    {
        ui.ctx().copy_text(format!(
            "{title}\n{order}: {}\n{material}: {}\n{due}: {}\n{count}\n{size}\n{notes}: {}",
            draft.order.trim(),
            draft.material.trim(),
            draft.due.trim(),
            draft.notes.trim()
        ));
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
    ui.data_mut(|d| d.insert_temp(key, draft));
}
