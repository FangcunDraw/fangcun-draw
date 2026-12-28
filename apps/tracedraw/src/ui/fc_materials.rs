use crate::{
    i18n::{tr, trf},
    ui::btn_icons::Ib,
};
use tracedraw_tracecut::calc::csv;
use crate::tracecut_nest::Counted;

/// The most materials a library keeps.
const MAX_ITEMS: usize = 30;
const MAX_NAME_CHARS: usize = 64;
const MAX_CATEGORY_CHARS: usize = 32;
const MAX_NOTE_CHARS: usize = 64;

/// A saved price. As public as [`Library`], whose items these are; the
/// fields stay the module's.
#[derive(Debug, Clone, PartialEq, Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub(crate) struct Material {
    pub(super) name: String,
    counted: Option<Counted>,
    // The group the material is filed under; empty for none.
    category: String,
    // A free note, e.g. the supplier.
    note: String,
    by_roll: bool,
    price: f64,
    width: f64,
    // Older presets leave the current currency unchanged.
    currency: Option<String>,
}

/// The saved prices. The fields are for the caller too: it builds one
/// from the materials [`parse_csv`] reads, as a literal or with
/// [`Library::from`].
#[derive(Debug, Clone, PartialEq, Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub(crate) struct Library {
    #[serde(skip)]
    pub(super) name: String,
    // The category the lists are filtered by; empty for all of them.
    #[serde(skip)]
    pub(super) category: String,
    pub(super) items: Vec<Material>,
}

impl From<Vec<Material>> for Library {
    fn from(items: Vec<Material>) -> Self {
        Self {
            items,
            ..Default::default()
        }
    }
}

impl Library {
    pub(super) fn same_prices(&self, other: &Self) -> bool {
        self.items == other.items
    }

    /// Add the materials of `other` this library has no material of the
    /// same name as, within [`MAX_ITEMS`]: (added, skipped). A material
    /// of both keeps this library's version.
    pub(super) fn merge_from(&mut self, other: Library) -> (usize, usize) {
        let mut added = 0;
        let mut skipped = 0;
        for m in other.items {
            let taken = m.name.is_empty()
                || self.items.len() >= MAX_ITEMS
                || self.items.iter().any(|mine| mine.name == m.name);
            if taken {
                skipped += 1;
            } else {
                self.items.push(m);
                added += 1;
            }
        }
        (added, skipped)
    }
}

/// What the user asked the caller to do with a file; the caller owns the
/// file dialogs. A bare `None` in this file is this enum's variant, so
/// the option is written `Option::None`.
#[derive(Debug, Default, PartialEq, Eq)]
pub(super) enum Io {
    #[default]
    None,
    Export,
    Import,
}

/// The samples: the keys of the name and of the category, then sold by
/// roll, the price and the roll width (mm).
const SAMPLES: [(&str, &str, bool, f64, f64); 10] = [
    ("fc_mat.sample1", "fc_mat.cat1", true, 56.0, 3200.0),
    ("fc_mat.sample2", "fc_mat.cat2", true, 22.0, 1260.0),
    ("fc_mat.sample3", "fc_mat.cat3", false, 35.0, 1260.0),
    ("fc_mat.sample4", "fc_mat.cat2", true, 10.0, 1070.0),
    ("fc_mat.sample5", "fc_mat.cat2", true, 12.0, 1070.0),
    ("fc_mat.sample6", "fc_mat.cat3", false, 150.0, 1260.0),
    ("fc_mat.sample7", "fc_mat.cat3", false, 260.0, 1260.0),
    ("fc_mat.sample8", "fc_mat.cat1", true, 15.0, 1500.0),
    ("fc_mat.sample9", "fc_mat.cat1", true, 28.0, 3200.0),
    ("fc_mat.sample10", "fc_mat.cat4", false, 45.0, 1260.0),
];

