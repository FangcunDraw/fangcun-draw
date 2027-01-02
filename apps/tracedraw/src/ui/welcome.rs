//! Welcome Screen: Get Started (new, open, recent documents), Workspace,
//! What's New, Learn, Templates.

use crate::app::{App, WelcomeTab};
use crate::i18n::{tr, trf};
use crate::settings::RecentFile;
use crate::theme::Tokens;
use crate::ui::btn_icons::IconUi;
use crate::ui::icons;
use crate::ui::time_text::DisplayFormat;
use crate::ui::tips::RichTip;
use egui::Ui;

/// One release in the What's New history: its version, its release date
/// and the language keys of its short title and its paragraph.
pub(crate) struct Release {
    pub version: &'static str,
    pub date: &'static str,
    pub title: &'static str,
    pub body: &'static str,
}

/// How many releases the What's New page lists.
pub(crate) const HISTORY_LEN: usize = 10;

/// The What's New history, newest first: the last [`HISTORY_LEN`]
/// releases. At each release add the new version on top (its title and
/// paragraph in every `lang/*.toml`, written from its `CHANGELOG.md`
/// section) and drop the last row; a test checks that the top row is the
/// version being built.
pub(crate) const RELEASES: &[Release] = &[
    Release {
        version: "0.64.0",
        date: "2026-12-24",
        title: "welcome.news.v0_64_0_title",
        body: "welcome.news.v0_64_0_body",
    },
    Release {
        version: "0.63.0",
        date: "2026-12-20",
        title: "welcome.news.v0_63_0_title",
        body: "welcome.news.v0_63_0_body",
    },
    Release {
        version: "0.62.0",
        date: "2026-12-18",
        title: "welcome.news.v0_62_0_title",
        body: "welcome.news.v0_62_0_body",
    },
    Release {
        version: "0.61.1",
        date: "2026-12-16",
        title: "welcome.news.v0_61_1_title",
        body: "welcome.news.v0_61_1_body",
    },
    Release {
        version: "0.61.0",
        date: "2026-12-15",
        title: "welcome.news.v0_61_0_title",
        body: "welcome.news.v0_61_0_body",
    },
    Release {
        version: "0.60.2",
        date: "2026-12-13",
        title: "welcome.news.v0_60_2_title",
        body: "welcome.news.v0_60_2_body",
    },
    Release {
        version: "0.60.1",
        date: "2026-12-11",
        title: "welcome.news.v0_60_1_title",
        body: "welcome.news.v0_60_1_body",
    },
    Release {
        version: "0.60.0",
        date: "2026-12-10",
        title: "welcome.news.v0_60_0_title",
        body: "welcome.news.v0_60_0_body",
    },
    Release {
        version: "0.59.0",
        date: "2026-12-06",
        title: "welcome.news.v0_59_0_title",
        body: "welcome.news.v0_59_0_body",
    },
    Release {
        version: "0.58.0",
        date: "2026-12-04",
        title: "welcome.news.v0_58_0_title",
        body: "welcome.news.v0_58_0_body",
    },
];

/// The GitHub release page of `version`, with its full list of changes.
pub(crate) fn release_page(version: &str) -> String {
    format!("https://github.com/FangcunDraw/fangcun-draw/releases/tag/v{version}")
}

/// The heading of a release's row: version, date and title.
fn news_heading(r: &Release) -> String {
    let date = DisplayFormat::current().date(r.date);
    format!("{}  \u{b7}  {date}  \u{b7}  {}", r.version, tr(r.title))
}

/// The id of a release's row in the What's New history.
pub(crate) fn news_row_id(version: &str) -> egui::Id {
    egui::Id::new(("welcome_news", version))
}

fn remember_entry(app: &mut App, tab: WelcomeTab) {
    app.welcome_tab = tab;
    if app.settings.welcome_entry != Some(tab) {
        app.settings.welcome_entry = Some(tab);
        app.settings.save();
    }
}

#[test]
fn welcome_entry_survives_restart_and_old_settings_still_show_the_guide() {
    let mut settings = crate::settings::Settings::default();
    let mut saved = serde_json::to_value(&settings).expect("settings");
    saved.as_object_mut().expect("object").remove("welcome_entry");
    settings = serde_json::from_value(saved).expect("legacy settings");
    assert_eq!(settings.welcome_entry, None);
    for tab in [WelcomeTab::GetStarted, WelcomeTab::Templates] {
        settings.welcome_entry = Some(tab);
        let json = serde_json::to_string(&settings).expect("save");
        settings = serde_json::from_str(&json).expect("restore");
        assert_eq!(settings.welcome_entry, Some(tab));
    }
}

pub fn welcome_screen(app: &mut App, ui: &mut Ui) {
    // A start page, not a document: its title, captions and headings
    // are not text to select, and a drag over them selects nothing
    // (#3206). What's New's paragraphs stay selectable to copy.
    ui.style_mut().interaction.selectable_labels = false;
    // At small sizes the whole start page scrolls, including the first
    // visit guide, so the tabs cannot push every action out of reach.
    let stacked = crate::ui::phone::phone()
        || ui.available_width() < 740.0
        || ui.available_height() < 544.0;
    if !stacked {
        header(app, ui);
        // Only the recent list scrolls on a large start page (#1383).
        if app.welcome_tab == WelcomeTab::GetStarted {
            get_started(app, ui, false);
            return;
        }
    }
    // Each tab keeps its own scroll position (#1288).
    egui::ScrollArea::vertical()
        .id_salt(("welcome_page", format!("{:?}", app.welcome_tab)))
        .auto_shrink([false, false])
        .show(ui, |ui| {
            if stacked {
                header(app, ui);
            }
            ui.add_space(8.0);
            match app.welcome_tab {
                WelcomeTab::GetStarted => get_started(app, ui, true),
                WelcomeTab::Workspace => workspace(app, ui),
                WelcomeTab::News => {
                    if let Some(url) = news(ui) {
                        app.open_url(&url);
                    }
                }
                WelcomeTab::Learn => learn(ui),
                WelcomeTab::Templates => templates(app, ui),
            }
            ui.add_space(8.0);
        });
}

fn header(app: &mut App, ui: &mut Ui) {
    use super::brand;
    let width = ui.available_width().max(0.0);
    let (rect, _) = ui.allocate_exact_size(egui::vec2(width, 56.0), egui::Sense::hover());
    let painter = ui.painter_at(rect);
    brand::gradient(&painter, rect);
    if width >= 360.0 {
        brand::curves(&painter, rect, 0.7, &[0.35, 0.7]);
    }
    let icon = egui::Rect::from_min_size(rect.min + egui::vec2(12.0, 10.0), egui::Vec2::splat(36.0));
    brand::paint_icon(&painter, brand::icon(ui.ctx()).as_ref(), icon);
    let name = brand::name_galley(&painter, if width < 220.0 { 16.0 } else { 20.0 });
    let at = egui::pos2(icon.right() + 8.0, rect.center().y - name.size().y / 2.0);
    painter.galley(at, name, Tokens::PAGE);
    if width >= 440.0 {
        let picker = egui::Rect::from_min_size(
            egui::pos2(rect.right() - 172.0, rect.center().y - 14.0),
            egui::vec2(160.0, 28.0),
        );
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(picker));
        language_picker(app, &mut child);
    } else {
        ui.scope(|ui| language_picker(app, ui));
    }
    ui.horizontal_wrapped(|ui| {
        let tabs = [
            (WelcomeTab::GetStarted, "welcome.get_started"),
            (WelcomeTab::Workspace, "welcome.workspace"),
            (WelcomeTab::News, "welcome.whats_new"),
            (WelcomeTab::Learn, "welcome.learn"),
            (WelcomeTab::Templates, "welcome.templates"),
        ]
        .map(|(tab, key)| {
            let response = ui
                .selectable_label(
                    app.welcome_tab == tab,
                    egui::RichText::new(tr(key)).size(14.0),
                )
                .rich_tip(tr(key));
            super::keyboard_actions::mark(ui, &response);
            if response.clicked() {
                remember_entry(app, tab);
            }
            response
        });
        // Get Started registers its quick actions below. Other pages enter at the tabs.
        if app.welcome_tab != WelcomeTab::GetStarted {
            super::tab_focus::set_welcome_actions(ui.ctx(), &tabs);
        }
    });
    ui.separator();
}

/// Like Options, follow the system only after an explicit choice.
fn language_picker(app: &mut App, ui: &mut Ui) {
    use crate::i18n::{language, LANGUAGES, SYSTEM};
    let current = language();
    let follows = app.settings.language == SYSTEM;
    let name = LANGUAGES
        .iter()
        .find(|(code, _)| *code == current)
        .map_or(current.as_str(), |(_, name)| *name);
    let shown = if follows {
        format!("{} ({name})", tr("options.language_system"))
    } else {
        name.to_string()
    };
    ui.spacing_mut().interact_size.y = 28.0;
    let mut picked = None;
    let response = super::keynav::ComboBox::from_id_salt("welcome_language")
        .named("options.language")
        .width(ui.available_width().min(200.0))
        .truncate()
        .selected_text(shown)
        .show_ui(ui, |ui| {
            if ui
                .selectable_label(follows, tr("options.language_system"))
                .clicked()
            {
                picked = Some(SYSTEM);
            }
            ui.separator();
            for (code, label) in LANGUAGES {
                if ui.selectable_label(!follows && code == current, label).clicked() {
                    picked = Some(code);
                }
            }
        })
        .response
        .rich_tip(super::tips::pair("options.language", "options.language_tip"));
    super::keyboard_actions::mark(ui, &response);
    if let Some(choice) = picked {
        choose_language(app, ui.ctx(), choice);
    }
}

