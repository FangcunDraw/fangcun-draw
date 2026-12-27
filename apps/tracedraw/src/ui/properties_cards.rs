//! Grouped Properties shares the editors with Classic. Only the transient
//! filter and the selection-scoped reset actions live here.
use super::{tr, App, Command, DockerTab, IconUi, RichTip, ShapeKind, Tokens, Ui};
use crate::assistant::guard::{self, GuardPolicy};
use crate::properties_sections::{PropertyId, PropertySectionModel, SectionId, MAX_QUERY_CHARS};
use tracedraw_core::{live::Effect, DefaultKind, Shape};

fn section(id: &str) -> Option<SectionId> {
    if id == "character" {
        Some(SectionId::Text)
    } else {
        SectionId::parse(id).ok()
    }
}

fn label(p: PropertyId) -> String {
    use PropertyId::*;
    let key = match p {
        Width => "dialog.width",
        Height => "dialog.height",
        EffectBlur => "fxp.blur",
        OutlineWidth => "docker.stroke_width",
        CornerRadius => "toolbar.corner_top_left",
        _ => p.label_key(),
    };
    tr(key).trim_end_matches([':', '：']).to_owned()
}

#[derive(Default)]
pub(super) struct Search {
    query: String,
    matches: Vec<PropertyId>,
}

impl Search {
    fn new(text: &str) -> Self {
        let query = text.trim().to_lowercase();
        if query.is_empty() {
            return Self::default();
        }
        let model = PropertySectionModel::new();
        let Ok(result) = model.search(&query) else {
            return Self::default();
        };
        let matches = PropertyId::ALL
            .into_iter()
            .filter(|p| {
                result.groups.iter().any(|g| g.properties.contains(p))
                    || label(*p).to_lowercase().contains(&query)
            })
            .collect();
        Self { query, matches }
    }

    pub(super) fn active(&self) -> bool {
        !self.query.is_empty()
    }

    pub(super) fn visible(&self, id: &str, key: &str) -> bool {
        !self.active()
            || tr(key).to_lowercase().contains(&self.query)
            || self
                .matches
                .iter()
                .any(|p| Some(p.section()) == section(id))
    }

    pub(super) fn highlights(&self, ui: &mut Ui, id: &str) {
        if !self.active() {
            return;
        }
        let labels: Vec<_> = self
            .matches
            .iter()
            .filter(|p| Some(p.section()) == section(id))
            .map(|p| label(*p))
            .collect();
        if !labels.is_empty() {
            ui.label(
                egui::RichText::new(labels.join(" · "))
                    .strong()
                    .color(crate::theme::link_color()),
            );
        }
    }
}

fn query_id() -> egui::Id {
    egui::Id::new("properties_card_query")
}

pub(super) fn clear(ui: &Ui) {
    ui.data_mut(|d| d.remove::<String>(query_id()));
}

pub(super) fn search(ui: &mut Ui) -> Search {
    let mut query = ui
        .data(|d| d.get_temp::<String>(query_id()))
        .unwrap_or_default();
    ui.horizontal(|ui| {
        let width = (ui.available_width() - 44.).max(16.);
        let field = ui.add(
            egui::TextEdit::singleline(&mut query)
                .char_limit(MAX_QUERY_CHARS)
                .hint_text(tr("docker.find_properties"))
                .desired_width(width),
        );
        query.retain(|c| !c.is_control());
        if ui
            .add_enabled(!query.is_empty(), egui::Button::new("×"))
            .rich_tip(tr("docker.clear"))
            .clicked()
        {
            query.clear();
            field.request_focus();
        }
    });
    let result = Search::new(&query);
    ui.data_mut(|d| d.insert_temp(query_id(), query));
    result
}

