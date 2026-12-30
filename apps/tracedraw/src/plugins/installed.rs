//! Installed JavaScript plugins share the settings list used by both menus.
//! Reading a card never loads a file, evaluates source or grants permissions.

use super::{catalog, App, Plugin};
use crate::assistant::plugin_manifest::Permission;
use crate::i18n::{tr, trf};
use crate::plugin_manager::{
    PluginManager, PluginRow, MAX_NAME_CHARS, MAX_PLUGINS, MAX_VERSION_CHARS,
};
use crate::theme::Tokens;
use crate::ui::btn_icons::{self, Ib};
use crate::ui::tips::{self, RichTip};
use egui::{Id, RichText, Ui};

pub(super) enum Action {
    Toggle(String, bool),
    Remove(String),
    Edit(String),
    Reload(String, std::path::PathBuf),
}

fn error_id() -> Id {
    Id::new("plugin_manager_toggle_error")
}

impl Action {
    pub(super) fn apply(self, app: &mut App, ctx: &egui::Context, close: &mut bool) {
        ctx.data_mut(|d| d.remove::<String>(error_id()));
        let changed = match self {
            Self::Toggle(name, on) => app.set_plugin_enabled(&name, on),
            Self::Remove(name) => app.remove_plugin(&name),
            Self::Edit(source) => {
                app.edit_plugin(&source);
                *close = true;
                return;
            }
            Self::Reload(name, path) => match crate::files::read_to_string(&path) {
                Ok(source) => app.install_plugin_source(&source, Some(path), Some(&name)),
                Err(err) => {
                    app.status = trf("status.could_not_read", &[("p", &name), ("e", &err.to_string())]);
                    false
                }
            },
        };
        if !changed {
            ctx.data_mut(|d| d.insert_temp(error_id(), app.status.clone()));
        }
    }
}

// These are host capabilities, not a manifest inferred from the name or
// source. Command and layer callbacks have the script host's file methods;
// click callbacks get coordinates and a temporary document, with no file I/O.
fn capabilities(plugin: &Plugin) -> Vec<Permission> {
    let mut permissions = Vec::new();
    if !plugin.canvas_tools.is_empty() {
        permissions.push(Permission::LocalRead);
    }
    if !plugin.commands.is_empty() || !plugin.layer_commands.is_empty() {
        permissions.extend([Permission::LocalEdit, Permission::WriteDisk]);
    }
    permissions
}

fn badge(permission: Permission) -> &'static str {
    match permission {
        Permission::LocalRead => "plugin.manager_clicks",
        Permission::LocalEdit => "plugin.manager_edit",
        Permission::WriteDisk => "plugin.manager_disk",
        Permission::Outbound => "plugin.manager_network",
        Permission::Paid => "plugin.manager_paid",
    }
}

fn caption(text: &str, limit: usize, fallback: &str) -> String {
    let text: String = text
        .trim()
        .chars()
        .filter(|c| !c.is_control())
        .take(limit)
        .collect();
    if text.is_empty() {
        tr(fallback)
    } else {
        text
    }
}

// A script's name can include arbitrary Unicode. Use a bounded local row
// identifier for the model, but always act on the original, uncut name.
fn rows(plugins: &[Plugin]) -> PluginManager {
    let mut manager = PluginManager::new();
    for (index, plugin) in plugins.iter().enumerate() {
        let row = PluginRow::new(
            format!("script-{index}"),
            caption(&plugin.name, MAX_NAME_CHARS, "plugin.manager_unknown"),
            caption(
                &plugin.version,
                MAX_VERSION_CHARS,
                "plugin.catalog_unversioned",
            ),
            plugin.enabled,
            capabilities(plugin),
            false,
        );
        if let Err(error) = manager.add(row) {
            log::warn!("Could not display plugin: {}", error.code());
        }
    }
    manager
}