fn choose_language(app: &mut App, ctx: &egui::Context, choice: &str) {
    let code = if choice == crate::i18n::SYSTEM {
        crate::i18n::system_language()
    } else {
        choice
    };
    #[cfg(not(target_arch = "wasm32"))]
    let previous = crate::i18n::language();
    crate::i18n::set_language(code);
    app.settings.language = choice.to_owned();
    app.settings.save();
    #[cfg(not(target_arch = "wasm32"))]
    crate::theme::language_changed(ctx, &previous, code);
    ctx.request_repaint();
}

/// A single measured line, including its ellipsis. The full label is
/// available from the card's tooltip and accessibility name.
fn card_line(
    painter: &egui::Painter,
    at: egui::Pos2,
    width: f32,
    text: String,
    size: f32,
    color: egui::Color32,
) {
    if width <= 0.0 || text.is_empty() {
        return;
    }
    let mut job = egui::text::LayoutJob::simple_singleline(
        text,
        egui::FontId::proportional(size),
        color,
    );
    job.wrap = egui::text::TextWrapping::truncate_at_width(width);
    let galley = painter.layout_job(job);
    painter.galley(at - egui::vec2(0.0, galley.size().y / 2.0), galley, color);
}

fn card_frame(ui: &Ui, response: &egui::Response, enabled: bool) {
    let hot = enabled && (response.hovered() || response.has_focus());
    let fill = if hot { Tokens::tool_hover() } else { Tokens::field() };
    let border = if hot { crate::theme::link_color() } else { Tokens::border() };
    ui.painter().rect(
        response.rect,
        5.0,
        fill,
        egui::Stroke::new(1.0, border),
        egui::StrokeKind::Inside,
    );
    super::keyboard_actions::mark(ui, response);
}

fn start_card(
    ui: &mut Ui,
    icon: icons::Action,
    title: String,
    subtitle: String,
    template: Option<&crate::templates::Template>,
) -> bool {
    let size = egui::vec2(ui.available_width().max(0.0), 52.0);
    let (rect, resp) = ui.allocate_exact_size(size, egui::Sense::click());
    card_frame(ui, &resp, true);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, resp.enabled(), &title));
    if ui.is_rect_visible(rect) {
        let painter = ui.painter_at(rect);
        let center = egui::pos2(rect.left() + 24.0, rect.center().y);
        if let Some(tex) = template.and_then(|t| super::template_dialog::thumbnail(ui.ctx(), t)) {
            let frame = egui::Rect::from_center_size(center, egui::Vec2::splat(36.0));
            card_image(&painter, frame, &tex);
        } else {
            let glyph = egui::Rect::from_center_size(center, egui::Vec2::splat(24.0));
            icons::draw_action(&painter, glyph, icon, crate::theme::link_color());
        }
        let x = rect.left() + 48.0;
        let w = rect.right() - x - 8.0;
        let y = if subtitle.is_empty() { center.y } else { center.y - 8.0 };
        card_line(&painter, egui::pos2(x, y), w, title.clone(), 13.0, Tokens::text());
        card_line(
            &painter,
            egui::pos2(x, center.y + 10.0),
            w,
            subtitle.clone(),
            11.0,
            Tokens::text_dim(),
        );
    }
    resp.rich_tip(format!("{title}\n{subtitle}")).clicked()
}

fn candidates<T: Copy>(ui: &mut Ui, values: &mut Vec<T>, label: impl Fn(T) -> String) {
    if let [value] = values.as_slice() {
        ui.strong(label(*value));
        return;
    }
    let chosen = values
        .iter()
        .copied()
        .find(|&value| ui.selectable_label(false, label(value)).clicked());
    if let Some(value) = chosen {
        values.clear();
        values.push(value);
    }
}

fn brief_card(ui: &mut Ui, q: &mut crate::quick_start::Start) -> bool {
    use crate::quick_start::{
        brief::{Brief, Source},
        ProductKind,
    };
    use crate::ui::btn_icons::Ib;
    if ui
        .add_enabled(
            !q.note.trim().is_empty(),
            Ib::with_text("dialog.find", tr("welcome.detect")),
        )
        .clicked()
    {
        q.detected = Some(Brief::parse(&q.note));
    }
    let Some(brief) = &mut q.detected else {
        return false;
    };
    if brief.empty() {
        ui.label(tr("welcome.no_fields"));
        return false;
    }
    ui.group(|ui| {
        if brief.conflicts() {
            ui.colored_label(ui.visuals().warn_fg_color, tr("welcome.resolve"));
        }
        ui.horizontal_wrapped(|ui| {
            candidates(ui, &mut brief.kinds, |kind| {
                tr(match kind {
                    ProductKind::Poster => "welcome.poster",
                    ProductKind::Card => "welcome.tpl_business_card",
                    ProductKind::Label => "welcome.label",
                    ProductKind::Other => "assistant.kind_other",
                })
                .to_string()
            });
            candidates(ui, &mut brief.sizes, |(w, h)| format!("{w} × {h} mm"));
            if !brief.quantities.is_empty() {
                ui.label(tr("print.copies"));
                candidates(ui, &mut brief.quantities, |n| n.to_string());
            }
        });
        if !brief.sources.is_empty() {
            ui.horizontal_wrapped(|ui| {
                ui.label(tr("tpl.source"));
                candidates(ui, &mut brief.sources, |source| {
                    tr(match source {
                        Source::Table => "tool.table",
                        Source::Manual => "welcome.manual_source",
                        Source::Image => "aigen.source",
                    })
                    .to_string()
                });
            });
        }
        if ui
            .add_enabled(!brief.conflicts(), Ib::new("docker.apply"))
            .clicked()
        {
            brief.apply(&mut q.draft);
        }
    });
    brief.conflicts()
}

fn quick_actions(app: &mut App, ui: &mut Ui, stacked: bool) {
    use crate::quick_start::{clear, save, ProductKind as Kind};
    use crate::ui::btn_icons::Ib;
    use crate::ui::dialogs::Dialog;
    ui.horizontal_wrapped(|ui| {
        ui.strong(tr("welcome.quick"));
        ui.add(egui::Label::new(tr("welcome.drag_here")).wrap());
    });
    let keys = [
        "welcome.brief",
        "welcome.sheet",
        "welcome.existing",
        "welcome.resume",
    ];
    let width = if stacked { ui.available_width() } else { 116.0 };
    let buttons = keys.map(|key| {
        Ib::new(key)
            .selected(key == "welcome.brief")
            .min_size(egui::vec2(width, 28.0))
    });
    let responses = if stacked {
        buttons.map(|button| {
            let response = ui.add(button);
            super::keyboard_actions::mark(ui, &response);
            response
        })
    } else {
        super::keyboard_actions::row(ui, buttons)
    };
    super::tab_focus::set_welcome_actions(ui.ctx(), &responses);
    let was_editing = app.quick.editing;
    for (i, (response, key)) in responses.into_iter().zip(keys).enumerate() {
        if response.rich_tip(tr(key)).clicked() {
            match i {
                0 => app.quick.editing = true,
                1 => {
                    app.dialog = Dialog::TableShapes(Box::new(crate::table_shapes::TableShapes {
                        from_welcome: true,
                        gap_mm: 5.,
                        ..Default::default()
                    }))
                }
                2 => app.open_dialog(),
                _ => app.quick.resume(),
            }
        }
    }
    ui.add_space(14.);
    if !app.quick.editing {
        return;
    }
    let mut open = true;
    let mut create = false;
    let q = &mut app.quick;
    egui::Window::new(tr("welcome.brief"))
        .id(egui::Id::new("quick_order"))
        .open(&mut open)
        .collapsible(false)
        .default_width(420.)
        .vscroll(true)
        .show(ui.ctx(), |ui| {
            ui.label(tr("welcome.local_note"));
            let note = ui.add(
                egui::TextEdit::multiline(&mut q.note)
                    .desired_rows(2)
                    .desired_width(f32::INFINITY)
                    .char_limit(2048),
            );
            // Move Tab navigation off the Welcome buttons. Focus after the edit
            // so the Enter that opened the window cannot insert a newline.
            if !was_editing {
                note.request_focus();
            }
            if note.changed() {
                q.detected = None;
            }
            let before = q.draft.clone();
            let unresolved = brief_card(ui, q);
            ui.horizontal_wrapped(|ui| {
                for (kind, key) in [
                    (Kind::Poster, "welcome.poster"),
                    (Kind::Card, "welcome.tpl_business_card"),
                    (Kind::Label, "welcome.label"),
                    (Kind::Other, "assistant.kind_other"),
                ] {
                    ui.selectable_value(&mut q.draft.kind, kind, tr(key));
                }
            });
            ui.horizontal_wrapped(|ui| {
                ui.label(tr("fxp.width"));
                ui.add(
                    egui::DragValue::new(&mut q.draft.width_mm)
                        .range(0..=100000)
                        .suffix(" mm"),
                );
                ui.label(tr("fxp.height"));
                ui.add(
                    egui::DragValue::new(&mut q.draft.height_mm)
                        .range(0..=100000)
                        .suffix(" mm"),
                );
                ui.label(tr("print.copies"));
                ui.add(egui::DragValue::new(&mut q.draft.quantity).range(0..=1000000));
            });
            if q.draft != before {
                q.saved = false;
            }
            ui.separator();
            ui.horizontal_wrapped(|ui| {
                if ui
                    .add_enabled(
                        !unresolved,
                        Ib::with_text("print.sheet_save", tr("dialog.save")),
                    )
                    .clicked()
                {
                    q.failed = save(&q.draft).is_err();
                    q.saved = !q.failed;
                }
                if ui
                    .add(Ib::with_text("shelf.delete_folder", tr("docker.clear")))
                    .clicked()
                {
                    if clear().is_ok() {
                        *q = Default::default();
                        q.editing = true;
                    } else {
                        q.failed = true;
                    }
                }
                create = ui
                    .add_enabled(
                        !unresolved && q.draft.width_mm > 0 && q.draft.height_mm > 0,
                        Ib::new("welcome.create_order"),
                    )
                    .clicked();
            });
            if q.failed {
                ui.colored_label(ui.visuals().error_fg_color, tr("welcome.draft_error"));
            } else if q.saved {
                ui.label(tr("paper.group_saved"));
            }
        });
    q.editing = open && !create;
    if create {
        let order = app.quick.draft.clone();
        let mut st = crate::new_document::NewDocState::from_settings(
            &app.settings.new_document,
            app.peek_untitled_name(),
        );
        st.settings.mark_custom();
        let v = &mut st.settings.values;
        v.width_mm = order.width_mm.into();
        v.height_mm = order.height_mm.into();
        v.units = "mm".into();
        v.page_size = crate::new_document::CUSTOM.into();
        app.dialog = Dialog::NewDocument(st);
    }
}

