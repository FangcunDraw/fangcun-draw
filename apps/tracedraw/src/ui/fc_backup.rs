//! Backup and restore of the Fangcun business records (saved material
//! prices, saved quotes and the production ledger) as one JSON file, and
//! the ledger as a CSV file for a spreadsheet. Both go where the user
//! chooses; nothing leaves the machine.
use crate::{
    app::App,
    i18n::{tr, trf},
    ui::fc_account::money,
    ui::fc_history::History,
    ui::fc_jobs::{JobRow, Register},
    ui::fc_materials::Library,
};

/// The `format` marker of a records file.
const FORMAT: &str = "fangcun-records";
/// The layout version of the records file this version writes and reads.
const VERSION: u32 = 1;
const RECORDS_FILE: &str = "fangcun-records.json";
const LEDGER_FILE: &str = "fangcun-jobs.csv";

/// The byte order mark that makes Excel read the ledger as UTF-8.
const BOM: &str = "\u{FEFF}";
/// The line break of a CSV file (RFC 4180).
const LINE_END: &str = "\r\n";
const COLUMNS: usize = 11;
/// The interface texts of the ledger's column headings, in order.
const COLUMN_KEYS: [&str; COLUMNS] = [
    "fc_bak.c1",
    "fc_bak.c2",
    "fc_bak.c3",
    "fc_bak.c4",
    "fc_bak.c5",
    "fc_bak.c6",
    "fc_bak.c7",
    "fc_bak.c8",
    "fc_bak.c9",
    "fc_bak.c10",
    "fc_bak.c11",
];

/// A records file as it is written: every part of the settings, by
/// reference. Only the derived serialization reads its fields.
#[derive(serde::Serialize)]
#[allow(dead_code)]
struct Snapshot<'a> {
    format: &'static str,
    version: u32,
    saved: String,
    materials: &'a Library,
    history: &'a History,
    jobs: &'a Register,
    next_order: u64,
    /// The day `next_order` counts ("YYYY-MM-DD").
    order_day: &'a str,
}

/// A records file as it is read: every part may be missing.
#[derive(Default, serde::Deserialize)]
#[serde(default)]
struct Backup {
    format: String,
    version: u32,
    materials: Option<Library>,
    history: Option<History>,
    jobs: Option<Register>,
    next_order: Option<u64>,
    order_day: Option<String>,
}

/// Write every business record to a JSON file the user chooses.
pub(super) fn export(app: &mut App) {
    let snapshot = Snapshot {
        format: FORMAT,
        version: VERSION,
        saved: jiff::Zoned::now().date().to_string(),
        materials: &app.settings.fc_materials,
        history: &app.settings.fc_history,
        jobs: &app.settings.fc_jobs,
        next_order: app.settings.fc_next_order,
        order_day: app.settings.fc_order_day.as_str(),
    };
    let Ok(json) = serde_json::to_string_pretty(&snapshot) else {
        app.status = tr("fc_file.failed");
        return;
    };
    save(app, json, "JSON", "json", RECORDS_FILE);
}

/// Read a records file the user chooses and merge its records into this
/// computer's. Nothing here is replaced: each collection adds what is new
/// to it and skips what it already has, and the next order number only
/// grows.
pub(super) fn import(app: &mut App) {
    crate::files::Dialog::new()
        .add_filter("JSON", &["json"])
        .pick_file(app, |app, path| match crate::files::read(&path) {
            Ok(bytes) => restore(app, &bytes),
            Err(e) => app.status = e.to_string(),
        });
}

/// Write the production ledger as a CSV file a spreadsheet opens directly.
pub(super) fn jobs_csv(app: &mut App) {
    let rows = app.settings.fc_jobs.rows();
    let csv = csv_text(&rows, &headings());
    save(app, csv, "CSV", "csv", LEDGER_FILE);
}

/// Ask where to save `text` as the `name` file of the `ext` type; the
/// status line says whether it was written.
fn save(app: &mut App, text: String, filter: &'static str, ext: &'static str, name: &'static str) {
    crate::files::Dialog::new()
        .add_filter(filter, &[ext])
        .set_file_name(name)
        .save_file(app, move |app, path| {
            let valid = path
                .extension()
                .is_some_and(|found| found.eq_ignore_ascii_case(ext));
            app.status = if valid && crate::files::write(&path, text.as_bytes()).is_ok() {
                tr("fc_file.saved")
            } else {
                tr("fc_file.failed")
            };
        });
}

