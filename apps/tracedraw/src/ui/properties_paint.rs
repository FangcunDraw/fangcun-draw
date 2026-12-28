//! Properties paint rows (#295). Slot zero is the object's own paint.
//! The remaining slots index extra_fills or extra_strokes. Only the
//! selected row opens a full editor, below the list.
use super::{paint_order_step, tr, trf, App, Command, Fill, FillLook, Stroke, Tokens};
use crate::ui::{arrowhead_editor, line_style};
use crate::ui::btn_icons::{self, IconUi, B};
use crate::ui::tips::RichTip;
use egui::{Id, Rect, Sense, Ui};
use tracedraw_core::patch::{self, FillField, StrokeField};
use tracedraw_core::{Shape, ShapeKind};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum Kind {
    Fill,
    Outline,
}

impl Kind {
    pub(super) fn section(id: &str) -> Option<Self> {
        match id {
            "fill" => Some(Self::Fill),
            "outline" => Some(Self::Outline),
            _ => None,
        }
    }

    fn count(self, s: &Shape) -> usize {
        match self {
            Self::Fill => s.extra_fills.len(),
            Self::Outline => s.extra_strokes.len(),
        }
    }

    // Only directly rendered objects reach Shape::layers. Group, table,
    // symbol and clip containers draw their contents before that branch.
    fn aligned(self, app: &App) -> Option<bool> {
        let key = match self {
            Self::Fill => "paint_fill_alignment",
            Self::Outline => "paint_outline_alignment",
        };
        *app.from_selection(key, |selected| {
            let first = selected.first()?;
            let count = self.count(first);
            let present = self.present(first);
            selected.iter().all(|s| {
                !matches!(
                    s.kind,
                    ShapeKind::Group { .. } | ShapeKind::ClipFrame { .. }
                        | ShapeKind::Table(_) | ShapeKind::SymbolInstance { .. }
                ) && self.count(s) == count && self.present(s) == present
            }).then_some(present)
        })
    }

    fn present(self, s: &Shape) -> bool {
        match self {
            Self::Fill => !matches!(s.fill, Fill::None),
            Self::Outline => s.stroke.is_some(),
        }
    }
}

#[derive(Clone, Copy)]
enum Edit<'a> {
    Add,
    Remove(usize),
    // Trade the extra at this index with its predecessor.
    Earlier(usize),
    Fill(usize, &'a Fill, &'a [FillField], Option<(FillLook, FillLook)>),
    Stroke(usize, &'a Stroke, &'a [StrokeField]),
}

/// Prepare one object's change. Never copy the other stack, or an
/// unrelated dash, colour or look, from the first object in a selection.
fn commands(s: &Shape, kind: Kind, edit: Edit<'_>, out: &mut Vec<Command>) {
    let shapes = vec![s.id];
    if matches!(edit, Edit::Remove(0)) {
        out.push(match kind {
            Kind::Fill => Command::SetFill { shapes, fill: Fill::None },
            Kind::Outline => Command::SetStroke { shapes, stroke: None },
        });
        return;
    }
    let count = kind.count(s);
    let mut fills = s.extra_fills.clone();
    let mut strokes = s.extra_strokes.clone();
    let mut looks = (kind == Kind::Fill).then(|| {
        (0..fills.len()).map(|i| s.fill_look(i)).collect::<Vec<_>>()
    });
    match edit {
        Edit::Add if kind.present(s) => {
            if let Some(looks) = &mut looks {
                fills.push(s.fill.clone());
                looks.push(FillLook::default());
            } else if let Some(stroke) = &s.stroke {
                strokes.push(stroke.clone());
            }
        }
        Edit::Remove(slot) if slot > 0 && slot <= count => {
            if let Some(looks) = &mut looks {
                fills.remove(slot - 1);
                looks.remove(slot - 1);
            } else {
                strokes.remove(slot - 1);
            }
        }
        Edit::Earlier(i) if i < count && (i > 0 || kind.present(s)) => {
            if let Some(looks) = &mut looks {
                let mut fill = s.fill.clone();
                paint_order_step(Some(&mut fill), &mut fills, i, true);
                // Only extras have looks. At the primary boundary the
                // first extra slot keeps its grow, move and blur values.
                paint_order_step(None, looks, i, true);
                if i == 0 {
                    out.push(Command::SetFill { shapes: shapes.clone(), fill });
                }
            } else {
                let mut stroke = s.stroke.clone();
                paint_order_step(stroke.as_mut(), &mut strokes, i, true);
                if i == 0 {
                    out.push(Command::SetStroke { shapes: shapes.clone(), stroke });
                }
            }
        }
        Edit::Fill(i, value, fields, look) => {
            let Some(target) = fills.get_mut(i) else { return };
            *target = patch::patch_fill(target, value, fields);
            if let (Some((old, new)), Some(target)) = (look, looks.as_mut().and_then(|l| l.get_mut(i))) {
                if old.grow != new.grow {
                    target.grow = new.grow;
                }
                if old.move_x != new.move_x {
                    target.move_x = new.move_x;
                }
                if old.move_y != new.move_y {
                    target.move_y = new.move_y;
                }
                if old.blur != new.blur {
                    target.blur = new.blur;
                }
            }
        }
        Edit::Stroke(i, value, fields) => {
            let Some(target) = strokes.get_mut(i) else { return };
            *target = patch::patch_stroke(Some(target), value, fields);
        }
        _ => return,
    }
    out.push(Command::SetExtraPaint { shapes, fills, strokes, looks });
}