/// Equal columns keep long translations inside the viewport at high zoom.
fn quick_tools(app: &mut App, ui: &mut Ui) {
    use super::menus::fangcun::START;

    ui.strong(format!("{} · {}", tr("menu.fangcun"), tr("welcome.quick_tools")));
    let gap = 4.0;
    let available = ui.available_width();
    let columns = if available >= 560.0 {
        5
    } else if available >= 220.0 {
        2
    } else {
        1
    };
    let width = ((available + gap) / columns as f32 - gap).max(1.0);
    for row in START.chunks(columns) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            for &tool in row {
                let label = tr(tool.key());
                let reason = tool.blocked(app);
                let button = egui::Button::new(label.as_str())
                    .truncate()
                    .min_size(egui::vec2(width, 26.0));
                let r = ui.add_enabled_ui(reason.is_none(), |ui| {
                    ui.add_sized([width, 26.0], button)
                }).inner;
                super::keyboard_actions::mark(ui, &r);
                if let Some(key) = reason {
                    r.rich_disabled_tip(tr(key));
                } else if r.rich_tip(label).clicked() {
                    tool.open(app, ui);
                }
            }
        });
    }
    ui.add_space(6.0);
}

fn get_started(app: &mut App, ui: &mut Ui, stacked: bool) {
    use super::btn_icons::Ib;
    if app.settings.welcome_entry.is_none() {
        ui.horizontal_wrapped(|ui| {
            ui.strong(tr("welcome.learn_1_title"));
            if ui.add(Ib::new("dialog.skip")).rich_tip(tr("dialog.skip")).clicked() {
                remember_entry(app, WelcomeTab::GetStarted);
            }
            if ui
                .add(Ib::with_text("dialog.open_entry", tr("welcome.open_document")))
                .rich_tip(tr("welcome.open_document"))
                .clicked()
            {
                remember_entry(app, WelcomeTab::GetStarted);
                app.open_dialog();
            }
        });
        ui.add(egui::Label::new(tr("welcome.learn_1_body")).wrap());
    }
    // Share the top band on wide windows so recent files stay within
    // reach of the wheel even when the first-visit guide is visible.
    if !stacked && ui.available_width() >= 1120.0 + ui.spacing().item_spacing.x {
        ui.columns(2, |columns| {
            quick_actions(app, &mut columns[0], false);
            quick_tools(app, &mut columns[1]);
        });
    } else {
        quick_actions(app, ui, stacked);
        quick_tools(app, ui);
    }
    if stacked {
        start_buttons(app, ui);
        if !crate::files::WEB {
            ui.add_space(12.0);
            recent_documents(app, ui, true);
        }
        featured_templates(app, ui);
        // The one-time thanks card waits until there is room for it.
        if ui.available_width() >= 240.0 {
            super::thanks::welcome_card(app, ui);
        }
        return;
    }
    ui.horizontal_top(|ui| {
        ui.add_space(WELCOME_SIDE_MARGIN);
        ui.vertical(|ui| {
            ui.set_width(260.0);
            start_buttons(app, ui);
            if !crate::files::WEB {
                featured_templates(app, ui);
            }
            super::thanks::welcome_card(app, ui);
        });
        ui.add_space(24.0);
        ui.vertical(|ui| {
            // A browser keeps no recent documents. Give templates their
            // own column there, without looking up any local file names.
            if crate::files::WEB {
                ui.set_width(260.0);
                featured_templates(app, ui);
            } else {
                ui.set_max_width((ui.available_width() - WELCOME_SIDE_MARGIN).max(0.0));
                recent_documents(app, ui, false);
            }
        });
    });
}

/// New Document, New From Template, Open and the shortcuts hint.
fn start_buttons(app: &mut App, ui: &mut Ui) {
    if start_card(
        ui,
        icons::Action::New,
        tr("welcome.new_document"),
        crate::shortcuts::shown("Ctrl+N".into()),
        None,
    ) {
        app.request_new_document();
    }
    if start_card(
        ui,
        icons::Action::Template,
        tr("welcome.new_from_template"),
        tr("tpl.more"),
        None,
    ) {
        app.open_template_dialog();
    }
    if start_card(
        ui,
        icons::Action::Open,
        tr("welcome.open_document"),
        crate::shortcuts::shown("Ctrl+O".into()),
        None,
    ) {
        app.open_dialog();
    }
    // A touch screen without keys gets the gestures instead (#1691).
    let hint = if crate::touch_modifiers::offered(ui.ctx()) {
        "welcome.touch_hint"
    } else {
        "welcome.shortcuts_hint"
    };
    ui.label(
        egui::RichText::new(tr(hint))
            .color(Tokens::text_dim())
            .size(11.0),
    );
}

/// Open the same unsaved drawing from the start page or the Templates tab.
pub(super) fn open_template(app: &mut App, template: &crate::templates::Template) {
    let name = app.next_untitled_name();
    if let Some(doc) = crate::templates::document(template, &name) {
        app.open_document(doc, None);
    } else {
        app.status = trf("status.template_unreadable", &[("n", &template.name)]);
    }
}

fn featured_templates(app: &mut App, ui: &mut Ui) {
    use crate::templates::Category;
    ui.strong(tr("welcome.templates"));
    let list = crate::templates::built_in();
    for category in [Category::BusinessCards, Category::Posters] {
        if let Some(template) = list.iter().find(|t| t.category == category) {
            if start_card(
                ui,
                icons::Action::Template,
                template.name.clone(),
                tr(category.key()),
                Some(template),
            ) {
                open_template(app, template);
            }
        }
    }
}

/// The recent documents heading, list and Clear button; the list scrolls
/// on its own except on a `phone`, whose whole page scrolls.
fn recent_documents(app: &mut App, ui: &mut Ui, phone: bool) {
    ui.strong(tr("welcome.recent_documents"));
    // The pinned documents first, then the rest from the most recent
    // (#486); the list is as long as Options > General keeps, plus the
    // pinned ones it holds on to.
    let recent: Vec<RecentFile> = app.settings.recent_sorted();
    if recent.is_empty() {
        super::panel_components::SectionCard::frame().show(ui, |ui| {
            ui.label(tr("welcome.no_recent"));
            ui.label(egui::RichText::new(tr("welcome.recent_hint")).color(Tokens::text_dim()));
        });
        return;
    }
    ui.add_space(4.0);
    // The list has a scroll area of its own, as tall as the window
    // leaves under the heading, less the Clear button and a margin
    // (#1383); the heading, the button and the left column stay put. On
    // a phone the whole page scrolls instead.
    let clear = ui.spacing().interact_size.y + ui.spacing().item_spacing.y;
    let mut actions = Vec::new();
    // With room, a table across the window: name, location, size and
    // the last edit (#1675); else (a phone, a narrow window) the name
    // over the folder.
    let table = !phone && ui.available_width() >= TABLE_MIN_WIDTH;
    let tz = jiff::tz::TimeZone::system();
    let look = RowLook {
        table,
        tz: &tz,
        format: DisplayFormat::current(),
    };
    if app.settings.recent_as_tiles {
        // On small screens each tile gets the full width of one row.
        if phone {
            for r in &recent {
                let width = ui.available_width();
                actions.push((recent_tile(app, ui, r, width), r.clone()));
            }
        } else {
            let height = (ui.available_height() - clear - 12.0).max(RECENT_TILE.y);
            egui::ScrollArea::vertical()
                .id_salt("welcome_recent_list")
                .max_height(height)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = egui::vec2(8.0, 8.0);
                        for r in &recent {
                            actions.push((recent_tile(app, ui, r, RECENT_TILE.x), r.clone()));
                        }
                    });
                });
        }
    } else if phone {
        for r in &recent {
            actions.push((recent_row(app, ui, r, &look), r.clone()));
        }
    } else {
        if table {
            table_header(ui);
        }
        let header = if table { TABLE_HEADER_H } else { 0.0 };
        let height = (ui.available_height() - clear - 12.0 - header).max(RECENT_ROW_HEIGHT);
        egui::ScrollArea::vertical()
            .id_salt("welcome_recent_list")
            .max_height(height)
            .auto_shrink([!table, true])
            .show(ui, |ui| {
                for r in &recent {
                    actions.push((recent_row(app, ui, r, &look), r.clone()));
                }
            });
    }
    for (action, r) in actions {
        match action {
            RecentAction::None => {}
            RecentAction::Open => {
                app.open_path(r.path.clone());
                app.show_welcome = false;
            }
            RecentAction::Remove => app.remove_recent(&r.path),
            RecentAction::Pin => {
                if let Some(i) = app.settings.recent_files.iter().position(|p| p == &r.path) {
                    app.settings.pin(i, !r.pinned);
                    app.settings.save();
                }
            }
        }
    }
    if !app.settings.recent_files.is_empty()
        && ui
            .small_button(tr("menu.file.clear_recent"))
            .rich_tip(tr("menu.file.clear_recent"))
            .clicked()
    {
        app.settings.recent_files.clear();
        app.settings.recent_pinned.clear();
        app.settings.save();
        crate::thumbnails::clear();
        app.recent_thumbs.clear();
    }
}

