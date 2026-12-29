//! Thumbnail tools share the gallery's existing command dispatch.
use super::{result_marks, texture};
use crate::ai_result_actions::{ResultAction, ResultActions, ResultStatus};
use crate::ai_result_marks::Edit;
use crate::app::App;
use crate::i18n::tr;
use crate::theme::Tokens;
use crate::ui::{ai_result_drag, btn_icons, tips::RichTip};
use egui::{vec2, Color32, Id, Rect, Sense, Stroke, StrokeKind, Ui, Vec2, WidgetInfo, WidgetType};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Action {
    Select,
    Enlarge,
    Again,
    Download,
    Insert,
    Discard,
    Mark(Edit),
}

const TOOLS: [(Action, &str); 4] = [
    (Action::Enlarge, "aigen.gallery_enlarge"),
    (Action::Again, "aigen.make_again"),
    (Action::Download, "options.download"),
    (Action::Insert, "aigen.place_again"),
];
const DISCARD: &str = "aigen.discard";

pub(super) fn card_id(index: usize) -> Id {
    Id::new(("aigen_result_card", index))
}

fn enabled(model: &ResultActions, tool: Action) -> bool {
    match tool {
        Action::Again => model.available(ResultAction::Reroll),
        Action::Download => model.available(ResultAction::SaveAs),
        Action::Insert => !model.busy() && model.available(ResultAction::Insert),
        Action::Discard => model.available(ResultAction::Discard),
        Action::Select | Action::Enlarge | Action::Mark(_) => true,
    }
}

fn button(ui: &Ui, rect: Rect, id: Id, key: &str, enabled: bool) -> bool {
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let button = ui.interact(rect, id.with(key), sense).rich_tip_with(|| {
        let note = match key {
            "aigen.gallery_enlarge" => "aigen.gallery_enlarge_note",
            "aigen.make_again" => "aigen.make_again_note",
            DISCARD => "aigen.discard_note",
            _ => return tr(key),
        };
        crate::ui::tips::pair(key, note)
    });
    button.widget_info(|| WidgetInfo::labeled(WidgetType::Button, enabled, tr(key)));
    if button.gained_focus() {
        button.scroll_to_me(None);
    }
    let hot = enabled && (button.hovered() || button.has_focus());
    let painter = ui.painter();
    painter.rect_filled(rect, 6.0, Tokens::field());
    let border = if hot {
        crate::theme::link_color()
    } else {
        Tokens::border()
    };
    painter.rect_stroke(
        rect,
        6.0,
        Stroke::new(if hot { 2.0 } else { 1.0 }, border),
        StrokeKind::Inside,
    );
    let icon = Rect::from_center_size(rect.center(), Vec2::splat((rect.width() - 6.0).min(17.0)));
    btn_icons::draw(
        painter,
        icon,
        key,
        if enabled {
            Tokens::text()
        } else {
            Tokens::icon_off()
        },
    );
    // The first click already acted. Do not also insert a copy on release
    // of the second click or repeat the action while Enter is held down.
    enabled
        && button.clicked()
        && !button.double_clicked()
        && !button.triple_clicked()
        && !ui.input(|input| {
            input.events.iter().any(|e| {
                matches!(
                    e,
                    egui::Event::Key {
                        key: egui::Key::Enter | egui::Key::Space,
                        repeat: true,
                        pressed: true,
                        ..
                    }
                )
            })
        })
}

fn shade(ui: &Ui, area: Rect) {
    let bottom = Tokens::panel().gamma_multiply(0.95);
    let mut fade = egui::Mesh::default();
    fade.colored_vertex(area.left_top(), Color32::TRANSPARENT);
    fade.colored_vertex(area.right_top(), Color32::TRANSPARENT);
    fade.colored_vertex(area.right_bottom(), bottom);
    fade.colored_vertex(area.left_bottom(), bottom);
    fade.add_triangle(0, 1, 2);
    fade.add_triangle(0, 2, 3);
    ui.painter().add(egui::Shape::mesh(fade));
}

