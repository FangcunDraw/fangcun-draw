//! The drawing's object styles. The search model only orders the cards:
//! the engine applies their full combination of properties, including text.
use super::{dim, kept_text, style_swatches};
use crate::app::App;
use crate::i18n::{tr, trf};
use crate::style_panel::{MAX_QUERY_CHARS, MAX_RESULTS, StyleCategory, StyleEntry, StylePanel};
use crate::theme::Tokens;
use crate::ui::btn_icons::{Ib, with_icons_only};
use crate::ui::tips::{RichTip, keyed};
use egui::{Color32, Response, Ui};
use tracedraw_core::{Command, Fill, ObjectStyle, Shape};

fn category(s: &ObjectStyle) -> StyleCategory {
    if s.text.is_some() && (s.parts.character || s.parts.paragraph) {
        StyleCategory::Text
    } else if s.parts.fill {
        StyleCategory::Fill
    } else if s.parts.outline {
        StyleCategory::Stroke
    } else {
        StyleCategory::Effect
    }
}

/// Use the source position, not the name or style id: older drawings
/// can have several unnamed or unnumbered styles. Bound each batch so
/// the model's result limit never hides a style from a large drawing.
fn matching(styles: &[ObjectStyle], query: &str) -> Vec<usize> {
    let mut indices = Vec::new();
    let mut merge = styles.len() > MAX_RESULTS;
    for (page, chunk) in styles.chunks(MAX_RESULTS).enumerate() {
        let offset = page * MAX_RESULTS;
        let mut entries = Vec::with_capacity(chunk.len());
        for (j, style) in chunk.iter().enumerate() {
            let i = offset + j;
            let result = StyleEntry::new(
                format!("{i:020}"),
                &style.name,
                category(style),
                "",
                false,
                vec![],
            );
            if let Ok(entry) = result {
                entries.push(entry);
            } else if style
                .name
                .to_ascii_lowercase()
                .contains(&query.trim().to_ascii_lowercase())
            {
                // Legacy names outside the model's limits remain searchable
                // in full. Never shorten or otherwise rewrite a saved name.
                merge = true;
                indices.push(i);
            }
        }
        if let Ok(result) = StylePanel::build(entries).and_then(|panel| panel.search(query, None)) {
            indices.extend(
                result
                    .entries
                    .iter()
                    .filter_map(|hit| hit.id.parse::<usize>().ok()),
            );
        }
    }
    // Merge sorted batches and any legacy entries.
    if merge {
        indices.sort_by_cached_key(|&i| {
            styles
                .get(i)
                .map(|s| (category(s), s.name.to_ascii_lowercase(), i))
        });
    }
    indices
}

#[derive(Clone, Default)]
struct Filter {
    context: Option<(u64, u64)>,
    query: String,
    order: Vec<usize>,
}

fn order(app: &App, ui: &mut Ui, reset: bool) -> Vec<usize> {
    let key = ui.make_persistent_id("object_style_filter");
    let context = (app.engine.instance(), app.engine.revision());
    let mut filter = ui.data(|d| d.get_temp::<Filter>(key)).unwrap_or_default();
    if reset || filter.context.map(|c| c.0) != Some(context.0) {
        filter = Filter::default();
    }
    let styles = &app.doc().object_styles;
    if styles.is_empty() {
        ui.data_mut(|d| d.remove::<Filter>(key));
        dim(ui, tr("docker.object_styles_hint"));
        return Vec::new();
    }
    let search = ui
        .add(
            egui::TextEdit::singleline(&mut filter.query)
                .id(key.with(context.0))
                .desired_width(f32::INFINITY)
                .char_limit(MAX_QUERY_CHARS)
                .hint_text(tr("docker.style_search")),
        )
        .rich_tip(tr("docker.style_search"));
    #[cfg(test)]
    ui.data_mut(|d| d.insert_temp(tests::button_id(Target::Drawing(0), "search"), search.rect));
    if search.changed() || filter.context != Some(context) {
        filter.query.retain(|c| !c.is_control());
        filter.context = Some(context);
        filter.order = matching(styles, &filter.query);
        ui.data_mut(|d| d.insert_temp(key, filter.clone()));
    }
    if filter.order.is_empty() {
        dim(ui, tr("docker.style_no_match"));
    }
    filter.order
}