fn apply(app: &mut App, kind: Kind, edit: Edit<'_>) {
    // Check the current targets again for a delayed dialog or stale row.
    let Some(present) = kind.aligned(app) else { return };
    if !present && matches!(edit, Edit::Add | Edit::Remove(0) | Edit::Earlier(0)) {
        return;
    }
    let selected = app.selected_rc();
    let mut cmds = Vec::new();
    for s in selected.iter() {
        commands(s, kind, edit, &mut cmds);
    }
    if cmds.is_empty() {
        return;
    }
    if cmds.len() == 1 {
        if let Some(command) = cmds.pop() {
            match command {
                Command::SetExtraPaint { fills, strokes, looks, .. } if selected.len() == 1 => {
                    super::set_extra_paint(app, fills, strokes, looks);
                }
                other => app.run(other),
            }
        }
    } else {
        let label = match (kind, edit) {
            (Kind::Fill, Edit::Earlier(_)) => "Fill Order",
            (Kind::Outline, Edit::Earlier(_)) => "Outline Order",
            _ => "Fills and Outlines",
        };
        if let Err(e) = app.run_batch_keeping_lines(label, &cmds) {
            app.status = e.to_string();
        } else if let Some(recording) = &mut app.recording {
            recording.extend(cmds);
        }
    }
}

fn head_scope(app: &App) -> Id {
    Id::new((app.engine.instance(), app.engine.revision(), app.page, &app.selection))
}

pub(in crate::ui) fn set_extra_head(app: &mut App, scope: Id, i: usize, new: &Stroke) {
    if scope == head_scope(app) {
        let selected = app.selected_rc();
        if let Some(old) = selected.first().and_then(|s| s.extra_strokes.get(i)) {
            apply(app, Kind::Outline, Edit::Stroke(i, new, &patch::stroke_changes(old, new)));
        }
    }
}

pub(super) fn edit_extra(app: &mut App, ui: &mut Ui, s: &Shape, kind: Kind, i: usize) {
    ui.push_id(("extra_paint", kind, i), |ui| match kind {
        Kind::Fill => {
            let Some(old) = s.extra_fills.get(i) else { return };
            let mut fill = old.clone();
            let original = s.fill_look(i);
            let mut look = original;
            let edited = super::fill_editor(ui, &mut fill);
            let changed = super::fill_look_row(app, ui, &mut look);
            if edited && matches!(fill, Fill::None) {
                apply(app, kind, Edit::Remove(i + 1));
            } else if edited || changed {
                let fields = patch::fill_changes(old, &fill);
                apply(app, kind, Edit::Fill(i, &fill, &fields, changed.then_some((original, look))));
            }
        }
        Kind::Outline => {
            let Some(old) = s.extra_strokes.get(i) else { return };
            let mut stroke = Some(old.clone());
            let lib = line_style::OutlineLib::of(app);
            // Preserve pending requests from a bar outside this row.
            let pending_line = line_style::take_request(ui.ctx());
            let pending_head = arrowhead_editor::take_request(ui.ctx());
            if super::outline_editor(ui, &mut stroke, &lib) {
                if let Some(value) = &stroke {
                    let fields = patch::stroke_changes(old, value);
                    apply(app, kind, Edit::Stroke(i, value, &fields));
                } else {
                    apply(app, kind, Edit::Remove(i + 1));
                }
            }
            extra_dialog(app, ui, i, stroke);
            if pending_line {
                line_style::request(ui);
            }
            if let Some(end) = pending_head {
                arrowhead_editor::request(ui, end);
            }
        }
    });
}

