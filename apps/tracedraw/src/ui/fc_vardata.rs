//! Text-only CSV records. Values are never interpreted as paths or templates.
use crate::{app::App, i18n::tr, ui::btn_icons::Ib, ui::tips::RichTip};
use std::{
    collections::{BTreeSet, HashSet},
    sync::Arc,
};
use tracedraw_core::{Shape, ShapeKind};

struct Table {
    headers: Vec<String>,
    rows: Vec<Vec<String>>,
}

fn parse(text: &str) -> Option<Table> {
    let (headers, rows) =
        crate::export::parse_csv(text.trim_start_matches('\u{feff}').trim_start());
    let mut seen = HashSet::new();
    if headers.is_empty()
        || rows.is_empty()
        || headers
            .iter()
            .any(|h| h.is_empty() || h.contains(['{', '}']) || !seen.insert(h))
    {
        return None;
    }
    Some(Table { headers, rows })
}

#[derive(Default)]
struct Preview {
    mapping: Vec<String>,
    missing: BTreeSet<String>,
    text: String,
}

fn substitute(
    template: &str,
    headers: &[String],
    row: &[String],
    missing: &mut BTreeSet<String>,
) -> String {
    let mut out = String::new();
    let mut rest = template;
    while let Some((before, tail)) = rest.split_once('{') {
        let Some((field, after)) = tail.split_once('}') else {
            break;
        };
        out.push_str(before);
        if let Some(col) = headers.iter().position(|h| h == field) {
            if let Some(value) = row.get(col) {
                out.push_str(value);
            }
        } else {
            missing.insert(field.to_string());
            out.push_str(&format!("{{{field}}}"));
        }
        rest = after;
    }
    out.push_str(rest);
    out
}

fn preview(app: &App, table: &Table, index: usize) -> Preview {
    fn visit(shapes: &[Shape], table: &Table, row: &[String], out: &mut Preview) {
        for shape in shapes {
            match &shape.kind {
                ShapeKind::Group { children } => visit(children, table, row, out),
                ShapeKind::ClipFrame { contents, .. } => visit(contents, table, row, out),
                ShapeKind::Text { spans, .. } => {
                    let template: String = spans.iter().map(|s| s.text.as_str()).collect();
                    if template.contains('{') && template.contains('}') {
                        if !out.text.is_empty() {
                            out.text.push('\n');
                        }
                        out.text.push_str(&substitute(
                            &template,
                            &table.headers,
                            row,
                            &mut out.missing,
                        ));
                    }
                }
                _ => {}
            }
        }
    }
    let mut out = Preview::default();
    if let Some(row) = table.rows.get(index) {
        for (i, h) in table.headers.iter().enumerate() {
            let value = row.get(i).map(String::as_str).unwrap_or_default();
            out.mapping.push(format!("{{{h}}} -> {value}"));
        }
        for page in &app.doc().pages {
            for layer in &page.layers {
                visit(&layer.shapes, table, row, &mut out);
            }
        }
    }
    out
}

#[derive(Clone)]
struct Records {
    table: Arc<Table>,
    index: usize,
    cached: Option<(u64, usize, Arc<Preview>)>,
}

pub(super) fn show(app: &mut App, ui: &mut egui::Ui) {
    let response = ui.collapsing(tr("f.vardata.title"), |ui| {
        let key = ui.id().with(app.engine.instance());
        ui.small(tr("f.vardata.hint"));
        if ui
            .add(Ib::with_text("menu.file.open", tr("f.vardata.load")))
            .clicked()
        {
            let ctx = ui.ctx().clone();
            crate::files::Dialog::new()
                .add_filter("CSV", &["csv"])
                .pick_file(app, move |app, path| match crate::files::read(&path) {
                    Ok(bytes) => {
                        if let Some(table) = parse(&crate::export::decode_text(&bytes)) {
                            ctx.data_mut(|d| {
                                d.insert_temp(
                                    key,
                                    Records {
                                        table: Arc::new(table),
                                        index: 0,
                                        cached: None,
                                    },
                                )
                            });
                        } else {
                            ctx.data_mut(|d| d.remove::<Records>(key));
                            app.status = tr("f.vardata.invalid");
                        }
                    }
                    Err(e) => app.status = e.to_string(),
                });
            return;
        }
        let Some(mut state) = ui.data(|d| d.get_temp::<Records>(key)) else {
            return;
        };
        let n = state.table.rows.len();
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(
                    state.index > 0,
                    Ib::with_text("aigen.gallery_previous", tr("f.vardata.prev")),
                )
                .clicked()
            {
                state.index = state.index.saturating_sub(1);
            }
            if ui
                .add_enabled(
                    state.index + 1 < n,
                    Ib::with_text("aigen.gallery_next", tr("f.vardata.next")),
                )
                .clicked()
            {
                state.index += 1;
            }
            ui.label(format!("{} / {n}", state.index + 1));
        });
        let rev = app.engine.revision();
        let view = match &state.cached {
            Some((r, i, v)) if (*r, *i) == (rev, state.index) => v.clone(),
            _ => {
                let v = Arc::new(preview(app, &state.table, state.index));
                state.cached = Some((rev, state.index, v.clone()));
                v
            }
        };
        egui::ScrollArea::vertical()
            .max_height(180.0)
            .show(ui, |ui| {
                for line in &view.mapping {
                    ui.label(line.as_str());
                }
                ui.separator();
                ui.label(view.text.as_str());
            });
        if !view.missing.is_empty() {
            ui.label(tr("f.vardata.unknown"));
            for name in &view.missing {
                ui.label(format!("{{{name}}}"));
            }
        }
        if ui
            .add_enabled(
                view.missing.is_empty() && !view.text.is_empty(),
                Ib::with_text("menu.edit.copy", tr("f.vardata.copy")),
            )
            .clicked()
        {
            ui.ctx().copy_text(view.text.clone());
            if state.index + 1 < n {
                state.index += 1;
            } else {
                app.status = tr("f.vardata.done");
            }
        }
        ui.data_mut(|d| d.insert_temp(key, state));
    });
    response
        .header_response
        .rich_tip(crate::ui::tips::pair("f.vardata.title", "f.vardata.hint"));
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn quoted_cells_blank_rows_and_missing_columns() {
        let t = parse("A,B\r\n\"a,b\",\"two\nlines\"\r\n\r\n{B}\r\n").unwrap();
        assert_eq!(t.rows.len(), 2);
        let mut unknown = BTreeSet::new();
        assert_eq!(
            substitute("{A}/{B}", &t.headers, &t.rows[0], &mut unknown),
            "a,b/two\nlines"
        );
        assert_eq!(
            substitute("{A}/{B}/{C}/{C}", &t.headers, &t.rows[1], &mut unknown),
            "{B}//{C}/{C}"
        );
        assert_eq!(unknown.into_iter().collect::<Vec<_>>(), ["C"]);
        assert!(parse("A,A\n1,2").is_none());
        assert!(parse("A,B\n").is_none());
    }
}
