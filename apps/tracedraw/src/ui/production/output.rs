//! Tiled export from a snapshot of the current page.
use super::{
    number, pager,
    plan::{tiles, Tile},
};
use crate::{app::App, files, i18n::tr, ui::btn_icons::Ib};
use egui::{Color32, TextureHandle, Ui};
use std::sync::{mpsc, Arc, Mutex};
use tracedraw_core::{
    geometry::{Affine, Size},
    Document, PageId,
};

type Job = Arc<Mutex<mpsc::Receiver<Option<Vec<u8>>>>>;
#[derive(Clone)]
pub(super) struct Settings {
    width: f64,
    height: f64,
    overlap: f64,
    dpi: f64,
    pdf: bool,
    index: usize,
    thumb: Option<(PageId, u64, TextureHandle)>,
    pending: Option<(String, &'static str, Job)>,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            width: 914.,
            height: 1200.,
            overlap: 10.,
            dpi: 100.,
            pdf: false,
            index: 0,
            thumb: None,
            pending: None,
        }
    }
}
pub(super) fn show(ui: &mut Ui, app: &mut App, s: &mut Settings) {
    if let Some((name, ext, rx)) = s.pending.take() {
        let result = rx.lock().ok().map(|r| r.try_recv());
        match result {
            Some(Ok(Some(bytes))) => files::Dialog::new()
                .set_title(tr("f.tile.title"))
                .add_filter(ext, &[ext])
                .set_file_name(name)
                .save_bytes(app, bytes),
            Some(Err(mpsc::TryRecvError::Empty)) => {
                s.pending = Some((name, ext, rx));
                ui.spinner();
                return;
            }
            _ => app.status = tr("f.tile.fail"),
        }
    }
    number(ui, "f.tile.w", &mut s.width, 0.01);
    number(ui, "f.tile.h", &mut s.height, 0.01);
    number(ui, "f.tile.overlap", &mut s.overlap, 0.);
    let size = app.page_size();
    let Some(list) = tiles(size.width, size.height, s.width, s.height, s.overlap) else {
        ui.label(tr("f.tile.invalid"));
        return;
    };
    let Some(last) = list.last() else { return };
    ui.label(format!("{} {} × {}", tr("f.tile.grid"), last.row, last.col));
    pager(ui, &mut s.index, list.len());
    let Some(&tile) = list.get(s.index) else {
        return;
    };
    thumbnail(ui, app, s, &list);
    ui.horizontal_wrapped(|ui| {
        ui.radio_value(&mut s.pdf, false, "PNG");
        ui.radio_value(&mut s.pdf, true, "PDF");
    });
    if !s.pdf {
        number(ui, "f.tile.dpi", &mut s.dpi, 1.);
    }
    let stem = files::clean_file_name_for(&app.export_stem(), true);
    let ext = if s.pdf { "pdf" } else { "png" };
    let name = tile.filename(&stem, ext);
    ui.label(&name);
    ui.label(format!(
        "({:.2}, {:.2}) · {:.2} × {:.2} mm",
        tile.x, tile.y, tile.w, tile.h
    ));
    let one = ui
        .add(Ib::with_text("quick_export.export", tr("f.tile.one")))
        .clicked();
    let all = ui
        .add(Ib::with_text("quick_export.export", tr("f.tile.all")))
        .clicked();
    if !one && !all {
        return;
    }
    let page = app.page;
    let doc = app.engine.shared_document();
    let dpi = s.dpi;
    let (tx, rx) = mpsc::channel();
    let (file, kind) = if all {
        (format!("{stem}.zip"), "zip")
    } else {
        (name, ext)
    };
    let ctx = ui.ctx().clone();
    let work = move || {
        let bytes = encode(
            &doc,
            page,
            if all {
                &list
            } else {
                std::slice::from_ref(&tile)
            },
            &stem,
            ext,
            dpi,
            all,
        );
        let _ = tx.send(bytes);
        ctx.request_repaint();
    };
    #[cfg(not(target_arch = "wasm32"))]
    if std::thread::Builder::new().spawn(work).is_err() {
        app.status = tr("f.tile.fail");
        return;
    }
    #[cfg(target_arch = "wasm32")]
    work();
    s.pending = Some((file, kind, Arc::new(Mutex::new(rx))));
}

