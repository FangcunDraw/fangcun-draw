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
    completed_at: Option<(usize, std::time::Duration)>,
    cancelled: Arc<AtomicBool>,
    cancel_button: Option<egui::Id>,
    cancel_press: Option<(egui::Pos2, f64)>,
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
            completed_at: None,
            cancelled,
            cancel_button: None,
            cancel_press: None,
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

    fn can_cancel(&self) -> bool {
        self.steps > 1
            && self.done.load(Ordering::Relaxed) < self.steps
            && !self.cancelled.load(Ordering::Relaxed)
    }

    fn request_cancel(&mut self) {
        if self.can_cancel() {
            // Keep the worker's actual status, including a late completion.
            self.last_options = false;
            self.cancelled.store(true, Ordering::Relaxed);
        }
    }

    /// Escape also works before the progress window appears.
    fn cancel_on_escape(&mut self, raw: &egui::RawInput) {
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
            self.request_cancel();
        }
    }

    /// Read only the visible button before saving::hold_input drops all
    /// clicks and key presses. Never replay them into the drawing.
    pub(crate) fn handle_cancel_input(&mut self, ctx: &egui::Context, raw: &egui::RawInput) {
        use egui::{Event, Key, PointerButton};
        self.cancel_on_escape(raw);
        let Some(button) = self.cancel_button.and_then(|id| ctx.read_response(id)) else {
            self.cancel_press = None;
            return;
        };
        let hit = |pos| {
            button.interact_rect.contains(pos) && ctx.layer_id_at(pos) == Some(button.layer_id)
        };
        if !self.can_cancel()
            || !raw.focused
            || !button.enabled()
            || !hit(button.interact_rect.center())
        {
            self.cancel_press = None;
            return;
        }
        let (distance, duration) = ctx.options(|o| {
            (
                o.input_options.max_click_dist,
                o.input_options.max_click_duration,
            )
        });
        let now = raw.time.unwrap_or_else(|| ctx.input(|i| i.time));
        if self.cancel_press.is_some_and(|(start, time)| {
            !hit(start) || !(0.0..=duration).contains(&(now - time))
        }) {
            self.cancel_press = None;
        }
        for event in &raw.events {
            match event {
                Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed,
                    ..
                } => {
                    if *pressed {
                        self.cancel_press = hit(*pos).then_some((*pos, now));
                    } else if self.cancel_press.take().is_some_and(|(start, _)| {
                        hit(*pos) && start.distance(*pos) <= distance
                    }) {
                        self.request_cancel();
                    }
                }
                Event::PointerMoved(pos) => {
                    if self.cancel_press.is_some_and(|(start, _)| {
                        !hit(*pos) || start.distance(*pos) > distance
                    }) {
                        self.cancel_press = None;
                    }
                }
                Event::WindowFocused(false) => {
                    self.cancel_press = None;
                    return;
                }
                Event::PointerGone
                | Event::Touch {
                    phase: egui::TouchPhase::Cancel,
                    ..
                } => self.cancel_press = None,
                Event::Key {
                    key: Key::Enter | Key::Space,
                    pressed: true,
                    repeat: false,
                    modifiers,
                    ..
                } if modifiers.is_none() && button.has_focus() => self.request_cancel(),
                Event::AccessKitActionRequest(action)
                    if action.target_node == button.id.accesskit_id()
                        && action.target_tree == egui::accesskit::TreeId::ROOT
                        && action.action == egui::accesskit::Action::Click =>
                {
                    self.request_cancel();
                }
                _ => {}
            }
        }
    }

    /// Sample the average only when a file finishes. Waiting for the next
    /// file consumes the estimate instead of increasing the average.
    fn seconds_left(&mut self, waited: std::time::Duration, done: usize) -> Option<u64> {
        if done == 0 || done >= self.steps || self.cancelled.load(Ordering::Relaxed) {
            return None;
        }
        let measured = match self.completed_at {
            Some((count, time)) if count == done => time,
            _ => {
                self.completed_at = Some((done, waited));
                waited
            }
        };
        let estimate = measured.as_secs_f64() * (self.steps - done) as f64 / done as f64;
        let left = estimate - waited.checked_sub(measured)?.as_secs_f64();
        (left > 0.0).then(|| left.ceil() as u64)
    }
}

