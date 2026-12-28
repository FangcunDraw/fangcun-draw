//! Offline production tools in the TraceCut cost panel.
mod output;
mod plan;
use crate::{
    app::App,
    i18n::tr,
    ui::{btn_icons::Ib, field::NumField},
};
use egui::Ui;
use plan::{Part, Sheet};
use std::fmt::Write as _;
use tracedraw_core::{
    geometry::Rect, Color, Command, Engine, Fill, PageId, Shape, ShapeKind, Stroke,
};

#[derive(Clone, PartialEq)]
struct Input {
    parts: Vec<Part>,
    w: f64,
    h: f64,
    kerf: f64,
}
#[derive(Clone)]
struct State {
    input: Input,
    roll: f64,
    custom: bool,
    material: String,
    price: f64,
    bleed: f64,
    index: usize,
    previous: Option<Input>,
    mixed: Option<(Sheet, Vec<usize>)>,
    boards: Result<Vec<Sheet>, usize>,
    output: output::Settings,
}
impl Default for State {
    fn default() -> Self {
        Self {
            input: Input {
                parts: vec![Part {
                    w: 400.,
                    h: 600.,
                    count: 2,
                }],
                w: 1220.,
                h: 2440.,
                kerf: 3.,
            },
            roll: 914.,
            custom: false,
            material: String::new(),
            price: 0.,
            bleed: 0.,
            index: 0,
            previous: None,
            mixed: None,
            boards: Ok(vec![]),
            output: Default::default(),
        }
    }
}
fn number(ui: &mut Ui, key: &str, value: &mut f64, min: f64) {
    ui.horizontal_wrapped(|ui| {
        ui.label(tr(key));
        let mut x = *value;
        if ui
            .add_sized(
                [92., 22.],
                NumField::new(&mut x).range(min..=1e6).max_decimals(2),
            )
            .changed()
            && x.is_finite()
        {
            *value = x.clamp(min, 1e6)
        }
    });
}
fn copy(ui: &mut Ui, text: String) {
    if ui.add(Ib::with_text("benchmark.copy", tr("f.cut.copy"))).clicked() {
        ui.ctx().copy_text(text)
    }
}
pub(super) fn show(ui: &mut Ui, app: &mut App) {
    ui.collapsing(tr("f.cut.tools"), |ui| {
        let key = ui.id().with(("production", app.engine.instance()));
        let mut s = ui
            .data_mut(|d| d.remove_temp::<State>(key))
            .unwrap_or_default();
        ui.collapsing(tr("f.tile.title"), |ui| {
            output::show(ui, app, &mut s.output)
        });
        ui.small(tr("f.cut.shared"));
        let mut remove = None;
        let multiple = s.input.parts.len() > 1;
        for (i, p) in s.input.parts.iter_mut().enumerate() {
            ui.push_id(i, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.strong(format!("#{}", i + 1));
                    if multiple
                        && ui
                            .add(Ib::with_text("fill_gallery.remove", tr("f.cut.remove")))
                            .clicked()
                    {
                        remove = Some(i)
                    }
                });
                number(ui, "f.cut.w", &mut p.w, 0.01);
                number(ui, "f.cut.h", &mut p.h, 0.01);
                let mut n = p.count as f64;
                number(ui, "f.cut.n", &mut n, 1.);
                p.count = n.round() as usize;
            });
        }
        if let Some(i) = remove {
            s.input.parts.remove(i);
        }
        if s.input.parts.len() < 100
            && ui.add(Ib::with_text("fill_gallery.add", tr("f.cut.add"))).clicked()
        {
            s.input.parts.push(Part {
                w: 100.,
                h: 100.,
                count: 1,
            })
        }
        ui.collapsing(tr("f.quote.title"), |ui| roll(ui, &mut s));
        ui.small(tr("f.cut.stock"));
        ui.horizontal_wrapped(|ui| {
            for (w, h) in [(1220, 2440), (1500, 3000), (600, 900)] {
                if ui.button(format!("{w} × {h}")).clicked() {
                    s.input.w = w as f64;
                    s.input.h = h as f64;
                }
            }
        });
        number(ui, "f.cut.w", &mut s.input.w, 0.01);
        number(ui, "f.cut.h", &mut s.input.h, 0.01);
        number(ui, "f.cut.kerf", &mut s.input.kerf, 0.);
        if s.previous.as_ref() != Some(&s.input) {
            let Input { parts, w, h, kerf } = &s.input;
            s.mixed = plan::shelf(parts, *w, *h);
            s.boards = plan::cut(parts, *w, *h, *kerf);
            s.previous = Some(s.input.clone());
            s.index = 0;
        }
        ui.collapsing(tr("f.cut.mix"), |ui| {
            if let Some((sheet, overflow)) = &s.mixed {
                ui.label(usage(sheet));
                if !overflow.is_empty() {
                    ui.label(format!("{} {:?}", tr("f.cut.overflow"), overflow));
                }
                if !sheet.pieces.is_empty()
                    && ui
                        .add(Ib::with_text("flow.preview", tr("f.cut.preview")))
                        .clicked()
                {
                    if let Err(e) = preview(&mut app.engine, app.page, sheet) {
                        app.status = e;
                    }
                }
            } else {
                ui.label(tr("f.cut.limit"));
            }
        });
        ui.collapsing(tr("f.cut.title"), |ui| match &s.boards {
            Err(0) => {
                ui.label(tr("f.cut.limit"));
            }
            Err(item) => {
                ui.label(format!("{} #{item}", tr("f.cut.large")));
            }
            Ok(sheets) => {
                pager(ui, &mut s.index, sheets.len());
                if let Some(sheet) = sheets.get(s.index) {
                    ui.label(detail(s.index, sheet));
                }
                if ui.add(Ib::with_text("benchmark.copy", tr("f.cut.copy"))).clicked() {
                    let mut text = format!(
                        "{} × {} mm\n{} {} mm\n",
                        s.input.w,
                        s.input.h,
                        tr("f.cut.kerf"),
                        s.input.kerf
                    );
                    for (i, sheet) in sheets.iter().enumerate() {
                        let _ = writeln!(text, "{}", detail(i, sheet));
                    }
                    ui.ctx().copy_text(text);
                }
            }
        });
        ui.data_mut(|d| d.insert_temp(key, s));
    });
}
fn pager(ui: &mut Ui, i: &mut usize, n: usize) {
    *i = (*i).min(n.saturating_sub(1));
    ui.horizontal_wrapped(|ui| {
        if ui.add_enabled(*i > 0, egui::Button::new("◀")).clicked() {
            *i = i.saturating_sub(1);
        }
        ui.label(format!("{} / {n}", *i + 1));
        if ui.add_enabled(*i + 1 < n, egui::Button::new("▶")).clicked() {
            *i += 1;
        }
    });
}
fn usage(s: &Sheet) -> String {
    let percent = s.usage.clamp(0., 1.) * 100.;
    format!(
        "{} {percent:.2}% · {} {:.2}%",
        tr("f.cut.use"),
        tr("f.cut.waste"),
        100. - percent
    )
}
fn detail(i: usize, s: &Sheet) -> String {
    let mut text = format!("{} {}\n{}\n", tr("f.cut.sheet"), i + 1, usage(s));
    for p in &s.pieces {
        let _ = writeln!(
            text,
            "#{} ({:.2}, {:.2}) {} × {} mm{}",
            p.item,
            p.x,
            p.y,
            p.w,
            p.h,
            if p.rotated { " ↻90°" } else { "" }
        );
    }
    text
}
fn roll(ui: &mut Ui, s: &mut State) {
    let label = if s.custom {
        tr("f.quote.custom")
    } else {
        format!("{} mm", s.roll)
    };
    egui::ComboBox::from_id_salt("roll")
        .selected_text(&label)
        .show_ui(ui, |ui| {
            for width in [914., 1070., 1270., 1520.] {
                if ui
                    .selectable_label(!s.custom && s.roll == width, format!("{width} mm"))
                    .clicked()
                {
                    s.custom = false;
                    s.roll = width;
                }
            }
            ui.selectable_value(&mut s.custom, true, tr("f.quote.custom"));
        });
    if s.custom {
        number(ui, "f.quote.width", &mut s.roll, 0.01);
    }
    ui.label(tr("f.quote.material"));
    ui.add(
        egui::TextEdit::singleline(&mut s.material)
            .char_limit(80)
            .desired_width(ui.available_width()),
    );
    number(ui, "f.quote.rate", &mut s.price, 0.);
    number(ui, "f.quote.bleed", &mut s.bleed, 0.);
    let Some(charges) = plan::quote(&s.input.parts, s.roll, s.bleed, s.price) else {
        ui.label(tr("f.quote.large"));
        return;
    };
    let mut text = format!(
        "{} {} · {} mm\n{} {:.2}\n{} {} mm\n",
        tr("f.quote.material"),
        s.material,
        s.roll,
        tr("f.quote.rate"),
        s.price,
        tr("f.quote.bleed"),
        s.bleed
    );
    let (mut length, mut area, mut total) = (0., 0., 0.);
    for (p, c) in s.input.parts.iter().zip(charges) {
        let _ = writeln!(
            text,
            "{} × {} mm × {}{}\n{} {} · {:.2} mm · {:.4} m²\n{} {:.2}",
            p.w,
            p.h,
            p.count,
            if c.rotated { " ↻90°" } else { "" },
            tr("f.quote.across"),
            c.across,
            c.length,
            c.area,
            tr("f.quote.sub"),
            c.cost
        );
        length += c.length;
        area += c.area;
        total += c.cost;
    }
    let _ = write!(
        text,
        "{} {length:.2} mm · {area:.4} m²\n{} {total:.2}",
        tr("f.quote.total"),
        tr("f.quote.price")
    );
    ui.label(&text);
    copy(ui, text);
}
fn preview(engine: &mut Engine, page: PageId, sheet: &Sheet) -> Result<(), String> {
    const NAME: &str = "Mixed layout";
    engine
        .run_with_label(
            &Command::AddLayer {
                page,
                name: tr("f.cut.mix"),
            },
            NAME,
        )
        .map_err(|e| e.to_string())?;
    let step = engine.last_step_id();
    let layer = engine
        .document()
        .page(page)
        .map_err(|e| e.to_string())?
        .layers
        .last()
        .ok_or_else(|| tr("f.cut.mix"))?
        .id;
    let mut cmds = Vec::new();
    for p in &sheet.pieces {
        let mut shape = Shape::new(
            engine.new_shape_id(),
            ShapeKind::Rect {
                rect: Rect::new(p.x, p.y, p.x + p.w, p.y + p.h),
                radius: 0.,
                corners: None,
            },
        );
        shape.name = Some(format!("#{}", p.item));
        shape.fill = Fill::None;
        shape.stroke = Some(Stroke::new(Color::BLACK, Stroke::HAIRLINE));
        cmds.push(Command::AddShape { layer, shape });
    }
    if let Err(e) = engine.amend_batch(NAME, &cmds) {
        if let Some(id) = step {
            engine.withdraw_step(id);
        }
        return Err(e.to_string());
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn preview_is_one_step() {
        let doc =
            tracedraw_core::Document::new("test", tracedraw_core::geometry::Size::new(100., 100.));
        let page = doc.pages[0].id;
        let mut engine = Engine::new(doc);
        let (s, _) = plan::shelf(
            &[Part {
                w: 20.,
                h: 50.,
                count: 3,
            }],
            100.,
            100.,
        )
        .unwrap();
        preview(&mut engine, page, &s).unwrap();
        assert_eq!(
            engine.document().pages[0]
                .layers
                .last()
                .unwrap()
                .shapes
                .len(),
            3
        );
        assert_eq!(engine.undo_len(), 1);
        engine.undo().unwrap();
        assert_eq!(engine.document().pages[0].layers.len(), 1);
    }
}
