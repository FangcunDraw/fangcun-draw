//! An inline, bounded session drawer below the instruction controls.
//! Opening an entry only reveals summaries. Live previews stay untouched.
use super::{hint, App, RichTip, Tokens, Ui};
use crate::assistant::history_drawer::{
    HistoryDrawer, SearchQuery, SessionRow, MAX_QUERY_CHARS, MAX_SESSIONS,
};
use crate::assistant::sessions::{Pending, State, Store};
use crate::i18n::{tr, trf};
use crate::ui::btn_icons::{self, Ib};
use egui::{Id, Key, Modifiers, Rect, Sense};
use jiff::{civil::Date, tz::TimeZone, Timestamp};

#[path = "session_export.rs"]
mod export;

fn search_id() -> Id {
    Id::new("assistant_session_search")
}

fn row_id(id: &str) -> Id {
    Id::new(("assistant_session", id))
}

fn pin_key(pinned: bool) -> &'static str {
    if pinned {
        "sessions.unpin"
    } else {
        "sessions.pin"
    }
}

fn day(row: &SessionRow, tz: &TimeZone, today: Date) -> &'static str {
    if row.pinned {
        return "sessions.pinned";
    }
    let date = i64::try_from(row.updated_at_ms)
        .ok()
        .and_then(|v| Timestamp::from_millisecond(v).ok())
        .map(|ts| ts.to_zoned(tz.clone()).date());
    if date == Some(today) {
        "sessions.today"
    } else if date.is_some() && date == today.yesterday().ok() {
        "sessions.yesterday"
    } else {
        "sessions.earlier"
    }
}

pub(super) fn show(app: &mut App, ui: &mut Ui) {
    let state = &mut app.assistant_panel.sessions;
    let store = &mut app.settings.assistant_sessions;
    ui.add_space(6.);
    let toggle = ui
        .add(Ib::selectable_text(
            state.open,
            "preset.category_all",
            tr("sessions.title"),
        ))
        .rich_tip(tr("sessions.toggle"));
    let opening = toggle.clicked() && !state.open;
    if toggle.clicked() {
        state.open = opening;
        state.cancel();
    }
    hint(
        ui,
        &tr(if store.paused {
            "sessions.paused"
        } else {
            "sessions.local"
        }),
    );
    if !store.paused && store.entries.len() >= MAX_SESSIONS {
        hint(ui, &tr("sessions.full"));
    }
    if !state.open {
        return;
    }
    let tz = crate::time_tracker::local_zone();
    let today = Timestamp::now().to_zoned(tz.clone()).date();
    let mut request = None;
    if contents(ui, state, store, opening, &tz, today, &mut request) {
        app.settings.save();
    }
    if let Some((id, format)) = request {
        export::save(app, id, format);
    }
}