/// The sample materials, named and grouped in the current language.
pub(super) fn samples() -> Vec<Material> {
    SAMPLES
        .iter()
        .map(|&(name, category, by_roll, price, width)| Material {
            name: tr(name),
            category: tr(category),
            note: String::new(),
            by_roll,
            counted: None,
            price,
            width,
            // A sample keeps the current currency.
            currency: Option::None,
        })
        .collect()
}

/// The library as CSV, with a header line: name, category, note, by_roll,
/// price, width, currency. An empty currency keeps the current one.
pub(super) fn to_csv(lib: &Library) -> String {
    let mut rows: Vec<Vec<String>> = vec![vec![
        "name".into(),
        "category".into(),
        "note".into(),
        "by_roll".into(),
        "price".into(),
        "width".into(),
        "currency".into(),
    ]];
    for m in &lib.items {
        rows.push(vec![
            m.name.clone(),
            m.category.clone(),
            m.note.clone(),
            match m.counted {
                Some(Counted::Piece) => "piece".into(),
                Some(Counted::Sheet) => "sheet".into(),
                None => m.by_roll.to_string(),
            },
            csv::number(m.price),
            csv::number(m.width),
            m.currency.clone().unwrap_or_default(),
        ]);
    }
    csv::write(&rows)
}

/// `s` cut to its first `max` characters.
fn cut(s: &str, max: usize) -> String {
    s.chars().take(max).collect()
}

/// A finite number not below zero, as spreadsheets write it.
fn number(field: &str) -> Option<f64> {
    csv::parse_number(field).filter(|v| *v >= 0.0)
}

/// Whether `m` is of the category `filter` names, or of any when that is
/// empty.
fn in_category(m: &Material, filter: &str) -> bool {
    filter.is_empty() || m.category == filter
}

/// The material of a row of [`to_csv`]'s fields. `Option::None` when the
/// row does not have its seven fields, has no name, a by_roll other than
/// `true` or `false`, or a price or width that is not a finite number
/// not below zero. Fields are trimmed; the name, the category and the
/// note are cut to the lengths of their fields.
fn material(row: &[String]) -> Option<Material> {
    let [name, category, note, by_roll, price, width, currency] = row else {
        return Option::None;
    };
    let name = cut(name.trim(), MAX_NAME_CHARS);
    if name.is_empty() {
        return Option::None;
    }
    let (by_roll, counted) = match by_roll.trim().to_ascii_lowercase().as_str() {
        "true" => (true, None),
        "false" => (false, None),
        "sheet" => (false, Some(Counted::Sheet)),
        "piece" => (false, Some(Counted::Piece)),
        _ => return None,
    };
    Some(Material {
        name,
        category: cut(category.trim(), MAX_CATEGORY_CHARS),
        note: cut(note.trim(), MAX_NOTE_CHARS),
        by_roll,
        counted,
        price: number(price)?,
        width: number(width)?,
        currency: Some(currency.trim().to_owned()).filter(|c| !c.is_empty()),
    })
}

/// Whether `row` is the header [`to_csv`] writes.
fn is_header(row: &[String]) -> bool {
    row.first()
        .is_some_and(|f| f.trim().eq_ignore_ascii_case("name"))
}

/// Read the CSV of a library (see [`to_csv`]). A row that does not read
/// is left out and counted, except a first row that is the header.
/// `Err` when the text has no row at all.
pub(super) fn parse_csv(text: &str) -> Result<(Vec<Material>, usize), String> {
    let rows = csv::parse(text);
    if rows.is_empty() {
        return Err("the file is empty".into());
    }
    let mut items = Vec::new();
    let mut skipped = 0;
    for (i, row) in rows.iter().enumerate() {
        match material(row) {
            Some(m) => items.push(m),
            Option::None if i == 0 && is_header(row) => {}
            Option::None => skipped += 1,
        }
    }
    Ok((items, skipped))
}