/// Fill textures are only needed for visible non-solid styles. The
/// shared fill renderer keys each texture by the actual fill definition.
fn swatch(ui: &mut Ui, style: &ObjectStyle) {
    let (rect, _) =
        ui.allocate_exact_size(egui::vec2(ui.available_width(), 36.0), egui::Sense::hover());
    if !ui.is_rect_visible(rect) {
        return;
    }
    ui.painter().rect_filled(rect, 3.0, Color32::WHITE);
    if style.parts.fill {
        match &style.fill {
            Fill::None => {
                ui.painter().line_segment(
                    [rect.left_bottom(), rect.right_top()],
                    egui::Stroke::new(1.5, Color32::from_rgb(208, 48, 48)),
                );
            }
            Fill::Solid(color) => {
                ui.painter()
                    .rect_filled(rect, 3.0, crate::canvas::to_color32(*color));
            }
            fill => {
                let bounds = tracedraw_core::geometry::Rect::new(0.0, 0.0, 36.0, 10.0);
                let slot = ui.make_persistent_id("style_preview");
                crate::ui::edit_fill::draw_fill_in(ui, rect, fill, bounds, slot);
            }
        }
    }
    if let Some(stroke) = style.stroke.as_ref().filter(|_| style.parts.outline) {
        let width = (stroke.width as f32 * 4.0).clamp(1.0, 6.0);
        ui.painter().rect_stroke(
            rect,
            3.0,
            egui::Stroke::new(width, crate::canvas::to_color32(stroke.color)),
            egui::StrokeKind::Inside,
        );
    }
    if style.parts.transparency {
        ui.painter().rect_filled(
            rect,
            3.0,
            Color32::from_white_alpha(((1.0 - style.opacity.clamp(0.0, 1.0)) * 255.0) as u8),
        );
    }
}

