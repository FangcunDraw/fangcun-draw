use super::{tr, trf, App, Rect, RichTip, Sense, Tokens, Ui, Vec2};
use crate::ui::icons;

pub(super) fn show(app: &mut App, ui: &mut Ui, space: Rect) -> f32 {
    if space.width() < 24.0 {
        return 0.0;
    }
    let dirty = app.engine.is_dirty();
    let mut details = vec![tr("toolbar.save")];
    let mut compact = Vec::new();
    if dirty {
        details.push(tr("save_state.changed"));
    }
    if let Some(clock) = &app.saved_clock {
        details.push(trf("save_state.last", &[("time", clock.as_str())]));
        compact.push(clock.clone());
    }
    let countdown = dirty
        .then(|| app.backup_in(web_time::Instant::now()))
        .flatten();
    if let Some(seconds) = countdown {
        let time = format!("{}:{:02}", seconds / 60, seconds % 60);
        details.push(trf("save_state.backup", &[("time", &time)]));
        compact.push(format!("↻ {time}"));
    }
    let painter = ui.painter_at(space);
    let ink = Tokens::text();
    let label = painter.layout_no_wrap(compact.join("  "), egui::FontId::proportional(12.0), ink);
    let extra = label.size().x.ceil();
    let wide = extra > 0.0 && space.width() >= extra + 80.0;
    let width = if wide { 28.0 + extra } else { 24.0 };
    let rect = Rect::from_min_size(space.min, Vec2::new(width, space.height()));
    let response = ui.interact(rect, egui::Id::new("status_save"), Sense::click());
    let tip = details.join("\n");
    response.widget_info(|| {
        egui::WidgetInfo::labeled(
            egui::WidgetType::Button,
            response.enabled(),
            tr("toolbar.save"),
        )
    });
    if response.hovered() || response.has_focus() {
        // Refresh on interaction without keeping an idle drawing awake.
        if countdown.is_some() && response.hovered() {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_secs(1));
        }
        painter.rect_filled(rect.shrink(1.0), 3.0, Tokens::border());
    }
    let center = egui::pos2(rect.left() + 10.0, rect.center().y);
    icons::draw_action(
        &painter,
        Rect::from_center_size(center, Vec2::splat(16.0)),
        icons::Action::Save,
        ink,
    );
    if dirty {
        painter.circle_filled(center + Vec2::new(10.0, -8.0), 3.0, ink);
    }
    if wide {
        painter.galley(
            egui::pos2(rect.left() + 25.0, center.y - label.size().y / 2.0),
            label,
            ink,
        );
    }
    if response.rich_tip(tip).clicked() && app.saving.is_none() {
        app.save_showing_progress(false);
    }
    width
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn save_state_tracks_edits_and_backup_interval() {
        let mut app = App::headless();
        app.open_document(Default::default(), None);
        let now = web_time::Instant::now();
        app.settings.backup.auto = true;
        app.settings.backup.minutes = 2;
        app.last_auto_backup = Some(now);
        if !crate::files::WEB {
            assert_eq!(
                app.backup_in(now + std::time::Duration::from_secs(61)),
                Some(59)
            );
        }
        app.settings.backup.auto = false;
        assert_eq!(app.backup_in(now), None);
        app.engine.mark_unsaved();
        assert!(app.engine.is_dirty());
        app.record_document_save();
        assert!(!app.engine.is_dirty());
        assert_eq!(app.saved_clock.as_deref().map(str::len), Some(5));
        let clock = app.saved_clock.clone();
        app.engine.mark_unsaved();
        assert_eq!(app.saved_clock, clock);
        let first = app.active_doc;
        app.open_document(Default::default(), None);
        assert!(app.saved_clock.is_none());
        app.switch_document(first);
        assert_eq!(app.saved_clock, clock);
    }

    #[test]
    fn save_control_stays_inside_its_reserved_space() {
        let mut app = App::headless();
        app.record_document_save();
        app.engine.mark_unsaved();
        let ctx = crate::theme::ui_context();
        for width in [24.0, 180.0, 340.0] {
            let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
                let rect = Rect::from_min_size(ui.min_rect().min, Vec2::new(width, 40.0));
                let used = show(&mut app, ui, rect);
                assert!(used >= 24.0 && used <= width);
            });
            out.textures_delta.clear();
            let response = ctx
                .read_response(egui::Id::new("status_save"))
                .expect("save button");
            assert!(response.rect.width() <= width);
        }
    }

    #[test]
    fn clicking_the_status_button_uses_the_normal_save_flow() {
        let ctx = crate::theme::ui_context();
        let mut app = App::headless();
        app.open_document(Default::default(), None);
        app.show_welcome = false;
        // Stop at the version prompt without opening a file picker or writing a file.
        app.cdr_unsaved_version = Some(7);
        app.engine.mark_unsaved();
        let mut frame = |events| {
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(
                        egui::Pos2::ZERO,
                        Vec2::new(340.0, 60.0),
                    )),
                    events,
                    ..Default::default()
                },
                |ui| super::super::status_bar(&mut app, ui),
            );
            out.textures_delta.clear();
        };
        frame(vec![]);
        let pos = ctx
            .read_response(egui::Id::new("status_save"))
            .unwrap()
            .rect
            .center();
        for pressed in [true, false] {
            frame(vec![
                egui::Event::PointerMoved(pos),
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                },
            ]);
        }
        assert!(matches!(
            app.dialog,
            crate::ui::dialogs::Dialog::OldCdrVersion { version: 7 }
        ));
        assert!(app.engine.is_dirty());
        assert!(app.saved_clock.is_none());
    }
}
