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
    ignore_escape_until_release: bool,
    cancel_button: Option<egui::Id>,
    cancel_press: Option<(egui::Pos2, f64)>,
    picture_button: Option<(u64, egui::Id)>,
    picture_press: Option<(egui::Pos2, f64)>,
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
            ignore_escape_until_release: false,
            cancel_button: None,
            cancel_press: None,
            picture_button: None,
            picture_press: None,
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
    fn cancel_on_escape(&mut self, raw: &egui::RawInput) -> bool {
        let mut cancel = false;
        for event in &raw.events {
            let egui::Event::Key {
                key: egui::Key::Escape,
                pressed,
                repeat,
                modifiers,
                ..
            } = event else {
                continue;
            };
            // Before egui processes the frame, a held key may arrive as
            // ordinary presses. Releasing Shift first must not turn a
            // shortcut into a fresh Escape.
            if !*pressed {
                self.ignore_escape_until_release = false;
            } else if *repeat || !modifiers.is_none() {
                self.ignore_escape_until_release = true;
            } else if !self.ignore_escape_until_release {
                cancel = true;
            }
        }
        if cancel {
            self.request_cancel();
        }
        cancel
    }

    /// Match press and release on the same visible control, even across frames.
    fn activated(
        ctx: &egui::Context,
        raw: &egui::RawInput,
        events: &[egui::Event],
        id: Option<egui::Id>,
        press: &mut Option<(egui::Pos2, f64)>,
    ) -> bool {
        use egui::{Event, Key, PointerButton};
        // This runs before begin_pass. read_response can still prefer the
        // hidden sizing pass over the button the user actually saw.
        let Some(button) = id.and_then(|id| ctx.viewport(|v| v.prev_pass.widgets.get(id).copied()))
        else {
            *press = None;
            return false;
        };
        let hit = |pos| {
            button.interact_rect.contains(pos) && ctx.layer_id_at(pos) == Some(button.layer_id)
        };
        if !button.enabled || !hit(button.interact_rect.center()) {
            *press = None;
            return false;
        }
        let (distance, duration) = ctx.options(|o| {
            (
                o.input_options.max_click_dist,
                o.input_options.max_click_duration,
            )
        });
        let now = raw.time.unwrap_or_else(|| ctx.input(|i| i.time));
        if press.is_some_and(|(start, time)| {
            !hit(start) || !(0.0..=duration).contains(&(now - time))
        }) {
            *press = None;
        }
        for event in events {
            match event {
                Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed,
                    ..
                } => {
                    if *pressed {
                        *press = hit(*pos).then_some((*pos, now));
                    } else if press.take().is_some_and(|(start, _)| {
                        hit(*pos) && start.distance(*pos) <= distance
                    }) {
                        return true;
                    }
                }
                Event::PointerMoved(pos) => {
                    if press.is_some_and(|(start, _)| {
                        !hit(*pos) || start.distance(*pos) > distance
                    }) {
                        *press = None;
                    }
                }
                Event::PointerGone
                | Event::Touch {
                    phase: egui::TouchPhase::Cancel,
                    ..
                } => *press = None,
                Event::Key {
                    key: Key::Enter | Key::Space,
                    pressed: true,
                    repeat: false,
                    modifiers,
                    ..
                } if modifiers.is_none()
                    && ctx.input(|i| i.focused)
                    && ctx.memory(|m| m.has_focus(button.id)) =>
                {
                    return true;
                }
                Event::AccessKitActionRequest(action)
                    if action.target_node == button.id.accesskit_id()
                        && action.target_tree == egui::accesskit::TreeId::ROOT
                        && action.action == egui::accesskit::Action::Click =>
                {
                    return true;
                }
                _ => {}
            }
        }
        false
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

fn generation(
    images: &crate::ai_image::ImageSession,
) -> Option<(u64, &crate::ai_progress::Progress)> {
    images.generation_started?;
    let run = images.progress.as_ref()?;
    (images.busy() && run.is_busy()).then_some((images.picture_batch, run))
}

