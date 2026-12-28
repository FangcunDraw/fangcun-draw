//! The Create panel's image budget, its random seed and the expected
//! provider calls.
use super::{tr, trf, App, ImageGenMode, ImageProvider, RichText, RichTip, Tokens, Ui, MAX_COUNT};
use egui::{vec2, Button, Label};

fn choices(ui: &mut Ui, value: &mut u8, maximum: u8) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.;
        let width = ((ui.available_width() - 12.) / f32::from(MAX_COUNT)).floor();
        for n in 1..=MAX_COUNT {
            if ui
                .add_enabled(
                    n <= maximum,
                    Button::new(n.to_string())
                        .min_size(vec2(width.max(16.), 26.))
                        .selected((*value).clamp(1, maximum) == n),
                )
                .clicked()
            {
                *value = n;
            }
        }
    });
}

pub(super) fn show(app: &mut App, ui: &mut Ui) {
    ui.add_space(6.);
    ui.add(Label::new(RichText::new(tr("aigen.gen_mode")).strong()).wrap());
    ui.horizontal_wrapped(|ui| {
        for mode in ImageGenMode::ALL {
            if ui
                .add(
                    Button::new(tr(mode.key()))
                        .selected(app.ai_image.gen_mode == mode)
                        .wrap(),
                )
                .clicked()
            {
                app.ai_image.gen_mode = mode;
            }
        }
    });
    let groups = app.ai_image.image_groups();
    ui.add(Label::new(tr(if groups > 1 { "ai.compare.per_side" } else { "aigen.images" })).wrap());
    choices(ui, &mut app.ai_image.count, MAX_COUNT);
    // Concurrent sends all pictures together, including a single call
    // for a provider that can batch. Keep the user's batch size for later.
    if app.ai_image.gen_mode == ImageGenMode::Sequential {
        ui.add(Label::new(tr("aigen.per_round")).wrap());
        choices(
            ui,
            &mut app.ai_image.per_round,
            app.ai_image.count.clamp(1, MAX_COUNT),
        );
    }
    if let Some(plan) = app.ai_image.create_plan() {
        let requests = if app.settings.ai.mock {
            0
        } else if let Some(prefs) = app.ai_image_prefs() {
            plan.requests(prefs.provider, app.ai_image.source.is_some()) * usize::from(groups)
        } else {
            0
        };
        let label = trf(
            "aigen.round_plan",
            &[
                ("total", &(plan.count * groups).to_string()),
                ("rounds", &plan.rounds.to_string()),
                ("requests", &requests.to_string()),
            ],
        );
        ui.add(Label::new(RichText::new(label).color(Tokens::text_dim()).size(11.)).wrap());
    }
    if groups > 1 {
        ui.add(Label::new(tr("ai.compare.preview")).wrap());
    } else {
        ui.checkbox(&mut app.ai_image.auto_place, tr("aigen.auto_place"))
            .rich_tip(tr("aigen.auto_place_tip"));
    }
    seed_row(app, ui);
    if app.settings.ai.mock {
        ui.add(
            Label::new(
                RichText::new(tr("aigen.mock_tip"))
                    .color(Tokens::text_dim())
                    .size(11.),
            )
            .wrap(),
        );
    }
}

