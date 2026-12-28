//! An export made and written on a worker thread, with a window that
//! shows how far it got. A drawing of many pages, or a large picture,
//! takes seconds to minutes to export, and the interface froze meanwhile
//! with nothing saying why.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{mpsc, Arc};

/// How long the export goes on before the window shows: one done sooner
/// ends without it flashing up.
pub const WINDOW_AFTER: std::time::Duration = std::time::Duration::from_millis(400);

/// An export running on a worker thread.
pub struct Exporting {
    pub path: PathBuf,
    /// The files written so far, of `steps`.
    pub done: Arc<AtomicUsize>,
    pub steps: usize,
    /// The options dialog was not shown: the status line says so at the
    /// end (`ui::dialogs::export_done`).
    pub last_options: bool,
    pub started: web_time::Instant,
    cancelled: Arc<AtomicBool>,
    rx: mpsc::Receiver<Result<String, String>>,
}

impl Exporting {
    /// Start `work` on a thread of its own.
    pub fn start(work: crate::export::ExportWork, last_options: bool) -> Result<Exporting, String> {
        let done = Arc::new(AtomicUsize::new(0));
        let cancelled = Arc::new(AtomicBool::new(false));
        let cancel_worker = cancelled.clone();
        let (tx, rx) = mpsc::channel();
        let (path, steps, count) = (work.path.clone(), work.steps(), done.clone());
        std::thread::Builder::new()
            .name("export".into())
            .spawn(move || {
                let _ = tx.send(work.run_cancellable(&count, || {
                    cancel_worker.load(Ordering::Relaxed)
                }));
            })
            .map_err(|e| e.to_string())?;
        Ok(Exporting {
            path,
            done,
            steps,
            last_options,
            started: web_time::Instant::now(),
            cancelled,
            rx,
        })
    }

    /// The outcome once the export is over: the status line's words, or
    /// the error.
    pub fn poll(&self) -> Option<Result<String, String>> {
        match self.rx.try_recv() {
            Ok(r) => Some(r),
            Err(mpsc::TryRecvError::Empty) => None,
            Err(mpsc::TryRecvError::Disconnected) => Some(Err("the export stopped".into())),
        }
    }

    /// Wait until the export is over (the program is closing, or another
    /// export starts): its outcome.
    pub fn wait(&self) -> Result<String, String> {
        self.rx
            .recv()
            .unwrap_or_else(|_| Err("the export stopped".into()))
    }

    /// The export dialog handles Escape before other input is blocked.
    pub(crate) fn cancel_on_escape(&mut self, raw: &egui::RawInput) {
        if self.steps < 2 || self.done.load(Ordering::Relaxed) >= self.steps {
            return;
        }
        if raw.events.iter().any(|event| {
            matches!(
                event,
                egui::Event::Key {
                    key: egui::Key::Escape,
                    pressed: true,
                    ..
                }
            )
        }) {
            // Keep the worker's actual status, including a late completion.
            self.last_options = false;
            self.cancelled.store(true, Ordering::Relaxed);
        }
    }
}

/// Estimate from completed files only. A single file has no usable sample.
fn seconds_left(waited: std::time::Duration, done: usize, steps: usize) -> Option<u64> {
    if done == 0 || done >= steps {
        return None;
    }
    Some((waited.as_secs_f64() * (steps - done) as f64 / done as f64).ceil() as u64)
}

