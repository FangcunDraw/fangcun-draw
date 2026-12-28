//! The same title row for docked, floating and embedded panels. The parent
//! retains drag, context menu, stacking and expansion behaviour.
use crate::app::{App, DockerPlace, DockerTab};
use crate::i18n::tr;
use crate::panel_header::{ActionState, HeaderAction, PanelHeaderSpec};
use crate::theme::{self, Tokens};
use crate::ui::btn_icons::{draw_b, B};
use crate::ui::tips::RichTip;
use egui::{Color32, FontId, Id, Rect, Sense, Ui};

const BUTTON: f32 = 24.;
const ICON: f32 = 16.;
const PAD: f32 = 5.;

#[derive(Clone)]
struct TitleLayout {
    width: f32,
    scale: f32,
    color: Color32,
    font: FontId,
    atlas_fill: f32,
    // A mirrored title can display a different word order than its source.
    rtl_source: Option<std::sync::Arc<str>>,
    galley: std::sync::Arc<egui::Galley>,
}

fn cached_title(
    ui: &Ui,
    id: Id,
    text: &str,
    rtl: bool,
    width: f32,
    layout: impl FnOnce(egui::text::LayoutJob) -> std::sync::Arc<egui::Galley>,
) -> std::sync::Arc<egui::Galley> {
    let id = id.with("heading_layout");
    let color = Tokens::text();
    let font = theme::bold(12.5);
    let scale = ui.ctx().pixels_per_point();
    let atlas_fill = ui.ctx().fonts(|fonts| fonts.font_atlas_fill_ratio());
    if let Some(old) = ui.data(|data| data.get_temp::<TitleLayout>(id)) {
        let same_title = match (&old.rtl_source, rtl) {
            (Some(source), true) => source.as_ref() == text,
            (None, false) => old.galley.text() == text,
            _ => false,
        };
        if old.width == width && old.scale == scale && old.color == color
            && old.font == font && same_title && old.atlas_fill <= atlas_fill
        {
            return old.galley;
        }
    }
    let visual = if rtl { super::tabs::seen_title(text) } else { text.to_owned() };
    let mut job = egui::text::LayoutJob::simple_singleline(visual, font.clone(), color);
    job.wrap = egui::text::TextWrapping::truncate_at_width(width);
    let galley = layout(job);
    ui.data_mut(|data| data.insert_temp(id, TitleLayout {
        width, scale, color, font, atlas_fill,
        rtl_source: rtl.then(|| std::sync::Arc::<str>::from(text)),
        galley: galley.clone(),
    }));
    galley
}

#[test]
fn static_heading_layout_calls() {
    let ctx = theme::ui_context();
    let mut calls = 0;
    for frame in 0..102 {
        let mut output = ctx.run_ui(Default::default(), |ui| {
            let text = if frame < 101 { "Example" } else { "Changed" };
            let width = if frame < 100 { 180. } else { 340. };
            let title = cached_title(ui, Id::new("test"), text, false, width, |job| {
                calls += 1;
                ui.painter().layout_job(job)
            });
            assert_eq!(title.text(), text);
        });
        output.textures_delta.clear();
    }
    // Without caching the title was laid out on all 102 passes.
    assert_eq!(calls, 3);
}

#[test]
fn heading_cache_tracks_direction_and_reuses_mirrored_words() {
    let ctx = theme::ui_context();
    let text = "تصدير العمل مقطعة*";
    let mut calls = 0;
    for rtl in [false, true, true, false] {
        let mut output = ctx.run_ui(Default::default(), |ui| {
            let title = cached_title(ui, Id::new("bidi"), text, rtl, 340., |job| {
                calls += 1;
                ui.painter().layout_job(job)
            });
            assert_eq!(title.text(), if rtl { "*مقطعة العمل تصدير" } else { text });
        });
        output.textures_delta.clear();
    }
    assert_eq!(calls, 3);
}

struct PanelHeader {
    id: Id,
    spec: PanelHeaderSpec,
    ratio: Option<String>,
    ink: Color32,
    fold_left: bool,
}

impl PanelHeader {
    fn action(&self, action: HeaderAction, active: bool) -> (B, String) {
        match action {
            HeaderAction::Close => (B::Cross, tr("docker.close_docker")),
            HeaderAction::Pin if active => (B::Pin, tr("panel_header.unpin")),
            HeaderAction::Pin => (B::Pin, tr("panel_header.pin")),
            HeaderAction::Collapse if self.ratio.is_some() => {
                if active {
                    (if crate::i18n::is_rtl() { B::ArrowLeft } else { B::ArrowRight }, tr("panel_header.expand"))
                } else {
                    (B::ArrowDown, tr("docker.collapse"))
                }
            }
            HeaderAction::Collapse => {
                let icon = if self.fold_left { B::ArrowLeft } else { B::ArrowRight };
                (icon, tr(if active { "docker.unstack" } else { "docker.collapse" }))
            }
        }
    }