fn extra_dialog(app: &mut App, ui: &Ui, i: usize, stroke: Option<Stroke>) {
    use crate::ui::dialogs::Dialog;
    if !matches!(app.dialog, Dialog::None) {
        return;
    }
    if line_style::take_request(ui.ctx()) {
        // Edit the same preset library, seeded from this row's pattern.
        if let Some(value) = stroke {
            app.dialog = Dialog::LineStyle(line_style::State::for_dash(
                &value.dash, &app.settings.custom_dashes,
            ));
        }
    } else if let Some(end) = arrowhead_editor::take_request(ui.ctx()) {
        app.show_arrowhead_editor(
            end,
            stroke,
            arrowhead_editor::Target::Extra(head_scope(app), i),
            (false, false),
        );
    }
}

#[derive(Clone, Copy)]
enum Sample<'a> {
    Paint(&'a Fill),
    Line(&'a Stroke),
    Mixed,
    Empty,
}

impl Sample<'_> {
    fn description(self) -> String {
        match self {
            Self::Empty => tr("docker.fill_none"),
            Self::Mixed => tr("docker.mixed"),
            Self::Paint(fill) => crate::app::fill_description(fill),
            Self::Line(s) => {
                let cap = match s.cap {
                    tracedraw_core::LineCap::Butt => "docker.cap_butt",
                    tracedraw_core::LineCap::Round => "docker.cap_round",
                    tracedraw_core::LineCap::Square => "docker.cap_square",
                };
                trf("docker.paint_line", &[
                    ("cap", &tr(cap)),
                    ("start", &super::arrowhead_name(&s.start_arrow)),
                    ("end", &super::arrowhead_name(&s.end_arrow)),
                ])
            }
        }
    }

    fn image(self) -> Option<egui::ColorImage> {
        match self {
            Self::Line(s) => arrowhead_editor::render_line(s, None, [144, 44]),
            Self::Paint(fill) => {
                // A square sample keeps the gradient's two axes distinct,
                // including translated and skewed handles, repeats and stops.
                let bounds = tracedraw_core::Rect::new(0., 0., 20., 20.);
                let pm = tracedraw_render::render_fill_image(fill, bounds, 60.)?;
                Some(egui::ColorImage::from_rgba_premultiplied(
                    [pm.width() as usize, pm.height() as usize],
                    pm.data(),
                ))
            }
            _ => None,
        }
    }

    fn draw(self, ui: &Ui, rect: Rect, slot: Id, version: Id) {
        use crate::ui::status::draw_swatch;
        let painter = ui.painter();
        let fallback = match self {
            Self::Mixed => return crate::ui::field::mixed_swatch(ui, rect),
            Self::Empty => return draw_swatch(painter, rect, None),
            Self::Paint(f @ (Fill::None | Fill::Solid(_))) => {
                return draw_swatch(painter, rect, crate::app::fill_preview_color(f));
            }
            Self::Paint(f) => crate::app::fill_preview_color(f),
            Self::Line(s) => Some(crate::canvas::to_color32(s.color)),
        };
        // Keep at most one texture per visible slot. Do not serialize or
        // clone bitmap patterns, custom heads or mesh nodes on every frame.
        type Cached = (Id, Option<egui::TextureHandle>);
        let kept = ui.data(|d| d.get_temp::<Cached>(slot));
        let texture = match kept {
            Some((v, t)) if v == version => t,
            _ => {
                let t = self.image().map(|img| {
                    ui.ctx().load_texture("paint_row", img, egui::TextureOptions::LINEAR)
                });
                ui.data_mut(|d| d.insert_temp(slot, (version, t.clone())));
                t
            }
        };
        let Some(t) = texture else {
            return draw_swatch(painter, rect, fallback);
        };
        painter.rect_filled(rect, 2., Tokens::field());
        if matches!(self, Self::Line(_)) {
            // A light and a dark half keep black and white lines visible.
            let mut half = rect;
            half.max.x = rect.center().x;
            painter.rect_filled(half, 2., Tokens::text_dim());
        }
        painter.image(
            t.id(), rect,
            Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1., 1.)),
            egui::Color32::WHITE,
        );
        painter.rect_stroke(rect, 2., (1., Tokens::border()), egui::StrokeKind::Inside);
    }
}