/// The window of an export on its way, once it has taken
/// [`WINDOW_AFTER`]: the file's name and a bar, which fills file by file
/// when the export writes several (a file for each page) and moves on its
/// own for one file. Nothing is typed or clicked into the drawing
/// meanwhile (the input is held back, as while a large drawing is saved).
pub fn window(app: &mut crate::app::App, ctx: &egui::Context) {
    use crate::i18n::{tr, trf};
    let Some(job) = &mut app.exporting else {
        return;
    };
    let waited = job.started.elapsed();
    job.cancel_button = None;
    let done = job.done.load(Ordering::Relaxed).min(job.steps);
    let remaining = job.seconds_left(waited, done);
    if waited < WINDOW_AFTER {
        ctx.request_repaint_after(WINDOW_AFTER - waited);
        return;
    }
    let name = job
        .path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_default();
    let width = (ctx.content_rect().width() - 32.0).clamp(64.0, 360.0);
    egui::Window::new(trf("exporting.title", &[("name", &name)]))
        .id(egui::Id::new("exporting_window"))
        .order(egui::Order::Foreground)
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
                let mut cancel = egui::Button::new(format!("{} (Esc)", tr("dialog.cancel")));
                if job.cancel_press.is_some() {
                    cancel = cancel.fill(ui.visuals().widgets.active.bg_fill);
                }
                let button = ui.add_enabled(job.can_cancel(), cancel);
                if button.enabled() && ui.is_rect_visible(button.interact_rect) {
                    job.cancel_button = Some(button.id);
                    if !button.has_focus() && ui.input(|i| i.focused) {
                        button.request_focus();
                    }
                    if button.clicked() {
                        job.request_cancel();
                    }
                } else {
                    job.cancel_press = None;
                }
                if let Some(seconds) = remaining {
                    let (key, amount) = if seconds < 60 {
                        ("updates.left_seconds", seconds)
                    } else {
                        ("updates.left_minutes", seconds.div_ceil(60))
                    };
                    ui.label(trf(key, &[("n", &amount.to_string())]));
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
        let seconds_left = |waited, done, steps| job(steps).seconds_left(waited, done);
        assert_eq!(seconds_left(elapsed, 0, 4), None);
        assert_eq!(seconds_left(elapsed, 1, 4), Some(8));
        assert_eq!(seconds_left(elapsed, 2, 4), Some(3));
        assert_eq!(seconds_left(elapsed, 4, 4), None);
        assert_eq!(seconds_left(elapsed, 5, 4), None);
        assert_eq!(seconds_left(elapsed, 0, 1), None);
        assert_eq!(seconds_left(elapsed, 0, 0), None);
    }

    #[test]
    fn export_estimates_count_down_and_are_local_to_each_job() {
        let mut first = job(3);
        let mut second = job(3);
        assert_eq!(first.seconds_left(Duration::from_secs(10), 1), Some(20));
        assert_eq!(first.seconds_left(Duration::from_secs(15), 1), Some(15));
        assert_eq!(second.seconds_left(Duration::from_secs(3), 1), Some(6));
        assert_eq!(first.seconds_left(Duration::from_secs(30), 1), None);
        assert_eq!(first.seconds_left(Duration::from_secs(32), 2), Some(16));
        assert_eq!(first.seconds_left(Duration::from_secs(35), 2), Some(13));
        assert_eq!(first.seconds_left(Duration::from_secs(36), 3), None);
    }

    fn job(steps: usize) -> Exporting {
        let (_, rx) = mpsc::channel();
        Exporting {
            path: PathBuf::new(),
            done: Arc::new(AtomicUsize::new(0)),
            steps,
            last_options: true,
            started: web_time::Instant::now(),
            completed_at: None,
            cancelled: Arc::new(AtomicBool::new(false)),
            cancel_button: None,
            cancel_press: None,
            rx,
        }
    }

    #[test]
    fn escape_requests_cancellation_only_for_an_unfinished_batch() {
        let mut job = job(1);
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
        assert_eq!(job.seconds_left(Duration::from_secs(5), 1), Some(5));
        job.cancel_on_escape(&raw);
        assert!(job.cancelled.load(Ordering::Relaxed));
        assert!(!job.last_options);
        assert_eq!(job.seconds_left(Duration::from_secs(6), 1), None);
    }

    fn visible_job(steps: usize) -> Exporting {
        let mut export = job(steps);
        export.started = export.started.checked_sub(WINDOW_AFTER).unwrap();
        export
    }

    /// Follow the shell's input order, then locate the rendered button.
    fn frame(
        ctx: &egui::Context,
        app: &mut crate::app::App,
        events: Vec<egui::Event>,
    ) -> Option<(egui::Pos2, bool)> {
        ctx.enable_accesskit();
        let mut raw = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(720.0, 480.0),
            )),
            events,
            ..Default::default()
        };
        app.exporting.as_mut().unwrap().handle_cancel_input(ctx, &raw);
        crate::saving::hold_input(&mut raw);
        assert!(!raw.events.iter().any(|e| matches!(
            e,
            egui::Event::PointerButton { .. } | egui::Event::Key { pressed: true, .. }
        )));
        let mut out = ctx.run_ui(raw, |ui| window(app, ui.ctx()));
        out.textures_delta.clear();
        let label = format!("{} (Esc)", crate::i18n::tr("dialog.cancel"));
        let tree = out.platform_output.accesskit_update?;
        tree.nodes.iter().find_map(|(_, node)| {
            if node.role() != egui::accesskit::Role::Button
                || node.label() != Some(label.as_str())
            {
                return None;
            }
            let b = node.bounds()?;
            let pos = egui::pos2(((b.x0 + b.x1) / 2.0) as f32, ((b.y0 + b.y1) / 2.0) as f32);
            Some((pos, !node.is_disabled()))
        })
    }

    fn primary(pos: egui::Pos2, pressed: bool) -> egui::Event {
        egui::Event::PointerButton {
            pos,
            pressed,
            button: egui::PointerButton::Primary,
            modifiers: egui::Modifiers::NONE,
        }
    }

    #[test]
    fn only_a_click_inside_the_visible_button_cancels_the_running_batch() {
        use egui::Event::{PointerMoved, WindowFocused};
        let ctx = crate::theme::ui_context();
        let mut app = crate::app::App::headless();
        app.exporting = Some(visible_job(3));
        frame(&ctx, &mut app, vec![]);
        let (pos, enabled) = frame(&ctx, &mut app, vec![]).unwrap();
        assert!(enabled);
        let outside = egui::pos2(8.0, 8.0);
        for events in [
            vec![primary(outside, true), primary(pos, false)],
            vec![primary(pos, true), primary(outside, false)],
            vec![primary(pos, true), PointerMoved(outside), primary(pos, false)],
            vec![primary(pos, true), WindowFocused(false)],
            vec![WindowFocused(true), primary(pos, false)],
        ] {
            assert!(frame(&ctx, &mut app, events).unwrap().1);
        }
        frame(&ctx, &mut app, vec![primary(pos, true)]);
        let export = app.exporting.as_mut().unwrap();
        export.cancel_press.as_mut().unwrap().1 -= 30.0;
        assert!(frame(&ctx, &mut app, vec![primary(pos, false)]).unwrap().1);
        let press = vec![PointerMoved(pos), primary(pos, true)];
        assert!(frame(&ctx, &mut app, press).unwrap().1);
        assert!(!frame(&ctx, &mut app, vec![primary(pos, false)]).unwrap().1);
        let export = app.exporting.as_ref().unwrap();
        assert!(export.cancelled.load(Ordering::Relaxed));
        assert!(!export.last_options);
    }

    #[test]
    fn single_and_finished_exports_ignore_cancel_and_only_the_focused_button_accepts_keys() {
        let ctx = crate::theme::ui_context();
        let mut app = crate::app::App::headless();
        let key = |key| egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        };
        app.exporting = Some(visible_job(1));
        frame(&ctx, &mut app, vec![]);
        assert!(frame(&ctx, &mut app, vec![key(egui::Key::Escape)]).is_none());
        let single = app.exporting.as_ref().unwrap();
        assert!(!single.cancelled.load(Ordering::Relaxed));
        app.exporting = Some(visible_job(2));
        frame(&ctx, &mut app, vec![]);
        let (pos, _) = frame(&ctx, &mut app, vec![]).unwrap();
        frame(&ctx, &mut app, vec![primary(pos, true)]);
        let export = app.exporting.as_ref().unwrap();
        export.done.store(export.steps, Ordering::Relaxed);
        let events = vec![primary(pos, false), key(egui::Key::Escape)];
        assert!(!frame(&ctx, &mut app, events).unwrap().1);
        assert!(app.exporting.as_ref().unwrap().last_options);
        for k in [egui::Key::Enter, egui::Key::Space] {
            app.exporting = Some(visible_job(2));
            frame(&ctx, &mut app, vec![primary(pos, false), key(k)]);
            assert!(frame(&ctx, &mut app, vec![]).unwrap().1);
            let id = app.exporting.as_ref().unwrap().cancel_button.unwrap();
            ctx.memory_mut(|m| m.surrender_focus(id));
            assert!(frame(&ctx, &mut app, vec![key(k)]).unwrap().1);
            assert!(!frame(&ctx, &mut app, vec![key(k)]).unwrap().1);
            let export = app.exporting.as_ref().unwrap();
            assert!(export.cancelled.load(Ordering::Relaxed));
        }
    }
}
