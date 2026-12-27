//! Shared export and print layout. Preview and options scroll independently
//! of the final action. Only the caller writes a file or sends a print job.
use super::{
    enter_pressed, export_fields, export_preview_box, export_preview_key, parse_page_list,
    print_fields, print_service_key, tr, trf, App, ExportState, PrintState, RichTip, Tokens, Ui,
    EXPORT_FORMATS,
};
use crate::export_options::{ExportFormat, OutputLayout, PRINT_MIN_DPI};
use crate::ui::{btn_icons::Ib, tips};
use egui::{RichText, ScrollArea};

fn body(
    ui: &mut Ui,
    layout: &OutputLayout,
    has_preview: bool,
    mut content: impl FnMut(&mut Ui, bool),
) {
    let height = layout.body_height;
    let width = ui.available_width();
    // Some specialized printer grids have a minimum size. Never let them
    // widen the enclosing dialog or move its buttons off screen.
    let scroll = ScrollArea::both()
        .id_salt("output_body")
        .min_scrolled_width(0.)
        .min_scrolled_height(0.)
        .max_height(height)
        .auto_shrink([false, false]);
    if !layout.stacked && has_preview {
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 12.;
            ui.vertical(|ui| {
                ui.set_width(layout.preview_width);
                ScrollArea::vertical()
                    .id_salt("output_preview")
                    .max_height(height)
                    .min_scrolled_height(0.)
                    .show(ui, |ui| content(ui, true));
            });
            let available = (ui.available_width() - 12.).max(1.);
            scroll.show(ui, |ui| {
                ui.set_width(available);
                content(ui, false);
            });
        });
    } else {
        scroll.show(ui, |ui| {
            ui.set_width((width - 12.).max(1.));
            if has_preview {
                ui.vertical_centered(|ui| {
                    ui.set_width(ui.available_width());
                    content(ui, true);
                });
                ui.add_space(6.);
            }
            content(ui, false);
        });
    }
}

fn page_count(count: usize) -> String {
    trf("output.page_count", &[("count", &count.to_string())])
}

fn export_summary(app: &App, st: &ExportState) -> String {
    let (name, ext) = EXPORT_FORMATS[st.format.min(EXPORT_FORMATS.len() - 1)];
    let format = ExportFormat::for_extension(ext);
    let name = st
        .script
        .as_deref()
        .unwrap_or_else(|| format.map_or(name, ExportFormat::label));
    let scope = if st.selection_only {
        tr("dialog.selected_only")
    } else if st.all_objects {
        tr("dialog.export_all_objects")
    } else {
        page_count(crate::export::export_page_indexes(app, st).len())
    };
    let mut summary = format!("{name} · {scope}");
    if st.script.is_some() {
        return summary;
    }
    if matches!(st.format, 2..=7 | 15) {
        summary.push_str(&format!(
            " · {:.0} dpi · {}",
            st.dpi,
            st.color_mode_for(ext).label()
        ));
        if matches!(ext, "jpg" | "webp") && !(ext == "webp" && st.webp_lossless) {
            summary.push_str(&format!(" · {}%", st.quality));
        }
    } else if format == Some(ExportFormat::Pdf) {
        summary.push_str(&format!(" · {} {:.1} mm", tr("dialog.bleed"), st.bleed_mm));
    } else if ext == "ico" {
        summary.push_str(&format!(" · {} px", st.ico_size));
    }
    summary
}

fn print_summary(app: &App, st: &PrintState) -> String {
    let destination = match st.destination {
        1 => tr("print.dest_pdf"),
        2 => tr("print.dest_ps"),
        _ if st.printer.is_some() => tr("print.printer"),
        _ => tr(print_service_key()),
    };
    let current = app
        .doc()
        .pages
        .iter()
        .position(|p| p.id == app.page)
        .unwrap_or(0);
    let count = st.page_indexes(app.doc().pages.len(), current).len();
    let mut text = format!(
        "{destination} · {} · {} {}",
        page_count(count),
        st.copies,
        tr("print.copies")
    );
    if st.as_bitmap {
        text.push_str(&format!(" · {:.0} dpi", st.bitmap_dpi));
    }
    if st.grayscale {
        text.push_str(&format!(" · {}", tr("palette.model_gray")));
    }
    if st.crop_marks {
        text.push_str(&format!(" · {}", tr("dialog.crop_marks")));
    }
    text
}

