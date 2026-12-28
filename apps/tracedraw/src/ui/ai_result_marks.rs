//! Compact, keyboard-accessible result marks and previously saved entries.
use crate::ai_result_favorites::MAX_RATING;
use crate::ai_result_marks::{picture_id, Edit};
use crate::app::App;
use crate::i18n::{tr, trf};
use crate::theme::Tokens;
use crate::ui::{btn_icons, tips::RichTip};
use egui::{pos2, vec2, Context, Id, Rect, Sense, Stroke, StrokeKind, TextureHandle, Ui};
use std::collections::HashSet;

/// Hash a loaded PNG once per thumbnail, never once per hover frame.
pub(super) fn identify(ctx: &Context, texture: &TextureHandle, png: &[u8]) -> String {
    let key = Id::new(("ai_result_digest", texture.id()));
    if let Some(id) = ctx.data(|data| data.get_temp::<String>(key)) {
        return id;
    }
    let id = picture_id(png);
    ctx.data_mut(|data| data.insert_temp(key, id.clone()));
    id
}

fn preview_key(app: &App, id: &str) -> Id {
    Id::new(("ai_mark_preview", app.engine.instance(), id))
}

/// A handle to the gallery's small texture is enough between batches.
pub(super) fn remember(app: &App, ctx: &Context, id: &str, texture: &TextureHandle) {
    let key = preview_key(app, id);
    ctx.data_mut(|data| {
        if data.get_temp::<TextureHandle>(key).is_none() {
            data.insert_temp(key, texture.clone());
        }
    });
}

fn preview(app: &App, ctx: &Context, id: &str) -> Option<TextureHandle> {
    let key = preview_key(app, id);
    if let Some(tex) = ctx.data(|data| data.get_temp::<TextureHandle>(key)) {
        return Some(tex);
    }
    let shape = app.doc().find_shape(*app.ai_result_marks.placed.get(id)?)?;
    let tracedraw_core::ShapeKind::Bitmap { png, .. } = &shape.kind else {
        return None;
    };
    // The shape might have been replaced before the first gallery visit.
    if picture_id(png.as_ref()) != id {
        return None;
    }
    let tex = super::texture(ctx, png.as_ref())?;
    remember(app, ctx, id, &tex);
    Some(tex)
}

fn columns(width: f32) -> usize {
    match width {
        w if w >= 124.0 => 6,
        w if w >= 62.0 => 3,
        w if w >= 42.0 => 2,
        _ => 1,
    }
}

pub(super) fn height(width: f32) -> f32 {
    6.0 / columns(width) as f32 * 23.0 - 2.0
}

/// The slot already includes these rows. Keep the star and rating
/// outside the thumbnail's clickable area and its hover tools.
pub(super) fn under_card(app: &App, ui: &Ui, owner: Id, id: &str) -> Option<Edit> {
    let card = ui.ctx().read_response(owner)?.rect;
    let size = vec2(card.width(), height(card.width()));
    let area = Rect::from_min_size(card.left_bottom() + vec2(0.0, 3.0), size);
    controls(app, ui, owner, id, area)
}