/// The window of an export on its way, once it has taken
/// [`WINDOW_AFTER`]: the file's name and a bar, which fills file by file
/// when the export writes several (a file for each page) and moves on its
/// own for one file. Nothing is typed or clicked into the drawing
/// meanwhile (the input is held back, as while a large drawing is saved).
pub fn window(app: &mut crate::app::App, ctx: &egui::Context) {
    use crate::i18n::{tr, trf};
    let Some(job) = &app.exporting else {
        return;
    };
    let waited = job.started.elapsed();
    if waited < WINDOW_AFTER {
        ctx.request_repaint_after(WINDOW_AFTER - waited);
        return;
    }
    let name = job
        .path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_default();
    let done = job.done.load(Ordering::Relaxed).min(job.steps);
    let width = (ctx.content_rect().width() - 32.0).clamp(64.0, 360.0);
    egui::Window::new(trf("exporting.title", &[("name", &name)]))
        .id(egui::Id::new("exporting_window"))
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
        .show(ctx, |ui| {
            ui.set_width(width);
            if job.steps > 1 {
                ui.label(trf(
                    "exporting.pages",
                    &[
                        ("n", &(done + 1).min(job.steps).to_string()),
                        ("total", &job.steps.to_string()),
                    ],
                ));
                ui.add(
                    egui::ProgressBar::new(done as f32 / job.steps as f32).show_percentage(),
                );
                let cancelled = job.cancelled.load(Ordering::Relaxed);
                if let Some(seconds) = seconds_left(waited, done, job.steps).filter(|_| !cancelled) {
                    let (key, amount) = if seconds < 60 {
                        ("updates.left_seconds", seconds)
                    } else {
                        ("updates.left_minutes", seconds.div_ceil(60))
                    };
                    ui.label(trf(key, &[("n", &amount.to_string())]));
                }
                if !cancelled && done < job.steps {
                    ui.label(format!("{} (Esc)", tr("dialog.cancel")));
                }
            } else {
                ui.label(tr("exporting.writing"));
                ui.add(egui::ProgressBar::new(1.0).animate(true));
            }
        });
    ctx.request_repaint_after(std::time::Duration::from_millis(50));
}

/// A large file of another format (a `.cdr`, a PDF, an SVG) about to be
/// opened: its name on screen before the reading starts, which stops the
/// window until the drawing is there. Before, the program stood still
/// from the moment the file was chosen with nothing saying why.
pub fn opening_notice(app: &mut crate::app::App, ctx: &egui::Context) {
    use crate::i18n::{tr, trf};
    let Some((path, _, _)) = &app.open_notice else {
        return;
    };
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_default();
    egui::Window::new(trf("opening.title", &[("name", &name)]))
        .id(egui::Id::new("opening_notice"))
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
        .show(ctx, |ui| {
            ui.set_width(360.0);
            ui.label(tr("opening.wait"));
            ui.add(egui::ProgressBar::new(1.0).animate(true));
        });
    ctx.request_repaint();
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn export_estimate_requires_a_completed_file_and_remaining_work() {
        let elapsed = Duration::from_millis(2500);
        assert_eq!(seconds_left(elapsed, 0, 4), None);
        assert_eq!(seconds_left(elapsed, 1, 4), Some(8));
        assert_eq!(seconds_left(elapsed, 2, 4), Some(3));
        assert_eq!(seconds_left(elapsed, 4, 4), None);
        assert_eq!(seconds_left(elapsed, 5, 4), None);
        assert_eq!(seconds_left(elapsed, 0, 1), None);
        assert_eq!(seconds_left(elapsed, 0, 0), None);
    }

    #[test]
    fn escape_requests_cancellation_only_for_an_unfinished_batch() {
        let (_, rx) = mpsc::channel();
        let mut job = Exporting {
            path: PathBuf::new(),
            done: Arc::new(AtomicUsize::new(0)),
            steps: 1,
            last_options: true,
            started: web_time::Instant::now(),
            cancelled: Arc::new(AtomicBool::new(false)),
            rx,
        };
        let raw = egui::RawInput {
            events: vec![egui::Event::Key {
                key: egui::Key::Escape,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
            ..Default::default()
        };
        job.cancel_on_escape(&raw);
        assert!(!job.cancelled.load(Ordering::Relaxed));
        job.steps = 2;
        job.cancel_on_escape(&raw);
        assert!(job.cancelled.load(Ordering::Relaxed));
        assert!(!job.last_options);
    }
}
