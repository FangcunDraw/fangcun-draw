//! Read-only shortcut reference for the Hints panel.
use super::{command_items, tr, App, Ui};
use crate::{shortcuts, ui::panel_style};
use std::{
    collections::{BTreeSet, HashMap},
    sync::Arc,
};

type Table = Vec<(String, String)>;
struct Overview {
    tables: [Table; 4],
    language: String,
    plugin_revision: Arc<()>,
    rows: Vec<Row>,
}
impl Overview {
    fn is_current(&self, app: &App) -> bool {
        Arc::ptr_eq(&self.plugin_revision, &app.shortcut_editor.plugin_revision)
            && self.language == crate::i18n::shown_language()
            && self.tables.each_ref() == tables(app)
    }
}
struct Row {
    group: String,
    name: String,
    key: String,
    search: String,
    conflict: bool,
}
fn tables(app: &App) -> [&Table; 4] {
    let s = &app.settings;
    [
        &s.shortcuts,
        &s.node_shortcuts,
        &s.text_shortcuts,
        &s.effect_shortcuts,
    ]
}
fn build(app: &App) -> Overview {
    let mut rows: Vec<Row> = Vec::new();
    let mut seen = BTreeSet::new();
    let mut owners = HashMap::new();
    let tables = tables(app);
    let contexts = [
        "options.shortcut_table_main",
        "options.shortcut_table_node",
        "options.shortcut_table_text",
        "options.shortcut_table_effects",
    ];
    for item in command_items(app, None, "") {
        for (scope, (table, context)) in tables.iter().zip(contexts).enumerate() {
            let default = (scope == 0).then_some(item.built_in.as_str());
            for raw in shortcuts::keys_for(table, &item.id, default) {
                let key = shortcuts::shown(raw.clone());
                let normalized = shortcuts::parse(&raw)
                    .map(|(m, k)| shortcuts::format(m, k))
                    .unwrap_or(raw);
                if !seen.insert((scope, item.id.clone(), normalized.clone())) {
                    continue;
                }
                let group = if scope == 0 {
                    item.place
                        .split(" > ")
                        .next()
                        .unwrap_or_default()
                        .to_owned()
                } else {
                    tr(context)
                };
                let previous: Option<usize> = owners.insert((scope, normalized), rows.len());
                if let Some(row) = previous.and_then(|i| rows.get_mut(i)) {
                    row.conflict = true;
                }
                rows.push(Row {
                    search: format!("{group} {} {key}", item.name).to_lowercase(),
                    group,
                    name: item.name.clone(),
                    key,
                    conflict: previous.is_some(),
                });
            }
        }
    }
    rows.sort_by(|a, b| (&a.group, &a.name).cmp(&(&b.group, &b.name)));
    Overview {
        tables: tables.map(Clone::clone),
        language: crate::i18n::shown_language(),
        plugin_revision: app.shortcut_editor.plugin_revision.clone(),
        rows,
    }
}
pub(in crate::ui) fn show(app: &mut App, ui: &mut Ui) {
    let id = ui.make_persistent_id("hint-shortcuts");
    let mut query = ui.data(|d| d.get_temp::<String>(id)).unwrap_or_default();
    panel_style::section_title(ui, &tr("hint.keys"));
    if ui
        .add(
            egui::TextEdit::singleline(&mut query)
                .desired_width(ui.available_width())
                .hint_text(tr("options.find_command")),
        )
        .changed()
    {
        ui.data_mut(|d| d.insert_temp(id, query.clone()));
    }
    let cached = ui.data(|d| d.get_temp::<Arc<Overview>>(id));
    let list = cached
        .filter(|c| c.is_current(app))
        .unwrap_or_else(|| {
            if app.shortcut_editor.entries.is_empty() {
                app.shortcut_editor.entries = crate::ui::menus::commands(app, ui.ctx());
            }
            let data = Arc::new(build(app));
            ui.data_mut(|d| d.insert_temp(id, data.clone()));
            data
        });
    let filter = query.trim().to_lowercase();
    let mut last = None;
    for row in list.rows.iter().filter(|r| r.search.contains(&filter)) {
        if last != Some(&row.group) {
            ui.separator();
            ui.strong(&row.group);
            last = Some(&row.group);
        }
        ui.horizontal_wrapped(|ui| {
            ui.label(&row.name);
            ui.monospace(&row.key);
            if row.conflict {
                ui.colored_label(ui.visuals().warn_fg_color, tr("hint.keys_conflict"));
            }
        });
    }
    if last.is_none() {
        panel_style::muted_hint(ui, &tr("hint.keys_empty"));
    }
}

#[test]
fn shortcut_overview_expires_on_plugin_change_or_editor_replacement() {
    crate::i18n::with_thread_language("en", || {
        let mut app = App::headless();
        let key = crate::plugins::command_key("Guides", "Guide preview");
        app.settings.shortcuts = vec![(key.clone(), "Ctrl+F8".into())];
        app.shortcut_editor.entries.push(crate::ui::menus::invoke::Entry {
            key,
            shortcut: String::new(),
            path: vec!["menu.tools".into(), "menu.tools.plugins".into()],
        });
        let original = build(&app);
        assert!(original.is_current(&app));
        assert!(original.rows.iter().any(|r| r.name == "Guide preview"));
        app.shortcut_editor.plugin_commands_changed();
        assert!(!original.is_current(&app));
        let refreshed = build(&app);
        assert!(refreshed.is_current(&app));
        assert!(!refreshed.rows.iter().any(|r| r.name == "Guide preview"));
        app.shortcut_editor = Default::default();
        assert!(!original.is_current(&app));
        assert!(!refreshed.is_current(&app));
    });
}

#[test]
fn shortcut_overview() {
    let mut app = App::headless();
    let a = crate::tools::Tool::Rectangle.id().to_owned();
    let b = crate::tools::Tool::Ellipse.id().to_owned();
    app.settings.shortcuts = vec![(a.clone(), "Ctrl+F8".into()), (b.clone(), "cmd+F8".into())];
    app.settings.text_shortcuts = vec![(a, "Ctrl+F8".into())];
    let list = build(&app);
    let hits: Vec<_> = list
        .rows
        .iter()
        .filter(|r| r.search.contains("f8"))
        .collect();
    assert_eq!(hits.iter().filter(|r| r.conflict).count(), 2);
    assert!(hits
        .iter()
        .any(|r| r.group == tr("options.shortcut_table_text") && !r.conflict));
    app.settings.shortcuts.retain(|(id, _)| id != &b);
    assert!(!build(&app).rows.iter().any(|r| r.conflict));
    for width in [180., 340.] {
        let ctx = crate::theme::ui_context();
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(width, 480.),
                )),
                ..Default::default()
            },
            |ui| {
                show(&mut app, ui);
                assert!(ui.min_rect().width() <= width + 1.);
            },
        );
        out.textures_delta.clear();
        assert!(!out.shapes.is_empty());
    }
    crate::batch_shot::render("498", 320., 560., |ui| show(&mut app, ui));
}
