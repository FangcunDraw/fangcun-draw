//! View-only ordering. Keep the original indices used by layer actions.
use super::{tr, Layer, RichTip, Ui};
use crate::layer_filter::family_of;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Order {
    #[default]
    Document,
    Name,
    Kind,
    Locked,
}

impl Order {
    fn key(self) -> &'static str {
        match self {
            Self::Document => "docker.order_document",
            Self::Name => "docker.order_name",
            Self::Kind => "docker.order_kind",
            Self::Locked => "docker.order_locked",
        }
    }
}

fn id() -> egui::Id {
    egui::Id::new("objects_layer_order")
}

pub(super) fn selected(ui: &Ui) -> Order {
    ui.data(|d| d.get_temp(id())).unwrap_or_default()
}

pub(super) fn show(ui: &mut Ui) {
    let mut order = selected(ui);
    crate::ui::keynav::ComboBox::from_id_salt(id())
        .named("docker.order_hint")
        .width(ui.available_width())
        .truncate()
        .selected_text(tr(order.key()))
        .show_ui(ui, |ui| {
            for choice in [Order::Document, Order::Name, Order::Kind, Order::Locked] {
                if ui
                    .selectable_value(&mut order, choice, tr(choice.key()))
                    .changed()
                {
                    ui.data_mut(|d| d.insert_temp(id(), order));
                }
            }
        })
        .response
        .rich_tip(tr("docker.order_hint"));
}

pub(super) fn rows(layers: &[Layer], order: Order) -> impl Iterator<Item = (usize, &Layer)> {
    let original = layers.iter().enumerate().rev();
    let mut sorted = Vec::new();
    if order != Order::Document {
        sorted.extend(original.clone());
        match order {
            Order::Document => (),
            Order::Name => sorted.sort_by_cached_key(|(_, l)| l.name.to_lowercase()),
            Order::Kind => sorted
                .sort_by_key(|(_, l)| l.shapes.last().map_or("z", |s| family_of(&s.kind).id())),
            Order::Locked => sorted.sort_by_key(|(_, l)| !l.locked),
        }
    }
    sorted
        .into_iter()
        .chain(original.take(if order == Order::Document {
            layers.len()
        } else {
            0
        }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::App;
    #[test]
    fn stable_rows_keep_original_indices_and_restore_top_first() {
        let mut app = App::headless();
        app.new_shape(tracedraw_core::ShapeKind::Rect {
            rect: tracedraw_core::Rect::new(0., 0., 12., 8.),
            radius: 0.,
            corners: None,
        })
        .unwrap();
        let mut layers = vec![
            app.doc().pages[0]
                .layers
                .iter()
                .find(|l| !l.shapes.is_empty())
                .unwrap()
                .clone();
            3
        ];
        layers[0].name = "alpha".into();
        layers[1].name = "Alpha".into();
        layers[2].name = "Beta".into();
        layers[0].locked = true;
        layers[1].locked = false;
        layers[2].locked = false;
        layers[2].shapes.clear();
        let indices = |order| rows(&layers, order).map(|(i, _)| i).collect::<Vec<_>>();
        assert_eq!(indices(Order::Name), [1, 0, 2]);
        assert_eq!(indices(Order::Locked), [0, 2, 1]);
        assert_eq!(indices(Order::Kind), [1, 0, 2]);
        assert_eq!(indices(Order::Document), [2, 1, 0]);
    }
    #[test]
    fn narrow_picker_is_view_state_only() {
        let app = App::headless();
        let revision = app.engine.revision();
        let ctx = crate::theme::ui_context();
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            ui.set_width(180.);
            ui.data_mut(|d| d.insert_temp(id(), Order::Kind));
            show(ui);
            assert_eq!(selected(ui), Order::Kind);
            assert!(ui.min_rect().width() <= 181.);
        });
        output.textures_delta.clear();
        assert_eq!(app.engine.revision(), revision);
    }
}