fn preview(ui: &mut Ui, style: &ObjectStyle) {
    swatch(ui, style);
    if let Some(t) = style
        .text
        .as_ref()
        .filter(|_| style.parts.character || style.parts.paragraph)
    {
        ui.add(
            egui::Label::new(format!(
                "{} · {:.1} pt",
                t.character.font_family, t.character.size_pt
            ))
            .truncate(),
        )
        .rich_tip(&t.character.font_family);
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Target {
    Drawing(usize),
    Library(usize),
}

#[derive(Clone)]
struct Pending {
    document: (u64, u64),
    target: Target,
    original: ObjectStyle,
    seen: u64,
}

fn clicked(response: Response, _target: Target, _action: &'static str) -> bool {
    #[cfg(test)]
    response
        .ctx
        .data_mut(|d| d.insert_temp(tests::button_id(_target, _action), response.rect));
    response.clicked()
}

fn request(ui: &mut Ui, target: Target) -> bool {
    let tip = match target {
        Target::Drawing(_) => "docker.style_delete_hint",
        Target::Library(_) => "docker.style_library_remove",
    };
    let response = with_icons_only(true, || {
        ui.add(Ib::new("docker.delete").small()).rich_tip(tr(tip))
    });
    clicked(response, target, "delete")
}

/// Confirm below the original button, so a double click cannot delete.
/// A changed document, hidden card or replaced library entry invalidates
/// the request. Library changes are preferences and have no undo step.
fn confirm(
    ui: &mut Ui,
    app: &App,
    target: Target,
    style: &ObjectStyle,
    requested: bool,
    pending: &mut Option<Pending>,
) -> bool {
    let document = (app.engine.instance(), app.engine.revision());
    let frame = ui.ctx().cumulative_frame_nr();
    if requested {
        *pending = Some(Pending {
            document,
            target,
            original: style.clone(),
            seen: frame,
        });
    }
    let Some(p) = pending
        .as_mut()
        .filter(|p| p.target == target && p.document == document && &p.original == style)
    else {
        return false;
    };
    p.seen = frame;
    let key = match target {
        Target::Drawing(_) => "docker.style_confirm_delete",
        Target::Library(_) => "docker.style_confirm_remove",
    };
    let prompt = trf(key, &[("name", &style.name)]);
    ui.add(egui::Label::new(&prompt).wrap());
    ui.horizontal_wrapped(|ui| {
        let cancel = ui
            .add(Ib::with_text("pixel.cancel", tr("dialog.cancel")).small())
            .rich_tip(keyed("dialog.cancel"));
        let delete = ui.add(Ib::new("docker.delete").small()).rich_tip(&prompt);
        let accepted = clicked(delete, target, "confirm");
        if accepted || clicked(cancel, target, "cancel") {
            *pending = None;
        }
        accepted
    })
    .inner
}

#[derive(Default)]
struct Actions {
    changed: bool,
    remove: Option<usize>,
    apply: Option<usize>,
    keep: Option<usize>,
    pending: Option<Pending>,
}

fn card(
    ui: &mut Ui,
    app: &App,
    i: usize,
    os: &mut ObjectStyle,
    n: usize,
    first: Option<&Shape>,
    actions: &mut Actions,
) {
    let target = Target::Drawing(i);
    preview(ui, os);
    let field = ui.make_persistent_id("object_style_name");
    let (_, typed) = kept_text(
        ui,
        field,
        (app.engine.instance(), i, os.id),
        &os.name,
        |ui, text| {
            ui.add(
                egui::TextEdit::singleline(text)
                    .id(field)
                    .desired_width(f32::INFINITY),
            )
            .rich_tip(keyed("docker.style_name"))
        },
    );
    if let Some(name) = typed {
        os.name = name;
        actions.changed = true;
    }
    dim(ui, trf("docker.style_objects", &[("n", &n.to_string())]));
    let requested = ui
        .horizontal_wrapped(|ui| {
            let apply = ui
                .add_enabled(!app.selection.is_empty(), Ib::new("docker.apply").small())
                .rich_tip_always(tr("docker.style_apply_hint"));
            if clicked(apply, target, "apply") {
                actions.apply = Some(i);
            }
            let update = ui
                .add_enabled(
                    first.is_some(),
                    Ib::with_text("docker.update_from_selection", tr("docker.style_update"))
                        .small(),
                )
                .rich_tip_always(tr("docker.style_update_hint"));
            if clicked(update, target, "update") {
                if let Some(s) = first {
                    let had_text = os.text.is_some();
                    os.update_from(s);
                    // A style that takes text for the first time sets it.
                    if !had_text && os.text.is_some() {
                        os.parts.character = true;
                        os.parts.paragraph = true;
                    }
                    actions.changed = true;
                }
            }
            with_icons_only(true, || {
                if ui
                    .add(Ib::new("docker.style_keep_for_all").small())
                    .rich_tip(keyed("docker.style_keep_for_all"))
                    .clicked()
                {
                    actions.keep = Some(i);
                }
            });
            request(ui, target)
        })
        .inner;
    if confirm(ui, app, target, os, requested, &mut actions.pending) {
        actions.remove = Some(i);
    }
    ui.horizontal_wrapped(|ui| {
        actions.changed |= ui
            .checkbox(&mut os.parts.fill, tr("docker.style_fill"))
            .rich_tip(keyed("docker.style_fill"))
            .changed();
        actions.changed |= ui
            .checkbox(&mut os.parts.outline, tr("docker.style_outline"))
            .rich_tip(keyed("docker.style_outline"))
            .changed();
        actions.changed |= ui
            .checkbox(&mut os.parts.transparency, tr("docker.style_transparency"))
            .rich_tip(keyed("docker.style_transparency"))
            .changed();
        if os.text.is_some() {
            actions.changed |= ui
                .checkbox(&mut os.parts.character, tr("docker.style_character"))
                .rich_tip(keyed("docker.style_character"))
                .changed();
            actions.changed |= ui
                .checkbox(&mut os.parts.paragraph, tr("docker.style_paragraph"))
                .rich_tip(keyed("docker.style_paragraph"))
                .changed();
        }
    });
}

fn library(app: &mut App, ui: &mut Ui, pending: &mut Option<Pending>) {
    let missing = app.library_styles_missing();
    if missing.is_empty() {
        return;
    }
    let mut add = Vec::new();
    let mut remove = None;
    ui.separator();
    ui.horizontal_wrapped(|ui| {
        ui.strong(tr("docker.style_library"));
        if ui
            .add(Ib::new("docker.style_add_all").small())
            .rich_tip(keyed("docker.style_add_all"))
            .clicked()
        {
            add = missing.clone();
        }
    });
    for k in missing {
        let Some(s) = app.settings.object_style_library.get(k) else {
            continue;
        };
        let target = Target::Library(k);
        ui.push_id(("library_style", k), |ui| {
            ui.add(egui::Label::new(&s.name).truncate())
                .rich_tip(&s.name);
            let requested = ui
                .horizontal_wrapped(|ui| {
                    style_swatches(ui, &s.fill, &s.stroke);
                    with_icons_only(true, || {
                        if ui
                            .add(Ib::new("docker.style_add_to_drawing").small())
                            .rich_tip(keyed("docker.style_add_to_drawing"))
                            .clicked()
                        {
                            add = vec![k];
                        }
                    });
                    request(ui, target)
                })
                .inner;
            if confirm(ui, app, target, s, requested, pending) {
                remove = Some(k);
            }
        });
    }
    if let Some(k) = remove {
        app.settings.object_style_library.remove(k);
    } else if !add.is_empty() {
        app.add_library_styles(&add);
    }
}

pub(super) fn show(app: &mut App, ui: &mut Ui) {
    let create = ui
        .horizontal_wrapped(|ui| {
            ui.strong(tr("docker.object_styles"));
            let new = ui
                .add_enabled(
                    !app.selection.is_empty(),
                    Ib::with_text("docker.new_style_from_selection", tr("docker.style_create"))
                        .small(),
                )
                .rich_tip_always(keyed("docker.new_style_from_selection"));
            clicked(new, Target::Drawing(0), "create")
        })
        .inner;
    if create {
        app.new_style_from_selection();
    }
    let order = order(app, ui, create);
    let pending_key = ui.make_persistent_id("style_confirmation");
    let frame = ui.ctx().cumulative_frame_nr();
    let pending = ui
        .data(|d| d.get_temp::<Pending>(pending_key))
        .filter(|p| p.seen.saturating_add(1) >= frame);
    let mut actions = Actions {
        pending,
        ..Default::default()
    };
    let mut styles = app.doc().object_styles.clone();
    if !order.is_empty() {
        let counts = crate::styles::linked_counts(app.doc());
        let selected = app.selected_rc();
        let cols = ((ui.available_width() / 190.0) as usize).clamp(1, 4);
        for row in order.chunks(cols) {
            ui.columns(cols, |slots| {
                for (slot, &i) in slots.iter_mut().zip(row) {
                    let Some(os) = styles.get_mut(i) else {
                        continue;
                    };
                    let count = counts.get(&os.id).copied().unwrap_or(0);
                    slot.push_id((app.engine.instance(), i, os.id), |ui| {
                        egui::Frame::new()
                            .fill(Tokens::panel())
                            .stroke(egui::Stroke::new(1.0, Tokens::border()))
                            .corner_radius(6)
                            .inner_margin(6)
                            .show(ui, |ui| {
                                card(ui, app, i, os, count, selected.first(), &mut actions);
                            });
                    });
                }
            });
        }
    }
    if let Some(i) = actions.remove {
        styles.remove(i);
        actions.changed = true;
    }
    if actions.changed {
        app.run(Command::SetObjectStyles { styles });
    }
    if let Some(i) = actions.apply {
        app.apply_style(i);
    }
    if let Some(i) = actions.keep {
        app.keep_style_for_all(i);
    }
    let linked = !app.styled_selection().is_empty();
    if ui
        .add_enabled(
            linked,
            Ib::with_text("docker.break_style_link", tr("docker.style_unlink")).small(),
        )
        .rich_tip_always(keyed("docker.break_style_link"))
        .clicked()
    {
        app.break_style_links();
    }
    library(app, ui, &mut actions.pending);
    ui.data_mut(|d| {
        if let Some(p) = actions.pending.filter(|p| p.seen == frame) {
            d.insert_temp(pending_key, p);
        } else {
            d.remove::<Pending>(pending_key);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::super::object_styles;
    use super::*;
    use Target::{Drawing, Library};
    use egui::{Context, Event, Id, Pos2, Rect};
    use tracedraw_core::{Color, ShapeId, ShapeKind};

    pub(super) fn button_id(target: Target, action: &str) -> Id {
        Id::new(("style_card_test", target, action))
    }

    fn context() -> Context {
        let ctx = crate::theme::ui_context();
        App::setup_context(&ctx);
        ctx
    }

    fn rect(app: &mut App, x: f64, color: Color) -> ShapeId {
        let id = app
            .new_shape(ShapeKind::Rect {
                rect: tracedraw_core::geometry::Rect::new(x, 0.0, x + 12.0, 10.0),
                radius: 0.0,
                corners: None,
            })
            .unwrap();
        app.select(vec![id]);
        app.apply_fill(Fill::Solid(color));
        id
    }

    fn frame(ctx: &Context, app: &mut App, width: f32, events: Vec<Event>) -> Vec<Color32> {
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(width, 2100.0))),
                events,
                ..Default::default()
            },
            |ui| {
                object_styles(app, ui);
                assert!(
                    ui.min_rect().right() <= width + 0.5,
                    "styles {width} {:?}",
                    ui.min_rect()
                );
            },
        );
        out.textures_delta.clear();
        out.shapes
            .iter()
            .filter_map(|s| match &s.shape {
                egui::Shape::Rect(p)
                    if (p.rect.height() - 36.0).abs() < 0.5 && p.rect.width() > 100.0 =>
                {
                    Some(p.fill)
                }
                _ => None,
            })
            .collect()
    }

    fn click(ctx: &Context, app: &mut App, target: Target, action: &str) {
        let id = button_id(target, action);
        ctx.data_mut(|d| d.remove::<Rect>(id));
        frame(ctx, app, 180.0, vec![]);
        let r = ctx
            .data(|d| d.get_temp::<Rect>(id))
            .unwrap_or_else(|| panic!("missing {target:?} {action}"));
        let pos = r.center();
        frame(ctx, app, 180.0, vec![Event::PointerMoved(pos)]);
        for pressed in [true, false] {
            frame(
                ctx,
                app,
                180.0,
                vec![Event::PointerButton {
                    pos,
                    pressed,
                    button: egui::PointerButton::Primary,
                    modifiers: egui::Modifiers::NONE,
                }],
            );
        }
        frame(ctx, app, 180.0, vec![]);
    }

    #[test]
    fn card_buttons_link_update_preview_confirm_and_undo() {
        let mut app = App::headless();
        let ctx = context();
        let red = Color::rgb8(232, 70, 62);
        let blue = Color::rgb8(31, 116, 211);
        let a = rect(&mut app, 0.0, red);
        let b = rect(&mut app, 15.0, blue);
        let c = rect(&mut app, 30.0, blue);
        app.select(vec![a]);
        assert!(app.doc().object_styles.is_empty());
        click(&ctx, &mut app, Drawing(0), "create");
        assert_eq!(app.doc().object_styles.len(), 1);
        assert!(frame(&ctx, &mut app, 180.0, vec![]).contains(&crate::canvas::to_color32(red)));
        app.select(vec![b]);
        click(&ctx, &mut app, Drawing(0), "apply");
        assert_eq!(app.doc().shape(b).unwrap().1.fill, Fill::Solid(red));
        app.select(vec![c]);
        let before = app.engine.undo_len();
        click(&ctx, &mut app, Drawing(0), "update");
        assert_eq!(app.engine.undo_len(), before + 1);
        for id in [a, b] {
            assert_eq!(app.doc().shape(id).unwrap().1.fill, Fill::Solid(blue));
        }
        let colors = frame(&ctx, &mut app, 180.0, vec![]);
        assert!(colors.contains(&crate::canvas::to_color32(blue)));
        assert!(!colors.contains(&crate::canvas::to_color32(red)));
        click(&ctx, &mut app, Drawing(0), "delete");
        click(&ctx, &mut app, Drawing(0), "cancel");
        assert_eq!(app.doc().object_styles.len(), 1);
        assert_eq!(app.engine.undo_len(), before + 1);
        click(&ctx, &mut app, Drawing(0), "delete");
        click(&ctx, &mut app, Drawing(0), "confirm");
        assert!(app.doc().object_styles.is_empty());
        assert_eq!(app.doc().shape(a).unwrap().1.style, None);
        app.undo();
        assert_eq!(app.doc().object_styles.len(), 1);
        assert!(app.doc().shape(a).unwrap().1.style.is_some());
    }

    #[test]
    fn search_keeps_original_indices_and_legacy_styles() {
        let mut app = App::headless();
        let ctx = context();
        let id = rect(&mut app, 0.0, Color::rgb8(70, 81, 98));
        let mut doc = app.doc().clone();
        let s = ObjectStyle::from_shape("Accent", doc.shape(id).unwrap().1);
        let mut z = s.clone();
        z.name = "Zinc".into();
        let mut accent = s.clone();
        accent.fill = Fill::Solid(Color::rgb8(241, 125, 23));
        doc.object_styles = vec![z, s.clone(), accent.clone()];
        assert_eq!(matching(&doc.object_styles, ""), vec![1, 2, 0]);
        assert_eq!(matching(&doc.object_styles, "aCC"), vec![1, 2]);
        let mut many = vec![s; 307];
        many[0].name.clear();
        many[306].name = format!("{}End", "A".repeat(200));
        assert_eq!(matching(&many, "").len(), 307);
        assert_eq!(matching(&many, "END"), vec![306]);
        app.open_document(doc, None);
        app.select(vec![id]);
        click(&ctx, &mut app, Drawing(0), "search");
        frame(&ctx, &mut app, 180.0, vec![Event::Text("Acc".into())]);
        let hidden = button_id(Drawing(0), "apply");
        ctx.data_mut(|d| d.remove::<Rect>(hidden));
        frame(&ctx, &mut app, 180.0, vec![]);
        assert!(ctx.data(|d| d.get_temp::<Rect>(hidden)).is_none());
        click(&ctx, &mut app, Drawing(2), "apply");
        let linked = app.doc().shape(id).unwrap().1;
        assert_eq!(linked.fill, accent.fill);
        assert_eq!(linked.style, Some(app.doc().object_styles[2].id));
    }

    #[test]
    fn confirmation_does_not_follow_a_replaced_drawing_or_library_entry() {
        let mut app = App::headless();
        let ctx = context();
        rect(&mut app, 0.0, Color::rgb8(70, 81, 98));
        app.new_style_from_selection();
        click(&ctx, &mut app, Drawing(0), "delete");
        let doc = app.doc().clone();
        app.open_document(doc, None);
        let assert_closed = |app: &mut App, target| {
            let button = button_id(target, "confirm");
            ctx.data_mut(|d| d.remove::<Rect>(button));
            frame(&ctx, app, 180.0, vec![]);
            assert!(ctx.data(|d| d.get_temp::<Rect>(button)).is_none());
        };
        assert_closed(&mut app, Drawing(0));
        let mut library = app.doc().object_styles[0].clone();
        library.name = "Library".repeat(16);
        app.settings.object_style_library = vec![library];
        click(&ctx, &mut app, Library(0), "delete");
        app.settings.object_style_library[0].name = "Replacement".into();
        assert_closed(&mut app, Library(0));
        assert_eq!(app.settings.object_style_library.len(), 1);
        click(&ctx, &mut app, Library(0), "delete");
        click(&ctx, &mut app, Library(0), "confirm");
        assert!(app.settings.object_style_library.is_empty());
        assert_eq!(app.doc().object_styles.len(), 1);
    }

    #[test]
    fn ui_pr398_shots() {
        let mut app = App::headless();
        let ctx = context();
        for width in [180.0, 255.0, 340.0] {
            frame(&ctx, &mut app, width, vec![]);
        }
        rect(&mut app, 0.0, Color::rgb8(32, 123, 177));
        app.new_style_from_selection();
        rect(&mut app, 15.0, Color::rgb8(235, 150, 75));
        app.new_style_from_selection();
        for width in [180.0, 240.0, 340.0, 420.0] {
            frame(&ctx, &mut app, width, vec![]);
            let button = |i| {
                ctx.data(|d| d.get_temp::<Rect>(button_id(Drawing(i), "apply")))
                    .unwrap()
            };
            assert_eq!(button(0).top() == button(1).top(), width >= 380.0);
        }
        if std::env::var_os("FANGCUN_SHOTS").is_some() {
            crate::batch_shot::render("398", 420.0, 530.0, |ui| object_styles(&mut app, ui));
        }
    }
}
