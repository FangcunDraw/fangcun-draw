use super::RichTip;
use crate::app::App;
use crate::i18n::tr;
use crate::ui::btn_icons::Ib;
use egui::{Id, Rect, Sense, Stroke, StrokeKind, Ui, Vec2, WidgetInfo, WidgetType};
use std::collections::BTreeSet;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum BatchAction {
    Place,
    Download,
    Discard,
    Reroll,
}

fn id(app: &App) -> Id {
    Id::new(("ai_result_multi", app.engine.instance()))
}

pub(super) fn active(app: &App, ui: &Ui) -> bool {
    ui.data(|d| d.get_temp::<bool>(id(app))).unwrap_or(false)
}

fn intersecting(cards: &[(usize, Rect)], area: Rect) -> BTreeSet<usize> {
    cards
        .iter()
        .filter_map(|&(i, r)| area.intersects(r).then_some(i))
        .collect()
}

fn selection_box(ui: &Ui, response: &egui::Response, grid: Id) -> Option<Rect> {
    // egui clears press_origin on release, before the final pointer position
    // reaches the panel. Keep the start only for this grid and source card.
    let key = grid.with(("box_start", response.id));
    if response.drag_started() {
        let start = ui.input(|i| i.pointer.press_origin())?;
        ui.data_mut(|d| d.insert_temp(key, start));
    }
    let start = if response.drag_stopped() {
        ui.data_mut(|d| d.remove_temp::<egui::Pos2>(key))?
    } else {
        ui.data(|d| d.get_temp::<egui::Pos2>(key))?
    };
    let end = ui.input(|i| i.pointer.interact_pos())?;
    Some(Rect::from_two_pos(start, end).intersect(ui.clip_rect()))
}

pub(super) fn panel(
    app: &App,
    ui: &mut Ui,
    order: &[usize],
    request: &mut Option<(BatchAction, Vec<usize>)>,
) -> bool {
    let key = id(app);
    let mut on = active(app, ui);
    if ui
        .add(Ib::selectable(on, "aigen.batch_mode").small())
        .rich_tip(tr("aigen.batch_tip"))
        .clicked()
    {
        on = !on;
        ui.data_mut(|d| {
            d.insert_temp(key, on);
            d.remove::<BTreeSet<usize>>(key);
            d.remove::<BTreeSet<usize>>(key.with("discard_confirm"));
        });
    }
    if !on {
        return false;
    }
    let pictures: Vec<_> = order
        .iter()
        .filter_map(|&index| {
            let image = app.ai_image.results.get(index)?;
            let tex = super::texture(ui.ctx(), &image.png)?;
            if app.ai_result_marks.only_favorites {
                let mark = super::result_marks::identify(ui.ctx(), &tex, &image.png);
                if !app.ai_result_marks.store.is_favorite(&mark) {
                    return None;
                }
            }
            Some((index, tex))
        })
        .collect();
    let visible: Vec<_> = pictures.iter().map(|(i, t)| (*i, t.id())).collect();
    // A locked seed can reuse every texture after a new generation, even
    // when the grid was hidden while the previous results were cleared.
    let signature = key.with((app.ai_image.picture_batch, &visible));
    if ui.data(|d| d.get_temp::<Id>(key)) != Some(signature) {
        ui.data_mut(|d| {
            d.insert_temp(key, signature);
            d.remove::<BTreeSet<usize>>(key);
            d.remove::<BTreeSet<usize>>(key.with("discard_confirm"));
        });
    }
    let mut set = selected(app, ui);
    let accent = crate::theme::link_color();
    egui::ScrollArea::vertical()
        .id_salt(key)
        .max_height(240.)
        .show(ui, |ui| {
            let width = ui.available_width();
            let side = if width >= 166. {
                ((width - 6.) / 2.).floor().min(110.)
            } else {
                width.min(110.)
            };
            let mut cards = Vec::new();
            let mut area = None;
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = Vec2::splat(6.);
                for (index, tex) in &pictures {
                    let (rect, response) =
                        ui.allocate_exact_size(Vec2::splat(side), Sense::click_and_drag());
                    let response = response.rich_tip(tr("aigen.batch_tip"));
                    // The scroll area lays out hidden rows under the toolbar.
                    if rect.intersect(ui.clip_rect()).is_positive() {
                        cards.push((*index, rect));
                    }
                    let size = tex.size_vec2();
                    let image =
                        Rect::from_center_size(rect.center(), size * (side / size.x.max(size.y)));
                    ui.painter().image(
                        tex.id(),
                        image,
                        Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1., 1.)),
                        egui::Color32::WHITE,
                    );
                    if response.clicked() && !set.remove(index) {
                        set.insert(*index);
                    }
                    if response.dragged() || response.drag_stopped() {
                        area = selection_box(ui, &response, signature);
                    }
                    response.widget_info(|| {
                        WidgetInfo::selected(
                            WidgetType::SelectableLabel,
                            true,
                            set.contains(index),
                            format!("{} {}", tr("aigen.batch_mode"), index + 1),
                        )
                    });
                    if response.has_focus() {
                        ui.painter().rect_stroke(
                            rect.shrink(4.),
                            2.,
                            Stroke::new(1., accent),
                            StrokeKind::Inside,
                        );
                    }
                }
            });
            if let Some(area) = area {
                set = intersecting(&cards, area);
                ui.painter()
                    .rect_stroke(area, 0., Stroke::new(1., accent), StrokeKind::Inside);
            }
            for (i, rect) in cards {
                if set.contains(&i) {
                    ui.painter()
                        .rect_stroke(rect, 3., Stroke::new(3., accent), StrokeKind::Inside);
                    let center = rect.min + Vec2::splat(12.);
                    ui.painter()
                        .circle_filled(center, 10., crate::theme::Tokens::panel());
                    ui.painter().line_segment(
                        [center + egui::vec2(-5., 0.), center + egui::vec2(-1., 4.)],
                        Stroke::new(2., accent),
                    );
                    ui.painter().line_segment(
                        [center + egui::vec2(-1., 4.), center + egui::vec2(5., -4.)],
                        Stroke::new(2., accent),
                    );
                }
            }
        });
    store(app, ui, set);
    let indices: Vec<_> = visible.iter().map(|v| v.0).collect();
    if let Some(action) = toolbar(app, ui, &indices) {
        let chosen = selected(app, ui);
        *request = Some((
            action,
            indices.into_iter().filter(|i| chosen.contains(i)).collect(),
        ));
    }
    true
}