pub(super) fn show(
    ui: &mut egui::Ui,
    s: &mut crate::tracecut_nest::CostSettings,
    lib: &mut Library,
) -> Io {
    let mut io = Io::None;
    ui.strong(tr("fc_mat.title"));

    // The filter: all, or one of the library's categories.
    let mut categories: Vec<String> = Vec::new();
    for c in lib.items.iter().map(|m| &m.category) {
        if !c.is_empty() && !categories.contains(c) {
            categories.push(c.clone());
        }
    }
    if !lib.category.is_empty() && !categories.contains(&lib.category) {
        // Its last material is gone.
        lib.category.clear();
    }
    crate::ui::keynav::ComboBox::from_id_salt("fc_materials_category").named("fc_mat.category")
        .selected_text(if lib.category.is_empty() {
            tr("fc_mat.all")
        } else {
            lib.category.clone()
        })
        .show_ui(ui, |ui| {
            ui.selectable_value(&mut lib.category, String::new(), tr("fc_mat.all"));
            for c in &categories {
                ui.selectable_value(&mut lib.category, c.clone(), c.as_str());
            }
        });
    let filter = lib.category.clone();

    if !lib.items.is_empty() {
        crate::ui::keynav::ComboBox::from_id_salt("fc_materials").named("fc_mat.name")
            .selected_text(
                lib.items
                    .iter()
                    .find(|m| m.name == lib.name.trim())
                    .map(|m| m.name.clone())
                    .unwrap_or_else(|| tr("fc_mat.name")),
            )
            .show_ui(ui, |ui| {
                for m in lib.items.iter().filter(|m| in_category(m, &filter)) {
                    let unit = tr(match m.counted {
                        Some(Counted::Sheet) => "f.prices.sheet",
                        Some(Counted::Piece) => "f.prices.piece",
                        None if m.by_roll => "tracecut.cost_by_roll",
                        None => "tracecut.cost_by_area",
                    });
                    let mut label = format!("{} · {} {}", m.name, m.price, unit);
                    if m.by_roll {
                        label.push_str(&format!(" · {} mm", m.width));
                    }
                    ui.selectable_value(&mut lib.name, m.name.clone(), label);
                }
            });
    }
    ui.add(
        egui::TextEdit::singleline(&mut lib.name)
            .char_limit(MAX_NAME_CHARS)
            .hint_text(tr("fc_mat.name")),
    );
    let name = lib.name.trim().to_owned();
    let index = lib.items.iter().position(|m| m.name == name);
    let full = lib.items.len() >= MAX_ITEMS && index.is_none();
    ui.horizontal_wrapped(|ui| {
        let action = if index.is_some() {
            tr("fc_mat.update")
        } else {
            tr("fc_mat.save")
        };
        if ui
            .add_enabled(
                !name.is_empty() && !full && name.chars().count() <= MAX_NAME_CHARS,
                Ib::with_text("menu.file.save", action),
            )
            .clicked()
        {
            let mut material = Material {
                name,
                by_roll: s.by_roll,
                counted: s.counted,
                price: s.material_price,
                width: s.roll_width,
                currency: Some(s.currency.clone()),
                ..Default::default()
            };
            if let Some(i) = index {
                // The category and the note of the row stay.
                material.category.clone_from(&lib.items[i].category);
                material.note.clone_from(&lib.items[i].note);
                lib.items[i] = material;
            } else {
                lib.items.push(material);
            }
        }
        if let Some(i) = index {
            if ui
                .add(Ib::with_text("menu.edit.paste", tr("fc_mat.apply")))
                .clicked()
            {
                let m = &lib.items[i];
                s.by_roll = m.by_roll;
                s.counted = m.counted;
                s.material_price = m.price;
                s.roll_width = m.width;
                if let Some(currency) = &m.currency {
                    s.currency.clone_from(currency);
                }
            }
            if ui
                .add(Ib::with_text("menu.edit.delete", tr("fc_mat.remove")))
                .clicked()
            {
                lib.items.remove(i);
                lib.name.clear();
            }
        }
    });
    if full {
        ui.label(tr("fc_mat.full"));
    }

    // The library's files, and the samples with their prices to edit.
    ui.horizontal_wrapped(|ui| {
        let list = samples();
        let missing = list
            .iter()
            .filter(|m| !lib.items.iter().any(|mine| mine.name == m.name))
            .count();
        if ui
            .add_enabled(
                missing > 0 && lib.items.len() < MAX_ITEMS,
                Ib::with_text("pixel.batch.add", tr("fc_mat.samples")),
            )
            .clicked()
        {
            lib.merge_from(list.into());
        }
        if ui
            .add_enabled(
                !lib.items.is_empty(),
                Ib::with_text("menu.file.export", tr("fc_mat.export")),
            )
            .clicked()
        {
            io = Io::Export;
        }
        if ui
            .add_enabled(
                lib.items.len() < MAX_ITEMS,
                Ib::with_text("menu.file.import", tr("fc_mat.import")),
            )
            .clicked()
        {
            io = Io::Import;
        }
        ui.small(tr("fc_mat.sample_note"));
    });

    // The category and the note of every material of the filtered list.
    if lib.items.iter().any(|m| in_category(m, &filter)) {
        ui.separator();
    }
    for (i, m) in lib.items.iter_mut().enumerate() {
        if !in_category(m, &filter) {
            continue;
        }
        ui.push_id(i, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.strong(m.name.as_str());
                ui.add(
                    egui::TextEdit::singleline(&mut m.category)
                        .char_limit(MAX_CATEGORY_CHARS)
                        .desired_width(110.0)
                        .hint_text(tr("fc_mat.category")),
                );
                ui.add(
                    egui::TextEdit::singleline(&mut m.note)
                        .char_limit(MAX_NOTE_CHARS)
                        .desired_width(150.0)
                        .hint_text(tr("fc_mat.note")),
                );
            });
        });
    }
    io
}

