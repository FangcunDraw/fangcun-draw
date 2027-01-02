//! Native print dialog: freeze a proof before choosing an output folder.
mod render;
mod resume;
mod store;
use crate::{
    app::App,
    files,
    i18n::{tr, trf},
    ui::{btn_icons::Ib, dialogs::PrintState, tips::RichTip},
};
use render::Mode;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, Weak};
use std::time::Duration;
use tracedraw_core::Document;
use web_time::Instant;

#[derive(Clone)]
struct Proof {
    source: (u64, u64),
    mode: Mode,
    records: usize,
    doc: Arc<Document>,
    image: egui::TextureHandle,
}

#[derive(Clone)]
struct ChangedRecipe {
    proof: Proof,
    dir: PathBuf,
    input: String,
}

#[derive(Default)]
struct Progress {
    label: String,
    mode: Mode,
    total: usize,
    done: AtomicUsize,
    closed: AtomicBool,
    timing: Mutex<Timing>,
}

#[derive(Default)]
struct Timing {
    elapsed: Duration,
    samples: usize,
    last: Option<Instant>,
}

impl Progress {
    // Count a verified file towards progress, but only use fresh encodes
    // for the estimate. Checking old receipts is much cheaper than printing.
    fn completed(&self, done: usize, started: Option<Instant>, now: Instant) {
        // Publish the count before releasing its matching timing sample.
        let mut sample = self.timing.lock();
        if let Ok(timing) = &mut sample {
            if let Some(start) = started {
                timing.elapsed += now.saturating_duration_since(start);
                timing.samples += 1;
            }
            timing.last = Some(now);
        }
        self.done.store(done, Ordering::Release);
    }

    fn seconds_left(&self, done: usize, now: Instant) -> Option<u64> {
        if done >= self.total || self.stopped() {
            return None;
        }
        let timing = self.timing.try_lock().ok()?;
        if timing.samples == 0 || self.done.load(Ordering::Acquire) != done {
            return None;
        }
        let average = timing.elapsed.as_secs_f64() / timing.samples as f64;
        let waited = now.checked_duration_since(timing.last?)?.as_secs_f64();
        let seconds = average * (self.total - done) as f64 - waited;
        (seconds > 0.).then(|| seconds.ceil() as u64)
    }

    fn detail(&self, done: usize, now: Instant) -> String {
        if self.stopped() || done >= self.total {
            return String::new();
        }
        let file = resume::output_name(render::kind(self.mode), done);
        let Some(seconds) = self.seconds_left(done, now) else {
            return file;
        };
        let (key, amount) = if seconds < 60 {
            ("updates.left_seconds", seconds)
        } else {
            ("updates.left_minutes", seconds.div_ceil(60))
        };
        let eta = trf(key, &[("n", &amount.to_string())]);
        format!("{file} · {eta}")
    }

    fn cancel(&self) {
        self.closed.store(true, Ordering::Relaxed);
    }

    fn stopped(&self) -> bool {
        self.closed.load(Ordering::Relaxed)
    }

    // Only one of cancellation and final publication can win. A late click
    // cannot turn a committed manifest into a cancelled job.
    fn begin_manifest(&self) -> bool {
        !self.closed.swap(true, Ordering::Relaxed)
    }
}

fn folder_name(dir: &Path) -> String {
    dir.file_name().unwrap_or_default().to_string_lossy().into_owned()
}

fn track(ctx: &egui::Context, dir: &Path, mode: Mode, records: usize) -> Arc<Progress> {
    let kind = match mode {
        Mode::Png => "p07.png",
        Mode::Pdf => "p07.pdf",
        Mode::Sheets => "p07.sheets",
    };
    let run = Arc::new(Progress {
        label: format!("{} · {}", tr(kind), folder_name(dir)),
        mode,
        total: if mode == Mode::Sheets { 1 } else { records },
        ..Default::default()
    });
    // A failed spawn or a finished print drops the only long-lived owner.
    ctx.data_mut(|d| {
        let runs = d.get_temp_mut_or_default::<Vec<Weak<Progress>>>(egui::Id::new("batch-runs"));
        runs.retain(|job| job.strong_count() > 0);
        runs.push(Arc::downgrade(&run));
    });
    run
}

