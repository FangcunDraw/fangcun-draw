//! Built-in scripts from the New Plugin template, documentation and examples.
//! This index is display metadata, never a manifest or an executable script.

use crate::i18n::{tr, trf};
use crate::plugin_catalog::{
    InstallButton, InstallState, PluginCatalog, MAX_ENTRIES, MAX_QUERY_CHARS,
};
use crate::scripting::Plugin;
use crate::theme::Tokens;
use crate::ui::btn_icons::{self, Ib, IconUi};
use crate::ui::tips::{self, RichTip};
use std::sync::OnceLock;

const INDEX: &str = include_str!("catalog.json");

// Never turn a field in the metadata index into executable code or a path.
// Only these known examples can be offered to the existing installer.
pub(super) struct Example {
    pub(super) name: &'static str,
    version: Option<&'static str>,
    icon: &'static str,
    pub(super) source: &'static str,
}

impl Example {
    pub(super) fn button(&self, installed: &[Plugin]) -> InstallButton {
        // An existing plugin may be disabled or edited by the user.
        let state = if installed.iter().any(|plugin| plugin.name == self.name) {
            InstallState::Installed
        } else {
            InstallState::NotInstalled
        };
        InstallButton::from_state(state)
    }
}

const EXAMPLES: &[Example] = &[
    Example {
        name: "My Plugin",
        version: Some("1.0"),
        icon: "menu.tools.plugin_new",
        source: super::TEMPLATE,
    },
    Example {
        name: "Boxes",
        version: Some("1.0"),
        icon: "comments.rect",
        source: r#"const TraceDrawPlugin = {
  name: 'Boxes',                 // required
  description: 'Packaging boxes.', // optional
  version: '1.0',                // optional
  commands: [                    // or one run() of its own
    { name: 'Square box', run() { ActiveLayer.CreateRectangle(20, 20, 50, 50); } },
  ],
};"#,
    },
    Example {
        name: "Layer tools",
        version: None,
        icon: "docker.layers_only",
        source: r#"const TraceDrawPlugin = {
  name: "Layer tools",
  layerCommands: [
    {
      name: "Count objects",
      run(layer) {
        print(layer.Name + ": " + layer.Shapes.Count);
      }
    }
  ]
};"#,
    },
    Example {
        name: "Reference points",
        version: None,
        icon: "comments.pin",
        source: r#"const TraceDrawPlugin = {
  name: "Reference points",
  canvasTools: [{
    name: "Pick reference points",
    pointerLabel: "X {x} mm, Y {y} mm",
    onClick(event) {
      if (event.points.length < 3) return String(event.points.length + 1);
    }
  }]
};"#,
    },
    Example {
        name: "弦格 Xiange",
        version: Some("1.0"),
        icon: "menu.object.add_dimensions_each",
        source: include_str!("../../../../examples/plugins/xiange.js"),
    },
];

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Entry {
    name: String,
    // The layer and canvas examples have no published version.
    version: serde_json::Value,
    permissions: Vec<String>,
    category: String,
    description: String,
}

impl Entry {
    fn valid(&self) -> bool {
        let text =
            |s: &str| !s.trim().is_empty() && s.len() <= 128 && !s.chars().any(char::is_control);
        let key =
            |s: &str, prefix: &str| text(s) && s.starts_with(prefix) && crate::i18n::has_english(s);
        text(&self.name)
            && (self.version.is_null() || self.version.as_str().is_some_and(text))
            && key(&self.category, "plugin.category_")
            && key(&self.description, "plugin.example_")
            && !self.permissions.is_empty()
            && self.permissions.iter().all(|p| key(p, "plugin.access_"))
    }