/// What a click on a recent document's row asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RecentAction {
    None,
    Open,
    /// Pin it to the top of the list, or take the pin back (#486).
    Pin,
    /// Take it off the list (the x on the row, or the row's right-click
    /// menu), #1152.
    Remove,
}

/// The id of the recent documents row of `path`.
pub(crate) fn recent_row_id(path: &std::path::Path) -> egui::Id {
    egui::Id::new(("welcome_recent_row", path))
}

/// The id of the x that takes `path` off the recent documents list.
pub(crate) fn remove_recent_id(path: &std::path::Path) -> egui::Id {
    egui::Id::new(("welcome_recent_remove", path))
}

/// The id of the pin toggle of `path` on the recent documents list.
pub(crate) fn pin_recent_id(path: &std::path::Path) -> egui::Id {
    egui::Id::new(("welcome_recent_pin", path))
}

/// The room left of the start buttons and right of the recent documents
/// on a desktop (#2867).
const WELCOME_SIDE_MARGIN: f32 = 24.0;
const RECENT_ROW_HEIGHT: f32 = 56.0;
/// The recent documents' thumbnail.
const RECENT_THUMB: egui::Vec2 = egui::vec2(64.0, 48.0);
/// The size of a recent document's tile in the grid (D#5496).
const RECENT_TILE: egui::Vec2 = egui::vec2(168.0, 168.0);
/// The room the remove button takes at a row's right.
const RECENT_X: f32 = 20.0;
/// The width from which the recent documents show as a table (#1675).
const TABLE_MIN_WIDTH: f32 = 560.0;
/// The table's header row.
const TABLE_HEADER_H: f32 = 20.0;
/// The table's columns after the thumbnail: their keys and shares of the
/// width.
const TABLE_COLUMNS: [(&str, f32); 4] = [
    ("welcome.col_name", 0.32),
    ("welcome.col_location", 0.38),
    ("welcome.col_size", 0.12),
    ("welcome.col_modified", 0.18),
];

/// How the recent rows are laid out this frame.
struct RowLook<'a> {
    table: bool,
    format: DisplayFormat,
    /// The time zone the last edits are shown in.
    tz: &'a jiff::tz::TimeZone,
}

/// The left edges and widths of the table's columns in a row spanning
/// `left..right`.
fn table_columns(left: f32, right: f32) -> [(f32, f32); 4] {
    let x0 = left + 4.0 + RECENT_THUMB.x + 10.0;
    // Reserve both the pin and the remove control, even before hover.
    let w = (right - 2.0 * RECENT_X - 8.0 - x0).max(0.0);
    let mut x = x0;
    TABLE_COLUMNS.map(|(_, share)| {
        let col = (x, w * share);
        x += w * share;
        col
    })
}

/// The table's header: the columns' names over them.
fn table_header(ui: &mut Ui) {
    let (rect, _) = ui.allocate_exact_size(
        egui::vec2(ui.available_width(), TABLE_HEADER_H),
        egui::Sense::hover(),
    );
    let painter = ui.painter();
    for ((key, _), (x, w)) in TABLE_COLUMNS
        .iter()
        .zip(table_columns(rect.left(), rect.right()))
    {
        card_line(
            painter,
            egui::pos2(x, rect.center().y),
            w - 6.0,
            tr(key),
            11.0,
            Tokens::text_dim(),
        );
    }
    painter.hline(
        rect.x_range(),
        rect.bottom() - 0.5,
        egui::Stroke::new(1.0, Tokens::border()),
    );
}

/// Keep the drawing's aspect ratio in cards of any width.
fn card_image(painter: &egui::Painter, frame: egui::Rect, texture: &egui::TextureHandle) {
    let size = texture.size_vec2();
    let scale = (frame.width() / size.x.max(1.0)).min(frame.height() / size.y.max(1.0));
    let image = egui::Rect::from_center_size(frame.center(), size * scale);
    painter.rect_filled(image, 0.0, Tokens::PAGE);
    painter.image(
        texture.id(),
        image,
        egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0)),
        Tokens::PAGE,
    );
    painter.rect_stroke(
        image,
        0.0,
        egui::Stroke::new(1.0, Tokens::border()),
        egui::StrokeKind::Inside,
    );
}

fn recent_preview(app: &mut App, ui: &Ui, path: &std::path::Path, frame: egui::Rect, exists: bool) {
    if !ui.is_rect_visible(frame) {
        return;
    }
    if let Some(texture) = exists.then(|| app.recent_thumbnail(ui.ctx(), path)).flatten() {
        card_image(ui.painter(), frame, &texture);
    } else {
        // A drawing with no cached preview still has an identifiable icon.
        let side = 24.0_f32.min(frame.width());
        icons::draw_action(
            ui.painter(),
            egui::Rect::from_center_size(frame.center(), egui::Vec2::splat(side)),
            icons::Action::Open,
            Tokens::icon_off(),
        );
    }
}

fn recent_folder(path: &std::path::Path, width: f32) -> String {
    // A picker URI is not a folder. Keep the beginning and end of a
    // regular folder, without the Windows device prefix (#3812, #486).
    let Some(folder) = path.parent().filter(|_| !crate::files::is_document_path(path)) else {
        return String::new();
    };
    let text = crate::files::plain_path(folder).display().to_string();
    let advance = if text.is_ascii() { 6.0 } else { 11.0 };
    crate::files::elide_middle(&text, (width / advance).clamp(3.0, 48.0) as usize)
}

fn recent_size(bytes: u64, format: DisplayFormat) -> String {
    let size = crate::export::human_size(usize::try_from(bytes).unwrap_or(usize::MAX));
    if let Some((number, unit)) = size.split_once(' ') {
        format!("{} {unit}", format.number(number))
    } else {
        size
    }
}

/// A row retains the size and date columns when there is room (#1675).
fn recent_row(app: &mut App, ui: &mut Ui, r: &RecentFile, look: &RowLook) -> RecentAction {
    const X: f32 = RECENT_X;
    let path = &r.path;
    // Presence checks still run off the window thread (#1388).
    let exists = crate::file_presence::exists(path, Some(ui.ctx()));
    let row = egui::vec2(ui.available_width().max(0.0), RECENT_ROW_HEIGHT);
    let (rect, _) = ui.allocate_exact_size(row, egui::Sense::hover());
    let resp = ui.interact(rect, recent_row_id(path), egui::Sense::click());
    let on_row = ui.rect_contains_pointer(rect);
    card_frame(ui, &resp, exists);
    let thumb_width = RECENT_THUMB.x.min((rect.width() * 0.22).max(0.0));
    let frame = egui::Rect::from_min_size(
        rect.min + egui::vec2(4.0, 4.0),
        egui::vec2(thumb_width, RECENT_THUMB.y),
    );
    recent_preview(app, ui, path, frame, exists);
    let painter = ui.painter();
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_default();
    let color = if exists {
        Tokens::text()
    } else {
        Tokens::text_dim()
    };
    if look.table {
        // Each text kept to its column; size and date as the disk last
        // said (read on the worker thread that checks the file is
        // there), empty for a missing file.
        let info = exists
            .then(|| crate::file_presence::info(path))
            .flatten()
            .unwrap_or_default();
        let size = info
            .size
            .map(|b| recent_size(b, look.format))
            .unwrap_or_default();
        let date = info
            .modified
            .map(|t| look.format.date_time(t, look.tz))
            .unwrap_or_default();
        let columns = table_columns(rect.left(), rect.right());
        let cells = [
            (name, 13.0, color),
            (recent_folder(path, columns[1].1 - 6.0), 11.0, Tokens::text_dim()),
            (size, 11.0, Tokens::text_dim()),
            (date, 11.0, Tokens::text_dim()),
        ];
        for ((text, size, c), (x, w)) in cells.into_iter().zip(columns) {
            card_line(painter, egui::pos2(x, rect.center().y), w - 6.0, text, size, c);
        }
    } else {
        let x = frame.right() + 8.0;
        let w = rect.right() - 2.0 * X - 8.0 - x;
        card_line(painter, egui::pos2(x, rect.center().y - 9.0), w, name, 13.0, color);
        card_line(
            painter,
            egui::pos2(x, rect.center().y + 10.0),
            w,
            recent_folder(path, w),
            11.0,
            Tokens::text_dim(),
        );
    }
    let xr = egui::Rect::from_center_size(
        egui::pos2(rect.right() - X / 2.0 - 4.0, rect.center().y),
        egui::vec2(X, X),
    );
    let pr = egui::Rect::from_center_size(
        egui::pos2(rect.right() - X / 2.0 - 4.0 - X, rect.center().y),
        egui::vec2(X, X),
    );
    recent_actions(app, ui, r, resp, on_row.then_some(xr), Some(pr), exists)
}