    fn paint(&self, ui: &Ui, bar: Rect) -> Option<HeaderAction> {
        let painter = ui.painter().with_clip_rect(bar);
        painter.rect_filled(bar, 0., Tokens::tab_strip());
        // Reserve space in logical coordinates. Mirror the centers and
        // hit targets, never the glyphs or the surrounding scroll area.
        let rtl = crate::i18n::is_rtl();
        let x = |logical: f32| if rtl { bar.left() + bar.right() - logical } else { logical };
        let mut left = bar.left() + PAD;
        let mut right = bar.right();
        let mut clicked = None;
        // Reserve hit targets first, from the outside inward.
        for action in HeaderAction::ALL.into_iter().rev() {
            let Some(state) = self.spec.action(action).filter(|s| s.is_available()) else {
                continue;
            };
            if right - bar.left() < BUTTON {
                break;
            }
            let center = egui::pos2(x(right - BUTTON * 0.5), bar.center().y);
            right -= BUTTON;
            let button = Rect::from_center_size(center, egui::Vec2::splat(BUTTON - 2.));
            let response = ui.interact(button, self.id.with(action), Sense::click());
            let (icon, tip) = self.action(action, state.is_active());
            response.widget_info(|| egui::WidgetInfo::labeled(
                egui::WidgetType::Button, response.enabled(), &tip,
            ));
            theme::paint_icon_button(
                &painter, button, response.hovered() || response.has_focus(),
                action == HeaderAction::Pin && state.is_active(),
            );
            draw_b(&painter, button.shrink(3.), icon, Tokens::icon());
            if response.rich_tip(tip).clicked() {
                clicked = Some(action);
            }
        }
        if let Some(text) = self.ratio.clone().or_else(|| self.spec.badge_label()) {
            let label = painter.layout_no_wrap(text, FontId::proportional(11.), self.ink);
            let width = label.size().x + 2. * PAD;
            if right - left >= width + ICON + PAD {
                let pill = Rect::from_center_size(
                    egui::pos2(x(right - width * 0.5), bar.center().y), egui::vec2(width, 19.),
                );
                painter.rect_filled(pill, 9., Tokens::field());
                painter.galley(pill.center() - label.size() * 0.5, label, self.ink);
                right -= width + PAD;
            }
        }
        if let Some(key) = self.spec.icon().filter(|_| right - left >= 2. * ICON + PAD) {
            let icon = match key {
                "image" => B::Picture,
                "chat" => B::Chat,
                _ => B::Plug,
            };
            let tile = Rect::from_center_size(
                egui::pos2(x(left + ICON * 0.5), bar.center().y), egui::Vec2::splat(ICON),
            );
            draw_b(&painter, tile, icon, Tokens::icon());
            left += ICON + PAD;
        }
        if right > left {
            let title = cached_title(ui, self.id, self.spec.title(), rtl, right - left, |job| {
                painter.layout_job(job)
            });
            let start = if rtl { x(left) - title.size().x } else { left };
            let origin = egui::pos2(start, bar.center().y - title.size().y * 0.5);
            painter.with_clip_rect(Rect::from_x_y_ranges(x(left).min(x(right))..=x(left).max(x(right)), bar.y_range()))
                .galley(origin, title, Tokens::text());
        }
        clicked
    }
}

fn docker_id(tab: DockerTab) -> Id {
    Id::new(("panel_header", tab.key()))
}

/// Share the context menu's saved lock. Other tabs open below a pinned
/// panel, preserving its position and the order of the existing tabs.
pub(super) fn docker(app: &mut App, ui: &Ui, bar: Rect, tab: DockerTab, place: DockerPlace) -> bool {
    let (icon, count) = match tab {
        DockerTab::AiGenerate => ("image", app.ai_image.results.len()),
        DockerTab::Assistant => ("chat", app.selection.len()),
        _ => return false,
    };
    let Ok(spec) = PanelHeaderSpec::new(&tr(tab.key())).and_then(|s| s.with_icon(icon)) else {
        return false;
    };
    let docked = place != DockerPlace::Floating;
    let lower = docked && app.docker_below(place) == Some(tab);
    let pinned = app.docker_locked(tab);
    let header = PanelHeader {
        id: docker_id(tab),
        spec: spec.with_badge(u32::try_from(count).unwrap_or(u32::MAX))
            .with_action(ActionState::new(HeaderAction::Pin, docked, pinned))
            .with_action(ActionState::new(HeaderAction::Collapse, docked, lower)),
        ratio: None,
        ink: theme::link_color(),
        fold_left: super::dockers::strip_at_left(place),
    };
    match header.paint(ui, bar) {
        Some(HeaderAction::Close) => app.close_docker(tab),
        Some(HeaderAction::Collapse) if lower => app.unstack_tab(place, tab),
        Some(HeaderAction::Collapse) => app.set_docker_column(place, false, None),
        Some(HeaderAction::Pin) => app.set_docker_locked(tab, !pinned),
        None => {}
    }
    true
}

