//! The password asked for when a protected PDF (or AI) file is opened or
//! imported and does not open without one.

use crate::app::App;
use crate::i18n::{tr, trf};
use crate::theme::Tokens;
use crate::ui::dialogs::{ok_cancel, window};
use egui::{Context, RichText};
use std::path::PathBuf;

/// The dialog's state.
#[derive(Clone, PartialEq)]
pub struct PdfPasswordState {
    pub path: PathBuf,
    /// Import into the drawing (File > Import) rather than open.
    pub import: bool,
    /// Kept with the question, so Escape also drops the answer.
    pub(crate) open_read: Option<crate::ui::pdf_import_dialog::PdfOpenRead>,
    pub password: String,
    /// The last password tried did not open the file.
    pub wrong: bool,
    /// The field has been given the keyboard once.
    pub focused_once: bool,
}

impl std::fmt::Debug for PdfPasswordState {
    // The password stays out of any log.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PdfPasswordState")
            .field("path", &self.path)
            .field("import", &self.import)
            .field("wrong", &self.wrong)
            .finish_non_exhaustive()
    }
}

impl App {
    /// Ask for the password of the protected PDF `path`; `wrong` when the
    /// one given did not open it.
    pub fn ask_pdf_password(&mut self, path: PathBuf, import: bool, wrong: bool) {
        let name = file_name(&path);
        self.status = trf("status.pdf_needs_password", &[("name", &name)]);
        self.dialog = crate::ui::dialogs::Dialog::PdfPassword(PdfPasswordState {
            open_read: if import { None } else { self.pdf_open_reads.remove(&path) },
            path,
            import,
            password: String::new(),
            wrong,
            focused_once: false,
        });
    }
}

fn file_name(path: &std::path::Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_default()
}