/// Only the two explicit controls may act before saving::hold_input drops input.
/// The image run may have finished or changed since the previous frame.
pub(crate) fn handle_cancel_input(
    app: &mut crate::app::App,
    ctx: &egui::Context,
    raw: &egui::RawInput,
) {
    let Some(job) = &mut app.exporting else {
        return;
    };
    // Check the whole frame before Escape or Tab can bypass a focus loss.
    let lost_focus = !raw.focused
        || raw
            .events
            .iter()
            .any(|e| matches!(e, egui::Event::WindowFocused(false)));
    if lost_focus {
        // The key release may go to the newly focused window.
        job.ignore_escape_until_release = false;
    }
    if lost_focus || job.cancel_on_escape(raw) {
        job.cancel_press = None;
        job.picture_press = None;
        return;
    }
    let export = job.cancel_button.filter(|_| job.can_cancel());
    let picture = job.picture_button.and_then(|(batch, id)| {
        (generation(&app.ai_image)?.0 == batch).then_some(id)
    });
    // Process the keys on each side of Tab with their own focus, even
    // when the OS delivers both Tab and Enter in a single input frame.
    let tab = |event: &egui::Event| {
        picture.is_some() && matches!(
            event,
            egui::Event::Key { key: egui::Key::Tab, pressed: true, repeat: false, modifiers, .. }
                if modifiers.is_none() || *modifiers == egui::Modifiers::SHIFT
        )
    };
    for (part, events) in raw.events.split(tab).enumerate() {
        if let Some(id) = picture.filter(|_| part != 0) {
            ctx.memory_mut(|m| {
                let target = if m.has_focus(id) { export.unwrap_or(id) } else { id };
                m.request_focus(target);
            });
        }
        if Exporting::activated(ctx, raw, events, export, &mut job.cancel_press) {
            job.request_cancel();
            job.picture_press = None;
            return;
        }
        if Exporting::activated(ctx, raw, events, picture, &mut job.picture_press) {
            job.cancel_press = None;
            job.picture_press = None;
            app.ai_image_cancel();
            return;
        }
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
    let old_picture_button = job.picture_button.take();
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
    let picture = generation(&app.ai_image);
    let picture_focused = old_picture_button.is_some_and(|(batch, id)| {
        picture.is_some_and(|(current, _)| current == batch) && ctx.memory(|m| m.has_focus(id))
    });
    let mut cancel_picture = false;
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
                let mut label = format!("{} (Esc)", tr("dialog.cancel"));
                if picture.is_some() {
                    label = format!("{} · {label}", tr("dialog.export"));
                }
                let mut cancel = egui::Button::new(label).wrap();
                if job.cancel_press.is_some() {
                    cancel = cancel.fill(ui.visuals().widgets.active.bg_fill);
                }
                let button = ui.add_enabled(job.can_cancel(), cancel);
                if button.enabled() && ui.is_rect_visible(button.interact_rect) {
                    job.cancel_button = Some(button.id);
                    if !picture_focused && !button.has_focus() && ui.input(|i| i.focused) {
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
            if let Some((batch, run)) = picture {
                ui.separator();
                let count = trf(
                    "aigen.progress_count",
                    &[
                        ("done", &run.completed().to_string()),
                        ("total", &run.total().to_string()),
                    ],
                );
                ui.add(egui::Label::new(count).wrap());
                let label = format!("{} · {}", tr("docker.ai_generate"), tr("dialog.cancel"));
                // Showing or hiding the export estimate above must not move
                // keyboard focus from picture cancellation to file cancellation.
                let id = egui::Id::new(("export_picture_cancel", batch));
                let button = ui
                    .scope_builder(egui::UiBuilder::new().id(id), |ui| {
                        let mut cancel = egui::Button::new(label).wrap();
                        if job.picture_press.is_some() {
                            cancel = cancel.fill(ui.visuals().widgets.active.bg_fill);
                        }
                        ui.add(cancel).on_hover_text(tr("aigen.progress_cancel_tip"))
                    })
                    .inner;
                if button.enabled() && ui.is_rect_visible(button.interact_rect) {
                    job.picture_button = Some((batch, button.id));
                    cancel_picture = button.clicked();
                }
            }
        });
    if old_picture_button != job.picture_button {
        job.picture_press = None;
        if let Some((_, id)) = old_picture_button {
            ctx.memory_mut(|m| m.surrender_focus(id));
        }
    }
    if cancel_picture {
        app.ai_image_cancel();
    }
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
            ignore_escape_until_release: false,
            cancel_button: None,
            cancel_press: None,
            picture_button: None,
            picture_press: None,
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
        let out = render(ctx, app, events, 720.0);
        button(&out, &format!("{} (Esc)", crate::i18n::tr("dialog.cancel")))
    }

    fn render(
        ctx: &egui::Context,
        app: &mut crate::app::App,
        events: Vec<egui::Event>,
        width: f32,
    ) -> egui::FullOutput {
        ctx.enable_accesskit();
        let mut raw = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(width, 480.0),
            )),
            events,
            ..Default::default()
        };
        handle_cancel_input(app, ctx, &raw);
        crate::saving::hold_input(&mut raw);
        assert!(!raw.events.iter().any(|e| matches!(
            e,
            egui::Event::PointerButton { .. } | egui::Event::Key { pressed: true, .. }
        )));
        let mut out = ctx.run_ui(raw, |ui| window(app, ui.ctx()));
        out.textures_delta.clear();
        out
    }

    fn button(out: &egui::FullOutput, label: &str) -> Option<(egui::Pos2, bool)> {
        let tree = out.platform_output.accesskit_update.as_ref()?;
        tree.nodes.iter().find_map(|(_, node)| {
            if node.role() != egui::accesskit::Role::Button
                || node.label() != Some(label)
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

    fn start_pictures(app: &mut crate::app::App) {
        app.settings.ai_enabled = true;
        app.settings.ai.mock = true;
        app.ai_image.prompt = "Paper boats".into();
        app.ai_image.count = 4;
        app.ai_image.auto_place = false;
        app.generate_from_panel();
        assert!(app.ai_image.busy());
    }

    #[test]
    fn concurrent_picture_cancel_keeps_the_export_and_completed_picture() {
        use crate::i18n::{tr, trf};
        let ctx = crate::theme::ui_context();
        let mut app = crate::app::App::headless();
        start_pictures(&mut app);
        assert!(app.poll_ai_image());
        assert!(app.poll_ai_image());
        assert_eq!(app.ai_image.results.len(), 1);
        // Keep the estimated time visible throughout this pointer test.
        let mut export = visible_job(3);
        export.started = export.started.checked_sub(Duration::from_secs(30)).unwrap();
        export.done.store(1, Ordering::Relaxed);
        app.exporting = Some(export);
        let draw = |app: &mut crate::app::App, events| render(&ctx, app, events, 280.0);
        let picture_label = format!("{} · {}", tr("docker.ai_generate"), tr("dialog.cancel"));
        let export_label = format!("{} · {} (Esc)", tr("dialog.export"), tr("dialog.cancel"));
        let count = trf("aigen.progress_count", &[("done", "1"), ("total", "4")]);
        draw(&mut app, vec![]);
        let out = draw(&mut app, vec![]);
        let (export, export_enabled) = button(&out, &export_label).unwrap();
        let (picture, picture_enabled) = button(&out, &picture_label).unwrap();
        assert!(export_enabled && picture_enabled);
        assert!(picture.y > export.y && picture.x < 280.0);
        assert!(out.shapes.iter().any(|s| {
            matches!(&s.shape, egui::Shape::Text(t) if t.galley.text() == count)
        }));
        for (from, to) in [(export, picture), (picture, export)] {
            draw(&mut app, vec![primary(from, true)]);
            draw(&mut app, vec![primary(to, false)]);
            assert!(app.ai_image.busy());
            assert!(app.exporting.as_ref().unwrap().can_cancel());
        }
        draw(&mut app, vec![primary(picture, true)]);
        let out = draw(&mut app, vec![primary(picture, false)]);
        assert!(!app.ai_image.busy());
        assert_eq!(app.ai_image.results.len(), 1);
        assert!(button(&out, &picture_label).is_none());
        let export = app.exporting.as_ref().unwrap();
        assert!(export.can_cancel() && export.last_options);
        assert_eq!(export.done.load(Ordering::Relaxed), 1);
    }

    #[test]
    fn showing_the_export_estimate_keeps_the_picture_cancel_button_focused() {
        let ctx = crate::theme::ui_context();
        let mut app = crate::app::App::headless();
        start_pictures(&mut app);
        app.exporting = Some(visible_job(3));
        let key = |key| egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        };
        frame(&ctx, &mut app, vec![]);
        frame(&ctx, &mut app, vec![]);
        frame(&ctx, &mut app, vec![key(egui::Key::Tab)]);
        let job = app.exporting.as_ref().unwrap();
        let (_, id) = job.picture_button.unwrap();
        assert!(ctx.memory(|m| m.has_focus(id)));
        assert!(job.completed_at.is_none());
        job.done.store(1, Ordering::Relaxed);
        frame(&ctx, &mut app, vec![key(egui::Key::Tab), key(egui::Key::Tab)]);
        frame(&ctx, &mut app, vec![]);
        frame(&ctx, &mut app, vec![]);
        assert!(app.exporting.as_ref().unwrap().completed_at.is_some());
        assert!(ctx.memory(|m| m.has_focus(id)));
        frame(&ctx, &mut app, vec![key(egui::Key::Enter)]);
        assert!(!app.ai_image.busy());
        assert!(app.exporting.as_ref().unwrap().can_cancel());
    }

    #[test]
    fn escape_only_stops_export_and_an_old_press_cannot_stop_a_new_picture_run() {
        let ctx = crate::theme::ui_context();
        let mut app = crate::app::App::headless();
        start_pictures(&mut app);
        app.exporting = Some(visible_job(2));
        let key = |key| egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        };
        frame(&ctx, &mut app, vec![]);
        frame(&ctx, &mut app, vec![]);
        frame(&ctx, &mut app, vec![key(egui::Key::Tab)]);
        let (_, id) = app.exporting.as_ref().unwrap().picture_button.unwrap();
        assert!(ctx.memory(|m| m.has_focus(id)));
        frame(&ctx, &mut app, vec![key(egui::Key::Escape)]);
        assert!(app.exporting.as_ref().unwrap().cancelled.load(Ordering::Relaxed));
        assert!(app.ai_image.busy());

        app.exporting = Some(visible_job(1));
        frame(&ctx, &mut app, vec![]);
        frame(&ctx, &mut app, vec![]);
        let (batch, id) = app.exporting.as_ref().unwrap().picture_button.unwrap();
        let started = app.ai_image.generation_started;
        let pos = ctx.viewport(|v| v.prev_pass.widgets.get(id).unwrap().interact_rect.center());
        frame(&ctx, &mut app, vec![primary(pos, true)]);
        assert!(app.exporting.as_ref().unwrap().picture_press.is_some());
        app.ai_image_cancel();
        start_pictures(&mut app);
        // The monotonic clock can return the same instant for both runs.
        assert_ne!(app.ai_image.picture_batch, batch);
        app.ai_image.generation_started = started;
        frame(&ctx, &mut app, vec![primary(pos, false)]);
        assert!(app.ai_image.busy());
        frame(&ctx, &mut app, vec![key(egui::Key::Tab), key(egui::Key::Enter)]);
        assert!(!app.ai_image.busy());
        let export = app.exporting.as_ref().unwrap();
        assert!(!export.cancelled.load(Ordering::Relaxed));
        assert!(export.picture_button.is_none());
    }

    #[test]
    fn losing_focus_disarms_both_cancel_buttons_before_escape_or_tab() {
        use crate::i18n::tr;
        use egui::{Event, Key, Modifiers};
        let ctx = crate::theme::ui_context();
        let mut app = crate::app::App::headless();
        start_pictures(&mut app);
        app.exporting = Some(visible_job(2));
        frame(&ctx, &mut app, vec![]);
        let out = render(&ctx, &mut app, vec![], 720.0);
        let export_label = format!("{} · {} (Esc)", tr("dialog.export"), tr("dialog.cancel"));
        let picture_label = format!("{} · {}", tr("docker.ai_generate"), tr("dialog.cancel"));
        let (export_pos, export_enabled) = button(&out, &export_label).unwrap();
        let (picture_pos, picture_enabled) = button(&out, &picture_label).unwrap();
        assert!(export_enabled && picture_enabled);
        let job = app.exporting.as_ref().unwrap();
        let export = job.cancel_button.unwrap();
        let picture = job.picture_button.unwrap().1;
        let key = |key, repeat, modifiers| Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat,
            modifiers,
        };
        let escape = key(Key::Escape, false, Modifiers::NONE);
        let tab = key(Key::Tab, false, Modifiers::NONE);
        let enter = key(Key::Enter, false, Modifiers::NONE);
        for (id, focused, events) in [
            (export, false, vec![escape.clone()]),
            (picture, false, vec![tab.clone(), enter.clone()]),
            (picture, true, vec![Event::WindowFocused(false), escape.clone()]),
            (export, true, vec![Event::WindowFocused(false), tab, enter]),
        ] {
            let pos = if id == export { export_pos } else { picture_pos };
            frame(&ctx, &mut app, vec![primary(pos, true)]);
            let job = app.exporting.as_ref().unwrap();
            assert_eq!(job.cancel_press.is_some(), id == export);
            assert_eq!(job.picture_press.is_some(), id == picture);
            let raw = egui::RawInput {
                focused,
                events,
                ..Default::default()
            };
            handle_cancel_input(&mut app, &ctx, &raw);
            let job = app.exporting.as_ref().unwrap();
            assert!(job.cancel_press.is_none() && job.picture_press.is_none());
            assert!(ctx.memory(|m| m.has_focus(export)));
            frame(
                &ctx,
                &mut app,
                vec![Event::WindowFocused(true), primary(pos, false)],
            );
            let job = app.exporting.as_ref().unwrap();
            assert!(job.can_cancel() && job.last_options && app.ai_image.busy());
        }
        let release = Event::Key {
            key: Key::Escape,
            physical_key: None,
            pressed: false,
            repeat: false,
            modifiers: Modifiers::NONE,
        };
        for first in [
            key(Key::Escape, true, Modifiers::NONE),
            key(Key::Escape, false, Modifiers::SHIFT),
        ] {
            frame(&ctx, &mut app, vec![first]);
            frame(&ctx, &mut app, vec![escape.clone()]);
            assert!(app.exporting.as_ref().unwrap().can_cancel());
            frame(&ctx, &mut app, vec![release.clone()]);
        }
        frame(&ctx, &mut app, vec![escape]);
        assert!(app.exporting.as_ref().unwrap().cancelled.load(Ordering::Relaxed));
        assert!(app.ai_image.busy());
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