pub(crate) fn progress_window(app: &App, ctx: &egui::Context) {
    if !matches!(app.dialog, crate::ui::dialogs::Dialog::None)
        || app.saving.is_some()
        || app.exporting.is_some()
        || app.opening.is_some()
        || app.open_notice.is_some()
        || app.page_pictures.is_some()
        || app.duplex_backs.is_some()
    {
        return;
    }
    let Some(jobs) = ctx.data(|d| d.get_temp::<Vec<Weak<Progress>>>(egui::Id::new("batch-runs"))) else {
        return;
    };
    let jobs: Vec<_> = jobs.iter().filter_map(Weak::upgrade).collect();
    if jobs.is_empty() {
        return;
    }
    let screen = ctx.content_rect();
    let width = (screen.width() - 40.0).clamp(100.0, 300.0);
    egui::Window::new(tr("p07.title"))
        .id(egui::Id::new("batch-progress"))
        .pivot(egui::Align2::RIGHT_BOTTOM)
        .default_pos(screen.right_bottom() - egui::vec2(16.0, 56.0))
        .resizable(false)
        .show(ctx, |ui| {
            ui.set_width(width);
            egui::ScrollArea::vertical().max_height(screen.height() * 0.35).show(ui, |ui| {
                for job in jobs {
                    ui.push_id(Arc::as_ptr(&job) as usize, |ui| {
                        ui.add(egui::Label::new(&job.label).truncate()).on_hover_text(&job.label);
                        let done = job.done.load(Ordering::Acquire);
                        let detail = job.detail(done, Instant::now());
                        if !detail.is_empty() {
                            ctx.request_repaint_after(Duration::from_secs(1));
                        }
                        // One line even when the estimate first appears, so
                        // the cancel button stays under the pointer.
                        ui.add(egui::Label::new(&detail).truncate()).on_hover_text(detail);
                        ui.horizontal_wrapped(|ui| {
                            ui.add(
                                egui::ProgressBar::new(done as f32 / job.total.max(1) as f32)
                                    .desired_width(width * 0.5)
                                    .text(format!("{done} / {}", job.total)),
                            );
                            let cancel = egui::Button::new(tr("dialog.cancel"));
                            if ui.add_enabled(!job.stopped(), cancel).clicked() {
                                job.cancel();
                                ui.ctx().request_repaint();
                            }
                        });
                    });
                }
            });
        });
}

fn start(app: &mut App, ctx: &egui::Context, p: Proof, dir: PathBuf, new_recipe: Option<String>) {
    let done = tr("p07.done");
    let failed = tr("p07.failed");
    let conflict = tr("p07.conflict");
    let cancelled = tr("status.cancelled");
    let child = new_recipe.as_ref().map(|input| {
        resume::recipe_folder(&dir, input, p.records, render::kind(p.mode))
    });
    let run = track(ctx, child.as_deref().unwrap_or(&dir), p.mode, p.records);
    app.start_print_job(move || {
        if run.stopped() {
            return Ok(cancelled);
        }
        let dir = if let Some(input) = new_recipe {
            resume::separate_folder(&dir, &input, p.records, render::kind(p.mode))
                .map_err(|e| format!("{failed}: {e}"))?
        } else {
            dir
        };
        let result = render::write_cancellable(&p.doc, p.records, p.mode, &dir, &run).map_err(|e| {
            let reason = if e.kind() == std::io::ErrorKind::AlreadyExists {
                conflict
            } else {
                failed
            };
            format!("{reason}: {e}")
        })?;
        Ok(match result {
            resume::Outcome::Complete => format!("{done} · {}", folder_name(&dir)),
            resume::Outcome::Cancelled => cancelled,
        })
    });
}