fn action(ui: &Ui, id: Id, rect: Rect, icon: B, key: &str, enabled: bool) -> bool {
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let r = ui.interact(rect, id, sense);
    r.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, enabled, tr(key)));
    crate::theme::paint_icon_button(ui.painter(), rect, enabled && (r.hovered() || r.has_focus()), false);
    let ink = if enabled { Tokens::icon() } else { Tokens::icon_off() };
    btn_icons::draw_b(ui.painter(), rect.shrink(4.), icon, ink);
    let tip = if icon == B::Minus { tr(key) } else { crate::ui::tips::keyed(key) };
    r.rich_tip(tip).clicked() && enabled
}

struct Row<'a> {
    kind: Kind,
    sample: Sample<'a>,
    slot: usize,
    count: usize,
    present: bool,
}

impl Row<'_> {
    fn show(&self, ui: &mut Ui, id: Id, version: Id, active: &mut usize) -> Option<Edit<'static>> {
        let n = self.slot;
        let outline = self.kind == Kind::Outline;
        let key = if outline { "docker.outline_n" } else { "docker.fill_n" };
        let name = trf(key, &[("n", &(n + 1).to_string())]);
        let width = ui.available_width();
        let buttons = if self.count == 0 { 1. } else { 3. };
        let label_width = (width - 26. * buttons).max(1.);
        let angle = match self.sample {
            Sample::Paint(Fill::Fountain(f))
                if f.angle.is_finite() && !matches!(
                    f.kind, tracedraw_core::FountainKind::Points | tracedraw_core::FountainKind::Shaped
                ) => Some(f.angle.rem_euclid(360.).to_radians() as f32),
            _ => None,
        };
        let preview_width: f32 = if outline { 72. } else { 22. };
        let show_chip = outline && label_width >= 106.;
        let detail = if angle.is_some() || show_chip { 24. } else { 0. };
        let split = label_width < preview_width + detail + 82.;
        let height = if split { 50. } else { 28. };
        let (row, _) = ui.allocate_exact_size(egui::vec2(width, height), Sense::hover());
        let face = Rect::from_min_size(row.min, egui::vec2(label_width, height));
        let r = ui.interact(face, id.with("edit"), Sense::click());
        if r.clicked() {
            *active = n;
            ui.ctx().request_repaint();
        }
        let selected = *active == n;
        let tip = trf("docker.paint_edit", &[("name", &name), ("paint", &self.sample.description())]);
        r.widget_info(|| egui::WidgetInfo::selected(
            egui::WidgetType::SelectableLabel, true, selected, &tip,
        ));
        if ui.is_rect_visible(row) {
            let p = ui.painter();
            crate::theme::paint_icon_button(p, face, r.hovered() || r.has_focus(), selected);
            if selected || r.has_focus() {
                p.rect_stroke(face, 3., (1., crate::theme::link_color()), egui::StrokeKind::Inside);
            }
            let sw = preview_width.min((label_width - 8.).max(1.));
            let sample = Rect::from_center_size(
                egui::pos2(face.left() + 4. + sw / 2., face.bottom() - 14.),
                egui::vec2(sw, 22. * sw / preview_width),
            );
            let texture = ui.id().with(("paint_tex", self.kind, n));
            self.sample.draw(ui, sample, texture, version);
            let center = sample.right_center() + egui::vec2(13., 0.);
            if let Some(angle) = angle.filter(|_| center.x + 8. <= face.right()) {
                // Fountain angles are counter-clockwise in page space.
                let axis = egui::vec2(angle.cos(), -angle.sin());
                let tip = center + axis * 7.;
                let side = egui::vec2(-axis.y, axis.x) * 3.;
                let ink = egui::Stroke::new(1.5, Tokens::text());
                p.line_segment([center - axis * 7., tip], ink);
                for offset in [side, -side] {
                    p.line_segment([tip, tip - axis * 4. + offset], ink);
                }
            } else if let (true, Sample::Line(s)) = (show_chip, self.sample) {
                let chip = Rect::from_center_size(center, egui::Vec2::splat(18.));
                if let Some(paint) = s.fill.as_deref() {
                    Sample::Paint(paint).draw(ui, chip, texture.with("chip"), version);
                } else {
                    crate::ui::status::draw_swatch(p, chip, Some(crate::canvas::to_color32(s.color)));
                }
            }
            let x = if split { face.left() + 4. } else { sample.right() + detail + 5. };
            let remaining = (face.right() - x - 4.).max(1.);
            let mut job = egui::text::LayoutJob::simple_singleline(
                name, egui::FontId::proportional(12.), Tokens::text(),
            );
            job.wrap = egui::text::TextWrapping::truncate_at_width(remaining);
            let galley = p.layout_job(job);
            let text_height = if split { 22. } else { 28. };
            let y = face.top() + (text_height - galley.size().y) / 2.;
            p.with_clip_rect(face).galley(egui::pos2(x, y), galley, Tokens::text());
        }
        r.rich_tip(tip);
        let button = |index: f32| Rect::from_center_size(
            egui::pos2(row.right() - 13. - index * 26., row.center().y),
            egui::Vec2::splat(24.),
        );
        if self.count > 0 {
            let earlier = n > 0 && (n > 1 || self.present);
            let later = n < self.count && (n > 0 || self.present);
            if action(ui, id.with("up"), button(2.), B::ArrowUp, "docker.paint_earlier", earlier) {
                *active = n.saturating_sub(1);
                return Some(Edit::Earlier(*active));
            }
            if action(ui, id.with("down"), button(1.), B::ArrowDown, "docker.paint_later", later) {
                *active = n + 1;
                return Some(Edit::Earlier(n));
            }
        }
        let remove = if outline { "docker.remove_outline" } else { "docker.remove_fill" };
        if action(ui, id.with("remove"), button(0.), B::Minus, remove, n > 0 || self.present) {
            if n > 0 && *active >= n {
                *active -= 1;
            }
            return Some(Edit::Remove(n));
        }
        None
    }
}