/// Keep the section toggle and reset as distinct keyboard targets. The
/// selection key also cancels a press if another drawing becomes active.
pub(super) fn reset_button(app: &mut App, ui: &mut Ui, id: &str, rect: &mut egui::Rect) {
    let Some(group) = section(id) else { return };
    if group == SectionId::Summary || app.selection.is_empty() {
        return;
    }
    let button = egui::Rect::from_min_max(
        egui::pos2(rect.right() - 24., rect.top()),
        rect.right_bottom(),
    );
    rect.max.x = button.left();
    let key = egui::Id::new((
        "reset_properties",
        group,
        app.engine.instance(),
        app.page,
        &app.selection,
    ));
    let r = ui.interact(button, key, egui::Sense::click());
    r.widget_info(|| {
        egui::WidgetInfo::labeled(egui::WidgetType::Button, true, tr("docker.reset_section"))
    });
    crate::theme::paint_icon_button(ui.painter(), button, r.hovered() || r.has_focus(), false);
    crate::ui::btn_icons::draw(
        ui.painter(),
        button.shrink(4.),
        "docker.reset",
        Tokens::icon(),
    );
    if r.rich_tip(tr("docker.reset_section")).clicked() {
        if let Err(message) = reset(app, group) {
            app.status = message;
        } else if group == SectionId::Qr {
            if let Some(shape) = app.selection.first() {
                ui.data_mut(|d| {
                    d.remove::<crate::qr::QrDraft>(egui::Id::new(("qr_draft", shape.raw())));
                    d.remove::<(bool, String)>(egui::Id::new(("qr_message", shape.raw())));
                });
            }
        }
        ui.ctx().request_repaint();
    }
}

/// The original editors have fixed minimum field sizes. In a narrow
/// docker, scroll only the editor, keeping the header and reset in reach.
pub(super) fn body(ui: &mut Ui, id: &str, classic: bool, add: impl FnOnce(&mut Ui)) {
    if classic || ui.available_width() >= 260. {
        add(ui);
    } else {
        egui::ScrollArea::horizontal()
            .id_salt(("card_body", id))
            .auto_shrink([false, true])
            .show(ui, |ui| {
                ui.set_width(280.);
                add(ui);
            });
    }
}

pub(super) fn transform(app: &mut App, ui: &mut Ui) {
    use crate::app::TransformTab;
    ui.horizontal_wrapped(|ui| {
        for (tab, key) in [
            (TransformTab::Position, "docker.position"),
            (TransformTab::Size, "docker.size"),
            (TransformTab::Rotate, "docker.rotation"),
            (TransformTab::Skew, "docker.skew"),
        ] {
            if ui.ibutton(key).rich_tip(tr(key)).clicked() {
                crate::ui::transform_docker::open(app, tab, false);
            }
        }
    });
}

pub(super) fn appearance(app: &mut App, ui: &mut Ui) {
    super::object_opacity_row(app, ui, "appearance");
    if ui
        .ibutton("docker.colour")
        .rich_tip(tr("docker.colour"))
        .clicked()
    {
        app.open_docker(DockerTab::Color);
    }
}