pub(super) fn show(ui: &mut Ui, installed: &[Plugin]) -> Option<Action> {
    if let Some(error) = ui.data(|d| d.get_temp::<String>(error_id())) {
        ui.colored_label(ui.visuals().error_fg_color, error);
    }
    if installed.is_empty() {
        ui.label(tr("dialog.plugins_none"));
        if ui
            .add(Ib::with_text(
                "menu.tools.plugin_new",
                tr("plugin.catalog_view"),
            ))
            .rich_tip(tips::pair("plugin.catalog_view", "plugin.catalog_hint"))
            .clicked()
        {
            catalog::browse(ui);
        }
        return None;
    }
    let footer = if ui.available_width() < 300. {
        124.
    } else {
        76.
    };
    let height = (ui.ctx().content_rect().bottom() - ui.cursor().top() - footer).clamp(64., 360.);
    let mut action = None;
    egui::ScrollArea::vertical()
        .id_salt("installed_plugin_cards")
        .min_scrolled_height(64.)
        .max_height(height)
        .auto_shrink([false, true])
        .show(ui, |ui| {
            // More than one bounded batch must still be reachable by scrolling.
            for batch in installed.chunks(MAX_PLUGINS) {
                let manager = rows(batch);
                for row in manager.rows() {
                    let Some(plugin) = row
                        .id
                        .strip_prefix("script-")
                        .and_then(|id| id.parse::<usize>().ok())
                        .and_then(|i| batch.get(i))
                    else {
                        continue;
                    };
                    ui.push_id(&plugin.name, |ui| {
                        if let Some(request) = card(ui, plugin, row, manager.can_uninstall(&row.id))
                        {
                            action = Some(request);
                        }
                    });
                }
            }
        });
    action
}