fn stack_id(app: &App, ui: &Ui, kind: Kind) -> Id {
    ui.id().with(("paint", kind, app.engine.instance(), app.page, &app.selection))
}

pub(super) fn stack(
    app: &mut App,
    ui: &mut Ui,
    first: &Shape,
    base: &Shape,
    kind: Kind,
    jump: bool,
) -> Option<(Kind, usize)> {
    let count = kind.count(first);
    let id = stack_id(app, ui, kind);
    let Some(present) = kind.aligned(app) else {
        ui.data_mut(|d| d.remove::<usize>(id));
        crate::ui::panel_style::muted_hint(ui, &tr("docker.paint_mixed_layers"));
        return None;
    };
    let (mixed, add, tip) = match kind {
        Kind::Fill => (
            !app.selection_fill_mix().is_empty(), "docker.add_fill", "docker.add_fill_tip",
        ),
        Kind::Outline => (
            !app.selection_stroke_mix().is_empty(), "docker.add_outline", "docker.add_outline_tip",
        ),
    };
    if !present && count == 0 {
        ui.data_mut(|d| d.remove::<usize>(id));
        return None;
    }
    let version = Id::new((app.engine.instance(), app.engine.revision(), first.id));
    let mut active = ui.data(|d| d.get_temp::<usize>(id)).unwrap_or(0);
    if jump || active > count {
        active = 0;
    }
    let mut change = None;
    let previous = active;
    let rows = |ui: &mut Ui| {
        crate::ui::panel_motion::rows(ui, id, count + usize::from(present));
        for slot in 0..=count {
            let sample = match (slot, kind) {
                (0, _) if mixed => Sample::Mixed,
                (0, Kind::Fill) => Sample::Paint(&base.fill),
                (0, Kind::Outline) => base.stroke.as_ref().map_or(Sample::Empty, Sample::Line),
                (_, Kind::Fill) => first.extra_fills.get(slot - 1).map_or(Sample::Empty, Sample::Paint),
                (_, Kind::Outline) => first.extra_strokes.get(slot - 1).map_or(Sample::Empty, Sample::Line),
            };
            let row = Row { kind, sample, slot, count, present };
            if let Some(op) = row.show(ui, id.with(slot), version, &mut active) {
                change = Some(op);
            }
        }
        if present && ui.ibutton(add).rich_tip(tr(tip)).clicked() {
            active = count + 1;
            change = Some(Edit::Add);
        }
    };
    if count > 0 {
        crate::ui::panel_components::SectionCard::frame().show(ui, rows);
    } else {
        ui.scope(rows);
    }
    ui.data_mut(|d| d.insert_temp(id, active));
    if let Some(change) = change {
        if app.live_arrow.is_some() {
            app.end_arrow_preview();
        }
        apply(app, kind, change);
        // Finish this pass with its original snapshot. The next pass
        // reads the command result before resolving the new index.
        active = previous;
        ui.ctx().request_repaint();
    }
    active.checked_sub(1).map(|i| (kind, i))
}

#[cfg(test)]
#[path = "properties_paint_tests.rs"]
mod tests;