/// The random seed of the last and next generation (#419): the value in
/// use, a dice to draw a new one and the lock that keeps it. Everything
/// wraps, so a 180 px panel holds the row too.
fn seed_row(app: &mut App, ui: &mut Ui) {
    ui.horizontal_wrapped(|ui| {
        ui.label(tr("aigen.seed"));
        let seed_text = match app.ai_image.seed {
            Some(seed) => seed.to_string(),
            None => tr("aigen.seed_none"),
        };
        ui.add(Label::new(RichText::new(seed_text).color(Tokens::text_dim())).wrap())
            .rich_tip(tr("aigen.seed"));
        if ui
            .add(crate::ui::btn_icons::Ib::with_text("aigen.seed_random_tip", "").small())
            .rich_tip(tr("aigen.seed_random_tip"))
            .clicked()
        {
            app.ai_image.seed = crate::ai_image::next_seed(app.ai_image.seed);
        }
        ui.checkbox(&mut app.ai_image.seed_locked, tr("aigen.seed_lock"))
            .rich_tip(tr("aigen.seed_lock_tip"));
    });
    // A service without a seed parameter: the panel says so, the seed is
    // only recorded and shown.
    if !app.settings.ai.mock {
        if let Some(prefs) = app.ai_image_prefs() {
            if prefs.provider == ImageProvider::OpenAi {
                ui.add(
                    Label::new(
                        RichText::new(tr("aigen.seed_openai"))
                            .color(Tokens::text_dim())
                            .size(11.),
                    )
                    .wrap(),
                );
            }
        }
    }
}