fn warning(ui: &mut Ui, app: &App, range: Option<&str>, dpi: Option<f64>) {
    if range.is_some_and(|pages| parse_page_list(pages, app.doc().pages.len()).is_empty()) {
        ui.colored_label(ui.visuals().warn_fg_color, tr("output.check_range"));
    }
    if dpi.is_some_and(|dpi| dpi < f64::from(PRINT_MIN_DPI)) {
        let message = trf("output.low_dpi", &[("dpi", &PRINT_MIN_DPI.to_string())]);
        ui.colored_label(ui.visuals().warn_fg_color, message);
    }
}

fn footer(
    ui: &mut Ui,
    close: &mut bool,
    primary: &str,
    summary: String,
    blocked: Option<&str>,
    enter: bool,
) -> bool {
    let (text, ink) = match blocked {
        Some(key) => (tr(key), ui.visuals().warn_fg_color),
        None => (summary, Tokens::text()),
    };
    ui.add(egui::Label::new(RichText::new(&text).size(12.).strong().color(ink)).truncate())
        .on_hover_text(&text);
    let mut confirm = false;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 4.;
        confirm = ui
            .add_enabled(blocked.is_none(), Ib::new(primary).small())
            .rich_tip_always(tips::pair(
                primary,
                blocked.unwrap_or(if primary == "dialog.print" {
                    "print.print_desc"
                } else {
                    "quick_export.export_desc"
                }),
            ))
            .clicked();
        if ui
            .add(Ib::new("dialog.cancel").small())
            .rich_tip(tips::keyed("dialog.cancel"))
            .clicked()
        {
            *close = true;
        }
    });
    if !*close && blocked.is_none() && (confirm || enter) {
        *close = true;
        return true;
    }
    false
}

pub(super) fn export(app: &mut App, ui: &mut Ui, st: &mut ExportState, close: &mut bool) -> bool {
    let layout = OutputLayout::new(ui.available_width(), ui.available_height(), false);
    let before = export_preview_key(app, st);
    let editing = st.preset_name.is_some()
        || st.preset_delete.is_some()
        || egui::Popup::is_any_open(ui.ctx());
    body(ui, &layout, true, |ui, preview| {
        if preview {
            let width = ui.available_width().min(layout.preview_width);
            let size = egui::vec2(
                width,
                if layout.stacked {
                    width.min(148.)
                } else {
                    290.
                },
            );
            let bytes = export_preview_box(app, ui, st, size);
            if let Some(bytes) = bytes.filter(|_| st.script.is_none()) {
                let text = trf(
                    "dialog.export_estimate",
                    &[("size", &crate::export::human_size(bytes))],
                );
                ui.label(RichText::new(text).size(11.).color(Tokens::text_dim()));
            }
        } else {
            export_fields(app, ui, st, close);
            let range = (st.all_pages && st.page_list && !st.selection_only && !st.all_objects)
                .then_some(st.pages.as_str());
            let dpi = (st.script.is_none() && matches!(st.format, 2..=7 | 15)).then_some(st.dpi);
            warning(ui, app, range, dpi);
        }
    });
    if before != export_preview_key(app, st) {
        ui.ctx().request_repaint();
    }
    let blocked = (st.selection_only && app.selection.is_empty()).then_some("output.no_selection");
    let enter = !editing && enter_pressed(ui) && !ui.memory(|m| m.focused().is_some());
    footer(
        ui,
        close,
        "dialog.export",
        export_summary(app, st),
        blocked,
        enter,
    )
}

