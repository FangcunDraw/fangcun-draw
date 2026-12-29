//! The type picker and its index. Leave the plain name search and its
//! localized labels in charge whenever no categories are checked.
use super::{
    App, LAYER_FILTER, Layer, LayerId, RichTip, Shape, ShapeId, ShapeKind, Ui, layer_name_hit,
    own_hit, tr,
};
use crate::layer_filter::{LayerFilter, LayerFilterKind, MAX_QUERY_CHARS, family_of};
use std::{collections::HashSet, sync::Arc};

const KINDS: &str = "objects_layer_kinds";

fn read(ui: &Ui) -> LayerFilter {
    ui.data(|d| d.get_temp::<LayerFilter>(egui::Id::new(KINDS)))
        .unwrap_or_default()
}

fn label(kind: LayerFilterKind) -> &'static str {
    use LayerFilterKind::*;
    match kind {
        Text => "docker.filter_text",
        Shape => "docker.filter_shape",
        Image => "docker.filter_image",
        Locked => "docker.filter_locked",
        Unlocked => "docker.filter_unlocked",
        Hidden => "docker.filter_hidden",
        Visible => "docker.filter_visible",
    }
}

pub(super) fn show(ui: &mut Ui) {
    let id = egui::Id::new(LAYER_FILTER);
    let mut filter = read(ui);
    let mut tag = super::tags::selected(ui).map(|[r, g, b]| tracedraw_core::Color::rgb8(r, g, b));
    filter.search = ui.data(|d| d.get_temp::<String>(id)).unwrap_or_default();
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        let width = (ui.available_width() - 66.0).max(20.0);
        ui.add(
            egui::TextEdit::singleline(&mut filter.search)
                .char_limit(MAX_QUERY_CHARS)
                .hint_text(tr("docker.search_layers"))
                .desired_width(width),
        )
        .rich_tip(tr("docker.search_layers"));
        filter.search.retain(|c| !c.is_control());
        let button = ui.add_sized(
            [24.0, 22.0],
            egui::Button::new("").selected(!filter.kinds.is_empty() || tag.is_some()),
        );
        let title = tr("docker.filter_by");
        button.widget_info(|| {
            egui::WidgetInfo::labeled(egui::WidgetType::Button, button.enabled(), &title)
        });
        let p = button.rect.center();
        for (y, half) in [(-4., 7.), (0., 4.5), (4., 2.)] {
            ui.painter().line_segment(
                [p + egui::vec2(-half, y), p + egui::vec2(half, y)],
                (1.5, ui.style().interact(&button).fg_stroke.color),
            );
        }
        egui::Popup::menu(&button)
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
            .show(|ui| {
                ui.label(tr("docker.layer_color"));
                super::tags::palette(ui, &mut tag);
                ui.separator();
                for &kind in LayerFilterKind::ALL {
                    if kind == LayerFilterKind::Locked {
                        ui.separator();
                    }
                    let mut selected = filter.kinds.contains(&kind);
                    if ui.checkbox(&mut selected, tr(label(kind))).changed() {
                        if selected {
                            filter.kinds.insert(kind);
                        } else {
                            filter.kinds.remove(&kind);
                        }
                    }
                }
            });
        let mut names = filter
            .kinds
            .iter()
            .map(|&k| tr(label(k)))
            .collect::<Vec<_>>();
        if let Some(color) = tag {
            let [r, g, b] = color.to_rgb8();
            names.push(format!("{} #{r:02X}{g:02X}{b:02X}", tr("docker.layer_color")));
        }
        button.rich_tip(if names.is_empty() {
            title
        } else {
            names.join(", ")
        });
        if ui
            .add_enabled(
                tag.is_some() || !filter.is_default() || !filter.search.is_empty(),
                egui::Button::new("×"),
            )
            .rich_tip(tr("docker.clear"))
            .clicked()
        {
            filter = filter.clear();
            tag = None;
        }
    });
    super::tags::store(ui, tag.map(|c| c.to_rgb8()));
    ui.data_mut(|d| {
        d.insert_temp(id, std::mem::take(&mut filter.search));
        d.insert_temp(egui::Id::new(KINDS), filter);
    });
}

/// Index matching rows once per edit, including master and range layers.
/// There is no 200-row summary cutoff in the interactive tree.
#[derive(Default)]
pub(super) struct Hits {
    pub layers: HashSet<LayerId>,
    pub direct: HashSet<ShapeId>,
    pub ancestors: HashSet<ShapeId>,
}

impl Hits {
    pub fn shows(&self, id: ShapeId) -> bool {
        self.direct.contains(&id) || self.ancestors.contains(&id)
    }