/// Reserve all rows before hover so exposing the tools never moves the grid.
fn card(
    ui: &mut Ui,
    id: Id,
    tex: &egui::TextureHandle,
    width: f32,
    model: ResultActions,
    compared: bool,
    source: (&App, usize),
) -> Option<Action> {
    const PAD: f32 = 5.0;
    const GAP: f32 = 2.0;
    let side = (width - 2.0 * PAD).clamp(1.0, 28.0);
    let pitch = side + GAP;
    let columns = if width >= 4.0 * pitch - GAP + 2.0 * PAD {
        4
    } else if width >= 2.0 * pitch - GAP + 2.0 * PAD {
        2
    } else {
        1
    };
    let bar_h = (TOOLS.len() / columns) as f32 * pitch - GAP;
    let height = width.max(bar_h + 36.0);
    let (_, slot) = ui.allocate_space(vec2(width, height + result_marks::height(width) + 3.0));
    let rect = Rect::from_min_size(slot.min, vec2(width, height));
    // Capture the card before egui advances focus on Tab. Otherwise the
    // controls would vanish on the frame in which the first takes focus.
    let focus = ui.memory(|m| m.focused());
    let draggable = enabled(&model, Action::Insert) && ai_result_drag::supported(ui);
    let (sense, tip) = if draggable {
        (Sense::click_and_drag(), "aigen.drag_result")
    } else {
        (Sense::click(), "aigen.candidate_note")
    };
    let picture = &source.0.ai_image.results[source.1];
    let badge = crate::ui::e117_result_badge::Badge::new(ui, rect, picture);
    let response = ui.interact(rect, id, sense).rich_tip_with(|| {
        if ui.rect_contains_pointer(badge.rect) {
            badge.tip.clone()
        } else {
            tr(tip)
        }
    });
    response.widget_info(|| {
        WidgetInfo::selected(
            WidgetType::SelectableLabel,
            true,
            model.selected(),
            tr("aigen.candidate_note"),
        )
    });
    if response.gained_focus() {
        response.scroll_to_me(None);
    }
    if response.has_focus() {
        ui.memory_mut(|m| m.set_focus_lock_filter(id, egui::EventFilter {
            horizontal_arrows: true,
            ..Default::default()
        }));
    }
    let reveal = ui.rect_contains_pointer(rect)
        || response.has_focus()
        || focus == Some(id)
        || focus == Some(id.with(DISCARD))
        || TOOLS.iter().any(|(_, key)| focus == Some(id.with(*key)));
    let painter = ui.painter();
    painter.rect_filled(rect, 8.0, Tokens::panel());
    let size = tex.size_vec2();
    let scale = ((width - 4.0) / size.x).min((height - 4.0) / size.y);
    let image = Rect::from_center_size(rect.center(), size * scale);
    egui::Image::new((tex.id(), image.size()))
        .corner_radius(6)
        .paint_at(ui, image);
    badge.paint(ui);
    let mut hit = response.clicked().then_some(Action::Select);
    if reveal {
        let top = rect.bottom() - PAD - bar_h;
        let left = rect.center().x - (columns as f32 * pitch - GAP) / 2.0;
        let mut area = rect.shrink(3.0);
        area.min.y = (top - 16.0).max(area.top());
        shade(ui, area);
        for (n, (tool, key)) in TOOLS.iter().copied().enumerate() {
            let pos = egui::pos2(
                left + (n % columns) as f32 * pitch,
                top + (n / columns) as f32 * pitch,
            );
            let target = Rect::from_min_size(pos, Vec2::splat(side));
            let available = enabled(&model, tool);
            if button(ui, target, id, key, available) {
                hit = Some(tool);
            } else if !available
                && response
                    .interact_pointer_pos()
                    .is_some_and(|pos| target.contains(pos))
            {
                // A disabled tool senses hover only. Its parent must not
                // turn a click on the tool into a change of selection.
                hit = None;
            }
        }
    }
    let cross = Rect::from_min_size(rect.right_top() + vec2(-27.0, PAD), Vec2::splat(22.0));
    // A click-only overlay can leave its parent in charge of a drag.
    // Reserve those hit boxes even after the pointer has left the card.
    if draggable && response.drag_started_by(egui::PointerButton::Primary) {
        let origin = ui.input(|i| i.pointer.press_origin());
        if origin.is_some_and(|p| !cross.contains(p) && p.y < rect.bottom() - PAD - bar_h) {
            ai_result_drag::start(source.0, source.1, tex.id(), &response);
        }
    }
    if button(ui, cross, id, DISCARD, enabled(&model, Action::Discard)) {
        hit = Some(Action::Discard);
    }
    let stroke = if model.selected() {
        Stroke::new(2.5, crate::theme::link_color())
    } else if compared {
        Stroke::new(1.0, crate::theme::link_color())
    } else {
        Stroke::new(1.0, Tokens::border())
    };
    painter.rect_stroke(rect, 8.0, stroke, StrokeKind::Inside);
    if response.has_focus() {
        painter.rect_stroke(
            rect.shrink(3.0),
            5.0,
            Stroke::new(1.5, Tokens::text()),
            StrokeKind::Inside,
        );
    }
    hit
}