fn contents(
    ui: &mut Ui,
    state: &mut State,
    store: &mut Store,
    opening: bool,
    tz: &TimeZone,
    today: Date,
    request: &mut Option<(u64, export::Format)>,
) -> bool {
    let mut changed = false;
    let query_id = search_id();
    if opening {
        ui.memory_mut(|m| m.request_focus(query_id));
    }
    let model = store.model();
    if state.pending.is_some() {
        return confirm(ui, state, store, &model);
    }
    let search = ui
        .add(
            egui::TextEdit::singleline(&mut state.query)
                .id(query_id)
                .char_limit(MAX_QUERY_CHARS)
                .desired_width(f32::INFINITY)
                .hint_text(tr("sessions.search")),
        )
        .rich_tip(tr("sessions.search_tip"));
    if search.changed() {
        state.expanded = None;
    }
    let query = SearchQuery::new(state.query.trim()).unwrap_or_default();
    let rows = model.search(&query);
    navigate(ui, &rows);
    egui::ScrollArea::vertical()
        .id_salt("assistant_session_rows")
        .max_height(230.)
        .min_scrolled_height(0.)
        .auto_shrink([false, true])
        .show(ui, |ui| {
            if rows.is_empty() {
                hint(
                    ui,
                    &tr(if model.is_empty() {
                        "sessions.empty"
                    } else {
                        "sessions.no_results"
                    }),
                );
            }
            let mut previous = None;
            for row in &rows {
                let key = day(row, tz, today);
                if previous != Some(key) {
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(tr(key))
                                .font(crate::theme::bold(12.))
                                .color(Tokens::text_dim()),
                        )
                        .truncate(),
                    );
                    previous = Some(key);
                }
                draw_row(ui, row, state, store, &model, tz, request);
            }
        });
    let mut record = !store.paused;
    if ui
        .checkbox(&mut record, tr("sessions.record"))
        .rich_tip(tr("sessions.record_tip"))
        .changed()
    {
        store.paused = !record;
        state.pause();
        changed = true;
    }
    if !store.entries.is_empty()
        && ui
            .add(Ib::with_text("dialog.remove_all_tabs", tr("sessions.clear")).small())
            .rich_tip(tr("sessions.clear_tip"))
            .clicked()
    {
        state.pending = Some(Pending::Clear);
    }
    changed
}

fn navigate(ui: &Ui, rows: &[SessionRow]) {
    let Some(focus) = ui.memory(|m| m.focused()) else {
        return;
    };
    let from = rows.iter().position(|r| row_id(&r.id) == focus);
    if focus != search_id() && from.is_none() {
        return;
    }
    let key = ui.input_mut(|input| {
        if input
            .events
            .iter()
            .any(|e| matches!(e, egui::Event::Ime(_)))
        {
            return None;
        }
        [Key::ArrowDown, Key::ArrowUp]
            .into_iter()
            .find(|key| input.consume_key(Modifiers::NONE, *key))
    });
    let index = match key {
        Some(Key::ArrowDown) => Some(from.map_or(0, |i| (i + 1).min(rows.len().saturating_sub(1)))),
        Some(Key::ArrowUp) => from.and_then(|i| i.checked_sub(1)),
        _ => return,
    };
    let target = index
        .and_then(|i| rows.get(i))
        .map_or(search_id(), |r| row_id(&r.id));
    ui.memory_mut(|m| {
        m.move_focus(egui::FocusDirection::None);
        m.request_focus(target);
    });
}

fn action(ui: &mut Ui, rect: Rect, id: Id, icon: &str, label: &str, active: bool) -> bool {
    let text = tr(label);
    let response = ui.interact(rect, id, Sense::click()).rich_tip(&text);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, &text));
    let hot = response.hovered() || response.has_focus();
    if hot {
        ui.painter().rect_filled(rect, 5., Tokens::tool_hover());
    }
    let ink = if hot || active {
        Tokens::accent()
    } else {
        Tokens::text_dim()
    };
    btn_icons::draw(ui.painter(), rect.shrink(4.), icon, ink);
    response.clicked()
}

