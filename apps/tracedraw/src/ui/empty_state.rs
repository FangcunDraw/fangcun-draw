//! Empty lists keep the action local to the owning panel.
use super::{btn_icons, panel_style, tips::RichTip};
use crate::{i18n::tr, theme};
use egui::{Ui, Vec2};

#[derive(Clone, Copy)]
pub(super) enum EmptyState {
    Comments,
    Assets,
    Presets,
    Bookmarks,
    MenuSearch,
}

impl EmptyState {
    pub fn show(self, ui: &mut Ui, enabled: bool) -> bool {
        let (title, body, icon, action) = match self {
            Self::Comments => (
                "docker.comments",
                "comments.empty",
                "comments.pin",
                "comments.pin",
            ),
            Self::Assets => (
                "docker.export",
                "export_docker.empty",
                "export_docker.add_current_page",
                "export_docker.add_current_page",
            ),
            Self::Presets => (
                "docker.presets",
                "preset.empty",
                "preset.import",
                "preset.import",
            ),
            Self::Bookmarks => (
                "dialog.places_bookmarks",
                "conn.bookmark_empty",
                "dialog.add_bookmark",
                "conn.bookmark_save",
            ),
            Self::MenuSearch => (
                "options.context_menu",
                "options.context_menu_no_results",
                "dialog.remove_all_tabs",
                "docker.clear",
            ),
        };
        panel_style::panel_card()
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.vertical_centered(|ui| {
                    let (rect, _) = ui.allocate_exact_size(Vec2::splat(32.), egui::Sense::hover());
                    let ink = theme::link_color();
                    ui.painter()
                        .circle_filled(rect.center(), 16., ink.gamma_multiply(0.12));
                    btn_icons::draw(ui.painter(), rect.shrink(6.), icon, ink);
                    panel_style::section_title(ui, &tr(title));
                    panel_style::muted_hint(ui, &tr(body));
                    let caption = tr(action);
                    ui.add_enabled(enabled, btn_icons::Ib::with_text(icon, &*caption))
                        .rich_tip_always(&caption)
                        .clicked()
                })
                .inner
            })
            .inner
    }
}

#[test]
fn empty_panels_wrap_with_actions() {
    use EmptyState::*;
    let ctx = theme::ui_context();
    crate::app::App::setup_context(&ctx);
    for width in [180., 340.] {
        for (state, key) in [
            (Comments, "comments.empty"),
            (Assets, "export_docker.empty"),
            (Presets, "preset.empty"),
            (Bookmarks, "conn.bookmark_empty"),
            (MenuSearch, "options.context_menu_no_results"),
        ] {
            let mut out = ctx.run_ui(Default::default(), |ui| {
                ui.set_width(width);
                assert!(!state.show(ui, true));
                assert!(ui.min_rect().width() <= width + 1., "{key}");
            });
            out.textures_delta.clear();
            assert!(
                out.shapes
                    .iter()
                    .any(|s| matches!(&s.shape, egui::Shape::Text(t)
                if t.galley.text() == tr(key) && !t.galley.elided)),
                "{key}"
            );
        }
    }
}