fn card(ui: &mut Ui, plugin: &Plugin, row: &PluginRow, removable: bool) -> Option<Action> {
    let id = ui.make_persistent_id("plugin_details");
    let mut expanded = ui.data(|d| d.get_temp::<bool>(id)).unwrap_or(false);
    let mut action = None;
    crate::ui::chrome::panel().corner_radius(5).show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        let accent = if row.enabled {
            crate::theme::link_color()
        } else {
            Tokens::text_dim()
        };
        ui.horizontal(|ui| {
            let (rect, _) = ui.allocate_exact_size(egui::Vec2::splat(24.), egui::Sense::hover());
            ui.painter().rect_filled(rect, 5., Tokens::tab_strip());
            btn_icons::draw(
                ui.painter(),
                rect.shrink(3.),
                "menu.tools.plugin_new",
                accent,
            );
            let title = RichText::new(&row.name).strong();
            let title = if row.enabled {
                title
            } else {
                title.color(Tokens::text_dim())
            };
            ui.add(egui::Label::new(title).truncate())
                .on_hover_text(&plugin.name);
        });
        ui.horizontal_wrapped(|ui| {
            let version = RichText::new(&row.version)
                .size(12.)
                .color(Tokens::text_dim());
            ui.add(egui::Label::new(version).truncate()).on_hover_text(
                if plugin.version.is_empty() {
                    &row.version
                } else {
                    &plugin.version
                },
            );
            let hint = tr("plugin.manager_access_hint");
            if row.permissions.is_empty() {
                ui.label(tr("plugin.manager_unknown")).rich_tip(&hint);
            }
            for permission in &row.permissions {
                let color = match permission {
                    Permission::WriteDisk | Permission::Outbound | Permission::Paid
                        if row.enabled =>
                    {
                        ui.visuals().warn_fg_color
                    }
                    _ => accent,
                };
                let text = RichText::new(format!(" {} ", tr(badge(*permission))))
                    .size(12.)
                    .color(color)
                    .background_color(Tokens::tab_strip());
                ui.label(text).rich_tip(&hint);
            }
        });
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().interact_size.y = 26.;
            let mut on = row.enabled;
            if ui
                .checkbox(&mut on, tr("dialog.plugins_on"))
                .rich_tip(tips::keyed("dialog.plugins_on"))
                .changed()
            {
                action = Some(Action::Toggle(plugin.name.clone(), on));
            }
            if ui
                .add(
                    Ib::with_text("font_manager.show_details", tr("plugin.manager_details"))
                        .selected(expanded),
                )
                .rich_tip(tips::pair(
                    "plugin.manager_details",
                    "plugin.manager_details_hint",
                ))
                .clicked()
            {
                expanded = !expanded;
                ui.data_mut(|d| d.insert_temp(id, expanded));
            }
        });
        if expanded {
            let list = plugin
                .commands
                .iter()
                .chain(&plugin.layer_commands)
                .chain(plugin.canvas_tools.iter().map(|tool| &tool.name))
                .cloned()
                .collect::<Vec<_>>()
                .join(", ");
            ui.label(trf("dialog.plugins_commands", &[("list", &list)]));
            if !plugin.description.is_empty() {
                ui.label(&plugin.description);
            }
            ui.label(
                RichText::new(tr("plugin.manager_access_hint"))
                    .size(12.)
                    .color(Tokens::text_dim()),
            );
            ui.horizontal_wrapped(|ui| {
                if ui
                    .add(Ib::new("docker.edit"))
                    .rich_tip(tips::keyed("dialog.plugins_edit"))
                    .clicked()
                {
                    action = Some(Action::Edit(plugin.source.clone()));
                }
                if let Some(path) = &plugin.source_path {
                    if ui
                        .add(Ib::with_text(
                            "preflight.refresh",
                            tr("plugin.manager_reload"),
                        ))
                        .rich_tip(tips::pair(
                            "plugin.manager_reload",
                            "plugin.manager_reload_hint",
                        ))
                        .clicked()
                    {
                        action = Some(Action::Reload(plugin.name.clone(), path.clone()));
                    }
                }
                let hint = if removable {
                    tips::keyed("dialog.plugins_remove")
                } else {
                    tips::pair("dialog.plugins_remove", "plugin.manager_disable_first")
                };
                if ui
                    .add_enabled(removable, Ib::new("docker.remove"))
                    .rich_tip_always(hint)
                    .clicked()
                    && removable
                {
                    action = Some(Action::Remove(plugin.name.clone()));
                }
            });
        }
    });
    action
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Event, Pos2};

    // In-memory metadata only. No installer, script evaluator or file dialog.
    fn sample(name: &str, enabled: bool, canvas: bool) -> Plugin {
        let mut plugin: Plugin = serde_json::from_value(serde_json::json!({
            "name": name,
            "version": "1.1",
            "description": "Example description",
            "enabled": enabled,
            "source": "never evaluated",
            "commands": ["Mark sheet"]
        }))
        .unwrap();
        if canvas {
            plugin.commands.clear();
            plugin
                .canvas_tools
                .push(crate::scripting::PluginCanvasTool {
                    name: "Pick a point".into(),
                    pointer_label: String::new(),
                });
        }
        plugin
    }

    #[test]
    fn script_badges_follow_callback_types_and_ignore_names_and_source() {
        let mut plugin = sample("Reference points", true, false);
        assert_eq!(
            capabilities(&plugin),
            [Permission::LocalEdit, Permission::WriteDisk]
        );
        plugin.layer_commands = std::mem::take(&mut plugin.commands);
        assert_eq!(
            capabilities(&plugin),
            [Permission::LocalEdit, Permission::WriteDisk]
        );
        let mut canvas = sample("Boxes", true, true);
        assert_eq!(capabilities(&canvas), [Permission::LocalRead]);
        canvas.commands.push("Export".into());
        assert!(capabilities(&canvas).contains(&Permission::WriteDisk));
        assert_ne!(badge(Permission::Outbound), badge(Permission::WriteDisk));
        assert_ne!(badge(Permission::Outbound), badge(Permission::LocalRead));
    }

    #[test]
    fn failed_toggle_preserves_menu_and_active_canvas_tool() {
        let mut app = App::headless();
        app.settings.plugins = vec![sample("Points", true, true)];
        app.activate_plugin_canvas_tool("Points", 0);
        assert!(app.active_plugin_canvas_tool().is_some());
        assert_eq!(
            app.update_plugin_enabled("Points", false, |settings| {
                assert!(!settings.plugins[0].enabled);
                false
            }),
            Err("plugin.manager_save_failed")
        );
        assert!(app.settings.plugins[0].enabled);
        assert!(app.active_plugin_canvas_tool().is_some());
        let ctx = crate::theme::ui_context();
        let mut close = false;
        Action::Toggle("Missing".into(), false).apply(&mut app, &ctx, &mut close);
        assert!(!close);
        let labels = frame(&ctx, &mut app, 340., vec![]);
        assert!(labels
            .iter()
            .any(|(s, _)| *s == tr("plugin.manager_invalid")));
        assert!(app.settings.plugins[0].enabled);
    }

    #[test]
    fn failed_install_or_removal_restores_the_previous_list_in_order() {
        let mut app = App::headless();
        let before = vec![
            sample("First", true, false),
            sample("Middle", false, false),
            sample("Last", true, false),
        ];
        app.settings.plugins = before.clone();
        assert!(!app.change_installed_plugin("New", Some(sample("New", true, false)), |s| {
            assert_eq!(s.plugins.last().unwrap().name, "New");
            false
        }));
        assert_eq!(app.settings.plugins, before);
        assert_eq!(app.status, tr("plugin.manager_save_failed"));
        assert!(!app.change_installed_plugin("Middle", None, |s| {
            assert_eq!(s.plugins, [before[0].clone(), before[2].clone()]);
            false
        }));
        assert_eq!(app.settings.plugins, before);
        assert_eq!(app.status, tr("plugin.manager_save_failed"));
        let mut replacement = sample("Middle", true, false);
        replacement.version = "2".into();
        assert!(app.change_installed_plugin("Middle", Some(replacement), |s| {
            assert_eq!(s.plugins[1].version, "2");
            !s.plugins[1].enabled
        }));
        assert!(!app.settings.plugins[1].enabled);
        assert!(app.change_installed_plugin("Middle", None, |_| true));
        assert_eq!(app.settings.plugins, [before[0].clone(), before[2].clone()]);
    }

    #[test]
    fn failed_reload_keeps_the_original_script_and_active_canvas_tool() {
        let mut app = App::headless();
        let old = sample("Points", true, true);
        let mut updated = old.clone();
        updated.source = "replacement".into();
        app.settings.plugins = vec![old.clone()];
        app.activate_plugin_canvas_tool("Points", 0);
        assert!(app.active_plugin_canvas_tool().is_some());
        assert!(!app.change_installed_plugin("Points", Some(updated.clone()), |s| {
            assert_eq!(s.plugins[0], updated);
            false
        }));
        assert_eq!(app.settings.plugins, [old]);
        assert!(app.active_plugin_canvas_tool().is_some());
        assert!(app.change_installed_plugin("Points", Some(updated.clone()), |_| true));
        assert_eq!(app.settings.plugins, [updated]);
        assert!(app.active_plugin_canvas_tool().is_none());
    }

    #[test]
    fn unreadable_reload_reports_the_error_without_closing_the_manager() {
        let mut app = App::headless();
        let old = sample("Points", true, true);
        app.settings.plugins = vec![old.clone()];
        app.activate_plugin_canvas_tool("Points", 0);
        let ctx = crate::theme::ui_context();
        let mut close = false;
        Action::Reload("Points".into(), std::path::PathBuf::new()).apply(&mut app, &ctx, &mut close);
        assert!(!close);
        assert_eq!(app.settings.plugins, [old]);
        assert!(app.active_plugin_canvas_tool().is_some());
        assert!(app.status.contains("Points"));
        let labels = frame(&ctx, &mut app, 340., vec![]);
        assert!(labels.iter().any(|(s, _)| *s == app.status));
    }

    type Labels = Vec<(String, Pos2)>;

    fn frame(ctx: &egui::Context, app: &mut App, width: f32, events: Vec<Event>) -> Labels {
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    Pos2::ZERO,
                    egui::vec2(width, 610.),
                )),
                events,
                ..Default::default()
            },
            |ui| {
                let (open, request) = catalog::show(ui, &app.settings.plugins);
                assert!(request.is_none());
                if !open {
                    if let Some(action) = show(ui, &app.settings.plugins) {
                        let mut close = false;
                        action.apply(app, ctx, &mut close);
                        assert!(!close);
                    }
                }
                assert!(
                    ui.min_rect().right() <= width + 1.,
                    "{:?} at {width}",
                    ui.min_rect()
                );
            },
        );
        output.textures_delta.clear();
        output
            .shapes
            .into_iter()
            .filter_map(|shape| match shape.shape {
                egui::Shape::Text(text) => Some((
                    text.galley.text().to_owned(),
                    text.pos + text.galley.rect.center().to_vec2(),
                )),
                _ => None,
            })
            .collect()
    }

    fn at(labels: &Labels, key: &str) -> Pos2 {
        let label = tr(key);
        labels
            .iter()
            .rev()
            .find(|(s, _)| s == &label)
            .unwrap_or_else(|| panic!("missing {label} in {labels:?}"))
            .1
    }

    fn click(ctx: &egui::Context, app: &mut App, pos: Pos2) {
        for pressed in [true, false] {
            frame(
                ctx,
                app,
                340.,
                vec![
                    Event::PointerMoved(pos),
                    Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
            );
        }
    }

    fn pick_points(app: &mut App) -> bool {
        let ctx = crate::theme::ui_context();
        let mut fired = false;
        let mut output = ctx.run_ui(Default::default(), |ui| {
            fired = crate::ui::menus::run_command(app, ui.ctx(), "plugin.canvas.Points.0");
        });
        output.textures_delta.clear();
        fired
    }

    #[test]
    fn card_switch_controls_canvas_only_menu_and_catalog_is_read_only() {
        crate::i18n::with_thread_language("en", || {
            let ctx = crate::theme::ui_context();
            let mut app = App::headless();
            app.settings.plugins = vec![sample("Points", true, true)];
            app.show_welcome = false;
            assert!(pick_points(&mut app));
            let labels = frame(&ctx, &mut app, 340., vec![]);
            click(&ctx, &mut app, at(&labels, "plugin.manager_details"));
            let labels = frame(&ctx, &mut app, 340., vec![]);
            assert!(labels.iter().any(|(s, _)| s.contains("Pick a point")));
            click(&ctx, &mut app, at(&labels, "dialog.plugins_on"));
            assert!(!app.settings.plugins[0].enabled);
            assert!(app.active_plugin_canvas_tool().is_none());
            assert!(!pick_points(&mut app));
            let labels = frame(&ctx, &mut app, 340., vec![]);
            click(&ctx, &mut app, at(&labels, "dialog.plugins_on"));
            assert!(app.settings.plugins[0].enabled);
            assert!(pick_points(&mut app));
            app.remove_plugin("Points");
            let labels = frame(&ctx, &mut app, 340., vec![]);
            assert!(labels.iter().any(|(s, _)| *s == tr("dialog.plugins_none")));
            click(&ctx, &mut app, at(&labels, "plugin.catalog_view"));
            let labels = frame(&ctx, &mut app, 340., vec![]);
            assert!(labels.iter().any(|(s, _)| *s == tr("plugin.catalog_hint")));
            assert!(app.settings.plugins.is_empty());
        });
    }

    #[test]
    fn ui_pr399_shots() {
        let mut app = App::headless();
        for language in ["en", "zh-CN"] {
            crate::i18n::with_thread_language(language, || {
                let ctx = crate::theme::ui_context();
                let mut long = sample(&"标签".repeat(MAX_NAME_CHARS), true, false);
                long.version = "x".repeat(128);
                long.description = "y".repeat(200);
                app.settings.plugins = vec![long];
                let labels = frame(&ctx, &mut app, 340., vec![]);
                click(&ctx, &mut app, at(&labels, "plugin.manager_details"));
                for width in [180., 240., 340.] {
                    let labels = frame(&ctx, &mut app, width, vec![]);
                    assert!(labels.iter().any(|(s, _)| s.contains("Mark sheet")));
                }
                app.settings.plugins.clear();
                for width in [180., 240., 340.] {
                    let labels = frame(&ctx, &mut app, width, vec![]);
                    assert!(labels.iter().any(|(s, _)| *s == tr("dialog.plugins_none")));
                }
            });
        }
        let ctx = crate::theme::ui_context();
        app.settings.plugins = (0..=MAX_PLUGINS)
            .map(|i| sample(&format!("Example {i:03}"), true, false))
            .collect();
        let labels = frame(&ctx, &mut app, 340., vec![]);
        let pos = labels.iter().find(|(s, _)| s == "Example 000").unwrap().1;
        frame(
            &ctx,
            &mut app,
            340.,
            vec![
                Event::PointerMoved(pos),
                Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Point,
                    delta: egui::vec2(0., -200.),
                    phase: egui::TouchPhase::Move,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
        );
        let moved = frame(&ctx, &mut app, 340., vec![]);
        assert!(!moved
            .iter()
            .any(|(s, p)| s == "Example 000" && p.y >= pos.y));
        if std::env::var_os("FANGCUN_SHOTS").is_some() {
            let examples = [
                sample("Boxes", true, false),
                sample("Reference points", true, true),
                sample("Sheet labels", false, false),
            ];
            crate::batch_shot::render("399", 340., 470., |ui| {
                let _ = catalog::show(ui, &examples);
                ui.label(RichText::new(tr("dialog.plugins_hint")).color(Tokens::text_dim()));
                let _ = show(ui, &examples);
            });
        }
    }
}