fn reset(app: &mut App, group: SectionId) -> Result<(), String> {
    use SectionId::*;
    let rejected = || tr("docker.reset_unavailable");
    if group == Summary
        || app.selection.is_empty()
        || app.engine.in_preview()
        || app.text_edit.is_some()
        || app.table_edit.is_some()
        || app.clip_frame_edit.is_some()
        || !app.focus.is_empty()
        || app.symmetry_edit.is_some()
        || app.curve.is_some()
        || app.crop_area.is_some()
    {
        return Err(rejected());
    }
    let guard = guard::check_ids(app, &app.selection, &GuardPolicy::default());
    if !guard.can_apply() || guard.total != app.selection.len() {
        return Err(rejected());
    }
    let page = app.doc().page(app.page).map_err(|_| rejected())?;
    let locked = app.locked_ids();
    if app.selection.iter().any(|&id| {
        locked.contains(&id)
            || !app.doc().shape(id).is_ok_and(|(l, _)| {
                app.layer_in_reach(l.id) && page.layers.iter().any(|item| item.id == l.id)
            })
    }) {
        return Err(rejected());
    }
    let selected = app.selected_rc();
    match group {
        Transform => {
            if selected.iter().any(|s| {
                !s.transform.determinant().is_finite() || s.transform.determinant().abs() < 1e-12
            }) {
                return Err(rejected());
            }
            app.clear_transformations();
            return Ok(());
        }
        Qr => {
            let [s] = selected.as_slice() else {
                return Err(rejected());
            };
            let mut code = s.qr.as_deref().ok_or_else(rejected)?.clone();
            let defaults = tracedraw_core::QrCode::default();
            code.ec = defaults.ec;
            code.margin_mm = defaults.margin_mm;
            code.pixel_mm = defaults.pixel_mm;
            code.dark = defaults.dark;
            return app.set_qr_code(s.id, code);
        }
        _ => {}
    }

    let mut commands = Vec::new();
    if matches!(group, Fill | Outline) {
        for s in app.paint_targets() {
            let default = app.doc().defaults.get(DefaultKind::of(&s.kind));
            let shapes = vec![s.id];
            if group == Fill {
                commands.push(Command::SetFill {
                    shapes: shapes.clone(),
                    fill: default.fill.clone(),
                });
            } else {
                commands.push(Command::SetStroke {
                    shapes: shapes.clone(),
                    stroke: default.stroke.clone(),
                });
            }
            if (group == Fill && !s.extra_fills.is_empty())
                || (group == Outline && !s.extra_strokes.is_empty())
            {
                commands.push(Command::SetExtraPaint {
                    shapes,
                    fills: if group == Fill {
                        Vec::new()
                    } else {
                        s.extra_fills
                    },
                    strokes: if group == Outline {
                        Vec::new()
                    } else {
                        s.extra_strokes
                    },
                    looks: None,
                });
            }
        }
    }
    for s in selected.iter() {
        let shape = s.id;
        match group {
            Appearance if s.opacity != 1. => commands.push(Command::SetOpacity {
                shapes: vec![shape],
                opacity: 1.,
            }),
            Corners => {
                if let ShapeKind::Rect { rect, .. } = &s.kind {
                    commands.push(Command::SetShapeKind {
                        shape,
                        kind: ShapeKind::Rect {
                            rect: *rect,
                            radius: 0.,
                            corners: None,
                        },
                    });
                }
            }
            Text => {
                if matches!(s.kind, ShapeKind::Text { .. }) {
                    let mut kind = s.kind.clone();
                    if let ShapeKind::Text {
                        spans, align, para, ..
                    } = &mut kind
                    {
                        *align = Default::default();
                        *para = app.doc().defaults.paragraph.clone();
                        for span in spans {
                            let mut plain = tracedraw_core::document::TextSpan::new(
                                &span.text,
                                &app.text_default_font,
                                app.text_default_size,
                            );
                            plain.fill = span.fill.take();
                            plain.background = span.background.take();
                            plain.outline = span.outline.take();
                            plain.overprint_fill = span.overprint_fill;
                            plain.overprint_outline = span.overprint_outline;
                            *span = plain;
                        }
                    }
                    commands.push(Command::SetShapeKind { shape, kind });
                }
            }
            Effects | Transparency => {
                if group == Transparency && s.opacity != 1. {
                    commands.push(Command::SetOpacity {
                        shapes: vec![shape],
                        opacity: 1.,
                    });
                }
                let wearer = if group == Effects {
                    super::effects_wearer(s)
                } else {
                    s.clone()
                };
                let mut stack = wearer.effect_stack();
                let len = stack.len();
                stack.retain(|(fx, _)| {
                    matches!(fx, Effect::Transparency { .. }) == (group == Effects)
                });
                if stack.len() != len {
                    let (effects, parked) = Shape::split_stack(stack);
                    commands.push(Command::SetEffectStack {
                        shape: wearer.id,
                        effects,
                        parked,
                    });
                }
                if group == Effects {
                    clear_effects(&wearer, &mut commands);
                }
            }
            _ => {}
        }
    }
    if !commands.is_empty() {
        app.engine
            .run_batch("Reset Properties Section", &commands)
            .map_err(|e| e.to_string())?;
        if let Some(recording) = &mut app.recording {
            recording.extend(commands);
        }
    }
    Ok(())
}