fn prepare(app: &App, st: &PrintState, mode: Mode) -> Result<Document, String> {
    let src = app.doc();
    if src.pages.is_empty() {
        return Err(tr("merge.no_records"));
    }
    let ready = |doc: &Document| {
        crate::preflight::ensure_production_ready(doc, &crate::preflight::missing_for(app, doc))
    };
    let clean = tracedraw_io::for_output(src);
    ready(&clean)?;
    if mode != Mode::Sheets {
        if mode == Mode::Png
            && clean.pages.iter().any(|p| {
                let w = (p.size.width * 300. / 25.4).ceil();
                let h = (p.size.height * 300. / 25.4).ceil();
                !(1.0..=32768.).contains(&w) || !(1.0..=32768.).contains(&h) || w * h > 40_000_000.
            })
        {
            return Err(tr("p07.limit"));
        }
        return Ok(clean.into_owned());
    }
    // One record per page, never multiply records by the printer copy count.
    let mut opts = st.clone();
    opts.range = 0;
    opts.all_pages = true;
    opts.parity = 0;
    opts.copies = 1;
    opts.as_bitmap = false;
    let sheets = crate::export::print_sheets(app, &opts);
    let out = tracedraw_io::for_output(&sheets);
    ready(&out)?;
    Ok(out.into_owned())
}

fn proof(app: &App, st: &PrintState, mode: Mode, ctx: &egui::Context) -> Result<Proof, String> {
    let doc = prepare(app, st, mode)?;
    let page = doc.pages.first().ok_or_else(|| tr("merge.no_records"))?;
    let dpi = 25.4 * 360. / page.size.width.max(page.size.height);
    if !dpi.is_finite() || dpi <= 0. {
        return Err(tr("p07.limit"));
    }
    let pix = tracedraw_render::render_page_export_image_ss(&doc, page.id, dpi, true, 1)
        .ok_or_else(|| tr("p07.failed"))?;
    let image = egui::ColorImage::from_rgba_premultiplied(
        [pix.width() as usize, pix.height() as usize],
        pix.data(),
    );
    Ok(Proof {
        source: (app.engine.instance(), app.engine.revision()),
        mode,
        records: app.doc().pages.len(),
        doc: Arc::new(doc),
        image: ctx.load_texture("batch-proof", image, Default::default()),
    })
}

pub(crate) fn clear(ctx: &egui::Context) {
    ctx.data_mut(|d| {
        let key = egui::Id::new("batch-proof");
        d.remove::<Proof>(key);
        d.remove::<String>(key);
        d.remove::<ChangedRecipe>(key);
        d.remove::<bool>(key);
    });
}

fn choices(ui: &mut egui::Ui, mode: &mut Mode) {
    ui.strong(tr("p07.title"));
    ui.label(tr("p07.all"));
    ui.label(tr("p07.hint"));
    ui.horizontal_wrapped(|ui| {
        for (value, key) in [
            (Mode::Png, "p07.png"),
            (Mode::Pdf, "p07.pdf"),
            (Mode::Sheets, "p07.sheets"),
        ] {
            ui.radio_value(mode, value, tr(key))
                .rich_tip(crate::ui::tips::pair(key, "p07.hint"));
        }
    });
}