    fn scan(&mut self, layer: &Layer, filter: &LayerFilter, query: &str) {
        let whole = query.is_empty() || layer_name_hit(layer, query);
        // Postorder lets us keep enclosing groups without storing a path
        // per result or recursively visiting children on each frame.
        let mut stack: Vec<_> = layer.shapes.iter().map(|s| (s, false)).collect();
        while let Some((s, done)) = stack.pop() {
            let children: &[Shape] = match &s.kind {
                ShapeKind::Group { children } => children,
                ShapeKind::ClipFrame { contents, .. } => contents,
                _ => &[],
            };
            if done {
                if children.iter().any(|c| self.shows(c.id)) {
                    self.ancestors.insert(s.id);
                }
                continue;
            }
            if filter.accepts(
                family_of(&s.kind),
                layer.locked || s.locked,
                !layer.visible || !s.visible,
            ) && (whole || own_hit(s, query))
            {
                self.direct.insert(s.id);
                self.layers.insert(layer.id);
            }
            if !children.is_empty() {
                stack.push((s, true));
                stack.extend(children.iter().map(|c| (c, false)));
            }
        }
    }
}

pub(super) fn hits(app: &App, ui: &Ui, query: &str) -> Option<Arc<Hits>> {
    let filter = read(ui);
    if filter.kinds.is_empty() {
        return None;
    }
    let key = egui::Id::new((
        app.engine.instance(),
        app.engine.revision(),
        &app.settings.language,
        query,
        &filter.kinds,
    ));
    let id = egui::Id::new("objects_filter_cache");
    if let Some((_, hits)) = ui
        .data(|d| d.get_temp::<(egui::Id, Arc<Hits>)>(id))
        .filter(|(k, _)| k == &key)
    {
        return Some(hits);
    }
    let mut hits = Hits::default();
    for layer in app.doc().all_layers().filter(|l| !l.guides) {
        hits.scan(layer, &filter, query);
    }
    let hits = Arc::new(hits);
    ui.data_mut(|d| d.insert_temp(id, (key, hits.clone())));
    Some(hits)
}

#[cfg(test)]
mod tests {
    use super::super::{Command, SHOWN_ROWS, objects_docker};
    use super::*;

    fn draw(ui: &mut Ui, app: &mut App, text: &str, kind: Option<LayerFilterKind>) -> Vec<ShapeId> {
        ui.data_mut(|d| {
            d.insert_temp(egui::Id::new(LAYER_FILTER), text.to_owned());
            d.insert_temp(
                egui::Id::new(KINDS),
                LayerFilter {
                    kinds: kind.into_iter().collect(),
                    ..Default::default()
                },
            );
        });
        SHOWN_ROWS.with(|rows| rows.borrow_mut().clear());
        objects_docker(app, ui);
        SHOWN_ROWS.with(|rows| rows.borrow().iter().map(|r| r.0).collect())
    }

    #[test]
    fn layer_colour_intersects_search_and_kind_without_editing() {
        let mut app = App::headless();
        let shape = app.new_shape(ShapeKind::Rect {
            rect: tracedraw_core::Rect::new(0., 0., 12., 8.),
            radius: 0.,
            corners: None,
        }).unwrap();
        app.run(Command::SetShapeName { shape, name: Some("Logo".into()) });
        let layer = app.active_layer().unwrap();
        app.run(Command::SetLayerColor {
            layer,
            color: Some(tracedraw_core::Color::rgb8(0, 0, 255)),
        });
        app.select(vec![]);
        let revision = app.engine.revision();
        let ctx = crate::theme::ui_context();
        for (tag, query, kind, visible) in [
            (Some([0, 0, 255]), "logo", Some(LayerFilterKind::Shape), true),
            (Some([0, 0, 255]), "logo", Some(LayerFilterKind::Image), false),
            (Some([0, 0, 255]), "absent", None, false),
            (Some([220, 58, 62]), "logo", None, false),
            (None, "logo", None, true),
        ] {
            let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
                ui.set_width(230.);
                super::super::tags::store(ui, tag);
                assert_eq!(draw(ui, &mut app, query, kind).contains(&shape), visible);
            });
            out.textures_delta.clear();
        }
        assert_eq!(app.engine.revision(), revision);
    }

    #[test]
    fn ui_pr334_shots() {
        let mut app = App::headless();
        let mut create = |name: &str| {
            let shape = app
                .new_shape(ShapeKind::Rect {
                    rect: tracedraw_core::Rect::new(0., 0., 12., 8.),
                    radius: 0.,
                    corners: None,
                })
                .expect("rectangle");
            app.run(Command::SetShapeName {
                shape,
                name: Some(name.into()),
            });
            shape
        };
        let wanted = create("Logo 门头");
        let other = create("Window");
        app.select(vec![]);
        let ctx = crate::theme::ui_context();
        let mut frame = |query: &str, kind| {
            let mut ids = Vec::new();
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(230., 500.),
                    )),
                    ..Default::default()
                },
                |ui| {
                    ids = draw(ui, &mut app, query, kind);
                },
            );
            out.textures_delta.clear();
            ids
        };
        assert_eq!(frame("LoGO 门", Some(LayerFilterKind::Shape)), vec![wanted]);
        assert!(frame("门", Some(LayerFilterKind::Image)).is_empty());
        let all = frame("", None);
        assert!(all.contains(&wanted) && all.contains(&other));
        assert!(app.selection.is_empty());
        if std::env::var_os("FANGCUN_SHOTS").is_some() {
            crate::batch_shot::render("334", 320., 350., |ui| {
                draw(ui, &mut app, "Logo", Some(LayerFilterKind::Shape));
            });
        }
    }
}
