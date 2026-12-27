use super::fc_account::{money, Account};
use crate::{i18n::tr, ui::btn_icons::Ib};
use std::collections::BTreeMap;
use std::fmt::Write;

pub(super) fn show(ui: &mut egui::Ui, rows: &[(&str, &Account)]) -> Option<String> {
    let mut groups = BTreeMap::new();
    let mut clients = BTreeMap::new();
    let mut unpriced = 0;
    for &(id, account) in rows {
        if account.total.is_none() {
            unpriced += 1;
            continue;
        }
        let currency = account.currency.as_str();
        groups
            .entry(currency)
            .or_insert_with(Vec::new)
            .push((id, account));
        let name = account.customer.trim();
        if !name.is_empty() {
            clients
                .entry((currency, name))
                .or_insert_with(Vec::new)
                .push((id, account));
        }
    }
    ui.strong(tr("fc_sum.title"));
    if unpriced > 0 {
        ui.small(format!("{} {unpriced}", tr("fc_sum.unpriced")));
    }
    for (currency, entries) in groups {
        section(ui, currency, None, &entries);
    }
    let mut print = None;
    if !clients.is_empty() {
        ui.collapsing(tr("fc_sum.clients"), |ui| {
            for ((currency, name), entries) in clients {
                if let Some(text) = section(ui, currency, Some(name), &entries) {
                    print = Some(text);
                }
            }
        });
    }
    print
}

fn section(
    ui: &mut egui::Ui,
    currency: &str,
    client: Option<&str>,
    entries: &[(&str, &Account)],
) -> Option<String> {
    let amounts = |total: u64, paid: u64, due: u64| {
        format!(
            "{} {}  {} {}  {} {}",
            tr("fc_pay.total"),
            money(total),
            tr("fc_pay.paid"),
            money(paid),
            tr("fc_pay.due"),
            money(due)
        )
    };
    let unknown = tr("fc_sum.unknown");
    let currency = if currency.is_empty() {
        unknown.as_str()
    } else {
        currency
    };
    let (mut total, mut paid, mut due) = (0_u64, 0_u64, 0_u64);
    for &(_, a) in entries {
        total = total.saturating_add(a.total.unwrap_or_default());
        paid = paid.saturating_add(a.paid());
        due = due.saturating_add(a.due().unwrap_or_default());
    }
    let summary = format!(
        "{} · {currency} ({})  {}",
        client.unwrap_or(&tr("fc_pay.all")),
        entries.len(),
        amounts(total, paid, due)
    );
    ui.horizontal_wrapped(|ui| {
        ui.label(&summary);
        let copy = ui
            .add(Ib::with_text(
                "menu.edit.copy",
                tr(if client.is_some() {
                    "fc_sum.copy"
                } else {
                    "fc_sum.internal"
                }),
            ))
            .clicked();
        let print = client.is_some()
            && ui
                .add(Ib::with_text("menu.file.print", tr("fc_sum.print")))
                .clicked();
        if !copy && !print {
            return None;
        }
        let title = tr(if client.is_some() {
            "fc_sum.clients"
        } else {
            "fc_sum.title"
        });
        let mut text = format!("{title}\n{summary}");
        for &(id, a) in entries {
            let detail = amounts(
                a.total.unwrap_or_default(),
                a.paid(),
                a.due().unwrap_or_default(),
            );
            let _ = write!(text, "\n{id}  {}  {detail}", a.customer.trim());
        }
        if copy {
            ui.ctx().copy_text(text.clone());
        }
        print.then_some(text)
    })
    .inner
}