/// Put the records of a backup file into the settings and save them; when
/// the settings cannot be written, everything is put back as it was.
fn restore(app: &mut App, bytes: &[u8]) {
    let Some(backup) = read_backup(bytes) else {
        app.status = tr("fc_bak.bad");
        return;
    };
    let s = &mut app.settings;
    // Kept to put back when the settings cannot be written.
    let old_materials = s.fc_materials.clone();
    let old_history = s.fc_history.clone();
    let old_jobs = s.fc_jobs.clone();
    let old_next_order = s.fc_next_order;
    let mut added = 0;
    let mut skipped = 0;
    if let Some(other) = backup.materials {
        let (new, known) = s.fc_materials.merge_from(other);
        added += new;
        skipped += known;
    }
    if let Some(other) = backup.history {
        let (new, known) = s.fc_history.merge_from(other);
        added += new;
        skipped += known;
    }
    if let Some(other) = backup.jobs {
        let (new, known) = s.fc_jobs.merge_from(other);
        added += new;
        skipped += known;
    }
    // The counter counts within one day: a backup of another day leaves
    // it alone.
    if let Some(next) = backup.next_order {
        let same_day = backup
            .order_day
            .as_deref()
            .is_none_or(|d| d == s.fc_order_day);
        if same_day {
            s.fc_next_order = s.fc_next_order.max(next);
        }
    }
    if !s.try_save() {
        s.fc_materials = old_materials;
        s.fc_history = old_history;
        s.fc_jobs = old_jobs;
        s.fc_next_order = old_next_order;
        app.status = tr("fc_print.storage");
    } else {
        app.status = trf(
            "fc_bak.imported",
            &[
                ("added", &added.to_string()),
                ("skipped", &skipped.to_string()),
            ],
        );
    }
}

/// The backup in a file's bytes, `None` when it is not a records file of
/// the version this program reads.
fn read_backup(bytes: &[u8]) -> Option<Backup> {
    let backup = serde_json::from_slice::<Backup>(bytes).ok()?;
    (backup.format == FORMAT && backup.version == VERSION).then_some(backup)
}

/// The column headings of the ledger in the interface language.
fn headings() -> [String; COLUMNS] {
    COLUMN_KEYS.map(tr)
}

/// The ledger as CSV text: the byte order mark, a line of headings, then
/// one line per ticket.
fn csv_text(rows: &[JobRow], headings: &[String]) -> String {
    let mut out = String::from(BOM);
    out.push_str(&csv_line(headings));
    for row in rows {
        out.push_str(&csv_line(&ticket_cells(row)));
    }
    out
}

/// One ticket in the ledger's columns, before the CSV escaping. Amounts
/// are cents and become text with two decimals; what a ticket lacks is
/// left empty.
fn ticket_cells(row: &JobRow) -> [String; COLUMNS] {
    [
        row.number.clone(),
        row.customer.clone(),
        row.currency.clone(),
        row.total.map(money).unwrap_or_default(),
        money(row.paid),
        row.due.map(money).unwrap_or_default(),
        stage(row.stage),
        row.deadline.clone(),
        row.copies.map(|n| n.to_string()).unwrap_or_default(),
        if row.ready {
            "x".to_owned()
        } else {
            String::new()
        },
        // A line break would split the cell, so each one becomes a space.
        row.text.replace("\r\n", " ").replace(['\r', '\n'], " "),
    ]
}

/// The name of a production stage; "?" for one this version does not know.
fn stage(code: u8) -> String {
    match code {
        0 => tr("fc_jobs.wait"),
        1 => tr("fc_jobs.making"),
        2 => tr("fc_jobs.ready"),
        3 => tr("fc_jobs.done"),
        _ => "?".to_owned(),
    }
}

/// One CSV line: the cells escaped and joined by commas, then the line
/// break.
fn csv_line(cells: &[String]) -> String {
    let mut line = cells
        .iter()
        .map(String::as_str)
        .map(csv_cell)
        .collect::<Vec<_>>()
        .join(",");
    line.push_str(LINE_END);
    line
}