/// `order` lists the indices of the pictures in the order they are
/// drawn (E105): the view the filter and sort bar chose. An index is
/// still the list's own, so a card acts on its own picture.
pub(super) fn marked_grid(
    app: &App,
    ui: &mut Ui,
    order: &[usize],
    shown: usize,
    compare: Option<usize>,
    live: &mut std::collections::HashSet<String>,
) -> Option<(usize, Action)> {
    let available = ui.available_width();
    let count = order.len();
    let width = if count == 1 {
        available.min(240.0)
    } else if available >= 166.0 {
        ((available - 6.0) / 2.0).floor().min(136.0)
    } else {
        available.min(136.0)
    };
    if width < 34.0 {
        return None;
    }
    let busy = app.ai_image.busy();
    let mut selected = None;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = Vec2::splat(6.0);
        for &index in order {
            let Some(result) = app.ai_image.results.get(index) else {
                continue;
            };
            let Some(tex) = texture(ui.ctx(), &result.png) else {
                continue;
            };
            let id = result_marks::identify(ui.ctx(), &tex, &result.png);
            live.insert(id.clone());
            let marks = &app.ai_result_marks;
            if marks.only_favorites && !marks.store.is_favorite(&id) {
                continue;
            }
            if marks.store.contains(&id) {
                result_marks::remember(app, ui.ctx(), &id, &tex);
            }
            let model =
                ResultActions::new(ResultStatus::Ready, shown == index, count > 1, true, busy);
            if let Some(action) = card(
                ui,
                card_id(index),
                &tex,
                width,
                model,
                compare == Some(index),
                (app, index),
            ) {
                selected = Some((index, action));
            }
            if let Some(edit) = result_marks::under_card(app, ui, card_id(index), &id) {
                selected = Some((index, Action::Mark(edit)));
            }
        }
    });
    selected
}