fn clear_effects(s: &Shape, commands: &mut Vec<Command>) {
    if s.shadow.is_some() {
        commands.push(Command::SetShadow {
            shapes: vec![s.id],
            shadow: None,
        });
    }
    if s.raster_fx.is_some() {
        commands.push(Command::SetRasterFx {
            shape: s.id,
            fx: None,
        });
    }
    if let ShapeKind::Bitmap {
        fx: Some(original), ..
    } = &s.kind
    {
        commands.push(Command::SetShapeKind {
            shape: s.id,
            kind: ShapeKind::Bitmap {
                rect: original.rect,
                width_px: original.width_px,
                height_px: original.height_px,
                png: original.png.clone(),
                fx: None,
            },
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tracedraw_core::{Color, Fill, ShapeId, Stroke};

    fn rectangle(app: &mut App) -> ShapeId {
        let id = app
            .new_shape(ShapeKind::Rect {
                rect: tracedraw_core::Rect::new(10., 20., 44., 51.),
                radius: 2.,
                corners: None,
            })
            .expect("rectangle");
        app.run(Command::SetFill {
            shapes: vec![id],
            fill: Fill::Solid(Color::rgb8(230, 100, 28)),
        });
        app.run(Command::SetStroke {
            shapes: vec![id],
            stroke: Some(Stroke::new(Color::BLACK, 2.)),
        });
        app.run(Command::SetOpacity {
            shapes: vec![id],
            opacity: 0.65,
        });
        app.select(vec![id]);
        id
    }

    #[test]
    fn properties_cards_resets_are_independent_and_undoable() {
        let mut app = App::headless();
        let id = rectangle(&mut app);
        let original = app.doc().find_shape(id).unwrap().clone();
        for group in [
            SectionId::Fill,
            SectionId::Outline,
            SectionId::Appearance,
            SectionId::Corners,
        ] {
            let steps = app.engine.undo_len();
            reset(&mut app, group).expect("valid reset");
            assert_eq!(app.engine.undo_len(), steps + 1);
            let next = app.doc().find_shape(id).unwrap();
            assert_eq!(next.fill == original.fill, group != SectionId::Fill);
            assert_eq!(next.stroke == original.stroke, group != SectionId::Outline);
            assert_eq!(
                next.opacity == original.opacity,
                group != SectionId::Appearance
            );
            assert_eq!(next.kind == original.kind, group != SectionId::Corners);
            app.undo();
            assert_eq!(app.doc().find_shape(id), Some(&original));
            app.select(vec![id]);
        }
        app.run(Command::SetLocked {
            shapes: vec![id],
            locked: true,
        });
        let before = app.engine.undo_len();
        assert!(reset(&mut app, SectionId::Fill).is_err());
        assert_eq!(app.engine.undo_len(), before);
    }

    #[test]
    fn ui_pr339_shots() {
        let mut app = App::headless();
        rectangle(&mut app);
        app.settings.properties_closed = vec!["transform".into()];
        let query = Search::new("旋转");
        assert!(query.visible("transform", "docker.transformations"));
        assert!(!query.visible("outline", "docker.outline"));
        assert!(Search::new("OuTliNe_WiDtH").visible("outline", "docker.outline"));
        let ctx = crate::theme::ui_context();
        let paint = |app: &mut App, ui: &mut Ui| {
            ui.data_mut(|d| d.insert_temp(query_id(), "旋转".to_string()));
            super::super::properties(app, ui);
        };
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(220., 480.),
                )),
                ..Default::default()
            },
            |ui| {
                paint(&mut app, ui);
            },
        );
        out.textures_delta.clear();
        assert_eq!(app.settings.properties_closed, ["transform"]);
        let reset_id = |group| {
            egui::Id::new((
                "reset_properties",
                group,
                app.engine.instance(),
                app.page,
                &app.selection,
            ))
        };
        let button = ctx
            .read_response(reset_id(SectionId::Transform))
            .expect("matching card");
        assert!(button.rect.right() <= 220.5, "{:?}", button.rect);
        assert!(ctx.read_response(reset_id(SectionId::Outline)).is_none());
        if std::env::var_os("FANGCUN_SHOTS").is_some() {
            crate::batch_shot::render("339", 320., 350., |ui| paint(&mut app, ui));
        }
    }
}
