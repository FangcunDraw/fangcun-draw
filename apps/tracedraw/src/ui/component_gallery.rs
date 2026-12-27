//! Debug-only preview. No document, provider or persistent settings are involved.
use super::{
    btn_icons::Ib,
    panel_components::{BannerVariant, HintBanner, PillStatus, SectionCard, StatusPill, TagChip},
    panel_style,
    tips::RichTip,
};
use crate::{i18n::tr, theme::Tokens};
#[cfg(debug_assertions)]
use egui::Id;
use egui::Ui;

#[cfg(debug_assertions)]
pub(super) fn window(ctx: &egui::Context) {
    let id = Id::new("component-gallery");
    let mut open = ctx.data(|d| d.get_temp::<bool>(id)).unwrap_or(false);
    if ctx.input_mut(|input| {
        input.consume_key(
            egui::Modifiers::CTRL | egui::Modifiers::ALT | egui::Modifiers::SHIFT,
            egui::Key::F12,
        )
    }) {
        open = !open;
    }
    if open {
        egui::Window::new(tr("gallery_debug.title"))
            .id(id)
            .open(&mut open)
            .default_width(280.)
            .min_width(160.)
            .vscroll(true)
            .show(ctx, samples);
    }
    ctx.data_mut(|d| d.insert_temp(id, open));
}

fn samples(ui: &mut Ui) {
    for expanded in [true, false] {
        let id = ui.make_persistent_id(("gallery-section", expanded));
        let open = ui.data(|d| d.get_temp::<bool>(id)).unwrap_or(expanded);
        SectionCard::frame().show(ui, |ui| {
            let title = tr("docker.presets");
            if SectionCard::disclosure(ui, id, &title, open, |ui, visible| {
                SectionCard::chevron(ui, visible, Tokens::text());
                ui.strong(&title);
            })
            .clicked()
            {
                ui.data_mut(|d| d.insert_temp(id, !open));
            }
            if open {
                panel_style::muted_hint(ui, &tr("preset.empty"));
                let _ = ui
                    .add(Ib::new("preset.import"))
                    .rich_tip(tr("preset.import_hint"));
            }
        });
    }
    ui.horizontal_wrapped(|ui| {
        for count in [0, 1, 99] {
            panel_style::badge(ui, count);
        }
    });
    for selected in [false, true] {
        let _ = TagChip::filter(ui, "preset.import", &tr("docker.presets"), selected);
    }
    for enabled in [true, false] {
        let _ = ui
            .add_enabled(enabled, Ib::new("preset.export").small())
            .rich_tip_always(tr("preset.export_hint"));
    }
    for (status, variant, key) in [
        (PillStatus::Ok, BannerVariant::Note, "gallery_debug.ok"),
        (PillStatus::Busy, BannerVariant::Info, "gallery_debug.busy"),
        (
            PillStatus::Warn,
            BannerVariant::Warning,
            "gallery_debug.warn",
        ),
        (
            PillStatus::Error,
            BannerVariant::Error,
            "gallery_debug.error",
        ),
    ] {
        let ink = status.status_ink();
        let label = tr(key);
        ui.horizontal(|ui| StatusPill::show(ui, status, &label, ink, true));
        HintBanner::plain(ui, variant, ink, &label);
    }
}

#[test]
fn gallery_samples_fit_and_show_all_states() {
    let ctx = crate::theme::ui_context();
    crate::app::App::setup_context(&ctx);
    for width in [180., 340.] {
        let mut out = ctx.run_ui(Default::default(), |ui| {
            ui.set_width(width);
            samples(ui);
            assert!(ui.min_rect().width() <= width + 1.);
        });
        out.textures_delta.clear();
        for key in [
            "gallery_debug.ok",
            "gallery_debug.busy",
            "gallery_debug.warn",
            "gallery_debug.error",
        ] {
            assert_eq!(
                out.shapes
                    .iter()
                    .filter(|s| matches!(&s.shape, egui::Shape::Text(t)
                if t.galley.text() == tr(key) && !t.galley.elided))
                    .count(),
                2,
                "{key}"
            );
        }
    }
}
