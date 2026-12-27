use super::fc_account::{money, Account};
use crate::{i18n::tr, ui::btn_icons::Ib};
use std::collections::BTreeMap;
use std::fmt::Write;

/// A ticket on display: its number, its billing and, when it came from a
/// quote, the quote's cost base in cents.
type Row<'a> = (&'a str, &'a Account, Option<u64>);

pub(super) fn show(ui: &mut egui::Ui, rows: &[Row]) -> Option<String> {
    let mut groups: BTreeMap<&str, Vec<Row>> = BTreeMap::new();
    let mut clients: BTreeMap<(&str, &str), Vec<Row>> = BTreeMap::new();
    let mut unpriced = 0;
    for &(id, account, base) in rows {
        if account.total.is_none() {
            unpriced += 1;
            continue;
        }
        let currency = account.currency.as_str();
        groups
            .entry(currency)
            .or_insert_with(Vec::new)
            .push((id, account, base));
        let name = account.customer.trim();
        if !name.is_empty() {
            clients
                .entry((currency, name))
                .or_insert_with(Vec::new)
                .push((id, account, base));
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
    entries: &[Row],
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
    // Cost and profit only cover the tickets that came from a quote.
    let (mut base, mut priced, mut priced_total) = (0_u64, 0_u32, 0_u64);
    for &(_, a, b) in entries {
        total = total.saturating_add(a.total.unwrap_or_default());
        paid = paid.saturating_add(a.paid());
        due = due.saturating_add(a.due().unwrap_or_default());
        if let Some(b) = b {
            base = base.saturating_add(b);
            priced += 1;
            priced_total = priced_total.saturating_add(a.total.unwrap_or_default());
        }
    }
    // A customer's statement never carries the shop's cost or profit.
    let gain = if client.is_none() && priced > 0 {
        let profit = priced_total.saturating_sub(base);
        let margin = if priced_total > 0 {
            profit as f64 / priced_total as f64 * 100.0
        } else {
            0.0
        };
        Some(format!(
            "  {} {} · {} {} ({margin:.1}%, {priced} {})",
            tr("fc_sum.cost"),
            money(base),
            tr("fc_sum.profit"),
            money(profit),
            tr("fc_sum.priced")
        ))
    } else {
        None
    };
    let summary = format!(
        "{} · {currency} ({})  {}{}",
        client.unwrap_or(&tr("fc_pay.all")),
        entries.len(),
        amounts(total, paid, due),
        gain.as_deref().unwrap_or_default()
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
        for &(id, a, _) in entries {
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
