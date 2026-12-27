//! Production ticket logic with no UI: order numbers, the process
//! templates kept in a ticket's notes, and the ticket's data for export.

/// The order number of `seq` on `day` ("YYYY-MM-DD"): "FC-20261228-001".
/// An empty day gives "FC-001".
pub(super) fn number(day: &str, seq: u32) -> String {
    let day = if day.is_empty() {
        String::new()
    } else {
        format!("{}-", day.replace('-', ""))
    };
    format!("FC-{day}{seq:03}")
}

/// The first sequence number free on `today`: the one after `last_seq`
/// when `last_day` is `today`, else 1. `taken` tells which numbers the
/// register already holds. None when 100,000 candidates are all taken.
pub(super) fn next_seq(
    today: &str,
    last_day: &str,
    last_seq: u32,
    taken: impl Fn(u32) -> bool,
) -> Option<u32> {
    let first = if today == last_day {
        last_seq.max(1)
    } else {
        1
    };
    let last = first.saturating_add(99_999);
    (first..=last).find(|&seq| !taken(seq))
}

/// Whether `notes` holds a line exactly equal to `template`.
pub(super) fn has_template(notes: &str, template: &str) -> bool {
    !template.is_empty() && notes.lines().any(|line| line == template)
}

/// `notes` with `template` added as its last line, or with every line
/// equal to it removed. The other lines keep their order and spacing;
/// only the blank lines a removal leaves behind are folded away.
pub(super) fn set_template(notes: &str, template: &str, on: bool) -> String {
    if template.is_empty() {
        return notes.to_owned();
    }
    if on {
        if has_template(notes, template) {
            return notes.to_owned();
        }
        return if notes.is_empty() {
            template.to_owned()
        } else {
            format!("{notes}\n{template}")
        };
    }
    let mut kept: Vec<&str> = Vec::new();
    let mut removed = false;
    let mut after_removal = false;
    let mut blank_skipped = false;
    for line in notes.lines() {
        if line == template {
            removed = true;
            after_removal = true;
            continue;
        }
        if after_removal && line.trim().is_empty() {
            blank_skipped = true;
            continue;
        }
        after_removal = false;
        // One blank line separates the neighbours of a removed template
        // when they had none between them.
        if blank_skipped && kept.last().is_some_and(|l| !l.trim().is_empty()) {
            kept.push("");
        }
        blank_skipped = false;
        kept.push(line);
    }
    if removed {
        while kept.last().is_some_and(|l| l.trim().is_empty()) {
            kept.pop();
        }
    }
    kept.join("\n")
}

/// A production ticket as data, for files other software can read.
#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub(super) struct Ticket {
    pub number: String,
    pub material: String,
    pub due: String,
    pub copies: u32,
    pub pages: u32,
    /// The finished size, as shown ("600.00 × 900.00 mm").
    pub size: String,
    pub notes: String,
}

/// The ticket as indented JSON; "{}" when it cannot be written.
pub(super) fn to_json(ticket: &Ticket) -> String {
    match serde_json::to_string_pretty(ticket) {
        Ok(text) => text,
        Err(_) => String::from("{}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_carry_the_day_and_grow_past_999() {
        assert_eq!(number("2026-12-28", 1), "FC-20261228-001");
        assert_eq!(number("2026-12-28", 1234), "FC-20261228-1234");
        assert_eq!(number("", 7), "FC-007");
    }

    #[test]
    fn the_sequence_grows_within_a_day_and_starts_over_on_the_next() {
        let free = |_: u32| false;
        assert_eq!(next_seq("2026-12-28", "2026-12-28", 4, free), Some(4));
        assert_eq!(next_seq("2026-12-29", "2026-12-28", 4, free), Some(1));
        assert_eq!(next_seq("2026-12-28", "2026-12-28", 0, free), Some(1));
    }

    #[test]
    fn taken_numbers_are_skipped() {
        let taken = |n: u32| n < 4 || n == 5;
        assert_eq!(next_seq("2026-12-28", "2026-12-28", 1, taken), Some(4));
        assert_eq!(next_seq("2026-12-28", "2026-12-28", 1, |_| true), None);
    }

    #[test]
    fn templates_switch_on_and_off_without_touching_other_lines() {
        assert_eq!(set_template("", "覆膜", true), "覆膜");
        assert_eq!(set_template("甲\n乙", "覆膜", true), "甲\n乙\n覆膜");
        assert_eq!(set_template("甲\n覆膜", "覆膜", true), "甲\n覆膜");
        assert!(!has_template("甲\n覆膜后裁切", "覆膜"));
        assert!(!has_template("甲", ""));
        assert_eq!(set_template("甲\n\n覆膜\n\n乙", "覆膜", false), "甲\n\n乙");
        assert_eq!(set_template("甲\n覆膜\n乙", "覆膜", false), "甲\n乙");
        assert_eq!(set_template("覆膜\n\n乙", "覆膜", false), "乙");
        assert_eq!(set_template("甲\n覆膜", "覆膜", false), "甲");
        assert_eq!(set_template("甲\n乙", "覆膜", false), "甲\n乙");
        assert_eq!(set_template("甲", "", true), "甲");
    }

    #[test]
    fn a_ticket_round_trips_through_json() {
        let ticket = Ticket {
            number: "FC-20261228-001".into(),
            material: "车贴".into(),
            due: "2026-12-30".into(),
            copies: 12,
            pages: 2,
            size: "600.00 × 900.00 mm".into(),
            notes: "覆膜".into(),
        };
        let back: Ticket = serde_json::from_str(&to_json(&ticket)).unwrap();
        assert_eq!(back, ticket);
    }
}