fn thumbnail(ui: &mut Ui, app: &App, s: &mut Settings, list: &[Tile]) {
    let size = app.page_size();
    let scale =
        (ui.available_width().clamp(1., 260.) / size.width as f32).min(180. / size.height as f32);
    let (frame, _) = ui.allocate_exact_size(
        egui::vec2(size.width as f32, size.height as f32) * scale,
        egui::Sense::hover(),
    );
    let rev = app.engine.revision();
    if !matches!(&s.thumb,Some((page,r,_)) if *page==app.page&&*r==rev) {
        s.thumb = tracedraw_render::render_page_image(
            app.doc(),
            app.page,
            25.4 * 320. / size.width.max(size.height),
        )
        .map(|pm| {
            let image = egui::ColorImage::from_rgba_premultiplied(
                [pm.width() as usize, pm.height() as usize],
                pm.data(),
            );
            (
                app.page,
                rev,
                ui.ctx()
                    .load_texture("tile-sheet", image, Default::default()),
            )
        });
    }
    let painter = ui.painter();
    painter.rect_filled(frame, 0, Color32::WHITE);
    if let Some((_, _, t)) = &s.thumb {
        painter.image(
            t.id(),
            frame,
            egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1., 1.)),
            Color32::WHITE,
        );
    }
    let rect = |tile: &Tile| {
        egui::Rect::from_min_size(
            frame.min + egui::vec2(tile.x as f32, tile.y as f32) * scale,
            egui::vec2(tile.w as f32, tile.h as f32) * scale,
        )
    };
    for tile in list {
        painter.rect_stroke(
            rect(tile),
            0,
            (1., Color32::DARK_GRAY),
            egui::StrokeKind::Inside,
        );
    }
    if let Some(tile) = list.get(s.index) {
        painter.rect_stroke(
            rect(tile),
            0,
            (2., ui.visuals().selection.bg_fill),
            egui::StrokeKind::Inside,
        );
    }
}

fn encode(
    doc: &Document,
    page: PageId,
    list: &[Tile],
    stem: &str,
    ext: &str,
    dpi: f64,
    all: bool,
) -> Option<Vec<u8>> {
    let i = doc.pages.iter().position(|p| p.id == page)?;
    let source = doc.with_master_layers_on_pages(&[i]);
    let mut entries = Vec::new();
    let mut bytes = 0usize;
    for &tile in list {
        let mut slice = source.clone();
        let p = slice.pages.first_mut()?;
        // Tile rows start at the top. Document y increases upwards.
        let shift = Affine::translate((-tile.x, tile.y + tile.h - p.size.height));
        p.size = Size::new(tile.w, tile.h);
        for shape in p.layers.iter_mut().flat_map(|l| l.shapes.iter_mut()) {
            shape.transform_by(shift);
            for effect in shape.effects.iter_mut() {
                if let tracedraw_core::live::Effect::Blend { end, .. } = effect {
                    end.transform_by(shift);
                }
            }
        }
        let id = p.id;
        let data = if ext == "png" {
            let w = (tile.w * dpi / 25.4).ceil();
            let h = (tile.h * dpi / 25.4).ceil();
            if w * h > 64e6 || w.max(h) > 32768. {
                return None;
            }
            let image = tracedraw_render::render_page_export_image_ss(&slice, id, dpi, true, 1)?;
            crate::export::record_dpi(image.encode_png().ok()?, "png", dpi)
        } else {
            let pdf = tracedraw_io::pdf::document_to_pdf(&slice);
            if !pdf.starts_with(b"%PDF-") {
                return None;
            }
            pdf
        };
        if !all {
            return Some(data);
        }
        bytes = bytes.checked_add(data.len())?;
        if bytes > 256 * 1024 * 1024 {
            return None;
        }
        entries.push((tile.filename(stem, ext), data));
    }
    files::zip_entries(&entries).ok()
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn export_both_formats_and_bundle() {
        let doc = Document::new("A", Size::new(50.8, 25.4));
        let page = doc.pages[0].id;
        let list = tiles(50.8, 25.4, 25.4, 25.4, 0.).unwrap();
        let png = encode(&doc, page, &list, "A", "png", 100., false).unwrap();
        let img = image::load_from_memory(&png).unwrap();
        assert_eq!((img.width(), img.height()), (100, 100));
        let pdf = encode(&doc, page, &list, "A", "pdf", 100., false).unwrap();
        assert!(pdf.starts_with(b"%PDF-"));
        let zip = encode(&doc, page, &list, "A", "png", 100., true).unwrap();
        let mut files = zip::ZipArchive::new(std::io::Cursor::new(zip)).unwrap();
        assert_eq!(files.len(), 2);
        assert!(files.by_name("A_片1x2.png").is_ok());
    }
}