fn selected(app: &App, ui: &Ui) -> BTreeSet<usize> {
    ui.data(|d| d.get_temp::<BTreeSet<usize>>(id(app)))
        .unwrap_or_default()
}

fn store(app: &App, ui: &Ui, value: BTreeSet<usize>) {
    ui.data_mut(|d| d.insert_temp(id(app), value));
}

fn toolbar(app: &App, ui: &mut Ui, order: &[usize]) -> Option<BatchAction> {
    let mut set = selected(app, ui);
    let mut action = None;
    let confirmation = id(app).with("discard_confirm");
    let mut pending = ui.data(|d| d.get_temp::<BTreeSet<usize>>(confirmation));
    if pending.as_ref() != Some(&set) || app.ai_image.busy() {
        pending = None;
    }
    ui.horizontal_wrapped(|ui| {
        ui.label(trf("aigen.batch_selected", set.len()));
        if ui
            .add(Ib::new("aigen.batch_select_all").small())
            .rich_tip(tr("aigen.batch_select_all"))
            .clicked()
        {
            set.extend(order.iter().copied());
        }
        if set.is_empty() {
            return;
        }
        if ui
            .add(Ib::new("aigen.batch_clear").small())
            .rich_tip(tr("aigen.batch_clear"))
            .clicked()
        {
            set.clear();
        }
        for (label, next) in [
            ("aigen.batch_place", BatchAction::Place),
            ("aigen.batch_download", BatchAction::Download),
            ("aigen.batch_discard", BatchAction::Discard),
            ("aigen.batch_reroll", BatchAction::Reroll),
        ] {
            if ui
                .add_enabled(!app.ai_image.busy(), Ib::with_text(label, "").small())
                .rich_tip(if next == BatchAction::Reroll {
                    tr("aigen.make_again_note")
                } else {
                    tr(label)
                })
                .clicked()
            {
                if next == BatchAction::Discard {
                    pending = Some(set.clone());
                } else {
                    pending = None;
                    action = Some(next);
                }
            }
        }
    });
    if pending.as_ref() == Some(&set) && !set.is_empty() {
        ui.add(egui::Label::new(trf("aigen.batch_confirm", set.len())).wrap());
        ui.horizontal_wrapped(|ui| {
            if ui
                .add(Ib::new("dialog.cancel").small())
                .rich_tip(tr("dialog.cancel"))
                .clicked()
            {
                pending = None;
            }
            if ui
                .add(Ib::new("aigen.batch_discard").small())
                .rich_tip(tr("aigen.batch_discard"))
                .clicked()
            {
                action = Some(BatchAction::Discard);
                pending = None;
            }
        });
    } else {
        pending = None;
    }
    ui.data_mut(|d| {
        d.remove::<BTreeSet<usize>>(confirmation);
        if let Some(value) = pending {
            d.insert_temp(confirmation, value);
        }
    });
    store(app, ui, set);
    action
}