pub fn dialog(app: &mut App, ctx: &Context, st: &mut PdfPasswordState, close: &mut bool) {
    window(ctx, tr("pdf_password.title")).show(ctx, |ui| {
        ui.set_max_width(380.0);
        ui.label(trf(
            "pdf_password.prompt",
            &[("name", &file_name(&st.path))],
        ));
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.label(tr("publish.password"));
            let field = ui.add_sized(
                [240.0, 20.0],
                egui::TextEdit::singleline(&mut st.password)
                    .password(true)
                    .id(egui::Id::new("pdf_password_field")),
            );
            // The field takes the keyboard once the window has it (asking
            // before the window is shown can stall some X11 setups).
            if !st.focused_once && ui.input(|i| i.focused) {
                field.request_focus();
                st.focused_once = true;
            }
        });
        if st.wrong {
            ui.label(RichText::new(tr("pdf_password.wrong")).color(Tokens::error()));
        }
        if ok_cancel(ui, close) {
            let path = st.path.clone();
            let password = std::mem::take(&mut st.password);
            if st.import {
                app.pdf_text_chosen = true;
                app.import_pdf_with_password(&path, &password);
            } else {
                if let Some(read) = st.open_read.take() {
                    app.pdf_open_reads.insert(path.clone(), read);
                }
                app.open_path_with_password(path, &password);
            }
        } else if *close {
            app.status = trf("status.pdf_not_opened", &[("name", &file_name(&st.path))]);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{vec2, Pos2, Rect};

    /// A drawing published with a password to open it.
    fn protected_pdf(dir: &std::path::Path) -> PathBuf {
        let app = App::headless();
        let mut st = crate::ui::publish_pdf::PublishState::new(&app);
        st.lock_open = true;
        st.open_password = "abc".into();
        let path = dir.join("locked.pdf");
        crate::ui::publish_pdf::publish(&app, &st, &path).expect("published");
        path
    }

    #[test]
    fn dismissing_a_pdf_password_drops_the_answer_for_that_file() {
        let mut app = App::headless();
        app.settings.formats.pdf_ask_text = true;
        app.settings.formats.pdf_as_picture = true;
        app.settings.formats.pdf_text_as_curves = false;
        let path = PathBuf::from("protected.pdf");
        app.pdf_text_chosen = true;
        let read = app.take_pdf_open_read(&path).expect("answered");
        app.pdf_open_reads.insert(path.clone(), read);
        app.ask_pdf_password(path.clone(), false, false);
        let crate::ui::dialogs::Dialog::PdfPassword(st) = &app.dialog else {
            panic!("expected a password question");
        };
        assert!(!st.open_read.as_ref().unwrap().options.text_as_curves);
        app.dialog = crate::ui::dialogs::Dialog::None;
        assert!(app.take_pdf_open_read(&path).is_none(), "opening again must ask");
    }

    #[test]
    fn queued_files_wait_for_each_pdf_password_and_resume_after_dismissal() {
        use crate::ui::dialogs::Dialog;
        let dir = std::env::temp_dir().join(format!("tracedraw-queued-pdfs-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("test directory");
        let first = protected_pdf(&dir);
        let second = dir.join("second.pdf");
        std::fs::copy(&first, &second).expect("another file");
        let mut app = App::headless();
        app.settings.formats.pdf_ask_text = true;
        for path in [&first, &second] {
            app.pdf_text_chosen = true;
            let read = app.take_pdf_open_read(path).expect("answered");
            app.pdf_open_reads.insert(path.to_path_buf(), read);
            app.opening_next.push((path.to_path_buf(), String::new()));
        }
        // Small files run synchronously here. The queue must stop at a
        // question, even when the next file is already available.
        app.open_queue.push_back(dir.join("third.pdf"));
        assert!(!app.open_next_queued());
        assert!(!app.poll_opening());
        assert!(matches!(&app.dialog, Dialog::PdfPassword(st) if st.path == first));
        assert_eq!(app.opening_next.len(), 1);
        assert!(!app.poll_opening());
        assert!(matches!(&app.dialog, Dialog::PdfPassword(st) if st.path == first));
        app.dialog = Dialog::None;
        assert!(!app.open_next_queued());
        assert!(!app.poll_opening());
        assert!(matches!(&app.dialog, Dialog::PdfPassword(st) if st.path == second));
        assert!(app.opening_next.is_empty());
        app.dialog = Dialog::None;
        assert!(app.open_next_queued());
        assert!(matches!(app.dialog, Dialog::PdfText(_)));
        let _ = std::fs::remove_file(first);
        let _ = std::fs::remove_file(second);
        let _ = std::fs::remove_dir(dir);
    }

    #[test]
    fn protected_pdfs_ask_for_their_password() {
        let dir = std::env::temp_dir().join(format!("tracedraw-pdfpw-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let path = protected_pdf(&dir);
        let mut app = App::headless();
        let docs = app.docs.len();
        app.open_path(path.clone());
        let crate::ui::dialogs::Dialog::PdfPassword(st) = &app.dialog else {
            panic!("no password asked: {:?}", app.dialog);
        };
        assert!(!st.wrong && !st.import);
        assert_eq!(app.docs.len(), docs);
        // A wrong password asks again, saying so.
        app.open_path_with_password(path.clone(), "nope");
        let crate::ui::dialogs::Dialog::PdfPassword(st) = &app.dialog else {
            panic!("no second question");
        };
        assert!(st.wrong);
        // The dialog draws.
        let ctx = crate::theme::ui_context();
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1200.0, 800.0))),
            ..Default::default()
        };
        for _ in 0..2 {
            let mut out = ctx.run_ui(input.clone(), |ui| {
                crate::ui::dialogs::show(&mut app, ui.ctx());
            });
            out.textures_delta.clear();
        }
        // The right one opens it.
        app.dialog = crate::ui::dialogs::Dialog::None;
        app.open_path_with_password(path.clone(), "abc");
        assert!(matches!(app.dialog, crate::ui::dialogs::Dialog::None));
        assert_eq!(app.docs.len(), docs + 1);
        // Importing asks the same way.
        app.import_pdf(&path);
        let crate::ui::dialogs::Dialog::PdfPassword(st) = &app.dialog else {
            panic!("no password asked on import");
        };
        assert!(st.import);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
