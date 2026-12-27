//! A local queue of immutable production tickets with editable progress.
use crate::{app::App, i18n::tr, ui::btn_icons::Ib};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Job {
    number: String,
    text: String,
    stage: u8,
    #[serde(default)]
    due: String,
    #[serde(default)]
    copies: Option<u32>,
    #[serde(default)]
    dispatch: super::fc_dispatch::Dispatch,
    #[serde(default)]
    account: super::fc_account::Account,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Register {
    jobs: Vec<Job>,
    #[serde(skip)]
    query: String,
    #[serde(skip)]
    balance: u8,
    #[serde(skip)]
    deadline: u8,
    #[serde(skip)]
    unchecked: bool,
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

pub(super) fn record(
    app: &mut App,
    ui: &mut egui::Ui,
    number: &str,
    text: &str,
    due: &str,
    copies: u32,
) {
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
            due: due.to_owned(),
            copies: Some(copies),
            dispatch: Default::default(),
            account: Default::default(),
        });
        book.query.clear();
        book.filter = None;
        book.balance = 0;
        book.deadline = 0;
        book.unchecked = false;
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
    let mut delivery = None;
    let mut due_change = None;
    let mut dispatch_change = None;
    let mut account_change = None;
    let mut update = None;
    let mut print = None;
    let mut handover = None;
    let mut statement = None;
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
            let today = jiff::Zoned::now().date();
            let state = |job: &Job| super::fc_deadline::classify(&job.due, job.stage, today);
            super::fc_deadline::filter(ui, &mut book.deadline, book.jobs.iter().map(state));
            ui.checkbox(&mut book.unchecked, tr("fc_ship.unchecked"));
            let filters = [
                tr("fc_pay.all"),
                tr("fc_pay.open"),
                tr("fc_pay.settled"),
                tr("fc_pay.unpriced"),
            ];
            ui.horizontal_wrapped(|ui| {
                for (i, label) in filters.iter().enumerate() {
                    ui.selectable_value(&mut book.balance, i as u8, label.as_str());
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
                        && (book.deadline == 0 || state(job) == book.deadline)
                        && (!book.unchecked || (job.stage != 3 && !job.dispatch.ready()))
                        && match book.balance {
                            1 => job.account.due().is_some_and(|n| n > 0),
                            2 => job.account.due() == Some(0),
                            3 => job.account.total.is_none(),
                            _ => true,
                        }
                        && (q.is_empty()
                            || job.text.to_lowercase().contains(&q)
                            || job.account.customer.to_lowercase().contains(&q))
                })
                .collect();
            if visible.is_empty() {
                ui.small(tr("fc_shift.none"));
                return;
            }
            let accounts: Vec<_> = visible
                .iter()
                .map(|(_, job)| (job.number.as_str(), &job.account))
                .collect();
            statement = super::fc_statement::show(ui, &accounts);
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
                    let deadline = super::fc_deadline::label(state(job));
                    let mut heading = format!("{} · {label}", job.number);
                    if !deadline.is_empty() {
                        heading.push_str(&format!(" · {deadline}"));
                    }
                    if job.dispatch.ready() {
                        heading.push_str(&format!(" · {}", tr("fc_ship.checked")));
                    }
                    egui::CollapsingHeader::new(heading)
                        .id_salt("job")
                        .show(ui, |ui| {
                            ui.label(job.text.as_str());
                            if job.stage != 3 {
                                if let Some(date) = super::fc_deadline::edit(ui, &job.due, today) {
                                    due_change = Some((index, date));
                                }
                            }
                            let mut dispatch = job.dispatch.clone();
                            if super::fc_dispatch::show(ui, &mut dispatch) {
                                dispatch_change = Some((index, dispatch));
                            }
                            if job.stage == 2 && !job.dispatch.ready() {
                                ui.small(tr("fc_ship.warning"));
                            }
                            ui.horizontal_wrapped(|ui| {
                                let copy = ui
                                    .add(Ib::with_text("menu.edit.copy", tr("fc_ship.copy")))
                                    .clicked();
                                let export = ui
                                    .add(Ib::with_text("menu.file.print", tr("fc_ship.print")))
                                    .clicked();
                                if copy || export {
                                    let slip = job.dispatch.slip(
                                        &job.number,
                                        &job.account.customer,
                                        job.copies,
                                    );
                                    if copy {
                                        ui.ctx().copy_text(slip.clone());
                                    }
                                    if export {
                                        delivery = Some(slip);
                                    }
                                }
                            });
                            let mut account = job.account.clone();
                            if super::fc_receipt::show(ui, &mut account) {
                                account_change = Some((index, account));
                            }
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
                                    && job.account.total.is_some()
                                {
                                    ui.colored_label(
                                        ui.visuals().error_fg_color,
                                        tr("fc_pay.delete_warn"),
                                    );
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
    if let Some((index, date)) = due_change {
        let old = std::mem::replace(&mut book.jobs[index].due, date);
        if !app.settings.try_save() {
            app.settings.fc_jobs.jobs[index].due = old;
            app.status = tr("fc_print.storage");
        } else {
            app.status = tr("fc_due.saved");
        }
    } else if let Some((index, dispatch)) = dispatch_change {
        book.pending = None;
        let old = std::mem::replace(&mut book.jobs[index].dispatch, dispatch);
        if !app.settings.try_save() {
            app.settings.fc_jobs.jobs[index].dispatch = old;
            app.status = tr("fc_print.storage");
        } else {
            app.status = tr("fc_ship.saved");
        }
    } else if let Some((index, account)) = account_change {
        book.pending = None;
        let old = std::mem::replace(&mut book.jobs[index].account, account);
        if !app.settings.try_save() {
            app.settings.fc_jobs.jobs[index].account = old;
            app.status = tr("fc_print.storage");
        } else {
            app.status = tr("fc_pay.saved");
        }
    } else if let Some((index, stage)) = update {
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
    if let Some(text) = delivery {
        super::fc_print::delivery(app, &text);
    }
    if let Some(text) = statement {
        super::fc_print::statement(app, &text);
    }
    if let Some(text) = print {
        super::fc_print::save(app, &text, true);
    }
}