/// What the pointer asks of a recent document's row or tile: the x at
/// `remove` (shown while the pointer is on it), Remove from List in the
/// right-click menu, or a click that opens it.
fn recent_actions(
    app: &mut App,
    ui: &mut Ui,
    r: &RecentFile,
    resp: egui::Response,
    remove: Option<egui::Rect>,
    pin: Option<egui::Rect>,
    exists: bool,
) -> RecentAction {
    let path = &r.path;
    let mut action = RecentAction::None;
    let pin_key = if r.pinned {
        "ui.recent_unpin"
    } else {
        "ui.recent_pin"
    };
    // The pin and remove controls take their clicks before the card.
    if let Some(pr) = pin {
        let pinr = ui
            .interact(pr, pin_recent_id(path), egui::Sense::click())
            .rich_tip(super::tips::keyed(pin_key));
        pinr.widget_info(|| {
            egui::WidgetInfo::labeled(egui::WidgetType::Button, pinr.enabled(), tr(pin_key))
        });
        super::keyboard_actions::mark(ui, &pinr);
        let p = ui.painter();
        if r.pinned || pinr.hovered() {
            p.rect_filled(pr, 3.0, Tokens::tool_hover());
        }
        p.text(
            pr.center(),
            egui::Align2::CENTER_CENTER,
            "\u{1F4CC}",
            egui::FontId::proportional(11.0),
            if r.pinned {
                Tokens::text()
            } else {
                Tokens::text_dim()
            },
        );
        if pinr.clicked() {
            action = RecentAction::Pin;
        }
    }
    // The x shows only while the pointer is on the row; added after the
    // row, it takes the click before the row does.
    if let Some(xr) = remove {
        let x = ui
            .interact(xr, remove_recent_id(path), egui::Sense::click())
            .rich_tip(super::tips::keyed("welcome.remove_recent"));
        x.widget_info(|| {
            egui::WidgetInfo::labeled(
                egui::WidgetType::Button,
                x.enabled(),
                tr("welcome.remove_recent"),
            )
        });
        let p = ui.painter();
        if x.hovered() {
            p.rect_filled(xr, 3.0, Tokens::border());
        }
        let c = xr.center();
        let s = egui::Stroke::new(
            1.5,
            if x.hovered() {
                Tokens::text()
            } else {
                Tokens::text_dim()
            },
        );
        p.line_segment([c + egui::vec2(-4.0, -4.0), c + egui::vec2(4.0, 4.0)], s);
        p.line_segment([c + egui::vec2(-4.0, 4.0), c + egui::vec2(4.0, -4.0)], s);
        if x.clicked() {
            action = RecentAction::Remove;
        }
    }
    crate::ui::context_menus::filter_popup(
        egui::Popup::context_menu(&resp),
        &app.settings.context_menus,
        "recent_file",
    )
    .show(|ui| {
        let _menu =
            crate::ui::context_menus::Scope::new(&app.settings.context_menus, "recent_file");
        if crate::ui::context_menus::show_item(ui, pin_key)
            && ui
                .ibutton(pin_key)
                .rich_tip(crate::ui::tips::keyed(pin_key))
                .clicked()
        {
            action = RecentAction::Pin;
            ui.close();
        }
        if crate::ui::context_menus::show_item(ui, "welcome.remove_recent")
            && ui
                .ibutton("welcome.remove_recent")
                .rich_tip(crate::ui::tips::keyed("welcome.remove_recent"))
                .clicked()
        {
            action = RecentAction::Remove;
            ui.close();
        }
    });
    resp.widget_info(|| {
        egui::WidgetInfo::labeled(
            egui::WidgetType::Button,
            exists && resp.enabled(),
            path.file_name().unwrap_or_default().to_string_lossy(),
        )
    });
    let resp = resp.rich_tip_with(|| {
        if crate::files::is_document_path(path) {
            path.file_name().unwrap_or_default().to_string_lossy().into_owned()
        } else {
            crate::files::plain_path(path).display().to_string()
        }
    });
    if action == RecentAction::None && exists && resp.clicked() {
        action = RecentAction::Open;
    }
    action
}

/// A tile keeps the same pin, remove and context actions as a row.
fn recent_tile(app: &mut App, ui: &mut Ui, r: &RecentFile, width: f32) -> RecentAction {
    let path = &r.path;
    let exists = crate::file_presence::exists(path, Some(ui.ctx()));
    let size = egui::vec2(width.max(0.0), RECENT_TILE.y);
    let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
    let resp = ui.interact(rect, recent_row_id(path), egui::Sense::click());
    let on_tile = ui.rect_contains_pointer(rect);
    card_frame(ui, &resp, exists);
    let frame = egui::Rect::from_min_size(
        rect.min + egui::vec2(4.0, 4.0),
        egui::vec2((width - 8.0).max(0.0), 120.0),
    );
    recent_preview(app, ui, path, frame, exists);
    let x = rect.left() + 8.0;
    let w = rect.width() - 16.0;
    card_line(
        ui.painter(),
        egui::pos2(x, frame.bottom() + 11.0),
        w,
        path.file_name().unwrap_or_default().to_string_lossy().into_owned(),
        12.0,
        if exists { Tokens::text() } else { Tokens::text_dim() },
    );
    card_line(
        ui.painter(),
        egui::pos2(x, frame.bottom() + 29.0),
        w,
        recent_folder(path, w),
        11.0,
        Tokens::text_dim(),
    );
    let xr = egui::Rect::from_min_size(
        egui::pos2(frame.right() - RECENT_X - 2.0, frame.top() + 2.0),
        egui::vec2(RECENT_X, RECENT_X),
    );
    let pr = egui::Rect::from_min_size(
        egui::pos2(frame.right() - 2.0 * RECENT_X - 4.0, frame.top() + 2.0),
        egui::vec2(RECENT_X, RECENT_X),
    );
    recent_actions(app, ui, r, resp, on_tile.then_some(xr), Some(pr), exists)
}

fn workspace(app: &mut App, ui: &mut Ui) {
    ui.horizontal_top(|ui| {
        ui.add_space(24.0);
        ui.vertical(|ui| {
            ui.strong(tr("welcome.choose_workspace"));
            for (ws, key, desc) in [
                (
                    crate::app::Workspace::Default,
                    "menu.window.workspace_default",
                    "welcome.ws_default_desc",
                ),
                (
                    crate::app::Workspace::Lite,
                    "menu.window.workspace_lite",
                    "welcome.ws_lite_desc",
                ),
                (
                    crate::app::Workspace::Essential,
                    "menu.window.workspace_essential",
                    "welcome.ws_essential_desc",
                ),
                (
                    crate::app::Workspace::Classic,
                    "menu.window.workspace_classic",
                    "welcome.ws_classic_desc",
                ),
                (
                    crate::app::Workspace::Illustration,
                    "menu.window.workspace_illustration",
                    "welcome.ws_illustration_desc",
                ),
                (
                    crate::app::Workspace::PageLayout,
                    "menu.window.workspace_page_layout",
                    "welcome.ws_page_layout_desc",
                ),
                (
                    crate::app::Workspace::Touch,
                    "menu.window.workspace_touch",
                    "welcome.ws_touch_desc",
                ),
            ] {
                ui.horizontal_wrapped(|ui| {
                    if ui
                        .selectable_label(
                            app.workspace == ws && !app.custom_workspace_on,
                            egui::RichText::new(tr(key)).size(13.0),
                        )
                        .clicked()
                    {
                        app.pick_workspace(ws);
                        app.save_settings();
                    }
                    ui.label(
                        egui::RichText::new(tr(desc))
                            .color(Tokens::text_dim())
                            .size(11.0),
                    );
                });
            }
            // The everyday commands and tools only, or all of them (#4569).
            ui.add_space(8.0);
            ui.horizontal_wrapped(|ui| {
                let mut simple = app.settings.simple_interface;
                if ui
                    .checkbox(
                        &mut simple,
                        egui::RichText::new(tr("menu.window.simple_interface")).size(13.0),
                    )
                    .changed()
                {
                    app.settings.simple_interface = simple;
                    app.save_settings();
                }
                ui.label(
                    egui::RichText::new(tr("welcome.simple_interface_desc"))
                        .color(Tokens::text_dim())
                        .size(11.0),
                );
            });
            ui.add_space(12.0);
            ui.strong(tr("options.language"));
            let current = crate::i18n::language();
            ui.horizontal_wrapped(|ui| {
                for (code, name) in crate::i18n::LANGUAGES {
                    if ui.selectable_label(current == code, name).clicked() {
                        choose_language(app, ui.ctx(), code);
                    }
                }
            });
        });
    });
}

/// The What's New history: a row per release, newest first and open, the
/// others closed; a row opens to its paragraph and a link to its release
/// page. Gives the address of a link clicked.
fn news(ui: &mut Ui) -> Option<String> {
    let mut open = None;
    ui.horizontal_top(|ui| {
        ui.add_space(24.0);
        ui.vertical(|ui| {
            ui.set_max_width(ui.available_width().min(640.0));
            for (i, r) in RELEASES.iter().take(HISTORY_LEN).enumerate() {
                ui.add_space(4.0);
                let heading = egui::RichText::new(news_heading(r)).strong().size(14.0);
                egui::CollapsingHeader::new(heading)
                    .id_salt(news_row_id(r.version))
                    .default_open(i == 0)
                    .show(ui, |ui| {
                        ui.add(egui::Label::new(tr(r.body)).selectable(true));
                        ui.add_space(2.0);
                        let url = release_page(r.version);
                        if ui
                            .link(tr("welcome.news.more"))
                            .on_hover_text(&url)
                            .clicked()
                        {
                            open = Some(url);
                        }
                    });
            }
        });
    });
    open
}