fn trf(key: &str, n: usize) -> String {
    crate::i18n::trf(key, &[("count", &n.to_string())])
}

fn archive(app: &App, indices: &[usize]) -> Result<Vec<u8>, String> {
    let entries: Vec<_> = indices
        .iter()
        .filter_map(|&i| {
            app.ai_image
                .results
                .get(i)
                .map(|img| (format!("image-{}.png", i + 1), img.png.clone()))
        })
        .collect();
    crate::files::zip_entries(&entries)
}

pub(super) fn finish(app: &App, ui: &Ui) {
    let key = id(app);
    ui.data_mut(|d| {
        d.remove::<bool>(key);
        d.remove::<BTreeSet<usize>>(key);
        d.remove::<BTreeSet<usize>>(key.with("discard_confirm"));
    });
}

pub(super) fn apply(app: &mut App, action: BatchAction, indices: &[usize]) -> bool {
    if indices.is_empty()
        || app.ai_image.busy()
        || indices.iter().any(|&i| i >= app.ai_image.results.len())
    {
        return false;
    }
    match action {
        BatchAction::Place => return app.place_results(indices),
        BatchAction::Discard => {
            let set: BTreeSet<_> = indices.iter().copied().collect();
            for i in set.into_iter().rev() {
                crate::ai_gallery::throw_away(app, i);
            }
        }
        BatchAction::Reroll => {
            let params = crate::ai_gallery::gallery(|g| {
                let p = g.params_for(*indices.first()?);
                (indices.len() <= usize::from(crate::ai_image::MAX_COUNT)
                    && indices.iter().skip(1).all(|&i| g.params_for(i) == p))
                .then_some(p)
            });
            let Some(params) = params else {
                app.status = tr("aigen.batch_mixed");
                return false;
            };
            crate::ai_gallery::fill_panel(app, &params);
            app.ai_image.count = indices.len() as u8;
            crate::ai_gallery::gallery_mut(|g| g.set_note("aigen.again_filled"));
        }
        BatchAction::Download => match archive(app, indices) {
            Ok(bytes) => {
                crate::files::Dialog::new()
                    .add_filter("ZIP", &["zip"])
                    .set_file_name("images.zip".to_string())
                    .save_bytes(app, bytes);
            }
            Err(error) => {
                app.status = error;
                return false;
            }
        },
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    fn sample() -> App {
        crate::ai_gallery::reset();
        let mut app = App::headless();
        app.settings.ai.mock = true;
        app.ai_image.prompt = "postcard".into();
        for n in 1..=3 {
            let img = image::RgbaImage::from_pixel(n, 1, image::Rgba([10, 20, 30, 255]));
            app.ai_image.results.push(crate::ai_image::GenImage {
                png: crate::bitmap_fx::encode(&img).unwrap(),
                width: n,
                height: 1,
                ..Default::default()
            });
        }
        crate::ai_gallery::gallery_mut(|g| g.sync(&app));
        app
    }

    #[test]
    fn non_adjacent_discard_preserves_middle_and_restores_both() {
        let mut app = sample();
        assert!(apply(&mut app, BatchAction::Discard, &[0, 2]));
        assert_eq!(app.ai_image.results.len(), 1);
        assert_eq!(app.ai_image.results[0].width, 2);
        assert!(app.restore_image(0));
        assert!(app.restore_image(0));
        assert_eq!(app.ai_image.results.len(), 3);
    }

    #[test]
    fn placement_uses_display_order_and_one_undo() {
        let mut app = sample();
        let before = app.engine.undo_len();
        assert!(apply(&mut app, BatchAction::Place, &[2, 0]));
        assert_eq!(app.engine.undo_len(), before + 1);
        let ids = app.selection.clone();
        assert_eq!(ids.len(), 2);
        let mut positions = Vec::new();
        for &id in &ids {
            let shape = app.doc().find_shape(id).unwrap();
            if let tracedraw_core::document::ShapeKind::Bitmap { rect, width_px, .. } = &shape.kind
            {
                positions.push((*width_px, rect.x0, rect.x1));
            }
        }
        positions.sort_by_key(|p| p.0);
        assert_eq!(positions.len(), 2);
        assert!(positions[1].2 <= positions[0].1);
        app.undo();
        assert!(ids.iter().all(|&id| app.doc().find_shape(id).is_none()));
    }

    #[test]
    fn prepare_only_fills_the_panel_and_rejects_mixed_settings() {
        let mut app = sample();
        app.ai_image.prompt = "edited".into();
        assert!(apply(&mut app, BatchAction::Reroll, &[2, 0]));
        assert_eq!(app.ai_image.prompt, "postcard");
        assert_eq!(app.ai_image.count, 2);
        assert!(!app.ai_image.busy());
        crate::ai_gallery::throw_away(&mut app, 0);
        crate::ai_gallery::gallery_mut(|g| g.batch.prompt = "different".into());
        assert!(app.restore_image(0));
        assert!(!apply(&mut app, BatchAction::Reroll, &[0, 1, 2]));
        assert_eq!(app.ai_image.prompt, "postcard");
    }

    #[test]
    fn a_restored_picture_with_a_different_negative_prompt_cannot_join_a_reroll() {
        let mut app = sample();
        assert!(apply(&mut app, BatchAction::Discard, &[0]));
        // A new order reproduces the remaining pictures with different exclusions.
        app.ai_image.negative_prompt.text = "rain".into();
        let params = crate::ai_gallery::panel_params(&app);
        crate::ai_gallery::gallery_mut(|g| g.begin_order(params));
        app.ai_image.picture_batch += 1;
        assert!(app.restore_image(0));
        app.ai_image.negative_prompt.text = "draft".into();
        let draft = crate::ai_gallery::panel_params(&app);
        assert!(!apply(&mut app, BatchAction::Reroll, &[0, 2]));
        assert_eq!(app.status, tr("aigen.batch_mixed"));
        assert_eq!(crate::ai_gallery::panel_params(&app), draft);
        assert!(apply(&mut app, BatchAction::Reroll, &[0, 1]));
        assert_eq!(app.ai_image.negative_prompt.text, "rain");
        assert_eq!(app.ai_image.count, 2);
        assert!(app.ai_image.sent.is_empty());
        crate::ai_gallery::reset();
    }

    #[test]
    fn archive_contains_only_the_selected_originals() {
        use std::io::Read as _;
        let app = sample();
        let bytes = archive(&app, &[2, 0]).unwrap();
        let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
        assert_eq!(zip.len(), 2);
        for i in [0, 2] {
            let mut png = Vec::new();
            zip.by_name(&format!("image-{}.png", i + 1))
                .unwrap()
                .read_to_end(&mut png)
                .unwrap();
            assert_eq!(png, app.ai_image.results[i].png);
        }
    }

    #[test]
    fn box_hits_only_intersecting_cards() {
        let r = |x| Rect::from_min_size(egui::pos2(x, 0.), Vec2::splat(8.));
        assert_eq!(
            intersecting(&[(2, r(0.)), (1, r(10.)), (0, r(20.))], r(5.)),
            BTreeSet::from([1, 2])
        );
    }

    #[test]
    fn box_selection_stops_at_the_viewport_and_uses_the_release_position() {
        let mut app = sample();
        let extra = app.ai_image.results[0].clone();
        app.ai_image.results.resize(8, extra);
        let ctx = crate::theme::ui_context();
        ctx.enable_accesskit();
        let key = id(&app);
        ctx.data_mut(|d| d.insert_temp(key, true));
        let frame = |events| {
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(280., 800.),
                    )),
                    events,
                    ..Default::default()
                },
                |ui| {
                    let mut request = None;
                    assert!(panel(&app, ui, &[0, 1, 2, 3, 4, 5, 6, 7], &mut request));
                    assert!(request.is_none());
                },
            );
            out.textures_delta.clear();
            out.platform_output.accesskit_update.expect("result grid")
        };
        let tree = frame(vec![]);
        let center = |number: usize| {
            let label = format!("{} {number}", tr("aigen.batch_mode"));
            let r = tree
                .nodes
                .iter()
                .find_map(|(_, node)| {
                    (node.label() == Some(label.as_str())).then(|| node.bounds()).flatten()
                })
                .expect("result card");
            egui::pos2(((r.x0 + r.x1) * 0.5) as f32, ((r.y0 + r.y1) * 0.5) as f32)
        };
        let chosen = || ctx.data(|d| d.get_temp::<BTreeSet<usize>>(key)).unwrap();
        let button = |pos, pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        let first = center(1);
        frame(vec![egui::Event::PointerMoved(first)]);
        frame(vec![button(first, true)]);
        frame(vec![egui::Event::PointerMoved(first + egui::vec2(5., 400.))]);
        assert!(chosen().contains(&2));
        assert!(!chosen().contains(&6), "the fourth row is outside the grid");
        frame(vec![button(center(2) + egui::vec2(0., 3.), false)]);
        assert_eq!(chosen(), BTreeSet::from([0, 1]));
        assert!(app.ai_image.sent.is_empty());
    }

    #[test]
    fn results_entry_isolates_documents_and_invalidates_a_changed_grid() {
        let mut app = sample();
        let other = App::headless();
        let ctx = crate::theme::ui_context();
        let key = id(&app);
        ctx.data_mut(|d| d.insert_temp(key, true));
        for pass in 0..2 {
            let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
                super::super::results(&mut app, ui);
                assert!(!active(&other, ui));
                assert!(ui.data(|d| d.get_temp::<Id>(key)).is_some());
                if pass == 0 {
                    let set = BTreeSet::from([0usize, 2]);
                    store(&app, ui, set.clone());
                    ui.data_mut(|d| d.insert_temp(key.with("discard_confirm"), set));
                } else {
                    assert!(selected(&app, ui).is_empty());
                    assert!(ui
                        .data(|d| d.get_temp::<BTreeSet<usize>>(key.with("discard_confirm")))
                        .is_none());
                }
            });
            out.textures_delta.clear();
            app.ai_image.results.swap(0, 2);
        }
    }

    #[test]
    fn identical_pictures_in_a_new_batch_require_a_fresh_selection_and_confirmation() {
        use crate::ai_image::ResultFilter;
        let mut app = sample();
        app.ai_image.picture_batch = 1;
        let ctx = crate::theme::ui_context();
        let key = id(&app);
        let confirm = key.with("discard_confirm");
        let frame = |app: &mut App| {
            let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
                super::super::results(app, ui);
            });
            out.textures_delta.clear();
        };
        ctx.data_mut(|d| d.insert_temp(key, true));
        frame(&mut app);
        let set = BTreeSet::from([0usize, 2]);
        ctx.data_mut(|d| {
            d.insert_temp(key, set.clone());
            d.insert_temp(confirm, set.clone());
        });
        frame(&mut app);
        let read = |id| ctx.data(|d| d.get_temp::<BTreeSet<usize>>(id));
        assert_eq!(read(key), Some(set.clone()));
        assert_eq!(read(confirm), Some(set));

        // Failed hides the grid. The next run returns the very same PNGs.
        app.ai_image.result_filter = ResultFilter::Failed;
        let pictures = std::mem::take(&mut app.ai_image.results);
        app.ai_image.picture_batch = 2;
        frame(&mut app);
        app.ai_image.results = pictures;
        frame(&mut app);
        app.ai_image.result_filter = ResultFilter::All;
        frame(&mut app);
        assert_eq!(read(key), Some(BTreeSet::new()));
        assert_eq!(read(confirm), None);
        assert_eq!(app.ai_image.results.len(), 3);
        assert!(app.ai_image.sent.is_empty());
    }

    #[test]
    fn selection_and_confirmation_fit_narrow_panels() {
        let app = sample();
        for width in [180., 240., 340.] {
            let ctx = crate::theme::ui_context();
            let key = id(&app);
            ctx.data_mut(|d| d.insert_temp(key, true));
            for _ in 0..2 {
                let mut out = ctx.run_ui(
                    egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(
                            egui::Pos2::ZERO,
                            egui::vec2(width, 900.),
                        )),
                        ..Default::default()
                    },
                    |ui| {
                        let mut request = None;
                        assert!(panel(&app, ui, &[2, 1, 0], &mut request));
                        assert!(request.is_none());
                        assert!(ui.min_rect().right() <= width + 0.5);
                        let set = BTreeSet::from([0usize, 2]);
                        store(&app, ui, set.clone());
                        ui.data_mut(|d| d.insert_temp(key.with("discard_confirm"), set));
                    },
                );
                out.textures_delta.clear();
            }
        }
    }
}