    fn example(&self) -> Option<&'static Example> {
        EXAMPLES
            .iter()
            .find(|example| example.name == self.name && example.version == self.version.as_str())
    }

    fn matches(&self, filter: &Filter) -> bool {
        if !filter.category.is_empty() && filter.category != self.category {
            return false;
        }
        let query = filter.search.trim().to_lowercase();
        let contains = |s: &str| s.to_lowercase().contains(&query);
        query.is_empty()
            || contains(&self.name)
            || self.version.as_str().is_some_and(contains)
            || contains(&tr(&self.category))
            || contains(&tr(&self.description))
            || self.permissions.iter().any(|p| contains(&tr(p)))
    }
}

#[derive(Default)]
struct Catalog {
    entries: Vec<Entry>,
    categories: Vec<String>,
    skipped: usize,
}

fn parse(source: &str) -> Result<Catalog, serde_json::Error> {
    let mut catalog = Catalog::default();
    for item in serde_json::from_str::<Vec<serde_json::Value>>(source)? {
        let entry = serde_json::from_value::<Entry>(item).ok().filter(|e| {
            catalog.entries.len() < MAX_ENTRIES
                && e.valid()
                && !catalog.entries.iter().any(|old| {
                    old.name.trim().eq_ignore_ascii_case(e.name.trim()) && old.version == e.version
                })
        });
        let Some(entry) = entry else {
            catalog.skipped += 1;
            continue;
        };
        if !catalog.categories.contains(&entry.category) {
            catalog.categories.push(entry.category.clone());
        }
        catalog.entries.push(entry);
    }
    Ok(catalog)
}

#[derive(Default, Clone)]
struct Filter {
    open: bool,
    search: String,
    category: String,
}

pub(super) fn browse(ui: &egui::Ui) {
    let id = ui.id().with("offline_plugin_catalog");
    ui.data_mut(|d| d.get_temp_mut_or_default::<Filter>(id).open = true);
    ui.ctx().request_repaint();
}

/// Return the active tab and a request only for an explicit Install click.
pub(super) fn show(ui: &mut egui::Ui, installed: &[Plugin]) -> (bool, Option<&'static Example>) {
    static DATA: OnceLock<Result<Catalog, serde_json::Error>> = OnceLock::new();
    let id = ui.id().with("offline_plugin_catalog");
    let mut filter = ui.data(|d| d.get_temp::<Filter>(id)).unwrap_or_default();
    let screen = ui.ctx().content_rect().width();
    ui.set_width(if filter.open {
        (screen - 36.0).clamp(136.0, 640.0)
    } else {
        (screen - 36.0).clamp(136.0, 440.0)
    });
    let mut requested = None;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().interact_size.y = 28.0;
        if ui
            .iselectable(!filter.open, "plugin.catalog_settings")
            .rich_tip(tips::pair("plugin.catalog_settings", "dialog.plugins_hint"))
            .clicked()
        {
            filter.open = false;
        }
        if ui
            .iselectable(filter.open, "plugin.catalog_view")
            .rich_tip(tips::pair("plugin.catalog_view", "plugin.catalog_hint"))
            .clicked()
        {
            filter.open = true;
        }
    });
    ui.separator();
    if filter.open {
        match DATA.get_or_init(|| parse(INDEX)) {
            Ok(catalog) => requested = contents(ui, catalog, &mut filter, installed),
            Err(_) => {
                ui.colored_label(ui.visuals().warn_fg_color, tr("plugin.catalog_invalid"));
            }
        }
    }
    let open = filter.open;
    ui.data_mut(|d| d.insert_temp(id, filter));
    (open, requested)
}