fn draw_row(
    ui: &mut Ui,
    row: &SessionRow,
    state: &mut State,
    store: &Store,
    model: &HistoryDrawer,
    tz: &TimeZone,
    request: &mut Option<(u64, export::Format)>,
) {
    let Ok(id) = row.id.parse::<u64>() else {
        return;
    };
    let root = row_id(&row.id);
    let expanded = state.expanded == Some(id);
    let (_, rect) = ui.allocate_space(egui::vec2(ui.available_width(), 43.));
    let left = Rect::from_min_max(rect.min, rect.max - egui::vec2(48., 0.));
    let response = ui.interact(left, root, Sense::click()).rich_tip(format!(
        "{}\n{}",
        row.title,
        tr("sessions.details")
    ));
    response.widget_info(|| {
        egui::WidgetInfo::selected(
            egui::WidgetType::SelectableLabel,
            true,
            expanded,
            &row.title,
        )
    });
    if response.gained_focus() {
        response.scroll_to_me(None);
    }
    let hot = response.hovered() || response.has_focus() || expanded;
    let painter = ui.painter().with_clip_rect(left.intersect(ui.clip_rect()));
    painter.rect_filled(
        left,
        5.,
        if hot {
            Tokens::tool_hover()
        } else {
            Tokens::control_fill()
        },
    );
    let mut title = egui::text::LayoutJob::simple_singleline(
        row.title.clone(),
        crate::theme::bold(12.),
        Tokens::text(),
    );
    title.wrap = egui::text::TextWrapping::truncate_at_width((left.width() - 10.).max(0.));
    painter.galley(
        left.min + egui::vec2(5., 4.),
        painter.layout_job(title),
        Tokens::text(),
    );
    let when = crate::time_tracker::date_time((row.updated_at_ms / 1000) as i64, tz);
    let stamp = if left.width() < 108. {
        when.get(5..).unwrap_or(&when)
    } else {
        &when
    };
    painter.text(
        left.left_bottom() + egui::vec2(5., -4.),
        egui::Align2::LEFT_BOTTOM,
        stamp,
        egui::FontId::proportional(10.5),
        Tokens::text_dim(),
    );
    if response.clicked() {
        state.expanded = if expanded { None } else { Some(id) };
    }
    // Reserve the hit areas even without a pointer, for Tab and touch.
    let pin = Rect::from_min_size(
        left.right_center() - egui::vec2(0., 12.),
        egui::Vec2::splat(24.),
    );
    if action(
        ui,
        pin,
        root.with("pin"),
        "comments.pin",
        pin_key(row.pinned),
        row.pinned,
    ) {
        state.pending = Some(Pending::Pin(id, !row.pinned));
    }
    if action(
        ui,
        pin.translate(egui::vec2(24., 0.)),
        root.with("delete"),
        "shelf.delete_folder",
        "sessions.delete",
        false,
    ) {
        let mut check = model.clone();
        if let Ok(token) = check.request_delete(&row.id) {
            state.pending = Some(Pending::Delete(check, token));
        }
    }
    if state.expanded == Some(id) {
        if let Some(item) = store.entries.iter().find(|item| item.id == id) {
            for (i, kind) in item.turns.iter().enumerate() {
                hint(ui, &format!("{}. {}", i + 1, kind.label()));
            }
            if let Some(format) = export::buttons(ui) {
                *request = Some((id, format));
            }
        }
    }
}