pub(crate) fn show(app: &mut App, ui: &mut egui::Ui, st: &PrintState, close: &mut bool) {
    let files::FolderAction::PickFolder(token) = files::FolderUse::ExportAssets.action() else {
        return;
    };
    let key = egui::Id::new("batch-proof");
    if ui.data(|d| d.get_temp::<bool>(key).unwrap_or(false)) {
        ui.data_mut(|d| d.remove::<bool>(key));
        *close = true;
        return;
    }
    let kind = key.with("mode");
    let mut mode = ui.data(|d| d.get_temp::<Mode>(kind)).unwrap_or_default();
    let old_mode = mode;
    choices(ui, &mut mode);
    if old_mode != mode {
        clear(ui.ctx());
    }
    ui.data_mut(|d| d.insert_temp(kind, mode));
    let mut sample = ui.data(|d| d.get_temp::<Proof>(key));
    if sample.as_ref().is_some_and(|s| {
        s.mode != mode || s.source != (app.engine.instance(), app.engine.revision())
    }) {
        clear(ui.ctx());
        sample = None;
    }
    if ui
        .add(Ib::new("menu.file.print_preview"))
        .rich_tip(crate::ui::tips::pair(
            "menu.file.print_preview",
            "p07.preview",
        ))
        .clicked()
    {
        clear(ui.ctx());
        sample = match proof(app, st, mode, ui.ctx()) {
            Ok(p) => {
                ui.data_mut(|d| d.insert_temp(key, p.clone()));
                Some(p)
            }
            Err(e) => {
                app.status = e.clone();
                ui.data_mut(|d| d.insert_temp(key, e));
                None
            }
        };
    }
    if let Some(reason) = ui.data(|d| d.get_temp::<String>(key)) {
        ui.colored_label(ui.visuals().error_fg_color, reason);
    }
    if let Some(p) = &sample {
        ui.horizontal(|ui| {
            ui.add(egui::Image::new(&p.image).fit_to_exact_size(p.image.size_vec2() * 0.48));
            ui.vertical(|ui| {
                ui.label(tr("p07.preview"));
                ui.label(tr("print.sheets").replace("{n}", &p.doc.pages.len().to_string()));
            });
        });
    }
    if let Some(pending) = ui.data(|d| d.get_temp::<ChangedRecipe>(key)) {
        if pending.proof.source != (app.engine.instance(), app.engine.revision()) {
            ui.data_mut(|d| d.remove::<ChangedRecipe>(key));
            app.status = tr("p07.preview");
            return;
        }
        ui.label(tr("p08.changed"));
        ui.horizontal_wrapped(|ui| {
            if ui
                .add(Ib::with_text("export_docker.export", tr("p08.confirm")))
                .rich_tip(crate::ui::tips::pair("p08.confirm", "p08.changed"))
                .clicked()
            {
                start(app, ui.ctx(), pending.proof, pending.dir, Some(pending.input));
                ui.data_mut(|d| d.remove::<ChangedRecipe>(key));
                *close = true;
            }
            if ui.add(Ib::new("dialog.cancel")).clicked() {
                ui.data_mut(|d| d.remove::<ChangedRecipe>(key));
            }
        });
        return;
    }
    ui.horizontal_wrapped(|ui| {
        if ui
            .add_enabled(
                sample.is_some(),
                Ib::with_text("export_docker.export", tr("p07.export")),
            )
            .rich_tip(crate::ui::tips::pair("p07.export", "p07.hint"))
            .rich_disabled_tip(tr("p07.preview"))
            .clicked()
        {
            if let Some(p) = sample {
                let ctx = ui.ctx().clone();
                files::pick_folder_with(token, None, move |app, dir| {
                    if p.source != (app.engine.instance(), app.engine.revision()) {
                        app.status = tr("p07.preview");
                        return;
                    }
                    let check = render::input_hash(&p.doc).and_then(|input| {
                        resume::changed(&dir, &input, p.records, render::kind(p.mode))
                            .map(|changed| (input, changed))
                    });
                    match check {
                        Ok((input, true)) => {
                            ctx.data_mut(|d| d.insert_temp(key, ChangedRecipe { proof: p, dir, input }));
                        }
                        Ok((_, false)) => {
                            start(app, &ctx, p, dir, None);
                            ctx.data_mut(|d| d.insert_temp(key, true));
                        }
                        Err(e) => app.status = format!("{}: {e}", tr("p07.failed")),
                    }
                });
            }
        }
        if ui
            .add(Ib::new("dialog.cancel"))
            .rich_tip(crate::ui::tips::keyed("dialog.cancel"))
            .clicked()
        {
            *close = true;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Leave the process between two PDF records. No in-memory progress or
    /// destructors can help the next process resume the CSV job (#117).
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn csv_pdf_restart_keeps_verified_records_and_rejects_changed_rows() {
        use crate::ui::dialogs::PrintMergeState;
        use std::{fs, process};
        use tracedraw_core::{Point, ShapeKind, TextSpan};

        const CHILD_DIR: &str = "TRACEDRAW_TEST_P08_CSV_CHILD_DIR";
        const STOPPED: i32 = 71;
        if let Some(dir) = std::env::var_os(CHILD_DIR) {
            let dir = PathBuf::from(dir);
            let original = fs::read(dir.join("proof.tdraw")).unwrap();
            let doc = Document::from_tdraw_bytes(&original).unwrap();
            let input = render::input_hash(&doc).unwrap();
            resume::save(&dir, &input, 2, "pdf", |i, _| {
                if i == 1 {
                    process::exit(STOPPED);
                }
                Ok(tracedraw_io::pdf::document_to_pdf(
                    &doc.with_master_layers_on_pages(&[i]),
                ))
            })
            .unwrap();
            panic!("the worker must exit before publishing record two");
        }

        let mut app = App::headless();
        app.new_shape(ShapeKind::Text {
            spans: vec![TextSpan::new("Card <Code>", "Arial", 12.0)],
            origin: Point::new(10.0, 10.0),
            frame: None,
            align: Default::default(),
            para: Default::default(),
            on_path: None,
        })
        .unwrap();
        let merge = |csv| {
            let (headers, rows) = crate::export::parse_csv(csv);
            let state = PrintMergeState { headers, rows, ..Default::default() };
            crate::print_merge::merged_document(&app, &state).unwrap()
        };
        let doc = merge("Code,Qty\nA01,2\nB02,3\n");
        assert_eq!(doc.pages.len(), 2);
        let dir = std::env::temp_dir().join(format!("p08-csv-restart-{}", process::id()));
        fs::create_dir(&dir).unwrap();
        let mut proof = Vec::new();
        doc.write_tdraw_version(&mut proof, tracedraw_core::document::TDRAW_FORMAT_VERSION)
            .unwrap();
        fs::write(dir.join("proof.tdraw"), &proof).unwrap();
        let child = process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "batch_output::tests::csv_pdf_restart_keeps_verified_records_and_rejects_changed_rows"])
            .env(CHILD_DIR, &dir)
            .output()
            .unwrap();
        assert_eq!(child.status.code(), Some(STOPPED), "{child:?}");
        let first = dir.join("record-0001.pdf");
        let receipt = dir.join(".batch-resume-v1/record-0001.pdf.sha256");
        let original = fs::read(&first).unwrap();
        let hash = fs::read_to_string(&receipt).unwrap();
        assert!(original.starts_with(b"%PDF-"));
        assert!(!dir.join("record-0002.pdf").exists());
        assert!(!dir.join("batch.csv").exists());

        let changed = merge("Code,Qty\nA01,2\nC03,3\n");
        let different = render::input_hash(&changed).unwrap();
        assert!(resume::changed(&dir, &different, 2, "pdf").unwrap());
        let err = resume::save(&dir, &different, 2, "pdf", |_, _| unreachable!()).unwrap_err();
        assert_eq!(err.kind(), std::io::ErrorKind::InvalidInput);
        let reopened = Document::from_tdraw_bytes(&proof).unwrap();
        let input = render::input_hash(&reopened).unwrap();
        let mut encoded = Vec::new();
        resume::save(&dir, &input, 2, "pdf", |i, _| {
            encoded.push(i);
            Ok(tracedraw_io::pdf::document_to_pdf(
                &reopened.with_master_layers_on_pages(&[i]),
            ))
        })
        .unwrap();
        assert_eq!(encoded, [1]);
        assert_eq!(fs::read(&first).unwrap(), original);
        assert_eq!(fs::read_to_string(receipt).unwrap(), hash);
        let report = fs::read_to_string(dir.join("batch.csv")).unwrap();
        assert_eq!(report.lines().count(), 3);
        assert!(report.contains(&format!(",1,record-0001.pdf,{input},{hash},ok")));
        assert!(report.contains(",2,record-0002.pdf,"));
        assert!(fs::read(dir.join("record-0002.pdf")).unwrap().starts_with(b"%PDF-"));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn resumed_batch_estimates_only_fresh_outputs_and_counts_down() {
        let ctx = crate::theme::ui_context();
        let job = track(&ctx, Path::new("out"), Mode::Png, 35);
        let start = Instant::now();
        job.completed(8, None, start);
        assert_eq!(job.detail(8, start), "record-0009.png");
        let next = start + Duration::from_secs(2);
        job.completed(9, Some(start), next);
        assert_eq!(job.seconds_left(8, next), None, "stale count");
        assert_eq!(job.seconds_left(9, next), Some(52));
        assert_eq!(job.seconds_left(9, next + Duration::from_secs(3)), Some(49));
        assert_eq!(job.seconds_left(9, next + Duration::from_secs(53)), None);
        assert!(job.detail(9, next).starts_with("record-0010.png · "));
        assert!(job.detail(35, next).is_empty());
        job.cancel();
        assert!(job.detail(9, next).is_empty());
        assert_eq!(job.seconds_left(9, next), None);
    }

    #[test]
    fn batch_progress_names_the_actual_recipe_folder_and_output() {
        let ctx = crate::theme::ui_context();
        let folder = resume::recipe_folder(Path::new("private/out"), "sample", 35, "pdf");
        let pdf = track(&ctx, &folder, Mode::Pdf, 35);
        let sheets = track(&ctx, Path::new("out"), Mode::Sheets, 35);
        let now = Instant::now();
        assert!(pdf.label.ends_with("batch-sample-35-pdf"));
        assert!(!pdf.label.contains("private"));
        assert_eq!(pdf.detail(20, now), "record-0021.pdf");
        assert_eq!(sheets.detail(0, now), "sheets.pdf");
        assert!(sheets.detail(1, now).is_empty());
    }

    #[test]
    fn only_the_clicked_batch_stops_after_the_print_dialog_closes() {
        use egui::{accesskit::Role, Event, Pos2};
        let ctx = crate::theme::ui_context();
        ctx.enable_accesskit();
        let mut app = App::headless();
        let (_tx, rx) = std::sync::mpsc::channel();
        // A later print can finish while an earlier batch is still running.
        app.print_jobs_before.push(rx);
        let first = track(&ctx, Path::new("private/first"), Mode::Png, 4);
        let second = track(&ctx, Path::new("private/second"), Mode::Sheets, 4);
        assert_eq!((first.total, second.total), (4, 1));
        assert!(first.label.ends_with("first") && !first.label.contains("private"));
        clear(&ctx);
        let mut frame = |events| {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(Pos2::ZERO, egui::vec2(720., 640.))),
                events,
                ..Default::default()
            };
            let mut out = ctx.run_ui(input, |ui| crate::ui::dialogs::show(&mut app, ui.ctx()));
            out.textures_delta.clear();
            let label = tr("dialog.cancel");
            let tree = out.platform_output.accesskit_update.unwrap();
            let mut buttons: Vec<_> = tree.nodes.iter().filter_map(|(_, node)| {
                if node.role() != Role::Button || node.label() != Some(label.as_str()) {
                    return None;
                }
                let b = node.bounds()?;
                let pos = egui::pos2(((b.x0 + b.x1) * 0.5) as f32, ((b.y0 + b.y1) * 0.5) as f32);
                Some((pos, !node.is_disabled()))
            }).collect();
            buttons.sort_by(|a, b| a.0.y.total_cmp(&b.0.y));
            buttons
        };
        frame(vec![]);
        let buttons = frame(vec![Event::Key {
            key: egui::Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }]);
        assert_eq!(buttons.len(), 2);
        assert!(!first.stopped() && !second.stopped());
        let pos = buttons[1].0;
        for pressed in [true, false] {
            frame(vec![
                Event::PointerMoved(pos),
                Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                },
            ]);
        }
        assert!(!first.stopped() && second.stopped());
        assert!(!second.begin_manifest());
        let buttons = frame(vec![]);
        assert!(buttons[0].1 && !buttons[1].1);
        drop(second);
        assert_eq!(frame(vec![]).len(), 1);
        assert!(first.begin_manifest());
        assert!(!frame(vec![])[0].1);
        drop(first);
        assert!(frame(vec![]).is_empty());
    }

    #[test]
    fn batch_uses_all_records_once_and_keeps_the_original_settings() {
        let mut app = App::headless();
        app.run(tracedraw_core::Command::AddPage {
            name: None,
            size: tracedraw_core::geometry::Size::new(90., 54.),
            layer: None,
        });
        assert_eq!(app.doc().pages.len(), 2);
        let st = PrintState {
            copies: 5,
            all_pages: false,
            range: 1,
            layout_kind: 1,
            cols: 2,
            rows: 1,
            ..Default::default()
        };
        let before = st.clone();
        let rev = app.engine.revision();
        for mode in [Mode::Png, Mode::Pdf, Mode::Sheets] {
            let doc = prepare(&app, &st, mode).unwrap();
            assert_eq!(doc.pages.len(), if mode == Mode::Sheets { 1 } else { 2 });
        }
        assert_eq!(app.engine.revision(), rev);
        assert_eq!(st, before);
    }
}