fn contents(
    ui: &mut egui::Ui,
    catalog: &Catalog,
    filter: &mut Filter,
    installed: &[Plugin],
) -> Option<&'static Example> {
    ui.label(egui::RichText::new(tr("plugin.catalog_hint")).color(Tokens::text_dim()));
    if catalog.skipped != 0 {
        ui.colored_label(
            ui.visuals().warn_fg_color,
            trf(
                "plugin.catalog_skipped",
                &[("count", &catalog.skipped.to_string())],
            ),
        );
    }
    ui.add_sized(
        [ui.available_width(), 28.0],
        egui::TextEdit::singleline(&mut filter.search)
            .char_limit(MAX_QUERY_CHARS)
            .vertical_align(egui::Align::Center)
            .hint_text(tr("plugin.catalog_search")),
    )
    .rich_tip(tips::pair("plugin.catalog_view", "plugin.catalog_search"));
    filter.search.retain(|ch| !ch.is_control());
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().interact_size.y = 28.0;
        ui.radio_value(
            &mut filter.category,
            String::new(),
            tr("plugin.catalog_all"),
        )
        .rich_tip(tips::pair("font_list.filter", "tpl.all_categories"));
        for key in &catalog.categories {
            ui.radio_value(&mut filter.category, key.clone(), tr(key))
                .rich_tip(tips::pair("font_list.filter", key));
        }
    });

    // The dialog keeps its top edge when changing tabs. Reserve space below
    // the results for Close even when the installed page was nearly empty.
    let height = (ui.ctx().content_rect().bottom() - ui.cursor().top() - 62.0).clamp(64.0, 352.0);
    egui::ScrollArea::vertical()
        .id_salt("catalog_results")
        .min_scrolled_height(64.0)
        .max_height(height)
        .auto_shrink([false, true])
        .show(ui, |ui| results(ui, catalog, filter, installed))
        .inner
}

fn results(
    ui: &mut egui::Ui,
    catalog: &Catalog,
    filter: &Filter,
    installed: &[Plugin],
) -> Option<&'static Example> {
    // Keep localized permission, category, and version searches supported
    // by the original metadata index, including entries with no version.
    let entries: Vec<_> = catalog
        .entries
        .iter()
        .filter(|e| e.matches(filter))
        .collect();
    if entries.is_empty() {
        ui.label(tr("plugin.catalog_empty"));
        return None;
    }
    let layout = PluginCatalog::layout(ui.available_width() as u32);
    let columns = if layout.is_single_column() { 1 } else { 2 };
    let mut requested = None;
    for row in entries.chunks(columns) {
        ui.columns(columns, |cells| {
            for (ui, entry) in cells.iter_mut().zip(row) {
                // Tie the button identity to the example even if a filter
                // changes the order between a press and its release.
                ui.push_id(&entry.name, |ui| {
                    if let Some(example) = card(ui, entry, installed) {
                        requested = Some(example);
                    }
                });
            }
        });
    }
    requested
}

fn card(ui: &mut egui::Ui, entry: &Entry, installed: &[Plugin]) -> Option<&'static Example> {
    let example = entry.example();
    crate::ui::chrome::panel()
        .corner_radius(5)
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal(|ui| {
                let (rect, _) =
                    ui.allocate_exact_size(egui::Vec2::splat(24.), egui::Sense::hover());
                ui.painter().rect_filled(rect, 5., Tokens::tab_strip());
                let icon = example.map_or("menu.tools.plugin_new", |item| item.icon);
                btn_icons::draw(
                    ui.painter(),
                    rect.shrink(3.),
                    icon,
                    crate::theme::link_color(),
                );
                ui.add(egui::Label::new(egui::RichText::new(&entry.name).strong()).truncate())
                    .on_hover_text(&entry.name);
            });
            ui.horizontal_wrapped(|ui| {
                egui::Frame::new()
                    .inner_margin(egui::Margin::symmetric(5, 2))
                    .fill(Tokens::tab_strip())
                    .corner_radius(5)
                    .show(ui, |ui| {
                        ui.label(
                            egui::RichText::new(tr(&entry.category))
                                .color(crate::theme::link_color())
                                .size(12.),
                        );
                    });
                let version = entry
                    .version
                    .as_str()
                    .map_or_else(|| tr("plugin.catalog_unversioned"), |v| format!("v{v}"));
                ui.label(
                    egui::RichText::new(version)
                        .color(Tokens::text_dim())
                        .size(12.),
                );
            });
            ui.label(tr(&entry.description));
            let access = entry
                .permissions
                .iter()
                .map(|p| tr(p))
                .collect::<Vec<_>>()
                .join(" / ");
            let caption = trf("plugin.catalog_permissions", &[("list", &access)]);
            ui.label(
                egui::RichText::new(caption)
                    .color(Tokens::text_dim())
                    .size(12.),
            );
            let Some(example) = example else {
                ui.colored_label(ui.visuals().warn_fg_color, tr("plugin.catalog_invalid"));
                return None;
            };
            let button = example.button(installed);
            let can_install = button == InstallButton::Installable;
            let (icon, hint) = if can_install {
                ("docker.install_plugin", "plugin.catalog_install_hint")
            } else {
                ("docker.apply", "plugin.catalog_installed_hint")
            };
            let response = ui
                .add_enabled(
                    can_install,
                    Ib::with_text(icon, tr(button.i18n_key())).min_size(egui::vec2(0., 28.)),
                )
                .rich_tip_always(tips::pair(button.i18n_key(), hint));
            (can_install && response.clicked()).then_some(example)
        })
        .inner
}

