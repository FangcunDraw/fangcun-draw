//! Quick character styles. Point sizes follow the text bar's page units.
use super::{
    App, RichTip, Shape, TYPE_PRESETS, TextSpan, Tokens, Ui, edit_spans_by_target, set_type_preset,
    tr,
};
use crate::ui::{btn_icons::Ib, tips};
use egui::{Response, RichText};

const NAMES: [&str; 3] = [
    "docker.type_heading",
    "docker.type_body",
    "docker.type_caption",
];

pub(super) fn card(ui: &mut Ui, add: impl FnOnce(&mut Ui)) {
    egui::Frame::new()
        .fill(Tokens::panel())
        .stroke(egui::Stroke::new(1.0, Tokens::border()))
        .corner_radius(6.0)
        .inner_margin(4)
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            add(ui);
        });
}

pub(super) fn name(response: &Response, label: &str, on: bool) {
    response.widget_info(|| {
        egui::WidgetInfo::selected(
            egui::WidgetType::SelectableLabel,
            response.enabled(),
            on,
            label,
        )
    });
    #[cfg(test)]
    response.ctx.data_mut(|d| {
        d.insert_temp(
            egui::Id::new(("text-control", label)),
            // A read_response after run_ui can still find the previous pass.
            (response.id, response.rect, on, response.enabled()),
        )
    });
}

#[derive(Clone, Copy)]
enum Change {
    Preset((f64, bool, f64)),
    Bold(bool),
    Italic(bool),
    Capitals(bool),
}

impl Change {
    fn apply(self, span: &mut TextSpan, scale: f64) {
        match self {
            Self::Preset((size, bold, tracking)) => {
                set_type_preset(span, (size / scale, bold, tracking));
            }
            Self::Bold(on) => span.bold = on,
            Self::Italic(on) => span.italic = on,
            Self::Capitals(on) => span.all_caps = on,
        }
    }

    fn commit(self, app: &mut App, first: &Shape) {
        let revision = app.engine.revision();
        edit_spans_by_target(app, |app, id| {
            let scale = id.map_or(1.0, |id| app.text_scale(id));
            move |span: &mut TextSpan| self.apply(span, scale)
        });
        if app.engine.revision() == revision {
            return;
        }
        if app.table_edit.is_some() {
            app.sync_text_bar_from_cell();
        } else {
            // Also update a pending typing style, keeping unrelated attributes.
            let scale = app.text_scale(first.id);
            if let Some(te) = app
                .text_edit
                .as_mut()
                .filter(|te| te.shape == first.id && !te.has_selection())
            {
                let caret = te.caret;
                if let Some((_, style)) = te.typing.as_mut().filter(|(at, _)| *at == caret) {
                    self.apply(style, scale);
                }
            }
            app.sync_text_defaults_from(first.id);
        }
    }
}

/// A cell is a temporary text shape. Its selection lives in TableEdit,
/// so the regular shape lookup cannot find the character at its caret.
pub(super) fn current_span(app: &App, shape: &Shape) -> Option<TextSpan> {
    if let (Some(edit), tracedraw_core::ShapeKind::Text { spans, .. }) =
        (&app.table_edit, &shape.kind)
    {
        let at = if edit.has_selection() {
            edit.selection().0
        } else {
            edit.caret.saturating_sub(1)
        };
        let mut end = 0;
        return spans
            .iter()
            .find(|s| {
                end += s.char_count();
                at < end
            })
            .or_else(|| spans.last())
            .cloned();
    }
    app.shown_span(shape)
}