/// A cell as a CSV field: as it is when it is plain; in quotes, with its
/// quotes doubled, when it holds a comma, a quote or a line break.
fn csv_cell(cell: &str) -> String {
    if cell.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", cell.replace('"', "\"\""))
    } else {
        cell.to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ticket(customer: &str, text: &str) -> JobRow {
        JobRow {
            number: "FC-0007".to_owned(),
            customer: customer.to_owned(),
            currency: "CNY".to_owned(),
            total: Some(123_456),
            paid: 100_000,
            due: Some(23_456),
            stage: 1,
            deadline: "2026-12-30".to_owned(),
            copies: Some(50),
            ready: true,
            text: text.to_owned(),
        }
    }

    #[test]
    fn a_cell_is_quoted_only_when_it_holds_a_comma_a_quote_or_a_break() {
        assert_eq!(csv_cell("plain cell"), "plain cell");
        assert_eq!(csv_cell(""), "");
        assert_eq!(csv_cell("Acme, Ltd"), "\"Acme, Ltd\"");
        assert_eq!(csv_cell("say \"hi\""), "\"say \"\"hi\"\"\"");
        assert_eq!(csv_cell("a\nb"), "\"a\nb\"");
        assert_eq!(csv_cell("a\rb"), "\"a\rb\"");
    }

    #[test]
    fn a_line_joins_the_cells_with_commas_and_ends_with_a_break() {
        let cells = ["plain", "a,b", "say \"hi\"", "a\nb"].map(str::to_owned);
        assert_eq!(
            csv_line(&cells),
            "plain,\"a,b\",\"say \"\"hi\"\"\",\"a\nb\"\r\n"
        );
    }

    #[test]
    fn the_ledger_starts_with_the_byte_order_mark() {
        let text = csv_text(&[], &headings());
        assert!(text.starts_with(BOM));
        // The headings make the one line after it.
        let lines = text.strip_prefix(BOM).map(|t| t.split(LINE_END).count());
        assert_eq!(lines, Some(2));
    }

    #[test]
    fn every_ticket_is_one_line_after_the_headings() {
        let rows = [
            ticket("Acme, Ltd", "cut first\nthen print"),
            ticket("Bo", ""),
        ];
        let text = csv_text(&rows, &headings());
        let lines: Vec<&str> = text
            .strip_prefix(BOM)
            .unwrap_or_default()
            .split(LINE_END)
            .collect();
        // Headings, two tickets, and nothing after the last break.
        assert_eq!(lines.len(), 4, "{text}");
        assert!(
            lines[1].starts_with("FC-0007,\"Acme, Ltd\",CNY,1234.56,1000.00,234.56,"),
            "{text}"
        );
        assert!(
            lines[1].ends_with(",2026-12-30,50,x,cut first then print"),
            "{text}"
        );
        assert!(lines[2].starts_with("FC-0007,Bo,CNY,"), "{text}");
        assert!(lines[2].ends_with(",2026-12-30,50,x,"), "{text}");
    }

    #[test]
    fn ticket_notes_flatten_line_breaks_before_csv_quoting() {
        for line_break in ["\n", "\r", "\r\n"] {
            let note = format!("cut, \"first\"{line_break}then print");
            let text = csv_text(&[ticket("Bo", &note)], &headings());
            assert!(text.ends_with(",\"cut, \"\"first\"\" then print\"\r\n"), "{text}");
        }
    }

    #[test]
    fn a_ticket_fills_the_columns_and_leaves_what_it_lacks_empty() {
        let cells = ticket_cells(&ticket("Acme", "cut first\r\nthen print\nsign"));
        assert_eq!(cells[0], "FC-0007");
        assert_eq!(cells[1], "Acme");
        assert_eq!(cells[2], "CNY");
        assert_eq!(cells[3], "1234.56");
        assert_eq!(cells[4], "1000.00");
        assert_eq!(cells[5], "234.56");
        assert_eq!(cells[7], "2026-12-30");
        assert_eq!(cells[8], "50");
        assert_eq!(cells[9], "x");
        assert_eq!(cells[10], "cut first then print sign");

        let mut bare = ticket("Bo", "");
        bare.total = None;
        bare.due = None;
        bare.copies = None;
        bare.ready = false;
        bare.stage = 200;
        let cells = ticket_cells(&bare);
        assert_eq!(cells[3], "");
        assert_eq!(cells[4], "1000.00");
        assert_eq!(cells[5], "");
        assert_eq!(cells[6], "?");
        assert_eq!(cells[8], "");
        assert_eq!(cells[9], "");
        assert_eq!(cells[10], "");
    }

    #[test]
    fn a_records_file_is_read_back_and_other_files_are_refused() {
        let (materials, history, jobs) =
            (Library::default(), History::default(), Register::default());
        let snapshot = Snapshot {
            format: FORMAT,
            version: VERSION,
            saved: "2026-12-28".to_owned(),
            materials: &materials,
            history: &history,
            jobs: &jobs,
            next_order: 7,
            order_day: "2026-12-28",
        };
        let json = serde_json::to_string_pretty(&snapshot).unwrap();
        let backup = read_backup(json.as_bytes()).unwrap();
        assert_eq!(backup.next_order, Some(7));

        // Every part may be missing; the marker and the version may not.
        assert!(read_backup(br#"{"format":"fangcun-records","version":1}"#).is_some());
        assert!(read_backup(br#"{"format":"fangcun-records"}"#).is_none());
        assert!(read_backup(br#"{"format":"other","version":1}"#).is_none());
        assert!(read_backup(br#"{"format":"fangcun-records","version":2}"#).is_none());
        assert!(read_backup(b"not json").is_none());
        assert!(read_backup(&[0xff, 0xfe]).is_none());
    }
}
