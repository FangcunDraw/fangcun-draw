//! A local queue of immutable production tickets with editable progress.
use crate::{app::App, i18n::tr, ui::btn_icons::Ib};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Job {
    number: String,
    text: String,
    stage: u8,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Register {
    jobs: Vec<Job>,
    #[serde(skip)]
    query: String,
    #[serde(skip)]
    filter: Option<u8>,
    #[serde(skip)]
    pending: Option<String>,
}

impl Register {
    pub(super) fn contains(&self, number: &str) -> bool {
        self.jobs
            .iter()
            .any(|j| j.number.eq_ignore_ascii_case(number.trim()))
    }
}

pub(super) fn record(app: &mut App, ui: &mut egui::Ui, number: &str, text: &str) {
    let number = number.trim();
    let book = &app.settings.fc_jobs;
    if book.contains(number) {
        ui.small(tr("fc_jobs.exists"));
    } else if book.jobs.len() >= 100 || text.chars().count() > 4096 {
        ui.small(tr("fc_jobs.limit"));
    } else if ui
        .add_enabled(
            !number.is_empty(),
            Ib::with_text("menu.file.save", tr("fc_jobs.add")),
        )
        .clicked()
    {
        let book = &mut app.settings.fc_jobs;
        book.jobs.push(Job {
            number: number.to_owned(),
            text: text.to_owned(),
            stage: 0,
        });
        book.query.clear();
        book.filter = None;
        if !app.settings.try_save() {
            app.settings.fc_jobs.jobs.pop();
            app.status = tr("fc_print.storage");
        } else {
            app.status = tr("fc_jobs.saved");
        }
    }
}

pub(super) fn show(app: &mut App, ui: &mut egui::Ui) {
    let book = &mut app.settings.fc_jobs;
    if book.jobs.is_empty() {
        return;
    }
    let stages = [
        tr("fc_jobs.wait"),
        tr("fc_jobs.making"),
        tr("fc_jobs.ready"),
        tr("fc_jobs.done"),
    ];
    let mut update = None;
    let mut print = None;
    let mut handover = None;
    egui::CollapsingHeader::new(format!("{} ({})", tr("fc_jobs.title"), book.jobs.len()))
        .id_salt("fc_jobs")
        .show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.selectable_value(&mut book.filter, None, tr("fc_jobs.all"));
                for (i, label) in stages.iter().enumerate() {
                    let n = book
                        .jobs
                        .iter()
                        .filter(|j| usize::from(j.stage) == i)
                        .count();
                    ui.selectable_value(&mut book.filter, Some(i as u8), format!("{label} {n}"));
                }
            });
            ui.add(egui::TextEdit::singleline(&mut book.query).hint_text(tr("fc_jobs.search")));
            let q = book.query.trim().to_lowercase();
            let visible: Vec<_> = book
                .jobs
                .iter()
                .enumerate()
                .rev()
                .filter(|(_, job)| {
                    book.filter.is_none_or(|s| s == job.stage)
                        && (q.is_empty() || job.text.to_lowercase().contains(&q))
                })
                .collect();
            if visible.is_empty() {
                ui.small(tr("fc_shift.none"));
                return;
            }
            let title = format!("{} ({})", tr("fc_shift.title"), visible.len());
            ui.strong(title.as_str());
            ui.horizontal_wrapped(|ui| {
                let copy = ui
                    .add(Ib::with_text("menu.edit.copy", tr("fc_shift.copy")))
                    .clicked();
                let save = ui
                    .add(Ib::with_text("menu.file.print", tr("fc_shift.print")))
                    .clicked();
                if copy || save {
                    let items: Vec<String> = visible
                        .iter()
                        .map(|(_, job)| {
                            let stage = stages
                                .get(usize::from(job.stage))
                                .map(String::as_str)
                                .unwrap_or("?");
                            format!(
                                "[ ] {} · {}
{}",
                                job.number,
                                stage,
                                job.text.lines().skip(1).collect::<Vec<_>>().join(
                                    "
"
                                )
                            )
                        })
                        .collect();
                    if copy {
                        ui.ctx().copy_text(format!(
                            "{title}
{}",
                            items.join(
                                "

"
                            )
                        ));
                    }
                    if save {
                        handover = Some((title, items));
                    }
                }
            });
            for (index, job) in visible {
                let label = stages
                    .get(usize::from(job.stage))
                    .map(String::as_str)
                    .unwrap_or("?");
                ui.push_id(&job.number, |ui| {
                    egui::CollapsingHeader::new(format!("{} · {label}", job.number))
                        .id_salt("job")
                        .show(ui, |ui| {
                            ui.label(job.text.as_str());
                            ui.horizontal_wrapped(|ui| {
                                for (i, name) in stages.iter().enumerate() {
                                    if ui
                                        .selectable_label(
                                            usize::from(job.stage) == i,
                                            name.as_str(),
                                        )
                                        .clicked()
                                    {
                                        update = Some((index, Some(i as u8)));
                                    }
                                }
                            });
                            ui.horizontal_wrapped(|ui| {
                                if ui
                                    .add(Ib::with_text("menu.edit.copy", tr("fc_ticket.copy")))
                                    .clicked()
                                {
                                    ui.ctx().copy_text(job.text.clone());
                                }
                                if ui
                                    .add(Ib::with_text("menu.file.print", tr("fc_print.ticket")))
                                    .clicked()
                                {
                                    print = Some(job.text.clone());
                                }
                                if ui
                                    .add(Ib::with_text("menu.edit.delete", tr("fc_hist.remove")))
                                    .clicked()
                                {
                                    book.pending = (book.pending.as_ref() != Some(&job.number))
                                        .then(|| job.number.clone());
                                }
                                if book.pending.as_ref() == Some(&job.number)
                                    && ui
                                        .add(Ib::with_text(
                                            "menu.edit.delete",
                                            tr("fc_hist.confirm"),
                                        ))
                                        .clicked()
                                {
                                    update = Some((index, None));
                                }
                            });
                        });
                });
            }
        });
    if let Some((index, stage)) = update {
        let old = book.jobs.clone();
        if let Some(stage) = stage {
            if let Some(job) = book.jobs.get_mut(index) {
                job.stage = stage;
            }
        } else {
            book.jobs.remove(index);
        }
        book.pending = None;
        if !app.settings.try_save() {
            app.settings.fc_jobs.jobs = old;
            app.status = tr("fc_print.storage");
        }
    }
    if let Some((title, items)) = handover {
        super::fc_print::handover(app, &title, &items);
    }
    if let Some(text) = print {
        super::fc_print::save(app, &text, true);
    }
}
