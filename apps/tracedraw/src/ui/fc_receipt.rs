use super::fc_account::{money, parse_money, Account};
use crate::i18n::tr;
use crate::ui::btn_icons::Ib;
use crate::ui::time_text::DisplayFormat;

#[derive(Clone, Default)]
struct Draft {
    customer: String,
    currency: String,
    total: String,
    amount: String,
    note: String,
    invalid: bool,
    undo: bool,
}

fn field(ui: &mut egui::Ui, key: &str, value: &mut String) {
    ui.label(tr(key));
    ui.add(egui::TextEdit::singleline(value).char_limit(64));
}

// The draft and exported amounts retain the plain decimal syntax.
fn amount_label(format: DisplayFormat, cents: u64) -> String {
    format.number(&money(cents))
}

pub(super) fn show(ui: &mut egui::Ui, account: &mut Account) -> bool {
    // The caller scopes the UI to one order.
    let key = ui.id().with("fc_receipt");
    let mut draft = ui
        .data(|d| d.get_temp::<Draft>(key))
        .unwrap_or_else(|| Draft {
            customer: account.customer.clone(),
            currency: account.currency.clone(),
            total: account.total.map(money).unwrap_or_default(),
            ..Default::default()
        });
    let mut changed = false;
    ui.collapsing(tr("fc_pay.title"), |ui| {
        field(ui, "fc_pay.customer", &mut draft.customer);
        let unlocked = account.payments.is_empty();
        if !unlocked {
            draft.currency.clone_from(&account.currency);
        }
        ui.add_enabled_ui(unlocked, |ui| {
            field(ui, "fc_pay.currency", &mut draft.currency);
        });
        field(ui, "fc_pay.total", &mut draft.total);
        if ui
            .add(Ib::with_text("menu.file.save", tr("fc_pay.save")))
            .clicked()
        {
            draft.undo = false;
            let customer = draft.customer.trim();
            draft.currency = draft.currency.trim().to_ascii_uppercase();
            let currency = draft.currency.as_str();
            let total = parse_money(draft.total.trim());
            draft.invalid = currency.is_empty() || !total.is_some_and(|v| v >= account.paid());
            if !draft.invalid {
                changed = account.customer != customer
                    || account.total != total
                    || (unlocked && account.currency != currency);
                account.customer = customer.to_owned();
                if unlocked {
                    account.currency = currency.to_owned();
                }
                account.total = total;
            }
        }
        ui.separator();
        let format = DisplayFormat::current();
        ui.label(format!(
            "{} {} {}",
            tr("fc_pay.paid"),
            account.currency,
            amount_label(format, account.paid())
        ));
        if let Some(due) = account.due() {
            ui.label(format!(
                "{} {} {}",
                tr("fc_pay.due"),
                account.currency,
                amount_label(format, due)
            ));
        }
        field(ui, "fc_pay.amount", &mut draft.amount);
        field(ui, "fc_pay.note", &mut draft.note);
        let add = Ib::with_text("pixel.batch.add", tr("fc_pay.add"));
        // Only accept payments against the saved price and currency.
        if ui
            .add_enabled(
                account.total.is_some()
                    && draft.customer.trim() == account.customer
                    && draft.currency.trim() == account.currency
                    && parse_money(draft.total.trim()) == account.total,
                add,
            )
            .clicked()
        {
            draft.undo = false;
            draft.invalid = !parse_money(draft.amount.trim())
                .is_some_and(|amount| account.receive(amount, draft.note.trim()));
            if !draft.invalid {
                changed = true;
                draft.amount.clear();
                draft.note.clear();
            }
        }
        if draft.invalid {
            ui.colored_label(ui.visuals().error_fg_color, tr("fc_pay.invalid"));
        }
        for (i, payment) in account.payments.iter().enumerate() {
            ui.label(format!(
                "{}. {} {}  {}",
                i + 1,
                account.currency,
                amount_label(format, payment.amount),
                payment.note
            ));
        }
        if !account.payments.is_empty() {
            let undo = Ib::with_text("menu.edit.delete", tr("fc_pay.undo"));
            if ui.add(undo).clicked() {
                draft.undo = !draft.undo;
            } else if draft.undo {
                let confirm = Ib::with_text("dialog.ok", tr("fc_pay.confirm"));
                if ui.add(confirm).clicked() {
                    account.payments.pop();
                    changed = true;
                    draft.undo = false;
                    draft.invalid = false;
                }
            }
        }
    });
    ui.data_mut(|d| d.insert_temp(key, draft));
    changed
}

#[test]
fn receipt_labels_keep_exact_cents_and_leave_the_draft_parseable() {
    crate::i18n::with_thread_language("de", || {
        let format = DisplayFormat::current();
        let draft = money(123_405);
        assert_eq!(amount_label(format, 123_405), "1.234,05");
        assert_eq!(draft, "1234.05");
        assert_eq!(parse_money(&draft), Some(123_405));
        assert_eq!(amount_label(format, u64::MAX), "184.467.440.737.095.516,15");
    });
}