pub(super) fn print(app: &mut App, ui: &mut Ui, st: &mut PrintState, close: &mut bool) -> bool {
    let layout = OutputLayout::new(ui.available_width(), ui.available_height(), true);
    let preview = app.settings.printing.inline_preview && st.tab != 7;
    body(ui, &layout, preview, |ui, preview| {
        if preview {
            crate::ui::print_preview::inline_preview(app, ui, st);
        } else {
            print_fields(app, ui, st, close);
            if st.tab != 7 {
                warning(
                    ui,
                    app,
                    (st.range == 2).then_some(st.pages.as_str()),
                    st.as_bitmap.then_some(st.bitmap_dpi),
                );
            }
        }
    });
    if st.tab == 7 {
        return false;
    }
    let blocked = if st.destination == 0 && st.looking_for_printers && st.printers.is_empty() {
        Some("print.looking")
    } else if st.range == 3 && app.selection.is_empty() {
        Some("output.no_selection")
    } else {
        None
    };
    let enter = ui.input(|i| i.key_pressed(egui::Key::Enter) && i.modifiers.is_none())
        && !ui.memory(|m| m.focused().is_some())
        && !egui::Popup::is_any_open(ui.ctx());
    footer(
        ui,
        close,
        "dialog.print",
        print_summary(app, st),
        blocked,
        enter,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use tracedraw_core::{document::ShapeKind, geometry::Rect, Color, Fill};

    fn sample() -> (App, ExportState) {
        let mut app = App::headless();
        for (y, height, r, g, b) in [
            (25., 245., 0.09, 0.22, 0.36),
            (56., 53., 0.97, 0.67, 0.28),
            (122., 110., 0.10, 0.67, 0.61),
        ] {
            let x = if y == 25. { 20. } else { 43. };
            app.new_shape_styled(
                ShapeKind::Rect {
                    rect: Rect::new(x, y, 210. - x, y + height),
                    radius: 8.,
                    corners: None,
                },
                |shape| {
                    shape.fill = Fill::Solid(Color::Rgb { r, g, b });
                },
            )
            .expect("sample layer");
        }
        (
            app,
            ExportState {
                format: 2,
                ..ExportState::default()
            },
        )
    }

    #[test]
    fn output_summary_and_preview_follow_the_writer_settings() {
        let (mut app, mut state) = sample();
        let key = export_preview_key(&app, &state);
        assert!(export_summary(&app, &state).contains("300 dpi"));
        state.dpi = 150.;
        assert_ne!(export_preview_key(&app, &state), key);
        assert!(export_summary(&app, &state).contains("150 dpi"));
        app.add_page();
        state.all_pages = true;
        assert!(export_summary(&app, &state).contains(&page_count(2)));
        state.format = 1;
        let key = export_preview_key(&app, &state);
        state.bleed_mm = 3.;
        assert_ne!(export_preview_key(&app, &state), key);
        let text = export_summary(&app, &state);
        assert!(text.contains("PDF") && text.contains("3.0 mm") && !text.contains("dpi"));
        let mut print = PrintState::default();
        let before = print_summary(&app, &print);
        print.copies = 9;
        assert_ne!(before, print_summary(&app, &print));
    }

    #[test]
    fn ui_pr375_shots() {
        let (mut app, mut st) = sample();
        let mut print_state = PrintState::default();
        app.settings.printing.inline_preview = true;
        print_state.looking_for_printers = true;
        print_state.printers.clear();
        let ctx = crate::theme::ui_context();
        let mut frame = |width: f32, printing: bool, events: Vec<egui::Event>| {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(width, 450.),
                )),
                events,
                ..Default::default()
            };
            let mut close = false;
            let mut out = ctx.run_ui(input, |ui| {
                let request = if printing {
                    print(&mut app, ui, &mut print_state, &mut close)
                } else {
                    export(&mut app, ui, &mut st, &mut close)
                };
                assert!(
                    !request,
                    "no output requested during a preview or cancellation"
                );
                assert!(ui.min_rect().width() <= width + 1., "{:?}", ui.min_rect());
            });
            out.textures_delta.clear();
            let labels: Vec<_> = out
                .shapes
                .into_iter()
                .filter_map(|s| match s.shape {
                    egui::Shape::Text(text) => {
                        Some((text.galley.text().to_owned(), text.visual_bounding_rect()))
                    }
                    _ => None,
                })
                .collect();
            (labels, close)
        };
        for printing in [false, true] {
            for width in [180., 260., 340., 980.] {
                let layout = OutputLayout::new(width, 450., printing);
                assert_eq!(layout.stacked, width < 500.);
                let (labels, closed) = frame(width, printing, vec![]);
                assert!(!closed);
                if printing {
                    assert!(labels.iter().any(|(text, _)| *text == tr("print.looking")));
                }
                let key = if printing {
                    "dialog.print"
                } else {
                    "dialog.export"
                };
                for key in [key, "dialog.cancel"] {
                    let rect = labels
                        .iter()
                        .find(|(text, _)| *text == tr(key))
                        .expect("fixed action")
                        .1;
                    assert!(
                        rect.bottom() <= 451. && rect.right() <= width + 1.,
                        "{rect:?}"
                    );
                }
            }
        }
        let (labels, _) = frame(320., false, vec![]);
        let pos = labels
            .iter()
            .find(|(text, _)| *text == tr("dialog.cancel"))
            .expect("cancel")
            .1
            .center();
        for pressed in [true, false] {
            let (_, closed) = frame(
                320.,
                false,
                vec![
                    egui::Event::PointerMoved(pos),
                    egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
            );
            assert_eq!(closed, !pressed);
        }
        if std::env::var_os("FANGCUN_SHOTS").is_some() {
            crate::batch_shot::render("375", 765., 636., |ui| {
                let mut close = false;
                assert!(!export(&mut app, ui, &mut st, &mut close));
            });
        }
    }
}