/// Write the library as CSV where the user chooses.
pub(super) fn export_csv(app: &mut crate::app::App) {
    let csv = to_csv(&app.settings.fc_materials);
    super::fc_print::save_text(app, csv, "CSV", "csv", "fangcun-materials.csv");
}

/// Read the CSV library the user chooses into this one.
pub(super) fn import_csv(app: &mut crate::app::App) {
    crate::files::Dialog::new()
        .add_filter("CSV", &["csv"])
        .pick_file(app, |app, path| match crate::files::read(&path) {
            Ok(bytes) => import_bytes(app, &bytes),
            Err(e) => app.status = e.to_string(),
        });
}

/// Add the materials of a file this library has no material of the same
/// name as; the others keep this library's price. Everything is put back
/// when the settings cannot be written.
fn import_bytes(app: &mut crate::app::App, bytes: &[u8]) {
    let text = String::from_utf8_lossy(bytes);
    let Ok((items, unreadable)) = parse_csv(&text) else {
        app.status = tr("fc_mat.bad_file");
        return;
    };
    let old = app.settings.fc_materials.clone();
    let (added, skipped) = app.settings.fc_materials.merge_from(items.into());
    if !app.settings.try_save() {
        app.settings.fc_materials = old;
        app.status = tr("fc_print.storage");
    } else {
        app.status = trf(
            "fc_mat.imported",
            &[
                ("added", &added.to_string()),
                ("skipped", &(skipped + unreadable).to_string()),
            ],
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn material(name: &str) -> Material {
        Material {
            name: name.into(),
            category: "板材, 5 mm".into(),
            note: "含 \"引号\"\n和换行".into(),
            by_roll: true,
            counted: None,
            price: 12.5,
            width: 1260.0,
            currency: Some("CNY".into()),
        }
    }

    fn library(items: Vec<Material>) -> Library {
        Library {
            items,
            ..Default::default()
        }
    }

    fn names(items: &[Material]) -> Vec<&str> {
        items.iter().map(|m| m.name.as_str()).collect()
    }

    #[test]
    fn written_text_reads_back_the_same() {
        let mut items = vec![material("灯布"), material("KT 板")];
        items.push(Material {
            by_roll: false,
            price: 35.0,
            width: 0.0,
            note: String::new(),
            currency: Option::None,
            ..material("展架画面")
        });
        let text = to_csv(&library(items.clone()));
        assert!(text.starts_with("name,category,note,by_roll,price,width,currency\r\n"));
        assert_eq!(parse_csv(&text), Ok((items, 0)));
    }

    #[test]
    fn counted_materials_round_trip_and_legacy_prices_still_load() {
        let legacy: Material = serde_json::from_str(r#"{"name":"board","by_roll":true}"#).unwrap();
        assert_eq!(legacy.counted, None);
        for unit in [Counted::Sheet, Counted::Piece] {
            let item = Material { counted: Some(unit), by_roll: false, ..material("board") };
            assert_eq!(parse_csv(&to_csv(&library(vec![item.clone()]))), Ok((vec![item], 0)));
        }
    }

    #[test]
    fn names_with_commas_and_quotes_read_back() {
        let items = vec![
            material("5\" × 7\", 白色"),
            material("a,b"),
            material("say \"hi\""),
            material("line\nbreak"),
        ];
        let text = to_csv(&library(items.clone()));
        assert_eq!(parse_csv(&text), Ok((items, 0)));
    }

    #[test]
    fn rows_that_do_not_read_are_skipped_and_counted() {
        let text = concat!(
            "\u{feff}name,category,note,by_roll,price,width,currency\r\n",
            "A,,,true,1,2,\r\n",
            "B,,,maybe,1,2,\r\n",
            "C,,,true,-1,2,\r\n",
            "D,,,true,abc,2,\r\n",
            "E,,,true,1,inf,\r\n",
            "F,,,true,1,2\r\n",
            ",,,true,1,2,\r\n",
            "G,,,FALSE,0,0,USD\r\n",
            "\r\n"
        );
        let (items, skipped) = parse_csv(text).unwrap();
        assert_eq!(names(&items), ["A", "G"]);
        assert_eq!(skipped, 6);
        assert_eq!(items[0].currency, Option::None);
        assert!(!items[1].by_roll);
        assert_eq!(items[1].currency.as_deref(), Some("USD"));

        // Without a header, a first row that does not read counts too.
        let (items, skipped) = parse_csv("B,,,maybe,1,2,\r\nA,,,true,1,2,\r\n").unwrap();
        assert_eq!((names(&items), skipped), (vec!["A"], 1));

        // Nothing to read at all.
        assert!(parse_csv("").is_err());
        assert!(parse_csv(" \r\n,,,,,,\r\n").is_err());
    }

    #[test]
    fn merge_keeps_the_local_materials_and_the_limit() {
        let mut mine = library(vec![material("A"), material("B")]);
        let other = library(vec![material("B"), material("C"), material("C")]);
        assert_eq!(mine.merge_from(other), (1, 2));
        assert_eq!(names(&mine.items), ["A", "B", "C"]);

        mine.items = (0..MAX_ITEMS).map(|i| material(&format!("m{i}"))).collect();
        assert_eq!(mine.merge_from(library(vec![material("Z")])), (0, 1));
        assert_eq!(mine.items.len(), MAX_ITEMS);
    }

    #[test]
    fn samples_are_ten_materials_of_distinct_names() {
        let list = samples();
        assert_eq!(list.len(), SAMPLES.len());
        for (i, a) in list.iter().enumerate() {
            assert!(!a.name.is_empty() && !a.category.is_empty());
            assert!(list.iter().skip(i + 1).all(|b| b.name != a.name));
            assert!(a.price.is_finite() && a.price >= 0.0 && a.width >= 0.0);
        }
        assert_eq!(Io::default(), Io::None);
    }
}
