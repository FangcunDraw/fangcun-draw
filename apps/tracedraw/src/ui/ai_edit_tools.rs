//! Reference-only generation does not establish mask or extension support.
use super::{tr, App, ImageProvider, Mode, RichTip, Ui};
use crate::ai_features::{Capability, EditCapability};
use crate::ai_image::SourceImage;
use crate::ui::btn_icons::Ib;

fn available(provider: Option<ImageProvider>) -> Capability {
    // Keep this exhaustive so a new adapter requires a capability review.
    match provider {
        None | Some(ImageProvider::Gemini | ImageProvider::OpenAi | ImageProvider::OpenRouter) => {
            Capability {
                inpaint: false,
                outpaint: false,
                upscale: false,
            }
        }
    }
}

fn areas(app: &App, mode: Mode) -> &[SourceImage] {
    match mode {
        Mode::Create => &app.ai_image.references,
        Mode::Remix => app.ai_image.source.as_slice(),
        _ => &[],
    }
}

pub(super) fn references(app: &App, ui: &mut Ui, mode: Mode) {
    egui::CollapsingHeader::new(tr("aigen.edit_tools")).show(ui, |ui| {
        card(
            ui,
            areas(app, mode),
            available(app.ai_image_prefs().map(|p| p.provider)),
        );
    });
}

fn card(ui: &mut Ui, images: &[SourceImage], cap: Capability) {
    if images.is_empty() {
        ui.add(egui::Label::new(tr("aigen.edit_no_reference")).wrap());
    }
    for (i, image) in images.iter().enumerate() {
        ui.add(
            egui::Label::new(format!("#{}  {} × {} px", i + 1, image.width, image.height)).wrap(),
        );
    }
    let reason = tr("aigen.edit_unavailable");
    ui.horizontal_wrapped(|ui| {
        for (kind, key) in [
            (EditCapability::Inpaint, "aigen.edit_redraw"),
            (EditCapability::Outpaint, "aigen.edit_expand"),
        ] {
            if !cap.supports(kind) {
                ui.add_enabled(false, Ib::new(key).small())
                    .rich_disabled_tip(&reason);
            }
        }
    });
    ui.add(egui::Label::new(reason).wrap());
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reference_adapters_do_not_accept_masks_or_extensions() {
        for provider in [
            None,
            Some(ImageProvider::Gemini),
            Some(ImageProvider::OpenAi),
            Some(ImageProvider::OpenRouter),
        ] {
            let cap = available(provider);
            assert!(!cap.supports(EditCapability::Inpaint));
            assert!(!cap.supports(EditCapability::Outpaint));
        }
    }
    #[test]
    fn summaries_follow_reference_removal_and_remix_in_narrow_cards() {
        let mut app = App::headless();
        let image = |width| SourceImage {
            width,
            height: 240,
            shape: None,
            png: vec![],
        };
        app.ai_image.references.push(image(320));
        app.ai_image.source = Some(image(640));
        assert_eq!(areas(&app, Mode::Create)[0].width, 320);
        assert_eq!(areas(&app, Mode::Remix)[0].width, 640);
        app.ai_image.references.clear();
        assert!(areas(&app, Mode::Create).is_empty());
        let ctx = crate::theme::ui_context();
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            ui.set_width(180.);
            for mode in [Mode::Create, Mode::Remix] {
                card(ui, areas(&app, mode), available(None));
            }
            assert!(ui.min_rect().width() <= 181.);
        });
        out.textures_delta.clear();
        assert!(app.ai_image.sent.is_empty());
    }
}
