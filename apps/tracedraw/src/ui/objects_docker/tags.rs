use super::{tr, Color32, RichTip, Ui};
use tracedraw_core::Color;

const PALETTE: [[u8; 3]; 6] = [
    [220, 58, 62],
    [232, 135, 23],
    [222, 190, 20],
    [27, 156, 103],
    [0, 0, 255],
    [150, 82, 202],
];

fn id() -> egui::Id {
    egui::Id::new("objects_layer_color_filter")
}

pub(super) fn selected(ui: &Ui) -> Option<[u8; 3]> {
    ui.data(|d| d.get_temp::<Option<[u8; 3]>>(id())).flatten()
}

pub(super) fn store(ui: &Ui, value: Option<[u8; 3]>) {
    ui.data_mut(|d| d.insert_temp(id(), value));
}

pub(super) fn dot(ui: &Ui, center: egui::Pos2, [r, g, b]: [u8; 3], radius: f32) {
    ui.painter().circle(
        center,
        radius,
        Color32::from_rgb(r, g, b),
        (1., ui.visuals().text_color()),
    );
}

pub(super) fn palette(ui: &mut Ui, value: &mut Option<Color>) {
    ui.horizontal_wrapped(|ui| {
        for rgb @ [r, g, b] in PALETTE {
            let on = value.as_ref().is_some_and(|c| c.to_rgb8() == rgb);
            let label = format!("{} #{r:02X}{g:02X}{b:02X}", tr("docker.layer_color"));
            let response = ui.add_sized([26., 26.], egui::Button::new("").selected(on));
            response.widget_info(|| {
                egui::WidgetInfo::labeled(egui::WidgetType::Button, response.enabled(), &label)
            });
            dot(ui, response.rect.center(), rgb, 7.);
            if response.rich_tip(label).clicked() {
                *value = (!on).then(|| Color::rgb8(r, g, b));
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::super::{App, Command, LayerProps};
    use super::*;

    #[test]
    fn layer_properties_keep_the_tag_across_rename_and_reload() {
        let mut app = App::headless();
        let layer = app.doc().pages[0].layers[0].id;
        let mut props = LayerProps::of(&app, layer).unwrap();
        let blue = Color::rgb8(0, 0, 255);
        props.color = Some(blue);
        for command in props.commands(&app) {
            app.run(command);
        }
        app.run(Command::RenameLayer {
            layer,
            name: "Labels".into(),
        });
        let data = serde_json::to_vec(app.doc()).unwrap();
        let doc: tracedraw_core::Document = serde_json::from_slice(&data).unwrap();
        assert_eq!(doc.layer_color(layer), Some(blue));
        app.undo();
        assert_eq!(app.doc().layer_color(layer), Some(blue));
        app.undo();
        assert_eq!(app.doc().layer_color(layer), None);
    }

    #[test]
    fn narrow_palette_preserves_a_custom_colour() {
        let ctx = crate::theme::ui_context();
        let mut value = Some(Color::rgb8(22, 33, 44));
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            ui.set_width(150.);
            palette(ui, &mut value);
            assert!(ui.min_rect().width() <= 151.);
        });
        out.textures_delta.clear();
        assert_eq!(value, Some(Color::rgb8(22, 33, 44)));
    }
}
