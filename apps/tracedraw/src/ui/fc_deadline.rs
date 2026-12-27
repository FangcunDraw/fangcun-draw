use crate::i18n::tr;
use jiff::civil::Date;

pub(super) fn classify(due: &str, stage: u8, today: Date) -> u8 {
    if stage == 3 {
        return 0;
    }
    let Ok(date) = due.parse::<Date>() else {
        return 5;
    };
    if due.len() != 10 || date.to_string() != due {
        return 5;
    }
    if date < today {
        1
    } else if date == today {
        2
    } else if today.tomorrow().ok() == Some(date) {
        3
    } else {
        4
    }
}

pub(super) fn filter(ui: &mut egui::Ui, selected: &mut u8, states: impl Iterator<Item = u8>) {
    let mut counts = [0usize; 6];
    for state in states {
        counts[0] += 1;
        if (1..=5).contains(&state) {
            counts[usize::from(state)] += 1;
        }
    }
    ui.horizontal_wrapped(|ui| {
        for state in 0..=5 {
            let name = if state == 0 {
                tr("fc_due.all")
            } else {
                label(state)
            };
            let count = counts[usize::from(state)];
            ui.selectable_value(selected, state, format!("{name} {count}"));
        }
    });
}

pub(super) fn label(state: u8) -> String {
    match state {
        1 => tr("fc_due.late"),
        2 => tr("fc_due.today"),
        3 => tr("fc_due.tomorrow"),
        4 => tr("fc_due.later"),
        5 => tr("fc_due.unknown"),
        _ => String::new(),
    }
}

pub(super) fn edit(ui: &mut egui::Ui, due: &str, today: Date) -> Option<String> {
    let key = ui.id().with("fc_due");
    let mut value = ui
        .data(|d| d.get_temp::<String>(key))
        .unwrap_or_else(|| due.to_owned());
    let mut result = None;
    ui.horizontal_wrapped(|ui| {
        ui.label(tr("fc_due.reminder"));
        ui.add(
            egui::TextEdit::singleline(&mut value)
                .desired_width(105.0)
                .hint_text("YYYY-MM-DD"),
        );
        let valid = classify(value.trim(), 0, today) != 5;
        if ui
            .add_enabled(
                valid && value.trim() != due,
                crate::ui::btn_icons::Ib::with_text("menu.file.save", tr("fc_due.save")),
            )
            .clicked()
        {
            result = Some(value.trim().to_owned());
        }
        if !valid && !value.is_empty() {
            ui.small(tr("fc_due.hint"));
        }
    });
    ui.data_mut(|d| d.insert_temp(key, value));
    result
}