#[cfg(test)]
pub(super) fn xiange_entry() -> &'static Example {
    parse(INDEX)
        .unwrap()
        .entries
        .iter()
        .find(|entry| entry.name == "弦格 Xiange")
        .and_then(Entry::example)
        .expect("Xiange must resolve through the offline catalog")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn installed_sample() -> Plugin {
        serde_json::from_value(serde_json::json!({
            "name": "My Plugin",
            "source": "",
            "commands": [],
            "enabled": false
        }))
        .expect("disabled local example")
    }

    #[test]
    fn only_matching_builtin_sources_are_offered_without_evaluating_scripts() {
        let catalog = parse(INDEX).unwrap();
        assert_eq!(catalog.entries.len(), EXAMPLES.len());
        let docs = include_str!("../../../../docs/behavior/plugins.md").replace("\r\n", "\n");
        for mut entry in catalog.entries {
            let example = entry.example().expect("trusted built-in");
            assert!(btn_icons::has(example.icon));
            if example.name == "弦格 Xiange" {
                assert_eq!(example.source, include_str!("../../../../examples/plugins/xiange.js"));
                assert!(docs.contains("examples/plugins/xiange.js"));
            } else {
                assert!(example.source == super::super::TEMPLATE || docs.contains(example.source));
            }
            assert!(
                example
                    .source
                    .contains(&format!("name: '{}'", example.name))
                    || example
                        .source
                        .contains(&format!("name: \"{}\"", example.name))
            );
            if let Some(version) = example.version {
                assert!(example.source.contains(&format!("version: '{version}'")));
            } else {
                assert!(!example.source.contains("version:"));
            }
            assert_eq!(example.button(&[]), InstallButton::Installable);
            entry.version = serde_json::json!("unknown");
            assert!(entry.example().is_none());
        }
        let installed = installed_sample();
        let example = EXAMPLES.iter().find(|e| e.name == installed.name).unwrap();
        assert_eq!(example.button(&[installed]), InstallButton::Installed);
    }

    #[test]
    fn ui_pr355_shots() {
        let catalog = parse(INDEX).unwrap();
        let installed = [installed_sample()];
        crate::i18n::with_thread_language("en", || {
            let ctx = crate::theme::ui_context();
            let draw = |width: f32, query: &str, category: &str, events| {
                let mut filter = Filter {
                    open: true,
                    search: query.into(),
                    category: category.into(),
                };
                let mut requested = None;
                let mut out = ctx.run_ui(
                    egui::RawInput {
                        screen_rect: Some(egui::Rect::from_min_size(
                            egui::Pos2::ZERO,
                            egui::vec2(width, 620.),
                        )),
                        events,
                        ..Default::default()
                    },
                    |ui| {
                        if let Some(example) = contents(ui, &catalog, &mut filter, &installed) {
                            requested = Some(example.name);
                        }
                        assert!(ui.min_rect().width() <= width + 1., "{:?}", ui.min_rect());
                    },
                );
                out.textures_delta.clear();
                let labels: Vec<_> = out
                    .shapes
                    .into_iter()
                    .filter_map(|s| match s.shape {
                        egui::Shape::Text(text) => Some((
                            text.galley.text().to_owned(),
                            text.pos + text.galley.rect.center().to_vec2(),
                        )),
                        _ => None,
                    })
                    .collect();
                (requested, labels)
            };
            for width in [180., 260., 340., 620.] {
                let (request, labels) = draw(width, "", "", vec![]);
                assert_eq!(request, None);
                let at = |key: &str| labels.iter().find(|(s, _)| s == key).unwrap().1;
                let first = at("My Plugin");
                let second = at("Boxes");
                if width < 480. {
                    assert!(first.y < second.y);
                } else {
                    assert!((first.y - second.y).abs() <= 1. && first.x < second.x);
                }
                assert!(labels
                    .iter()
                    .any(|(text, _)| text == &tr("plugin_catalog.button.installed")));
            }
            let (_, empty) = draw(320., "square", "plugin.category_canvas", vec![]);
            assert!(empty
                .iter()
                .any(|(text, _)| text == &tr("plugin.catalog_empty")));
            for (query, label, expected) in [
                ("My Plugin", "plugin_catalog.button.installed", None),
                ("square", "plugin_catalog.button.install", Some("Boxes")),
                ("Xiange", "plugin_catalog.button.install", Some("弦格 Xiange")),
            ] {
                let frame = |events| draw(320., query, "plugin.category_drawing", events);
                let (_, labels) = frame(vec![]);
                let pos = labels
                    .iter()
                    .find(|(text, _)| text == &tr(label))
                    .unwrap()
                    .1;
                let click = |pressed| {
                    vec![
                        egui::Event::PointerMoved(pos),
                        egui::Event::PointerButton {
                            pos,
                            button: egui::PointerButton::Primary,
                            pressed,
                            modifiers: egui::Modifiers::NONE,
                        },
                    ]
                };
                assert_eq!(frame(click(true)).0, None);
                assert_eq!(frame(click(false)).0, expected);
            }
        });
        if std::env::var_os("FANGCUN_SHOTS").is_some() {
            crate::batch_shot::render("355", 676., 495., |ui| {
                let id = ui.id().with("offline_plugin_catalog");
                ui.data_mut(|d| {
                    d.insert_temp(
                        id,
                        Filter {
                            open: true,
                            ..Default::default()
                        },
                    )
                });
                assert!(show(ui, &installed).1.is_none());
            });
        }
    }

    #[test]
    fn catalog_filters_names_versions_permissions_and_translated_descriptions() {
        crate::i18n::with_thread_language("en", || {
            let catalog = parse(INDEX).unwrap();
            assert_eq!(catalog.skipped, 0);
            assert_eq!(catalog.categories.len(), 3);
            let count = |search: &str, category: &str| {
                let filter = Filter {
                    search: search.into(),
                    category: category.into(),
                    open: true,
                };
                catalog
                    .entries
                    .iter()
                    .filter(|e| e.matches(&filter))
                    .count()
            };
            assert_eq!(count("   bOxEs  ", ""), 1);
            assert_eq!(count("1.0", ""), 3);
            assert_eq!(count("edit active layer", ""), 3);
            assert_eq!(count("", "plugin.category_drawing"), 3);
            assert_eq!(count("crop marks", "plugin.category_drawing"), 1);
            assert_eq!(count("square", "plugin.category_drawing"), 1);
            assert_eq!(count("square", "plugin.category_canvas"), 0);
            assert_eq!(count("canvas", ""), 1);
        });
        crate::i18n::with_thread_language("zh-CN", || {
            let filter = Filter {
                search: "正方形".into(),
                ..Default::default()
            };
            assert!(parse(INDEX)
                .unwrap()
                .entries
                .iter()
                .any(|e| e.name == "Boxes" && e.matches(&filter)));
        });
    }

    #[test]
    fn malformed_and_duplicate_metadata_cannot_hide_valid_neighbors() {
        use serde_json::json;
        let mut rows: Vec<serde_json::Value> = serde_json::from_str(INDEX).unwrap();
        let seed = rows.first().unwrap().clone();
        rows.insert(0, json!(null));
        for (key, bad) in [
            ("name", json!("  ")),
            ("version", json!(42)),
            ("permissions", json!([])),
            ("category", json!("plugin.category_missing")),
            ("description", json!(null)),
            ("script", json!("ignored")),
        ] {
            let mut bad_row = seed.clone();
            bad_row["name"] = json!(key);
            bad_row[key] = bad;
            rows.insert(1, bad_row);
        }
        rows.push(seed);
        let catalog = parse(&serde_json::to_string(&rows).unwrap()).unwrap();
        assert_eq!(catalog.entries.len(), 5);
        assert_eq!(catalog.skipped, 8);
        assert!(parse("{").is_err());
        assert!(parse("{}").is_err());
    }

    #[test]
    fn catalog_registers_tips_for_both_tabs_search_and_filters() {
        crate::i18n::with_thread_language("en", || {
            let ctx = crate::theme::ui_context();
            tips::start_recording();
            let mut frame = ctx.run_ui(Default::default(), |ui| {
                let id = ui.id().with("offline_plugin_catalog");
                ui.data_mut(|d| {
                    d.insert_temp(
                        id,
                        Filter {
                            open: true,
                            ..Default::default()
                        },
                    )
                });
                assert!(show(ui, &[]).0);
            });
            frame.textures_delta.clear();
            let registered = tips::recorded();
            for (title, description) in [
                ("plugin.catalog_settings", "dialog.plugins_hint"),
                ("plugin.catalog_view", "plugin.catalog_hint"),
                ("plugin.catalog_view", "plugin.catalog_search"),
                ("font_list.filter", "tpl.all_categories"),
                ("font_list.filter", "plugin.category_drawing"),
                ("font_list.filter", "plugin.category_layers"),
                ("font_list.filter", "plugin.category_canvas"),
            ] {
                assert!(
                    registered.contains(&tips::pair(title, description)),
                    "{description}"
                );
            }
        });
    }

    #[test]
    fn catalog_renders_warning_results_and_empty_state_at_narrow_width() {
        crate::i18n::with_thread_language("en", || {
            let ctx = crate::theme::ui_context();
            let catalog = parse(&INDEX.replacen('[', "[false,", 1)).unwrap();
            let draw = |query: &str| {
                let mut filter = Filter {
                    search: query.into(),
                    ..Default::default()
                };
                let mut frame = ctx.run_ui(Default::default(), |ui| {
                    ui.set_width(260.0);
                    assert!(contents(ui, &catalog, &mut filter, &[]).is_none());
                    assert!(ui.min_rect().width() <= 261.0, "{:?}", ui.min_rect());
                });
                frame.textures_delta.clear();
                frame
                    .shapes
                    .into_iter()
                    .filter_map(|s| match s.shape {
                        egui::Shape::Text(text) => Some(text.galley.text().to_owned()),
                        _ => None,
                    })
                    .collect::<Vec<_>>()
            };
            let results = draw("square");
            assert!(results.contains(&trf("plugin.catalog_skipped", &[("count", "1")])));
            assert!(results.contains(&"Boxes".to_string()));
            assert!(!results.contains(&"My Plugin".to_string()));
            assert!(draw("missing").contains(&tr("plugin.catalog_empty")));
            assert!(crate::ui::btn_icons::has("plugin.catalog_settings"));
            assert!(crate::ui::btn_icons::has("plugin.catalog_view"));
        });
    }
}
