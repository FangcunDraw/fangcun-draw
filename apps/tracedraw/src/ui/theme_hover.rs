//! A hovered card overrides only the display. Never serialize hover.
use crate::theme::Theme;
use crate::ui::dialogs::{Dialog, OptionsPage};
use egui::{Context, Id, Rect};

type Preview = (Theme, Rect);

fn key() -> Id {
    Id::new("appearance_theme_hover")
}

pub(super) fn update(ctx: &Context, hovered: Option<Preview>) {
    let previous = ctx.data(|d| d.get_temp::<Preview>(key()));
    if previous != hovered {
        ctx.data_mut(|d| {
            d.remove::<Preview>(key());
            if let Some(card) = hovered {
                d.insert_temp(key(), card);
            }
        });
        ctx.request_repaint();
    }
}

pub(in crate::ui) fn display(ctx: &Context, app: &super::App) -> String {
    let saved = crate::settings::effective_theme(&app.settings);
    let Some((theme, rect)) = ctx.data(|d| d.get_temp::<Preview>(key())) else {
        return saved;
    };
    if !matches!(app.dialog, Dialog::Options)
        || !matches!(app.options_page, OptionsPage::Appearance)
        || super::cards::active(ctx)
        || !ctx
            .pointer_hover_pos()
            .is_some_and(|pos| rect.contains(pos))
        || !ctx.input(|i| i.focused)
    {
        update(ctx, None);
        return saved;
    }
    if app.settings.follow_high_contrast && crate::system_prefs::get().high_contrast.is_some() {
        return saved;
    }
    theme.id().to_owned()
}

#[test]
fn hovering_a_card_changes_only_the_display_until_exit() {
    use egui::{Event, RawInput};
    let ctx = crate::theme::ui_context();
    let mut app = super::App::headless();
    app.dialog = Dialog::Options;
    app.options_page = OptionsPage::Appearance;
    app.settings.theme = Theme::Light.id().into();
    app.settings.follow_high_contrast = false;
    let draw = |app: &mut super::App, events| {
        let mut out = ctx.run_ui(
            RawInput {
                events,
                focused: true,
                ..Default::default()
            },
            |ui| {
                super::theme_cards(ui, Theme::Light, &mut app.settings.theme);
            },
        );
        out.textures_delta.clear();
    };
    draw(&mut app, vec![]);
    let id = Id::new(("options_dialog_test_control", Theme::Dark.id()));
    let (rect, _): (Rect, Rect) = ctx.data(|d| d.get_temp(id)).unwrap();
    let hover = Event::PointerMoved(rect.center());
    draw(&mut app, vec![hover.clone()]);
    assert_eq!(display(&ctx, &app), Theme::Dark.id());
    assert_eq!(app.settings.theme, Theme::Light.id());
    draw(&mut app, vec![Event::PointerGone]);
    assert_eq!(display(&ctx, &app), Theme::Light.id());
    draw(&mut app, vec![hover]);
    app.dialog = Dialog::None;
    assert_eq!(display(&ctx, &app), Theme::Light.id());
    assert!(ctx.data(|d| d.get_temp::<Preview>(key())).is_none());
}

#[test]
fn quick_settings_end_the_preview_even_if_the_pointer_does_not_move() {
    use super::cards;
    let ctx = crate::theme::ui_context();
    super::App::setup_context(&ctx);
    let mut app = super::App::headless();
    app.dialog = Dialog::Options;
    app.options_page = OptionsPage::Appearance;
    app.settings.theme = Theme::Light.id().into();
    app.settings.follow_high_contrast = false;
    let rect = Rect::from_min_size(egui::pos2(30., 80.), egui::vec2(200., 38.));
    let input = egui::RawInput {
        screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(320., 520.))),
        events: vec![egui::Event::PointerMoved(rect.center())],
        focused: true,
        ..Default::default()
    };
    let mut out = ctx.run_ui(input, |ui| {
        update(&ctx, Some((Theme::Dark, rect)));
        assert_eq!(display(&ctx, &app), Theme::Dark.id());
        assert_eq!(cards::show(&mut app, ui), (false, false));
        assert!(cards::active(&ctx));
        assert_eq!(display(&ctx, &app), Theme::Light.id());
        cards::close(&ctx);
        assert_eq!(display(&ctx, &app), Theme::Light.id());
        assert_eq!(app.settings.theme, Theme::Light.id());
    });
    out.textures_delta.clear();
}