fn confirm(ui: &mut Ui, state: &mut State, store: &mut Store, model: &HistoryDrawer) -> bool {
    let (key, row) = match &state.pending {
        Some(Pending::Pin(id, pin)) => (pin_key(!pin), model.get(&id.to_string())),
        Some(Pending::Delete(_, token)) => ("sessions.delete", model.get(token.id())),
        Some(Pending::Clear) => ("sessions.clear", None),
        None => return false,
    };
    ui.add(egui::Label::new(trf("sessions.confirm", &[("action", &tr(key))])).wrap());
    if let Some(row) = row {
        ui.add(egui::Label::new(&row.title).truncate())
            .rich_tip(&row.title);
    } else {
        hint(ui, &tr("sessions.clear_tip"));
    }
    let mut save = false;
    ui.horizontal_wrapped(|ui| {
        if ui
            .add(Ib::new("dialog.cancel"))
            .rich_tip(tr("dialog.cancel"))
            .clicked()
        {
            state.cancel();
        }
        if ui.add(Ib::new("dialog.yes")).rich_tip(tr(key)).clicked() {
            state.confirm(store);
            save = true;
        }
    });
    save
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::assistant::panel_input::SubmitOutcome;
    use crate::assistant::sessions::{submit, Session, Summary};
    use crate::settings::Settings;
    use egui::{Event, Pos2};

    fn fixture() -> App {
        let mut app = App::headless();
        app.assistant_panel.sessions.open = true;
        let now = Timestamp::now().as_millisecond() as u64;
        for (id, age, summary) in [
            (1, 4, Summary::Font),
            (2, 0, Summary::Up),
            (3, 1, Summary::Right),
            (4, 3, Summary::Sequence),
        ] {
            app.settings.assistant_sessions.entries.push(Session {
                id,
                updated_ms: now - age * 86_400_000,
                pinned: id == 1,
                turns: vec![summary],
            });
        }
        app
    }

    fn frame(ctx: &egui::Context, app: &mut App, width: f32, events: Vec<Event>) {
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(width, 520.))),
                events,
                ..Default::default()
            },
            |ui| {
                show(app, ui);
                assert!(
                    ui.min_rect().right() <= width + 1.,
                    "{width}: {:?}",
                    ui.min_rect()
                );
            },
        );
        out.textures_delta.clear();
    }

    fn key(key: Key) -> Event {
        Event::Key {
            key,
            pressed: true,
            physical_key: None,
            repeat: false,
            modifiers: Modifiers::NONE,
        }
    }

    fn click(ctx: &egui::Context, app: &mut App, id: Id) {
        frame(ctx, app, 300., vec![]);
        let pos = ctx
            .read_response(id)
            .expect("visible control")
            .rect
            .center();
        for pressed in [true, false] {
            frame(
                ctx,
                app,
                300.,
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
    }

    #[test]
    fn ui_pr395_shots() {
        let ctx = crate::theme::ui_context();
        let mut app = fixture();
        let mut long = fixture();
        long.settings.assistant_sessions.entries[1].turns = vec![Summary::Right; 32];
        let rows = long.settings.assistant_sessions.model().rows();
        assert_eq!(rows[0].id, "1");
        assert_eq!(
            rows[1].title.chars().count(),
            crate::assistant::history_drawer::MAX_TITLE_CHARS
        );
        for width in [180., 240., 320., 340.] {
            frame(&ctx, &mut long, width, vec![]);
            let row = row_id("2");
            let title = ctx.read_response(row).unwrap().rect;
            let pin = ctx.read_response(row.with("pin")).unwrap().rect;
            let trash = ctx.read_response(row.with("delete")).unwrap().rect;
            assert!(title.right() <= pin.left() && pin.right() <= trash.left());
            assert!(trash.right() <= width + 1.);
        }
        frame(&ctx, &mut app, 300., vec![]);
        ctx.memory_mut(|m| m.request_focus(search_id()));
        frame(
            &ctx,
            &mut app,
            300.,
            vec![Event::Text(tr("assistant.font_choice"))],
        );
        assert_eq!(
            app.assistant_panel.sessions.query,
            tr("assistant.font_choice")
        );
        let filtered = app
            .settings
            .assistant_sessions
            .model()
            .search(&SearchQuery::new(&app.assistant_panel.sessions.query).unwrap());
        assert_eq!(filtered.len(), 1);
        frame(&ctx, &mut app, 300., vec![key(Key::ArrowDown)]);
        assert!(ctx.memory(|m| m.has_focus(row_id("1"))));
        frame(&ctx, &mut app, 300., vec![key(Key::Enter)]);
        assert_eq!(app.assistant_panel.sessions.expanded, Some(1));
        frame(&ctx, &mut app, 300., vec![key(Key::ArrowUp)]);
        assert!(ctx.memory(|m| m.has_focus(search_id())));
        app.assistant_panel.sessions.query.clear();
        app.assistant_panel.sessions.expanded = None;
        click(&ctx, &mut app, row_id("1").with("pin"));
        assert!(app.settings.assistant_sessions.entries[0].pinned);
        app.assistant_panel
            .sessions
            .confirm(&mut app.settings.assistant_sessions);
        assert!(!app.settings.assistant_sessions.entries[0].pinned);
        click(&ctx, &mut app, row_id("2").with("delete"));
        app.assistant_panel.sessions.cancel();
        assert_eq!(app.settings.assistant_sessions.entries.len(), 4);
        click(&ctx, &mut app, row_id("2").with("delete"));
        app.assistant_panel
            .sessions
            .confirm(&mut app.settings.assistant_sessions);
        let roundtrip: Settings =
            serde_json::from_str(&serde_json::to_string(&app.settings).unwrap()).unwrap();
        assert_eq!(roundtrip.assistant_sessions.entries.len(), 3);
        assert!(!roundtrip
            .assistant_sessions
            .entries
            .iter()
            .any(|s| s.id == 2 || s.pinned));
        assert_eq!(
            roundtrip.reset_keeping_history().assistant_sessions,
            roundtrip.assistant_sessions
        );
        if std::env::var_os("FANGCUN_SHOTS").is_some() {
            let mut example = fixture();
            crate::batch_shot::render("395", 308., 396., |ui| show(&mut example, ui));
        }
    }

    #[test]
    fn local_sessions_only_store_action_kinds_and_never_reapply_a_preview() {
        let mut app = App::headless();
        app.add_page_frame();
        let before = app.engine.revision();
        app.assistant_panel.input = "上移 3 毫米".into();
        assert!(matches!(submit(&mut app), SubmitOutcome::Previewed { .. }));
        app.assistant_panel.input = "再往上 2 毫米".into();
        assert!(matches!(
            submit(&mut app),
            SubmitOutcome::Previewed { merged: true, .. }
        ));
        let store = &app.settings.assistant_sessions;
        assert_eq!(store.entries.len(), 1);
        assert_eq!(store.entries[0].turns, [Summary::Up, Summary::Up]);
        app.assistant_panel.input = "fictional private note".into();
        let _ = submit(&mut app);
        let json = serde_json::to_string(&app.settings.assistant_sessions).unwrap();
        assert!(!json.contains("private") && !json.contains("毫米"));
        let preview = app.assistant_sequence.as_ref().unwrap().len();
        app.assistant_panel.sessions.open = true;
        let ctx = crate::theme::ui_context();
        let id = app.settings.assistant_sessions.entries[0].id;
        click(&ctx, &mut app, row_id(&id.to_string()));
        assert_eq!(app.assistant_panel.sessions.expanded, Some(id));
        assert_eq!(app.engine.revision(), before);
        assert_eq!(app.assistant_sequence.as_ref().unwrap().len(), preview);
        assert_eq!(app.assistant_panel.input, "fictional private note");
        app.settings.assistant_sessions.paused = true;
        let original = app.settings.assistant_sessions.clone();
        let _ = submit(&mut app);
        assert_eq!(app.settings.assistant_sessions, original);
    }

    #[test]
    fn summaries_use_local_dates_and_do_not_drop_other_entries_on_bad_input() {
        let tz = TimeZone::fixed(jiff::tz::offset(8));
        let now: Timestamp = "2026-04-20T16:01:00Z".parse().unwrap();
        let today = now.to_zoned(tz.clone()).date();
        for (mins, group) in [
            (0, "sessions.today"),
            (2, "sessions.yesterday"),
            (1442, "sessions.earlier"),
        ] {
            let when = now.as_millisecond() as u64 - mins * 60_000;
            let item = SessionRow::new("id", "title", when, false, 1).unwrap();
            assert_eq!(day(&item, &tz, today), group);
        }
        let settings: Settings = serde_json::from_str(r#"{"language":"fr","assistant_sessions":{"entries":[null,{"id":3,"updated_ms":4,"pinned":true,"turns":["up"]},false]}}"#).unwrap();
        assert_eq!(settings.language, "fr");
        assert_eq!(settings.assistant_sessions.entries.len(), 1);
        assert!(settings.assistant_sessions.entries[0].pinned);
    }
}