fn learn(ui: &mut Ui) {
    ui.horizontal_top(|ui| {
        ui.add_space(24.0);
        ui.vertical(|ui| {
            ui.set_max_width(ui.available_width().min(640.0));
            for (t, b) in [
                ("welcome.learn_1_title", "welcome.learn_1_body"),
                ("welcome.learn_2_title", "welcome.learn_2_body"),
                ("welcome.learn_3_title", "welcome.learn_3_body"),
                ("welcome.learn_4_title", "welcome.learn_4_body"),
                ("welcome.learn_5_title", "welcome.learn_5_body"),
            ] {
                ui.add_space(6.0);
                ui.label(egui::RichText::new(tr(t)).strong().size(14.0));
                ui.label(tr(b));
            }
        });
    });
}

fn templates(app: &mut App, ui: &mut Ui) {
    ui.horizontal_top(|ui| {
        ui.add_space(24.0);
        ui.vertical(|ui| {
            ui.strong(tr("welcome.templates"));
            let list = crate::templates::built_in();
            if let Some(i) = crate::ui::template_dialog::strip(ui, &list) {
                if let Some(t) = list.get(i) {
                    open_template(app, t);
                }
            }
            ui.add_space(6.0);
            if ui.ibutton("tpl.more").rich_tip(tr("tpl.more")).clicked() {
                app.open_template_dialog();
            }
            ui.add_space(12.0);
            ui.strong(tr("welcome.my_templates"));
            if ui
                .ibutton("welcome.open_template")
                .rich_tip(tr("welcome.open_template"))
                .clicked()
            {
                crate::files::Dialog::new()
                    .add_filter(tr("file.template"), &["tdt", "tdraw"])
                    .pick_file(app, |app, p| app.open_as_template(p));
            }
            if let Some(dir) = super::template_dialog::user_dir().filter(|_| !crate::files::WEB) {
                for template in crate::templates::user_templates(Some(dir.clone())) {
                    if let crate::templates::Source::File(path) = template.source {
                        if ui.button(&template.name).rich_tip(&template.name).clicked() {
                            app.open_as_template(path);
                        }
                    }
                }
                ui.label(
                    egui::RichText::new(trf(
                        "welcome.templates_folder",
                        &[("d", &dir.display().to_string())],
                    ))
                    .color(Tokens::text_dim())
                    .size(11.0),
                );
            }
        });
    });
}

#[cfg(test)]
#[path = "welcome_start_tests.rs"]
mod start_tests;

#[cfg(test)]
mod tests {
    use super::*;