fn controls(app: &App, ui: &Ui, owner: Id, id: &str, area: Rect) -> Option<Edit> {
    let store = &app.ai_result_marks.store;
    let enabled = app.can_mark_result() && ui.is_enabled();
    let width = area.width();
    let cols = columns(width);
    let pitch = ((width + 2.0) / cols as f32).min(29.0);
    let row_width = pitch * cols as f32 - 2.0;
    let mut edit = None;
    for n in 0..=MAX_RATING {
        let i = usize::from(n);
        let min = pos2(
            area.center().x - row_width / 2.0 + (i % cols) as f32 * pitch,
            area.top() + (i / cols) as f32 * 23.0,
        );
        let rect = Rect::from_min_size(min, vec2(pitch - 2.0, 21.0));
        let selected = if n == 0 { store.is_favorite(id) } else { store.rating(id) == Some(n) };
        let star = if selected { "aigen.unstar_result" } else { "aigen.star_result" };
        let label = if n == 0 {
            tr(star)
        } else {
            let key = if selected { "aigen.clear_rating" } else { "aigen.rate_result" };
            trf(key, &[("n", &n.to_string())])
        };
        let sense = if enabled { Sense::click() } else { Sense::hover() };
        let response = ui
            .interact(rect, owner.with(("mark", n)), sense)
            .rich_tip_with(|| if enabled { label.clone() } else { tr("aigen.marks_unavailable") });
        response.widget_info(|| {
            egui::WidgetInfo::selected(egui::WidgetType::Button, enabled, selected, &label)
        });
        if response.gained_focus() {
            response.scroll_to_me(None);
        }
        let hot = response.hovered() || response.has_focus();
        let accent = crate::theme::link_color();
        let stroke = if selected || hot { accent } else { Tokens::border() };
        let ink = if !enabled {
            Tokens::icon_off()
        } else if selected {
            accent
        } else {
            Tokens::text()
        };
        let painter = ui.painter();
        let fill = if selected { accent.gamma_multiply(0.16) } else { Tokens::field() };
        painter.rect_filled(rect, 5.0, fill);
        painter.rect_stroke(
            rect,
            5.0,
            Stroke::new(if selected || hot { 2.0 } else { 1.0 }, stroke),
            StrokeKind::Inside,
        );
        if n == 0 {
            let icon = Rect::from_center_size(rect.center(), egui::Vec2::splat(16.0));
            if hot || selected {
                let key = if hot { star } else { "aigen.star_result" };
                btn_icons::draw(painter, icon, key, ink);
            } else {
                let path: Vec<_> = (0..10)
                    .map(|i| {
                        let angle = (i as f32 * 0.2 - 0.5) * std::f32::consts::PI;
                        let radius = if i % 2 == 0 { 7.0 } else { 3.3 };
                        rect.center() + vec2(angle.cos(), angle.sin()) * radius
                    })
                    .collect();
                painter.add(egui::Shape::closed_line(path, Stroke::new(1.1, ink)));
            }
        } else {
            painter.text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                n.to_string(),
                egui::FontId::proportional(12.0),
                ink,
            );
        }
        if enabled && response.clicked() && !response.double_clicked() && !response.triple_clicked() {
            edit = Some(if n == 0 { Edit::Star } else { Edit::Rate(n) });
        }
    }
    edit
}

/// Marks not in the latest batch stay manageable after a restart. For
/// unplaced results there are no pixels in the document to reconstruct.
pub(super) fn saved(
    app: &App,
    ui: &mut Ui,
    live: &HashSet<String>,
) -> Option<(String, Edit)> {
    let marks = &app.ai_result_marks;
    let mut edit = None;
    let mut heading = false;
    for entry in marks.store.entries() {
        if (marks.only_favorites && !entry.favorite) || live.contains(&entry.id) {
            continue;
        }
        if !heading {
            ui.label(egui::RichText::new(tr("aigen.saved_marks")).strong());
            heading = true;
        }
        let owner = Id::new(("ai_saved_mark", app.engine.instance(), &entry.id));
        let width = ui.available_width().clamp(34.0, 240.0);
        if let Some(tex) = preview(app, ui.ctx(), &entry.id) {
            let pixels = tex.size_vec2();
            let size = pixels * (width.min(92.0) / pixels.x.max(pixels.y));
            ui.add(egui::Image::new((tex.id(), size)));
        } else {
            let short = entry.id.get(..10).unwrap_or_default();
            ui.label(trf("aigen.mark_without_picture", &[("id", short)]));
        }
        let (_, area) = ui.allocate_space(vec2(width, height(width)));
        if let Some(change) = controls(app, ui, owner, &entry.id, area) {
            edit = Some((entry.id, change));
        }
        ui.add_space(4.0);
    }
    if marks.only_favorites && !heading && !live.iter().any(|id| marks.store.is_favorite(id)) {
        ui.label(tr("aigen.favorites_empty"));
    }
    edit
}