#[cfg(test)]
fn grid(
    app: &App,
    ui: &mut Ui,
    order: &[usize],
    shown: usize,
    compare: Option<usize>,
) -> Option<(usize, Action)> {
    marked_grid(app, ui, order, shown, compare, &mut Default::default())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ai_image::GenImage;
    use egui::{Event, Key, Modifiers, Pos2};

    fn sample() -> App {
        crate::ai_gallery::reset();
        let mut app = App::headless();
        app.settings.ai_enabled = true;
        app.settings.ai.mock = true;
        app.ai_image.prompt = "Mountain postcard".into();
        for warm in [true, false] {
            let image = image::RgbaImage::from_fn(120, 120, |x, y| {
                let x = x as i32;
                let y = y as i32;
                let sky = if warm {
                    [254, 221, 181]
                } else {
                    [188, 221, 247]
                };
                let peak = if warm { [205, 108, 78] } else { [60, 107, 143] };
                let [r, g, b] = if y > 68 + (x - 36).abs() / 2 {
                    [30, 77, 92]
                } else if y > 34 + (x - 82).abs() * 2 / 3 {
                    peak
                } else if (x - 37).pow(2) + (y - 38).pow(2) < 17 * 17 {
                    [255, 163, 71]
                } else {
                    sky
                };
                image::Rgba([r, g, b, 255])
            });
            app.ai_image.results.push(GenImage {
                meta: Default::default(),
                png: crate::bitmap_fx::encode(&image).expect("encode sample"),
                width: 120,
                height: 120,
            });
        }
        app
    }

    fn key(key: Key) -> Vec<Event> {
        [true, false]
            .into_iter()
            .map(|pressed| Event::Key {
                key,
                physical_key: None,
                pressed,
                repeat: false,
                modifiers: Modifiers::NONE,
            })
            .collect()
    }

    fn draw(
        ctx: &egui::Context,
        width: f32,
        events: Vec<Event>,
        mut show: impl FnMut(&mut Ui),
    ) -> egui::FullOutput {
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(width, 1000.0))),
                events,
                ..Default::default()
            },
            |ui| {
                show(ui);
                assert!(ui.min_rect().right() <= width + 0.5, "{:?}", ui.min_rect());
            },
        );
        output.textures_delta.clear();
        output
    }

    #[test]
    fn marks_fit_each_card_in_narrow_and_wide_grids() {
        let app = sample();
        for width in [180., 240., 340.] {
            let ctx = crate::theme::ui_context();
            draw(&ctx, width, vec![], |ui| {
                grid(&app, ui, &[1, 0], 0, None);
            });
            for index in [0, 1] {
                let id = card_id(index);
                let card = ctx.read_response(id).expect("thumbnail").rect;
                let mut buttons = Vec::new();
                for n in 0..=5u8 {
                    let button = ctx.read_response(id.with(("mark", n))).expect("mark button").rect;
                    assert!(button.left() >= card.left() && button.right() <= card.right());
                    assert!(button.top() > card.bottom());
                    assert!(buttons.iter().all(|b: &Rect| !b.intersects(button)));
                    buttons.push(button);
                }
            }
        }
        crate::ai_gallery::reset();
    }

    #[test]
    fn starring_and_rating_a_card_immediately_filter_the_gallery_without_selecting_it() {
        use crate::ai_result_marks::picture_id;
        crate::i18n::with_thread_language("en", || {
            let mut app = sample();
            let ctx = crate::theme::ui_context();
            ctx.enable_accesskit();
            let before = app.ai_image.results.clone();
            let undo = app.engine.undo_len();
            let id = picture_id(&before[1].png);
            let frame = |app: &mut App, events| {
                draw(&ctx, 340., events, |ui| super::super::results(app, ui))
            };
            frame(&mut app, vec![]);
            let mark = |app: &mut App, n: u8| {
                let button = card_id(1).with(("mark", n));
                ctx.memory_mut(|m| m.request_focus(button));
                frame(app, key(Key::Enter));
            };
            mark(&mut app, 0);
            assert!(app.ai_result_marks.store.is_favorite(&id));
            for n in 1..=5 {
                mark(&mut app, n);
                assert_eq!(app.ai_result_marks.store.rating(&id), Some(n));
            }
            let out = frame(&mut app, vec![]);
            let tree = out.platform_output.accesskit_update.expect("accessible results");
            let label = tr("aigen.results_favorites");
            let b = tree.nodes.iter().find_map(|(_, node)| {
                (node.label() == Some(label.as_str())).then(|| node.bounds()).flatten()
            }).expect("favorites filter");
            let pos = egui::pos2(((b.x0 + b.x1) * 0.5) as f32, ((b.y0 + b.y1) * 0.5) as f32);
            frame(&mut app, vec![Event::PointerMoved(pos)]);
            for pressed in [true, false] {
                frame(&mut app, vec![Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: Modifiers::NONE,
                }]);
            }
            assert!(app.ai_result_marks.only_favorites);
            frame(&mut app, vec![]);
            assert!(ctx.read_response(card_id(0)).is_none());
            assert!(ctx.read_response(card_id(1)).is_some());
            mark(&mut app, 0);
            assert!(!app.ai_result_marks.store.is_favorite(&id));
            assert_eq!(app.ai_result_marks.store.rating(&id), Some(5));
            assert_eq!(app.ai_image.results, before);
            assert_eq!(app.ai_image.result_index, 0);
            assert!(app.ai_image.sent.is_empty());
            assert_eq!(app.engine.undo_len(), undo);
            crate::ai_gallery::reset();
        });
    }

    #[test]
    fn reopened_marks_render_a_placed_thumbnail_and_an_unplaced_rating_without_a_batch() {
        use crate::ai_result_marks::{picture_id, ResultMarks};
        let mut app = sample();
        let image = app.ai_image.results[0].clone();
        let star = picture_id(&image.png);
        let rated = picture_id(&app.ai_image.results[1].png);
        app.ai_place_image(&image, None, false);
        app.mark_result(&star, Edit::Star);
        app.mark_result(&rated, Edit::Rate(4));
        let mut copy = std::borrow::Cow::Borrowed(app.doc());
        app.ai_result_marks.include_in_save(&mut copy).unwrap();
        let mut doc = copy.into_owned();
        let marks = ResultMarks::take_local(&mut doc);
        let mut fresh = App::headless();
        fresh.open_document(doc, None);
        fresh.ai_result_marks = marks;
        let ctx = crate::theme::ui_context();
        let instance = fresh.engine.instance();
        let control = |id: &str, n: u8| {
            Id::new(("ai_saved_mark", instance, id)).with(("mark", n))
        };
        let frame = |app: &mut App, events| {
            draw(&ctx, 180., events, |ui| super::super::results(app, ui))
        };
        frame(&mut fresh, vec![]);
        assert!(ctx.read_response(control(&star, 0)).is_some());
        assert!(ctx.read_response(control(&rated, 4)).is_some());
        let has_preview = |id: &str| {
            let key = Id::new(("ai_mark_preview", instance, id));
            ctx.data(|d| d.get_temp::<egui::TextureHandle>(key).is_some())
        };
        assert!(has_preview(&star));
        assert!(!has_preview(&rated));
        fresh.ai_result_marks.only_favorites = true;
        frame(&mut fresh, vec![]);
        frame(&mut fresh, vec![]);
        assert!(ctx.read_response(control(&star, 0)).is_some());
        assert!(ctx.read_response(control(&rated, 4)).is_none());
        ctx.memory_mut(|m| m.request_focus(control(&star, 0)));
        frame(&mut fresh, key(Key::Enter));
        assert!(!fresh.ai_result_marks.store.contains(&star));
        assert_eq!(fresh.ai_result_marks.store.rating(&rated), Some(4));
        assert!(fresh.ai_image.results.is_empty() && fresh.ai_image.sent.is_empty());
        crate::ai_gallery::reset();
    }

    #[test]
    fn arrows_follow_display_order_and_respect_custom_bindings() {
        let mut app = sample();
        let ctx = crate::theme::ui_context();
        let frame = |app: &App, events| {
            let mut next = None;
            draw(&ctx, 180., events, |ui| {
                next = super::super::panel_keys::step(app, ui, &[1, 0]);
                grid(app, ui, &[1, 0], 0, None);
            });
            next
        };
        frame(&app, vec![]);
        ctx.memory_mut(|m| m.request_focus(card_id(1)));
        frame(&app, vec![]);
        assert_eq!(frame(&app, key(Key::ArrowRight)), Some(0));
        assert_eq!(frame(&app, key(Key::ArrowLeft)), Some(1));
        app.settings.shortcuts.push(("other".into(), "Right".into()));
        assert_eq!(frame(&app, key(Key::ArrowRight)), None);
    }

    #[test]
    fn tab_reaches_and_activates_each_tool_on_the_target_card() {
        let app = sample();
        let ctx = crate::theme::ui_context();
        let id = card_id(1);
        let frame = |events| {
            let mut result = None;
            draw(&ctx, 180., events, |ui| result = grid(&app, ui, &[0, 1], 0, None));
            result
        };
        frame(vec![]);
        ctx.memory_mut(|m| m.request_focus(id));
        frame(vec![]);
        for (action, label) in TOOLS {
            assert_eq!(frame(key(Key::Tab)), None);
            assert_eq!(ctx.memory(|m| m.focused()), Some(id.with(label)));
            assert_eq!(frame(key(Key::Enter)), Some((1, action)));
        }
        let busy = ResultActions::new(ResultStatus::Ready, true, true, true, true);
        assert!(!enabled(&busy, Action::Again));
        assert!(!enabled(&busy, Action::Insert));
        assert!(enabled(&busy, Action::Download));
    }

    #[test]
    fn card_actions_reuse_the_batch_and_insert_only_one_picture() {
        let mut app = sample();
        let ctx = crate::theme::ui_context();
        let frame = |app: &mut App, events| {
            draw(&ctx, 340., events, |ui| super::super::results(app, ui));
        };
        frame(&mut app, vec![]);
        let undo = app.engine.undo_len();
        app.ai_image.prompt = "edited".into();
        let press = |app: &mut App, name: &str| {
            ctx.memory_mut(|m| m.request_focus(card_id(1).with(name)));
            frame(app, key(Key::Enter));
        };
        press(&mut app, "aigen.make_again");
        assert_eq!(app.ai_image.prompt, "Mountain postcard");
        assert_eq!(app.ai_image.result_index, 1);
        assert!(!app.ai_image.busy() && app.ai_image.sent.is_empty());
        assert_eq!(app.engine.undo_len(), undo);
        app.ai_image.result_index = 0;
        // Click the actual overlay on the other card twice in quick
        // succession. The second release must not insert another image.
        let target = ctx
            .read_response(card_id(1).with("aigen.place_again"))
            .expect("insert tool")
            .rect
            .center();
        frame(&mut app, vec![Event::PointerMoved(target)]);
        for _ in 0..2 {
            for pressed in [true, false] {
                frame(
                    &mut app,
                    vec![Event::PointerButton {
                        pos: target,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: Modifiers::NONE,
                    }],
                );
            }
        }
        assert_eq!(app.engine.undo_len(), undo + 1);
        assert_eq!(app.ai_image.result_index, 1);
        app.engine.undo().expect("undo insertion");
        assert_eq!(app.engine.undo_len(), undo);
        crate::ai_gallery::reset();
    }

    #[test]
    fn the_results_filter_changes_the_view_without_touching_the_data() {
        crate::i18n::with_thread_language("en", || {
            let mut app = sample();
            app.ai_image.errors.push("offline".into());
            let ctx = crate::theme::ui_context();
            ctx.enable_accesskit();
            let discard = tr("aigen.discard");
            let enlarge = tr("aigen.gallery_enlarge");
            let buttons = |tree: &egui::accesskit::TreeUpdate, label: &str| {
                tree.nodes
                    .iter()
                    .filter(|(_, node)| {
                        node.role() == egui::accesskit::Role::Button
                            && node.label() == Some(label)
                    })
                    .count()
            };
            let frame = |app: &mut App, events: Vec<Event>| {
                draw(&ctx, 340., events, |ui| super::super::results(app, ui))
            };
            // Only the detail view offers Enlarge until a card is hovered.
            let out = frame(&mut app, vec![]);
            let tree = out
                .platform_output
                .accesskit_update
                .expect("accessible results");
            assert_eq!(buttons(&tree, &enlarge), 1);
            let hover = |index| {
                let card = ctx.read_response(card_id(index)).expect("result card");
                vec![Event::PointerMoved(card.rect.center())]
            };
            // Every attempt: two cards, the first card's tools and the failed line.
            let out = frame(&mut app, hover(0));
            let tree = out
                .platform_output
                .accesskit_update
                .expect("accessible results");
            assert_eq!(buttons(&tree, &discard), 3);
            assert_eq!(buttons(&tree, &enlarge), 2);
            // Only the pictures made: the failed line is hidden, the
            // data stays.
            app.ai_image.result_filter = crate::ai_image::ResultFilter::Ok;
            let out = frame(&mut app, hover(1));
            let tree = out
                .platform_output
                .accesskit_update
                .expect("accessible results");
            assert_eq!(buttons(&tree, &discard), 2);
            assert_eq!(buttons(&tree, &enlarge), 2);
            assert_eq!(app.ai_image.errors.len(), 1);
            // Only the failed ones: no card tools, and throwing the line
            // away touches nothing but the line.
            app.ai_image.result_filter = crate::ai_image::ResultFilter::Failed;
            let out = frame(&mut app, vec![]);
            let tree = out
                .platform_output
                .accesskit_update
                .expect("accessible results");
            assert_eq!(buttons(&tree, &discard), 1);
            assert_eq!(buttons(&tree, &enlarge), 0);
            let bounds = tree
                .nodes
                .iter()
                .find_map(|(_, node)| {
                    (node.role() == egui::accesskit::Role::Button
                        && node.label() == Some(discard.as_str()))
                    .then(|| node.bounds())
                    .flatten()
                })
                .expect("discard button");
            let pos = Pos2::new(
                ((bounds.x0 + bounds.x1) / 2.0) as f32,
                ((bounds.y0 + bounds.y1) / 2.0) as f32,
            );
            frame(&mut app, vec![Event::PointerMoved(pos)]);
            for pressed in [true, false] {
                frame(
                    &mut app,
                    vec![Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: Modifiers::NONE,
                    }],
                );
            }
            assert!(app.ai_image.errors.is_empty());
            assert_eq!(app.ai_image.results.len(), 2);
            assert!(app.ai_image.sent.is_empty());
            crate::ai_gallery::reset();
        });
    }

    #[test]
    fn disabled_tools_do_not_select_the_compared_picture_while_busy() {
        let mut app = sample();
        let pictures = std::mem::take(&mut app.ai_image.results);
        app.generate_from_panel();
        assert!(app.ai_image.busy());
        app.ai_image.results = pictures;
        let ctx = crate::theme::ui_context();
        let frame = |app: &mut App, events| {
            draw(&ctx, 340., events, |ui| super::super::results(app, ui));
        };
        frame(&mut app, vec![]);
        crate::ai_gallery::gallery_mut(|g| g.set_compare(1, 0, 2));
        let id = card_id(1);
        let center = ctx.read_response(id).expect("second card").rect.center();
        frame(&mut app, vec![Event::PointerMoved(center)]);
        let undo = app.engine.undo_len();
        app.ai_image.prompt = "edited".into();
        for name in ["aigen.place_again", "aigen.make_again"] {
            let pos = ctx
                .read_response(id.with(name))
                .expect("disabled tool")
                .rect
                .center();
            frame(&mut app, vec![Event::PointerMoved(pos)]);
            for pressed in [true, false] {
                frame(
                    &mut app,
                    vec![Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: Modifiers::NONE,
                    }],
                );
            }
            assert_eq!(app.ai_image.result_index, 0);
            assert_eq!(crate::ai_gallery::gallery(|g| g.compare), Some(1));
            assert_eq!(app.ai_image.prompt, "edited");
            assert_eq!(app.engine.undo_len(), undo);
            assert!(app.ai_image.sent.is_empty() && app.ai_image.busy());
        }
        app.ai_image_cancel();
        crate::ai_gallery::reset();
    }

    #[test]
    fn dragging_a_thumbnail_previews_the_right_picture_and_only_release_adds_it() {
        use tracedraw_core::{Point, ShapeKind};

        for width in [180., 240., 340.] {
            let mut app = sample();
            let ctx = crate::theme::ui_context();
            let canvas = Rect::from_min_size(egui::pos2(width + 10., 0.), vec2(650., 800.));
            app.canvas_rect = canvas;
            app.view.fit(app.page_rect(), canvas);
            app.snap.off = true;
            let frame = |app: &mut App, events| {
                draw(&ctx, width + 700., events, |ui| {
                    ai_result_drag::cancel_on_escape(&ctx);
                    let panel = Rect::from_min_size(Pos2::ZERO, vec2(width, 800.));
                    ui.scope_builder(egui::UiBuilder::new().max_rect(panel), |ui| {
                        // The first card on screen is the second source picture.
                        grid(app, ui, &[1, 0], 0, None);
                        assert!(ui.min_rect().right() <= width + 0.5);
                    });
                    let response = ui.interact(canvas, Id::new("drop_test"), Sense::click_and_drag());
                    ai_result_drag::canvas(app, &response, &ui.painter_at(canvas));
                })
            };
            frame(&mut app, vec![]);
            let source = ctx.read_response(card_id(1)).unwrap().rect.left_top() + vec2(12., 12.);
            let button = |pos, pressed| Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            };
            let texture = texture(&ctx, &app.ai_image.results[1].png).unwrap().id();
            let preview = |out: &egui::FullOutput| {
                out.shapes.iter().find_map(|clipped| match &clipped.shape {
                    egui::Shape::Mesh(m)
                        if m.texture_id == texture && canvas.contains(m.calc_bounds().center()) =>
                    {
                        Some(m.calc_bounds())
                    }
                    _ => None,
                })
            };
            let undo = app.engine.undo_len();
            let size = app.page_size();
            let at = |x: f64, y: f64| Point::new(size.width * x, size.height * (1.0 - y));
            let first = app.view.to_screen(at(0.02, 0.03));
            let last = app.view.to_screen(at(0.13, 0.14));
            let begin = |app: &mut App| {
                frame(app, vec![Event::PointerMoved(source)]);
                frame(app, vec![button(source, true)]);
                frame(app, vec![Event::PointerMoved(first)])
            };
            let ghost = preview(&begin(&mut app)).expect("preview over drawing");
            assert!(ghost.min.distance(first) < 0.01);
            let moved = frame(&mut app, vec![Event::PointerMoved(last)]);
            let ghost = preview(&moved).expect("preview followed the pointer");
            assert!(ghost.min.distance(last) < 0.01);
            assert!(app.selection.is_empty());
            assert_eq!(app.engine.undo_len(), undo);
            let released = frame(&mut app, vec![button(last, false)]);
            assert!(preview(&released).is_none());
            assert_eq!(app.engine.undo_len(), undo + 1);
            assert_eq!(app.selection.len(), 1);
            let id = app.selection[0];
            let shape = app.doc().find_shape(id).expect("inserted bitmap");
            let ShapeKind::Bitmap { rect, png, .. } = &shape.kind else {
                panic!("a drop should place a bitmap");
            };
            assert_eq!(png.as_ref(), app.ai_image.results[1].png.as_slice());
            assert_eq!(app.view.rect_to_screen(*rect), ghost);

            // Escape takes the preview back and leaves the earlier selection.
            assert!(preview(&begin(&mut app)).is_some());
            let cancelled = frame(&mut app, key(Key::Escape));
            assert!(preview(&cancelled).is_none());
            frame(&mut app, vec![button(first, false)]);
            assert_eq!(app.selection, vec![id]);
            assert_eq!(app.engine.undo_len(), undo + 1);
            // A release back over the panel does not use the last valid position.
            assert!(preview(&begin(&mut app)).is_some());
            frame(&mut app, vec![Event::PointerMoved(source)]);
            frame(&mut app, vec![button(source, false)]);
            assert_eq!(app.engine.undo_len(), undo + 1);
            app.engine.undo().expect("undo the only insertion");
            assert_eq!(app.engine.undo_len(), undo);
            assert!(app.doc().find_shape(id).is_none());
            assert!(app.ai_image.sent.is_empty());
        }
        crate::ai_gallery::reset();
    }

    #[test]
    fn phone_sheet_keeps_the_insert_button_and_does_not_capture_drags() {
        let mut app = sample();
        let ctx = crate::theme::ui_context();
        let frame = |app: &mut App, events| {
            draw(&ctx, 180., events, |ui| super::super::results(app, ui));
        };
        let phone = crate::ui::phone::phone();
        crate::ui::phone::set_phone(true);
        frame(&mut app, vec![]);
        let card = ctx.read_response(card_id(1)).expect("phone result");
        let before = app.engine.undo_len();
        let button = card_id(1).with("aigen.place_again");
        ctx.memory_mut(|m| m.request_focus(button));
        frame(&mut app, key(Key::Enter));
        crate::ui::phone::set_phone(phone);
        assert!(card.sense.senses_click() && !card.sense.senses_drag());
        assert_eq!(app.engine.undo_len(), before + 1);
        assert_eq!(app.ai_image.result_index, 1);
        crate::ai_gallery::reset();
    }

    #[test]
    fn ui_pr433_shots() {
        let mut app = sample();
        app.ai_image.results[0].meta = crate::ai_image::ResultMeta {
            model: Some("studio/ink".into()),
            seed: Some(42),
            elapsed_ms: Some(731),
        };
        if std::env::var_os("FANGCUN_SHOTS").is_some() {
            crate::batch_shot::render("433", 280., 480., |ui| {
                grid(&app, ui, &[0], 0, None);
                ui.set_max_width(180.);
                ui.push_id("narrow", |ui| grid(&app, ui, &[0, 1], 0, None));
            });
        }
        crate::ai_gallery::reset();
    }

    #[test]
    fn ui_pr413_shots() {
        crate::i18n::with_thread_language("en", || {
            let app = sample();
            for width in [140., 180., 240., 340., 560.] {
                let ctx = crate::theme::ui_context();
                ctx.enable_accesskit();
                let render = |events| {
                    let mut bounds = Rect::NOTHING;
                    let out = draw(&ctx, width, events, |ui| {
                        grid(&app, ui, &[0, 1], 0, Some(1));
                        bounds = ui.min_rect();
                    });
                    (
                        bounds,
                        out.platform_output
                            .accesskit_update
                            .expect("accessible grid"),
                    )
                };
                let (original, _) = render(vec![]);
                let (hover, tree) = render(vec![Event::PointerMoved(egui::pos2(20., 20.))]);
                assert_eq!(original, hover);
                let mut rows = Vec::new();
                for (_, key) in TOOLS {
                    assert!(btn_icons::has(key));
                    let label = tr(key);
                    let b = tree
                        .nodes
                        .iter()
                        .find_map(|(_, node)| {
                            (node.role() == egui::accesskit::Role::Button
                                && node.label() == Some(label.as_str()))
                            .then(|| node.bounds())
                            .flatten()
                        })
                        .expect("labeled action");
                    assert!(b.x0 >= 0.0 && b.x1 <= f64::from(width));
                    rows.push(b.y0);
                }
                rows.dedup();
                assert_eq!(
                    rows.len(),
                    if width == 180. || width == 240. { 2 } else { 1 }
                );
            }
        });
        if std::env::var_os("FANGCUN_SHOTS").is_some() {
            let mut app = sample();
            crate::batch_shot::render("413", 322., 542., |ui| {
                ui.memory_mut(|m| m.request_focus(card_id(0).with("aigen.gallery_enlarge")));
                super::super::results(&mut app, ui);
            });
        }
        crate::ai_gallery::reset();
    }
}