    /// One frame of the Welcome Screen in a window 1200 x 600; the top of
    /// the New Document button's title as drawn.
    fn run(ctx: &egui::Context, app: &mut App, events: Vec<egui::Event>) -> Option<f32> {
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1200.0, 600.0),
            )),
            events,
            ..Default::default()
        };
        let mut out = ctx.run_ui(input, |ui| {
            egui::CentralPanel::default().show(ui, |ui| welcome_screen(app, ui));
        });
        out.textures_delta.clear();
        let title = tr("welcome.new_document");
        out.shapes.iter().find_map(|c| match &c.shape {
            egui::Shape::Text(t) if t.galley.text() == title => Some(t.pos.y),
            _ => None,
        })
    }

    #[test]
    fn tab_enters_restored_welcome_pages_and_prefers_quick_actions_on_get_started() {
        use crate::app::WelcomeTab::{GetStarted, Learn, Templates, Workspace};
        use egui::{Event, Key, Modifiers};

        for (start, direction, target) in [
            (Workspace, Modifiers::NONE, GetStarted),
            (Learn, Modifiers::SHIFT, Templates),
            (GetStarted, Modifiers::NONE, GetStarted),
        ] {
            let ctx = crate::theme::ui_context();
            let mut app = App::headless();
            app.settings.startup = crate::settings::Startup::WelcomeScreen;
            app.settings.welcome_entry = Some(start);
            app.settings.thanks_card_seen = true;
            app.settings.follow_text_size = false;
            app.open_on_start();
            let revision = app.engine.revision();
            let frame = |app: &mut App, events| {
                let mut input = egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(960., 960.) / 1.5,
                    )),
                    events,
                    ..Default::default()
                };
                input
                    .viewports
                    .entry(egui::ViewportId::ROOT)
                    .or_default()
                    .native_pixels_per_point = Some(1.5);
                let mut out = ctx.run_ui(input, |ui| crate::ui::root(app, ui));
                out.textures_delta.clear();
                assert_eq!(out.pixels_per_point, 1.5);
            };
            let press = |app: &mut App, key, modifiers| {
                for pressed in [true, false] {
                    let event = Event::Key {
                        key,
                        physical_key: None,
                        pressed,
                        repeat: false,
                        modifiers,
                    };
                    frame(app, vec![Event::ModifiersChanged(modifiers), event]);
                }
            };
            frame(&mut app, vec![]);
            assert_eq!(app.welcome_tab, start);
            assert!(ctx.memory(|m| m.focused().is_none()));
            press(&mut app, Key::Tab, direction);
            assert!(ctx.memory(|m| m.focused().is_some()), "{start:?}");
            press(&mut app, Key::Enter, Modifiers::NONE);
            assert_eq!(app.welcome_tab, target);
            assert_eq!(app.settings.welcome_entry, Some(target));
            assert_eq!(app.quick.editing, start == GetStarted);
            if start == GetStarted {
                frame(&mut app, vec![Event::Text("90 x 54 mm".into())]);
                assert_eq!(app.quick.note, "90 x 54 mm");
                let note = ctx.memory(|m| m.focused()).expect("order note");
                press(&mut app, Key::Tab, Modifiers::NONE);
                let next = ctx.memory(|m| m.focused()).expect("next order control");
                assert_ne!(next, note);
                assert_eq!(
                    ctx.read_response(next).expect("focused control").layer_id.id,
                    egui::Id::new("quick_order")
                );
            }
            assert!(!app.quick.saved && !app.quick.failed);
            assert!(app.selection.is_empty());
            assert_eq!(app.engine.revision(), revision);
        }
    }

    #[test]
    fn recent_sizes_and_release_dates_follow_the_language_without_changing_the_source() {
        let release = Release {
            version: "1.2.3",
            date: "2024-02-29",
            title: "welcome.title",
            body: "welcome.title",
        };
        for (language, size, date) in [
            ("en", "1,500.0 MB", "02/29/2024"),
            ("de", "1.500,0 MB", "29.02.2024"),
        ] {
            crate::i18n::with_thread_language(language, || {
                assert_eq!(recent_size(1500 * 1024 * 1024, DisplayFormat::current()), size);
                assert!(news_heading(&release).contains(date));
                assert_eq!(release.date, "2024-02-29");
            });
        }
    }

    /// #1675: with room, the recent documents are a table across the
    /// window under a header (name, location, size, last edit), the size
    /// and date read from the disk off the window's thread; a missing
    /// file shows neither.
    #[test]
    fn the_recent_documents_are_a_table_with_size_and_date() {
        crate::i18n::with_thread_language("en", check_recent_table);
    }

    fn check_recent_table() {
        if crate::files::WEB {
            return;
        }
        let dir = std::env::temp_dir().join(format!("td-recent-table-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("dir");
        let here = dir.join("here.tdraw");
        std::fs::write(&here, vec![0u8; 3000]).expect("write");
        let gone = dir.join("gone.tdraw");
        let mut app = App::headless();
        app.show_welcome = true;
        app.welcome_tab = WelcomeTab::GetStarted;
        app.settings.recent_files = vec![here.clone(), gone.clone()];
        let ctx = crate::theme::ui_context();
        let texts = |ctx: &egui::Context, app: &mut App| {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1200.0, 600.0),
                )),
                ..Default::default()
            };
            let mut out = ctx.run_ui(input, |ui| {
                egui::CentralPanel::default().show(ui, |ui| welcome_screen(app, ui));
            });
            out.textures_delta.clear();
            out.shapes
                .iter()
                .filter_map(|c| match &c.shape {
                    egui::Shape::Text(t) => Some(t.galley.text().to_string()),
                    _ => None,
                })
                .collect::<Vec<String>>()
        };
        let size = crate::export::human_size(3000);
        let mut shown = Vec::new();
        let start = std::time::Instant::now();
        while start.elapsed() < std::time::Duration::from_secs(10) {
            shown = texts(&ctx, &mut app);
            if shown.contains(&size) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        for key in [
            "welcome.col_name",
            "welcome.col_location",
            "welcome.col_size",
            "welcome.col_modified",
        ] {
            assert!(shown.contains(&tr(key)), "{key} heads a column");
        }
        assert!(shown.contains(&size), "the size: {shown:?}");
        let info = crate::file_presence::info(&here).expect("read");
        let date = DisplayFormat::current().date_time(
            info.modified.expect("a date"),
            &jiff::tz::TimeZone::system(),
        );
        assert!(shown.contains(&date), "the last edit {date}: {shown:?}");
        assert_eq!(crate::file_presence::info(&gone), None);
        // The rows take the window's width, past the narrow list's.
        let row = ctx
            .read_response(recent_row_id(&here))
            .expect("the row")
            .rect;
        assert!(row.width() > 600.0, "{row:?}");
        // #2867: and stop short of the window's right edge, as far from
        // it as the buttons are from the left.
        assert!(
            row.right() <= 1200.0 - WELCOME_SIDE_MARGIN,
            "the table touches the right edge: {row:?}"
        );
        // The size and date stand in their columns, right of the name.
        let cols = table_columns(row.left(), row.right());
        assert!(cols[2].0 > cols[1].0 && cols[3].0 > cols[2].0);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// #1288: recent documents below the window are reached with the
    /// wheel.
    #[test]
    fn the_recent_documents_scroll_into_view() {
        if crate::files::WEB {
            return;
        }
        let mut app = App::headless();
        app.show_welcome = true;
        app.welcome_tab = WelcomeTab::GetStarted;
        let paths: Vec<std::path::PathBuf> = (0..30)
            .map(|i| std::path::PathBuf::from(format!("/no/such/folder/drawing-{i}.tdraw")))
            .collect();
        app.settings.recent_files = paths.clone();
        app.settings.recent_documents = paths.len();
        let ctx = crate::theme::ui_context();
        run(&ctx, &mut app, Vec::new());
        run(&ctx, &mut app, Vec::new());
        let last = paths.last().expect("a path");
        let bottom = |ctx: &egui::Context| {
            ctx.read_response(recent_row_id(last))
                .expect("the last row is laid out")
                .rect
                .bottom()
        };
        let before = bottom(&ctx);
        assert!(before > 600.0, "{before}");
        run(
            &ctx,
            &mut app,
            vec![egui::Event::PointerMoved(egui::pos2(600.0, 300.0))],
        );
        for _ in 0..40 {
            run(
                &ctx,
                &mut app,
                vec![egui::Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Line,
                    delta: egui::vec2(0.0, -10.0),
                    phase: egui::TouchPhase::Move,
                    modifiers: egui::Modifiers::NONE,
                }],
            );
        }
        for _ in 0..30 {
            run(&ctx, &mut app, Vec::new());
        }
        let after = bottom(&ctx);
        assert!(after <= 600.0, "the last row ends at {after}");
    }

    /// #1383: only the list of recent documents scrolls; the New and Open
    /// buttons and the list's heading stay where they are, and the wheel
    /// over the buttons scrolls nothing.
    #[test]
    fn only_the_recent_documents_scroll() {
        if crate::files::WEB {
            return;
        }
        let mut app = App::headless();
        app.show_welcome = true;
        app.welcome_tab = WelcomeTab::GetStarted;
        let paths: Vec<std::path::PathBuf> = (0..30)
            .map(|i| std::path::PathBuf::from(format!("/no/such/folder/drawing-{i}.tdraw")))
            .collect();
        app.settings.recent_files = paths.clone();
        app.settings.recent_documents = paths.len();
        let ctx = crate::theme::ui_context();
        run(&ctx, &mut app, Vec::new());
        let new_at = run(&ctx, &mut app, Vec::new()).expect("the New Document button");
        let row = |ctx: &egui::Context, p: &std::path::Path| {
            ctx.read_response(recent_row_id(p))
                .expect("the row is laid out")
                .rect
        };
        let first = row(&ctx, &paths[0]);
        let wheel = |ctx: &egui::Context, app: &mut App, at: egui::Pos2| {
            run(ctx, app, vec![egui::Event::PointerMoved(at)]);
            let mut new_at = None;
            for _ in 0..40 {
                new_at = run(
                    ctx,
                    app,
                    vec![egui::Event::MouseWheel {
                        unit: egui::MouseWheelUnit::Line,
                        delta: egui::vec2(0.0, -10.0),
                        phase: egui::TouchPhase::Move,
                        modifiers: egui::Modifiers::NONE,
                    }],
                );
            }
            for _ in 0..30 {
                new_at = run(ctx, app, Vec::new());
            }
            new_at
        };
        // The wheel over the buttons moves neither them nor the list.
        let at = wheel(&ctx, &mut app, egui::pos2(120.0, 150.0));
        assert_eq!(at, Some(new_at));
        assert_eq!(row(&ctx, &paths[0]), first);
        // The wheel over the list scrolls it to its last row, inside the
        // window, and the buttons stay.
        let at = wheel(&ctx, &mut app, first.center());
        assert_eq!(at, Some(new_at));
        let last = row(&ctx, paths.last().expect("a path"));
        assert!(
            last.bottom() <= 600.0,
            "the last row ends at {}",
            last.bottom()
        );
        assert!(row(&ctx, &paths[0]).top() < first.top());
        // The list starts under its heading and never above it: its clip
        // keeps the rows off the heading.
        assert!(first.top() > new_at - 20.0);
    }

    /// The version numbers of `v` (`0.39.0`, `0.39.0-rc.1`) as numbers.
    fn numbers(v: &str) -> Vec<u32> {
        let core = v.split(['-', '+']).next().unwrap_or(v);
        core.split('.')
            .map(|n| n.parse().expect("a number"))
            .collect()
    }

    /// A release PR cannot forget What's New: its newest row is the
    /// version being built (major.minor.patch).
    #[test]
    fn the_newest_release_is_this_version() {
        let newest = RELEASES.first().expect("a release");
        assert_eq!(
            numbers(newest.version),
            numbers(env!("CARGO_PKG_VERSION")),
            "add the What's New paragraph of {} on top of RELEASES (ui/welcome.rs) \
             and drop the oldest; see MAINTAINING.md",
            env!("CARGO_PKG_VERSION")
        );
    }

    /// At most ten releases, newest first, each with its own keys, all of
    /// them in the English file (`every_language_covers_english_keys`
    /// checks the other languages).
    #[test]
    fn the_history_holds_ten_releases_with_their_texts() {
        assert!(!RELEASES.is_empty());
        assert!(
            RELEASES.len() <= HISTORY_LEN,
            "{} releases; drop the oldest",
            RELEASES.len()
        );
        for pair in RELEASES.windows(2) {
            assert!(
                numbers(pair[0].version) > numbers(pair[1].version),
                "{} before {}",
                pair[0].version,
                pair[1].version
            );
            assert!(pair[0].date >= pair[1].date, "{}", pair[0].version);
        }
        let en = crate::i18n::parse(include_str!("../../lang/en.toml"));
        for r in RELEASES {
            let n = numbers(r.version);
            assert_eq!(n.len(), 3, "{}", r.version);
            assert_eq!(r.date.len(), 10, "{}", r.date);
            let stem = format!("welcome.news.v{}_{}", n[0], n[1]);
            assert!(r.title.starts_with(&stem), "{} for {}", r.title, r.version);
            assert!(r.body.starts_with(&stem), "{} for {}", r.body, r.version);
            for key in [r.title, r.body] {
                let text = en
                    .get(key)
                    .unwrap_or_else(|| panic!("{key} not in en.toml"));
                assert!(!text.is_empty(), "{key}");
                assert!(!text.contains('\u{2014}'), "{key} has an em dash");
            }
        }
        assert!(en.contains_key("welcome.news.more"));
    }

    /// Each row's link opens its own version's release page.
    #[test]
    fn each_release_links_to_its_own_page() {
        let mut seen = std::collections::HashSet::new();
        for r in RELEASES {
            let url = release_page(r.version);
            assert_eq!(
                url,
                format!(
                    "https://github.com/FangcunDraw/fangcun-draw/releases/tag/v{}",
                    r.version
                )
            );
            assert!(seen.insert(url), "{}", r.version);
        }
        assert_eq!(
            release_page("0.39.0"),
            "https://github.com/FangcunDraw/fangcun-draw/releases/tag/v0.39.0"
        );
    }

    /// One frame of the What's New page alone in a window 1200 x 2000:
    /// the link clicked, if any, and every text drawn with its rectangle.
    fn news_frame(
        ctx: &egui::Context,
        events: Vec<egui::Event>,
    ) -> (Option<String>, Vec<(String, egui::Rect)>) {
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1200.0, 2000.0),
            )),
            events,
            ..Default::default()
        };
        let mut url = None;
        let mut out = ctx.run_ui(input, |ui| {
            egui::CentralPanel::default().show(ui, |ui| url = news(ui));
        });
        out.textures_delta.clear();
        let texts = out
            .shapes
            .iter()
            .filter_map(|c| match &c.shape {
                egui::Shape::Text(t) => Some((
                    t.galley.text().to_string(),
                    t.galley.rect.translate(t.pos.to_vec2()),
                )),
                _ => None,
            })
            .collect();
        (url, texts)
    }

    /// Moves to `at`, presses and lets go there; the link clicked, if any.
    fn news_click(ctx: &egui::Context, at: egui::Pos2) -> Option<String> {
        let button = |pressed| egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        let mut url = news_frame(ctx, vec![egui::Event::PointerMoved(at)]).0;
        url = url.or(news_frame(ctx, vec![button(true)]).0);
        url = url.or(news_frame(ctx, vec![button(false)]).0);
        // Let the row's opening animation end.
        for _ in 0..30 {
            url = url.or(news_frame(ctx, Vec::new()).0);
        }
        url
    }

    fn find(texts: &[(String, egui::Rect)], text: &str) -> Option<egui::Rect> {
        texts.iter().find(|(t, _)| t == text).map(|(_, r)| *r)
    }

    /// Help > What's New shows the history: every release's row, the
    /// newest open with its paragraph and the others closed.
    #[test]
    fn help_whats_new_opens_the_history() {
        let mut app = App::headless();
        app.show_welcome = true;
        app.welcome_tab = WelcomeTab::GetStarted;
        let ctx = crate::theme::ui_context();
        crate::ui::menus::open_whats_new(&mut app);
        assert_eq!(app.welcome_tab, WelcomeTab::News);
        let input = || egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1200.0, 2000.0),
            )),
            ..Default::default()
        };
        let mut texts = Vec::new();
        for _ in 0..3 {
            let mut out = ctx.run_ui(input(), |ui| {
                egui::CentralPanel::default().show(ui, |ui| welcome_screen(&mut app, ui));
            });
            out.textures_delta.clear();
            texts = out
                .shapes
                .iter()
                .filter_map(|c| match &c.shape {
                    egui::Shape::Text(t) => Some(t.galley.text().to_string()),
                    _ => None,
                })
                .collect::<Vec<_>>();
        }
        for r in RELEASES {
            assert!(texts.contains(&news_heading(r)), "{}", r.version);
        }
        assert!(texts.contains(&tr(RELEASES[0].body)));
        for r in &RELEASES[1..] {
            assert!(!texts.contains(&tr(r.body)), "{} is open", r.version);
        }
    }

    /// A click on a closed row opens it to its paragraph and its link,
    /// which opens that release's page; the newest row stays open.
    #[test]
    fn a_click_opens_a_closed_release() {
        if crate::files::WEB {
            return;
        }
        let ctx = crate::theme::ui_context();
        news_frame(&ctx, Vec::new());
        let (_, texts) = news_frame(&ctx, Vec::new());
        let r = &RELEASES[2];
        assert!(find(&texts, &tr(r.body)).is_none(), "{} is open", r.version);
        assert!(find(&texts, &tr(RELEASES[0].body)).is_some());
        let heading = find(&texts, &news_heading(r)).expect("the row's heading");
        assert_eq!(news_click(&ctx, heading.center()), None);
        let (_, texts) = news_frame(&ctx, Vec::new());
        let body = find(&texts, &tr(r.body)).expect("the row opened");
        assert!(body.top() > heading.bottom());
        assert!(find(&texts, &tr(RELEASES[0].body)).is_some());
        assert!(find(&texts, &tr(RELEASES[1].body)).is_none());
        // Its link is the one under its paragraph, and opens its page.
        let link = texts
            .iter()
            .filter(|(t, rect)| *t == tr("welcome.news.more") && rect.top() > body.bottom())
            .map(|(_, rect)| *rect)
            .min_by(|a, b| a.top().total_cmp(&b.top()))
            .expect("the row's link");
        assert_eq!(
            news_click(&ctx, link.center()),
            Some(release_page(r.version))
        );
    }

    /// #3206: the welcome screen's title and captions are not text to
    /// select (no text cursor over them, a drag selects nothing); a
    /// What's New paragraph still is, to copy from.
    #[test]
    fn the_title_is_not_selectable_text() {
        let mut app = App::headless();
        app.show_welcome = true;
        let ctx = crate::theme::ui_context();
        let frame = |app: &mut App, events: Vec<egui::Event>| {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1200.0, 2000.0),
                )),
                events,
                ..Default::default()
            };
            let mut out = ctx.run_ui(input, |ui| {
                egui::CentralPanel::default().show(ui, |ui| welcome_screen(app, ui));
            });
            out.textures_delta.clear();
            let texts: Vec<(String, egui::Rect)> = out
                .shapes
                .iter()
                .filter_map(|c| match &c.shape {
                    egui::Shape::Text(t) => Some((
                        t.galley.text().to_string(),
                        t.galley.rect.translate(t.pos.to_vec2()),
                    )),
                    _ => None,
                })
                .collect();
            (out.platform_output.cursor_icon, texts)
        };
        let cursor_over = |app: &mut App, text: &str| {
            let (_, texts) = frame(app, Vec::new());
            let at = find(&texts, text).expect(text).center();
            frame(app, vec![egui::Event::PointerMoved(at)]);
            frame(app, vec![egui::Event::PointerMoved(at)]).0
        };
        for tab in [WelcomeTab::GetStarted, WelcomeTab::Learn] {
            app.welcome_tab = tab;
            assert_ne!(cursor_over(&mut app, "方寸 Draw"), egui::CursorIcon::Text);
        }
        app.welcome_tab = WelcomeTab::News;
        assert_eq!(
            cursor_over(&mut app, &tr(RELEASES[0].body)),
            egui::CursorIcon::Text
        );
    }
}

