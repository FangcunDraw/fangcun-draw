use crate::{i18n::tr, ui::btn_icons::Ib};

const LIMIT: usize = 50;

impl History {
    pub(super) fn len(&self) -> usize {
        self.entries.len()
    }

    /// Add the entries of `other` not held yet (same name and text).
    /// Returns (added, skipped).
    pub(super) fn merge_from(&mut self, other: History) -> (usize, usize) {
        let (mut added, mut skipped) = (0, 0);
        for entry in other.entries {
            let held = self
                .entries
                .iter()
                .any(|e| e.name == entry.name && e.text == entry.text);
            if held || self.entries.len() >= LIMIT {
                skipped += 1;
            } else {
                self.entries.push(entry);
                added += 1;
            }
        }
        (added, skipped)
    }
}

#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub(crate) struct History {
    entries: Vec<Entry>,
    #[serde(skip)]
    name: String,
    #[serde(skip)]
    search: String,
    #[serde(skip)]
    pending: Option<usize>,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
struct Entry {
    name: String,
    text: String,
}

pub(super) fn show(
    ui: &mut egui::Ui,
    history: &mut History,
    current: Option<&str>,
) -> Option<String> {
    let mut print = None;
    ui.collapsing(tr("fc_hist.title"), |ui| {
        let text = current.unwrap_or_default().trim();
        let warning = if history.entries.len() >= LIMIT {
            Some("fc_hist.full")
        } else if text.is_empty() {
            Some("fc_hist.empty")
        } else if history
            .entries
            .iter()
            .any(|entry| entry.text == text && entry.name == history.name.trim())
        {
            Some("fc_hist.duplicate")
        } else {
            None
        };
        ui.add(
            egui::TextEdit::singleline(&mut history.name)
                .char_limit(32)
                .hint_text(tr("fc_hist.name")),
        );
        let save = Ib::with_text("menu.file.save", tr("fc_hist.save"));
        if ui.add_enabled(warning.is_none(), save).clicked() {
            history.entries.push(Entry {
                name: history.name.trim().to_owned(),
                text: text.to_owned(),
            });
            history.name.clear();
            history.search.clear();
            history.pending = None;
        }
        if let Some(key) = warning {
            ui.label(tr(key));
        }
        if history.entries.is_empty() {
            return;
        }
        let search =
            egui::TextEdit::singleline(&mut history.search).hint_text(tr("fc_hist.search"));
        if ui.add(search).changed() {
            history.pending = None;
        }
        let query = history.search.trim().to_lowercase();
        let mut remove = None;
        for (index, entry) in history.entries.iter().enumerate().rev() {
            if !query.is_empty()
                && !entry.name.to_lowercase().contains(&query)
                && !entry.text.to_lowercase().contains(&query)
            {
                continue;
            }
            ui.separator();
            if !entry.name.is_empty() {
                ui.strong(entry.name.as_str());
            }
            ui.label(entry.text.as_str());
            ui.horizontal_wrapped(|ui| {
                let copy = Ib::with_text("menu.edit.copy", tr("fc_hist.copy"));
                if ui.add(copy).clicked() {
                    ui.ctx().copy_text(entry.text.clone());
                }
                if ui
                    .add(Ib::with_text("menu.file.print", tr("fc_print.quote")))
                    .clicked()
                {
                    print = Some(entry.text.clone());
                }
                let delete = Ib::with_text("menu.edit.delete", tr("fc_hist.remove"));
                if ui.add(delete).clicked() {
                    history.pending = (history.pending != Some(index)).then_some(index);
                }
                if history.pending == Some(index) {
                    let confirm = Ib::with_text("menu.edit.delete", tr("fc_hist.confirm"));
                    if ui.add(confirm).clicked() {
                        remove = Some(index);
                    }
                }
            });
        }
        if let Some(index) = remove {
            history.entries.remove(index);
            history.pending = None;
        }
    });
    print
}