/// The manager owns its expansion state and any pending navigation.
/// Leave the body there, and report clicks on either the bar or its arrow.
pub(super) fn connections(
    ui: &mut Ui, id: Id, open: bool, badge: &(String, Color32),
) -> Option<(egui::Response, bool)> {
    let title = tr("conn.title");
    let spec = PanelHeaderSpec::new(&title).and_then(|s| s.with_icon("plug")).ok()?;
    let header = PanelHeader {
        id,
        spec: spec.with_action(ActionState::available(HeaderAction::Collapse).with_active(!open))
            .with_action(ActionState::unavailable(HeaderAction::Pin))
            .with_action(ActionState::unavailable(HeaderAction::Close)),
        ratio: Some(badge.0.clone()),
        ink: badge.1,
        fold_left: false,
    };
    let (bar, response) = ui.allocate_exact_size(
        egui::vec2(ui.available_width(), super::dockers::TITLE_H), Sense::click(),
    );
    response.widget_info(|| egui::WidgetInfo::labeled(
        egui::WidgetType::Button, response.enabled(), &title,
    ));
    let action = header.paint(ui, bar);
    Some((response.rich_tip(title), action == Some(HeaderAction::Collapse)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(app: &mut App, ui: &mut Ui, tab: DockerTab) {
        let (bar, _) = ui.allocate_exact_size(
            egui::vec2(ui.available_width(), super::super::dockers::TITLE_H),
            Sense::click_and_drag(),
        );
        assert!(docker(app, ui, bar, tab, DockerPlace::Right));
    }

    #[test]
    fn arabic_headers_mirror_hit_areas_inside_scrolling_panels() {
        crate::i18n::with_thread_language("ar", || {
            for width in [180., 340.] {
                let mut app = App::headless();
                let tab = DockerTab::Assistant;
                app.open_docker(tab);
                let ctx = theme::ui_context();
                App::setup_context(&ctx);
                for _ in 0..2 {
                    let mut out = ctx.run_ui(egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(width, 100.))),
                        ..Default::default()
                    }, |ui| {
                        egui::ScrollArea::vertical().show(ui, |ui| {
                            row(&mut app, ui, tab);
                            ui.add_space(200.);
                        });
                    });
                    out.textures_delta.clear();
                }
                let button = |action| ctx.read_response(docker_id(tab).with(action)).unwrap().rect;
                let close = button(HeaderAction::Close);
                let pin = button(HeaderAction::Pin);
                assert!(close.right() <= pin.left());
                assert!(close.left() >= 0. && pin.right() < width);
                crate::batch_shot::render(&format!("494-{width}"), width, 96., |ui| {
                    row(&mut app, ui, tab);
                    let _ = connections(ui, Id::new("section"), false, &("1/2".into(), theme::link_color()));
                });
            }
        });
    }

    #[test]
    fn ui_pr370_shots() {
        for width in [180., 340.] {
            for tab in [DockerTab::AiGenerate, DockerTab::Assistant] {
                let mut app = App::headless();
                app.open_docker(tab);
                let ctx = theme::ui_context();
                App::setup_context(&ctx);
                ctx.enable_accesskit();
                let frame = |app: &mut App, events| {
                    let mut out = ctx.run_ui(egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(
                            egui::Pos2::ZERO, egui::vec2(width, 160.),
                        )),
                        events,
                        ..Default::default()
                    }, |ui| {
                        row(app, ui, tab);
                        assert!(ui.min_rect().right() <= width + 1.);
                    });
                    out.textures_delta.clear();
                    out.platform_output.accesskit_update.unwrap()
                };
                frame(&mut app, Vec::new());
                let tree = frame(&mut app, Vec::new());
                for key in ["docker.collapse", "panel_header.pin", "docker.close_docker"] {
                    let text = tr(key);
                    assert!(tree.nodes.iter().any(|(_, node)| {
                        node.label() == Some(text.as_str())
                    }), "missing accessible name {text}");
                }
                let click = |app: &mut App, action| {
                    let response = ctx.read_response(docker_id(tab).with(action)).unwrap();
                    let pos = response.rect.center();
                    assert!(response.interact_rect.contains(pos));
                    assert!(ctx.content_rect().contains_rect(response.rect));
                    for pressed in [true, false] {
                        frame(app, vec![
                            egui::Event::PointerMoved(pos),
                            egui::Event::PointerButton {
                                pos, button: egui::PointerButton::Primary, pressed,
                                modifiers: Default::default(),
                            },
                        ]);
                    }
                };
                click(&mut app, HeaderAction::Pin);
                assert!(app.docker_locked(tab));
                click(&mut app, HeaderAction::Pin);
                assert!(!app.docker_locked(tab));
                click(&mut app, HeaderAction::Collapse);
                assert!(!app.docker_column(DockerPlace::Right).2);
                app.open_docker(tab);
                click(&mut app, HeaderAction::Close);
                assert!(app.docker_place(tab).is_none());
            }
        }
        if std::env::var_os("FANGCUN_SHOTS").is_some() {
            let mut app = App::headless();
            app.set_docker_locked(DockerTab::Assistant, true);
            crate::batch_shot::render("370", 300., 104., |ui| {
                row(&mut app, ui, DockerTab::AiGenerate);
                row(&mut app, ui, DockerTab::Assistant);
                let _ = connections(ui, Id::new("connections_section"), false,
                    &("1/2".into(), theme::link_color()));
            });
        }
    }
}