#[cfg(test)]
mod hidden_recent_popup_tests {
    use super::*;

    fn frame(app: &mut App, ctx: &egui::Context, events: Vec<egui::Event>) {
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1200.0, 600.0),
                )),
                events,
                ..Default::default()
            },
            |ui| {
                egui::CentralPanel::default().show(ui, |ui| welcome_screen(app, ui));
            },
        );
        output.textures_delta.clear();
    }

    fn right_click(app: &mut App, ctx: &egui::Context, position: egui::Pos2) {
        frame(app, ctx, vec![egui::Event::PointerMoved(position)]);
        for pressed in [true, false] {
            frame(
                app,
                ctx,
                vec![egui::Event::PointerButton {
                    pos: position,
                    button: egui::PointerButton::Secondary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                }],
            );
        }
        frame(app, ctx, Vec::new());
    }

    #[test]
    fn hidden_recent_menu_closes_without_removing_the_file_or_reopening() {
        let path = std::path::PathBuf::from("missing-context-menu-recent.tdraw");
        let mut app = App::headless();
        app.show_welcome = true;
        app.welcome_tab = WelcomeTab::GetStarted;
        app.settings.recent_files = vec![path.clone()];
        let ctx = crate::theme::ui_context();
        frame(&mut app, &ctx, Vec::new());
        frame(&mut app, &ctx, Vec::new());
        let position = ctx
            .read_response(recent_row_id(&path))
            .expect("recent row")
            .rect
            .center();
        right_click(&mut app, &ctx, position);
        assert!(egui::Popup::is_any_open(&ctx), "default menu opens");
        app.settings
            .context_menus
            .set_visible("recent_file", "welcome.remove_recent", false);
        frame(&mut app, &ctx, Vec::new());
        assert!(
            !egui::Popup::is_any_open(&ctx),
            "existing empty menu closes"
        );
        right_click(&mut app, &ctx, position);
        assert!(!egui::Popup::is_any_open(&ctx), "hidden menu stays closed");
        assert_eq!(app.settings.recent_files, vec![path]);
        app.settings
            .context_menus
            .set_visible("recent_file", "welcome.remove_recent", true);
        frame(&mut app, &ctx, Vec::new());
        assert!(
            !egui::Popup::is_any_open(&ctx),
            "restoring does not reopen it"
        );
        right_click(&mut app, &ctx, position);
        assert!(egui::Popup::is_any_open(&ctx), "a fresh click opens it");
    }

    /// The pinned document sorts to the top of the welcome list, every
    /// row carries a pin, and clicking a row's pin pins it (#486).
    #[test]
    fn pinned_recent_documents_sort_first_and_the_row_pin_toggles() {
        if crate::files::WEB {
            return;
        }
        let dir = std::env::temp_dir().join(format!("td-recent-pin-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("dir");
        let alpha = dir.join("alpha.tdraw");
        let beta = dir.join("beta.tdraw");
        std::fs::write(&alpha, b"x").expect("write");
        std::fs::write(&beta, b"xx").expect("write");
        let mut app = App::headless();
        app.show_welcome = true;
        app.welcome_tab = WelcomeTab::GetStarted;
        // beta is the more recent one; pinning it puts it first.
        app.settings.recent_files = vec![beta.clone(), alpha.clone()];
        app.settings.pin(0, true);
        let ctx = crate::theme::ui_context();
        frame(&mut app, &ctx, Vec::new());
        let alpha_y = ctx
            .read_response(recent_row_id(&alpha))
            .expect("alpha row")
            .rect
            .top();
        let beta_y = ctx
            .read_response(recent_row_id(&beta))
            .expect("beta row")
            .rect
            .top();
        assert!(beta_y < alpha_y, "the pinned document sorts first");
        // The pin of the unpinned row toggles it, and toggles it back.
        let pin_at = |ctx: &egui::Context, path: &std::path::Path| {
            ctx.read_response(pin_recent_id(path))
                .expect("pin button")
                .rect
                .center()
        };
        let pos = pin_at(&ctx, &alpha);
        frame(&mut app, &ctx, vec![egui::Event::PointerMoved(pos)]);
        for pressed in [true, false] {
            frame(
                &mut app,
                &ctx,
                vec![egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                }],
            );
        }
        frame(&mut app, &ctx, Vec::new());
        assert!(app.settings.is_pinned(&alpha), "the row pin pinned it");
        assert_eq!(app.settings.recent_pinned.len(), 2);
        assert!(
            app.settings
                .recent_sorted()
                .first()
                .is_some_and(|r| r.path == beta),
            "the newer pinned document still shows first"
        );
        let pos = pin_at(&ctx, &alpha);
        frame(&mut app, &ctx, vec![egui::Event::PointerMoved(pos)]);
        for pressed in [true, false] {
            frame(
                &mut app,
                &ctx,
                vec![egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                }],
            );
        }
        frame(&mut app, &ctx, Vec::new());
        assert!(!app.settings.is_pinned(&alpha), "the row pin unpinned it");
        assert_eq!(app.settings.recent_pinned, vec![beta.clone()]);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