pub(super) fn outcome(app: &App, ui: &mut Ui) -> bool {
    let Some(result) = app.ai_image.outcome else {
        return false;
    };
    let partial = result.done > 0 && result.done < usize::from(result.total);
    let label = if result.cancelled {
        tr("status.cancelled")
    } else if partial {
        tr("aigen.round_partial")
    } else if result.timed_out {
        tr("aigen.round_timeout")
    } else if result.done == 0 {
        tr("conn.cap_state_failed")
    } else {
        trf("aigen.done", &[("n", &result.done.to_string())])
    };
    let count = trf(
        "aigen.progress_count",
        &[
            ("done", &result.done.to_string()),
            ("total", &result.total.to_string()),
        ],
    );
    ui.add(Label::new(RichText::new(format!("{label} · {count}")).strong()).wrap());
    if partial && result.timed_out && !result.cancelled {
        ui.add(Label::new(tr("aigen.round_timeout")).wrap());
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ai_image::Mode;
    use egui::{accesskit::Role, Event, Pos2, Rect};

    #[test]
    fn ui_pr414_shots() {
        let mut app = App::headless();
        app.settings.ai_enabled = true;
        app.settings.ai.mock = true;
        app.ai_image.auto_place = false;
        app.ai_image.prompt = "Paper boats".into();
        let ctx = crate::theme::ui_context();
        let frame = |app: &mut App, width: f32, events: Vec<Event>| {
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(width, 800.))),
                events,
                ..Default::default()
            };
            let mut out = ctx.run_ui(input, |ui| {
                show(app, ui);
                assert!(ui.min_rect().right() <= width + 1.);
            });
            out.textures_delta.clear();
            out.shapes
        };
        let click = |app: &mut App, text: &str, occurrence: usize| {
            let pos = frame(app, 300., vec![])
                .iter()
                .filter_map(|shape| {
                    if let egui::Shape::Text(t) = &shape.shape {
                        if t.galley.text() == text {
                            return Some(t.pos + t.galley.size() / 2.);
                        }
                    }
                    None
                })
                .nth(occurrence)
                .expect("control");
            for pressed in [true, false] {
                frame(
                    app,
                    300.,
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
        };
        click(&mut app, &tr("aigen.mode_sequential"), 0);
        click(&mut app, "3", 0);
        click(&mut app, "2", 1);
        assert_eq!(app.ai_image.gen_mode, ImageGenMode::Sequential);
        assert_eq!((app.ai_image.count, app.ai_image.per_round), (3, 2));
        for width in [180., 260., 340.] {
            frame(&mut app, width, vec![]);
        }
        assert!(!app.ai_image.busy());
        app.generate_from_panel();
        assert!(app.poll_ai_image());
        assert!(app.poll_ai_image());
        assert!(app.poll_ai_image());
        assert_eq!(app.ai_image.results.len(), 2);
        assert_eq!(app.ai_image.current_round(), Some((2, 2, true)));
        crate::batch_shot::render("414", 330., 495., |ui| {
            egui::Frame::new().inner_margin(10).show(ui, |ui| {
                ui.strong(tr("aigen.mock"));
                show(&mut app, ui);
                ui.separator();
                super::super::progress::show(&mut app, ui);
            });
        });
        assert!(!app.poll_ai_image());
        assert_eq!(app.ai_image.results.len(), 3);
        assert!(app.ai_image.sent.is_empty());
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            super::super::footer(&mut app, ui, Mode::Create, true);
        });
        out.textures_delta.clear();
        let done = trf("aigen.progress_count", &[("done", "3"), ("total", "3")]);
        assert!(out.shapes.iter().any(|s| {
            matches!(&s.shape, egui::Shape::Text(t) if t.galley.text().contains(&done))
        }));
    }

    /// The seed row (#419): the value shows, the icon draws a new one,
    /// the lock keeps it, and a 180 px panel still holds everything.
    #[test]
    fn the_seed_row_shows_the_seed_and_fits_narrow_panels() {
        let mut app = App::headless();
        app.settings.ai_enabled = true;
        app.settings.ai.mock = true;
        app.ai_image.seed = Some(12345);
        let ctx = crate::theme::ui_context();
        ctx.enable_accesskit();
        let frame = |app: &mut App, width: f32, events: Vec<Event>| {
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(width, 800.))),
                events,
                ..Default::default()
            };
            let mut out = ctx.run_ui(input, |ui| {
                show(app, ui);
                assert!(ui.min_rect().right() <= width + 1., "{width} px");
            });
            out.textures_delta.clear();
            out
        };
        // Keep testing the visible lock label as well as its accessible name.
        let lock_center = |app: &mut App, text: &str| {
            frame(app, 300., vec![])
                .shapes
                .iter()
                .filter_map(|shape| {
                    if let egui::Shape::Text(t) = &shape.shape {
                        if t.galley.text() == text {
                            return Some(t.pos + t.galley.size() / 2.);
                        }
                    }
                    None
                })
                .next()
                .expect("control")
        };
        let click = |app: &mut App, role: Role, label: &str| {
            // The random seed button paints an icon without a text glyph.
            let tree = frame(app, 300., vec![])
                .platform_output
                .accesskit_update
                .expect("seed controls");
            let bounds = tree
                .nodes
                .iter()
                .find(|(_, node)| node.role() == role && node.label() == Some(label))
                .and_then(|(_, node)| node.bounds())
                .unwrap_or_else(|| panic!("missing seed control: {label}"));
            let pos = Pos2::new(
                ((bounds.x0 + bounds.x1) * 0.5) as f32,
                ((bounds.y0 + bounds.y1) * 0.5) as f32,
            );
            let pos = if role == Role::CheckBox {
                let painted = lock_center(app, label);
                assert!(bounds.contains(egui::accesskit::Point::new(
                    f64::from(painted.x),
                    f64::from(painted.y),
                )));
                painted
            } else {
                pos
            };
            for pressed in [true, false] {
                frame(
                    app,
                    300.,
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
        };
        for width in [180., 260., 340.] {
            let shapes = frame(&mut app, width, vec![]).shapes;
            assert!(
                shapes.iter().any(|s| {
                    matches!(&s.shape, egui::Shape::Text(t) if t.galley.text().contains("12345"))
                }),
                "the seed value shows at {width} px"
            );
        }
        click(&mut app, Role::Button, &tr("aigen.seed_random_tip"));
        assert_ne!(app.ai_image.seed, Some(12345), "the button draws a new seed");
        assert_eq!(
            app.ai_image.seed,
            crate::ai_image::next_seed(Some(12345)),
            "the drawn seed continues the chain"
        );
        click(&mut app, Role::CheckBox, &tr("aigen.seed_lock"));
        assert!(app.ai_image.seed_locked, "the lock keeps the seed");
    }
}