/// Return true when the caller needs a fresh selection for the number fields.
pub(super) fn controls(app: &mut App, ui: &mut Ui, first: Option<&Shape>) -> bool {
    let current = first.and_then(|shape| current_span(app, shape));
    let scale = first.map_or(1.0, |shape| app.text_scale(shape.id));
    let enabled = current.is_some();
    let mut picked = None;
    ui.horizontal_wrapped(|ui| {
        ui.strong(tr("docker.presets"));
        let bold = current.as_ref().is_some_and(|sp| sp.bold);
        let italic = current.as_ref().is_some_and(|sp| sp.italic);
        let caps = current.as_ref().is_some_and(|sp| sp.all_caps);
        for (key, icon, on, change) in [
            (
                "toolbar.bold",
                RichText::new("B").strong(),
                bold,
                Change::Bold(!bold),
            ),
            (
                "toolbar.italic",
                RichText::new("I").italics(),
                italic,
                Change::Italic(!italic),
            ),
            (
                "docker.all_caps",
                RichText::new("AB"),
                caps,
                Change::Capitals(!caps),
            ),
        ] {
            let response = ui
                .add_enabled(
                    enabled,
                    egui::Button::selectable(on, icon).min_size(egui::vec2(28.0, 26.0)),
                )
                .rich_tip(tips::keyed(key))
                .rich_disabled_tip(tr("docker.text_hint"));
            name(&response, &tr(key), on);
            if response.clicked() {
                picked = Some(change);
            }
        }
    });
    ui.horizontal_wrapped(|ui| {
        for (key, preset) in NAMES.into_iter().zip(TYPE_PRESETS) {
            let (size, bold, tracking) = preset;
            let on = current.as_ref().is_some_and(|span| {
                (span.size_pt * scale - size).abs() < 0.005
                    && span.bold == bold
                    && (span.tracking_pct - tracking).abs() < 1e-6
            });
            let label = format!("{} {size} pt", tr(key));
            let text = RichText::new(&label).size(12.);
            let button = Ib::selectable_text(
                on,
                "font_manager.sample_family",
                if bold { text.strong() } else { text },
            )
            .min_size(egui::vec2(76., 26.));
            let style = tr(if bold {
                "toolbar.bold"
            } else {
                "font_list.regular"
            });
            let tip = format!(
                "{label}\n{style}, {} {tracking}%\n{}",
                tr("docker.tracking"),
                tr("docker.type_apply_desc")
            );
            let response = ui
                .add_enabled(enabled, button)
                .rich_tip(tip)
                .rich_disabled_tip(tr("docker.text_hint"));
            name(&response, &label, on);
            if response.clicked() {
                picked = Some(Change::Preset(preset));
            }
        }
    });
    if let (Some(change), Some(shape)) = (picked, first) {
        change.commit(app, shape);
        true
    } else {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::text_docker::{first_text, text_docker};
    use egui::{Event, Id, Key, Modifiers, Pos2, Rect};
    use tracedraw_core::{
        Command, ShapeId, ShapeKind, TextAlign,
        geometry::{Affine, Point},
    };

    fn sample(app: &mut App) -> ShapeId {
        let mut span = TextSpan::new("Sample", "Selawik", 16.);
        span.italic = true;
        span.tracking_pct = 3.;
        let id = app
            .new_shape(ShapeKind::Text {
                spans: vec![span],
                origin: Point::new(10., 10.),
                frame: None,
                align: TextAlign::Left,
                para: Default::default(),
                on_path: None,
            })
            .unwrap();
        app.select(vec![id]);
        app.sync_text_defaults_from(id);
        id
    }

    fn span(app: &App, id: ShapeId) -> TextSpan {
        app.shown_span(app.doc().find_shape(id).unwrap()).unwrap()
    }

    #[test]
    fn presets_keep_page_size_for_a_mixed_selection_in_one_undo() {
        let mut app = App::headless();
        let a = sample(&mut app);
        let b = sample(&mut app);
        app.run(Command::TransformShapes {
            shapes: vec![b],
            transform: Affine::scale(2.0),
        });
        app.select(vec![a, b]);
        let before = [span(&app, a), span(&app, b)];
        let steps = app.engine.undo_len();
        let target = first_text(&app).unwrap();
        Change::Preset(TYPE_PRESETS[0]).commit(&mut app, &target);
        for id in [a, b] {
            let s = span(&app, id);
            assert_eq!(
                (s.size_pt * app.text_scale(id), s.bold, s.tracking_pct),
                TYPE_PRESETS[0]
            );
            assert!(s.italic);
            assert_eq!(s.text, "Sample");
        }
        assert_eq!(app.engine.undo_len(), steps + 1);
        app.undo();
        assert_eq!([span(&app, a), span(&app, b)], before);
    }

    #[test]
    fn preset_changes_only_the_selected_characters() {
        let mut app = App::headless();
        let id = sample(&mut app);
        let mut edit = crate::text_editing::TextEdit::at_end(id, 4);
        edit.anchor = 1;
        app.text_edit = Some(edit);
        let target = first_text(&app).unwrap();
        Change::Preset(TYPE_PRESETS[2]).commit(&mut app, &target);
        let spans = app.edit_spans().unwrap();
        let runs: Vec<_> = spans
            .iter()
            .map(|s| (s.text.as_str(), s.size_pt, s.tracking_pct))
            .collect();
        assert_eq!(runs, [("S", 16., 3.), ("amp", 9., 2.), ("le", 16., 3.)]);
        assert!(spans.iter().all(|s| s.italic));
        assert_eq!(app.text_size_pt, 9.);
    }

    #[test]
    fn cell_fields_follow_the_selected_characters_after_a_preset() {
        let mut app = App::headless();
        app.tool = crate::tools::Tool::Table;
        let table = tracedraw_core::Table::new(
            tracedraw_core::geometry::Rect::new(0., 0., 80., 30.),
            2,
            2,
            None,
        );
        let id = app.new_shape(ShapeKind::Table(table)).unwrap();
        app.select(vec![id]);
        app.table_click(id, Point::new(10., 5.), false);
        app.cell_insert("Sample");
        let edit = app.table_edit.as_mut().unwrap();
        edit.anchor = 1;
        edit.caret = 4;
        let target = first_text(&app).unwrap();
        Change::Preset(TYPE_PRESETS[2]).commit(&mut app, &target);
        let current = current_span(&app, &first_text(&app).unwrap()).unwrap();
        assert_eq!(current.text, "amp");
        assert_eq!(
            (app.text_size_pt, app.text_bold, current.tracking_pct),
            TYPE_PRESETS[2]
        );
        assert_eq!(app.cell_text(), "Sample");
    }

    fn narrow_panels() {
        for width in [180., 260., 340.] {
            let mut app = App::headless();
            let id = sample(&mut app);
            app.settings.text_docker_checks = width == 180.;
            let ctx = crate::theme::ui_context();
            App::setup_context(&ctx);
            ctx.enable_accesskit();
            let frame = |app: &mut App, events| {
                let mut out = ctx.run_ui(
                    egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(
                            Pos2::ZERO,
                            egui::vec2(width, 1500.),
                        )),
                        events,
                        ..Default::default()
                    },
                    |ui| {
                        let layer = ui.layer_id();
                        text_docker(app, ui);
                        assert!(
                            ui.min_rect().right() <= width + 1.,
                            "text panel {width}: {:?}, first overflowing control {:?}",
                            ui.min_rect(),
                            ui.ctx().viewport(|v| v
                                .this_pass
                                .widgets
                                .get_layer(layer)
                                .find(|w| w.sense.interactive() && w.rect.right() > width + 1.)
                                .map(|w| w.rect))
                        );
                    },
                );
                out.textures_delta.clear();
                out.platform_output.accesskit_update.unwrap()
            };
            let control = |label: &str| {
                ctx.data(|d| d.get_temp::<(Id, Rect, bool, bool)>(Id::new(("text-control", label))))
                    .unwrap()
            };
            frame(&mut app, vec![]);
            let tree = frame(&mut app, vec![]);
            let title = format!("{} 24 pt", tr(NAMES[0]));
            for label in [
                &title,
                &tr("toolbar.bold"),
                &tr("docker.all_caps"),
                &tr("docker.align_left_short"),
            ] {
                assert!(
                    tree.nodes
                        .iter()
                        .any(|(_, node)| node.label() == Some(label.as_str())),
                    "{label}"
                );
                assert!(ctx.content_rect().contains_rect(control(label).1));
            }
            assert!(control(&title).3, "preset enabled for selected text");
            let pos = control(&title).1.center();
            let caption = format!("{} 9 pt", tr(NAMES[2]));
            if width == 180. {
                assert!(control(&caption).1.top() > pos.y);
            }
            let click = |app: &mut App, pos| {
                for pressed in [true, false] {
                    frame(
                        app,
                        vec![
                            Event::PointerMoved(pos),
                            Event::PointerButton {
                                pos,
                                pressed,
                                button: egui::PointerButton::Primary,
                                modifiers: Modifiers::NONE,
                            },
                        ],
                    );
                }
            };
            let before = app.engine.undo_len();
            click(&mut app, pos);
            frame(&mut app, vec![]);
            assert!(control(&title).2);
            assert_eq!(app.engine.undo_len(), before + 1);
            assert_eq!((app.text_size_pt, app.text_bold), (24., true));
            let applied = span(&app, id);
            assert_eq!(
                (applied.size_pt, applied.bold, applied.tracking_pct),
                TYPE_PRESETS[0]
            );
            assert!(applied.italic);
            let (button, ..) = control(&caption);
            ctx.memory_mut(|m| m.request_focus(button));
            for pressed in [true, false] {
                frame(
                    &mut app,
                    vec![Event::Key {
                        key: Key::Space,
                        physical_key: None,
                        pressed,
                        repeat: false,
                        modifiers: Modifiers::NONE,
                    }],
                );
            }
            assert!(control(&caption).2);
            assert_eq!((app.text_size_pt, app.text_bold), (9., false));
            let applied = span(&app, id);
            assert_eq!(
                (applied.size_pt, applied.bold, applied.tracking_pct),
                TYPE_PRESETS[2]
            );
            app.select(vec![]);
            assert!(first_text(&app).is_none());
            frame(&mut app, vec![]);
            assert!(!control(&title).3, "preset disabled without selected text");
            let before = app.engine.undo_len();
            click(&mut app, control(&title).1.center());
            assert!(!control(&title).3);
            assert_eq!(app.engine.undo_len(), before);
            assert_eq!(span(&app, id), applied);
        }
    }

    #[test]
    fn ui_pr363_shots() {
        crate::i18n::with_thread_language("en", narrow_panels);
        crate::i18n::with_thread_language("zh-CN", narrow_panels);
        if std::env::var_os("FANGCUN_SHOTS").is_some() {
            let mut app = App::headless();
            sample(&mut app);
            let first = first_text(&app).unwrap();
            Change::Preset(TYPE_PRESETS[0]).commit(&mut app, &first);
            crate::batch_shot::render("363", 320., 670., |ui| text_docker(&mut app, ui));
        }
    }
}
