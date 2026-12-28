use crate::i18n::tr;
use crate::ui::btn_icons::Ib;

#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub(super) struct Dispatch {
    count: bool,
    quality: bool,
    pack: bool,
    recipient: String,
    note: String,
}

impl Dispatch {
    pub(super) fn ready(&self) -> bool {
        self.count && self.quality && self.pack
    }

    pub(super) fn slip(&self, number: &str, customer: &str, copies: Option<u32>) -> String {
        let mut lines = vec![
            tr("fc_ship.slip"),
            format!("{}: {number}", tr("fc_ticket.id")),
            format!("{}: {customer}", tr("fc_pay.customer")),
        ];
        if let Some(copies) = copies {
            lines.push(format!("{}: {copies}", tr("fc_ticket.copies")));
        }
        for (checked, label) in [
            (self.count, tr("fc_ship.count")),
            (self.quality, tr("fc_ship.quality")),
            (self.pack, tr("fc_ship.pack")),
        ] {
            let mark = if checked { "x" } else { " " };
            lines.push(format!("[{mark}] {label}"));
        }
        lines.push(format!("{}: {}", tr("fc_ship.recipient"), self.recipient));
        lines.join("\n")
    }
}

#[derive(Clone)]
struct Draft {
    recipient: String,
    note: String,
}

pub(super) fn show(ui: &mut egui::Ui, d: &mut Dispatch) -> bool {
    let key = ui.id().with("fc_dispatch");
    let mut changed = false;
    ui.collapsing(tr("fc_ship.title"), |ui| {
        changed |= ui.checkbox(&mut d.count, tr("fc_ship.count")).changed();
        changed |= ui.checkbox(&mut d.quality, tr("fc_ship.quality")).changed();
        changed |= ui.checkbox(&mut d.pack, tr("fc_ship.pack")).changed();

        let mut draft = ui
            .data(|data| data.get_temp::<Draft>(key))
            .unwrap_or_else(|| Draft {
                recipient: d.recipient.clone(),
                note: d.note.clone(),
            });
        ui.label(tr("fc_ship.recipient"));
        ui.add(egui::TextEdit::singleline(&mut draft.recipient).char_limit(64));
        ui.label(tr("fc_ship.note"));
        ui.add(egui::TextEdit::multiline(&mut draft.note).char_limit(512));
        if ui
            .add(Ib::with_text("menu.file.save", tr("fc_ship.save")))
            .clicked()
        {
            let recipient = draft.recipient.trim();
            let note = draft.note.trim();
            changed |= d.recipient != recipient || d.note != note;
            d.recipient = recipient.to_owned();
            d.note = note.to_owned();
            ui.data_mut(|data| data.remove::<Draft>(key));
        } else {
            ui.data_mut(|data| data.insert_temp(key, draft));
        }
    });
    changed
}
