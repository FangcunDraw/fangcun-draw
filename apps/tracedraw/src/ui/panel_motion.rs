//! Animate only the paint. Selection, hit boxes and scroll geometry always
//! use the final layout, including the first frame of a transition.
use crate::app::DockerTab;
use crate::panel_animation::{MotionMode, PanelAnimation};
use egui::{Id, Ui};

fn preference(test: bool, reduce: bool, contrast: bool) -> MotionMode {
    if test {
        MotionMode::Instant
    } else if reduce || contrast {
        MotionMode::Reduced
    } else {
        MotionMode::Full
    }
}

pub(super) fn begin(ui: &Ui, reduce: bool) {
    let sys = crate::system_prefs::get();
    let mode = preference(
        cfg!(test),
        reduce || sys.reduce_motion,
        sys.high_contrast.is_some() || crate::theme::theme() == crate::theme::Theme::HighContrast,
    );
    ui.data_mut(|d| d.insert_temp(Id::new("panel_motion_mode"), mode));
}

pub(super) fn enabled(ctx: &egui::Context) -> bool {
    ctx.data(|d| d.get_temp::<MotionMode>(Id::new("panel_motion_mode"))) == Some(MotionMode::Full)
}

fn now(ui: &Ui) -> u64 {
    ui.input(|i| (i.time * 1000.).round() as u64)
}

/// Only visible disclosures need per-widget state. First paint is at rest.
pub(super) fn openness(ui: &Ui, key: Id, open: bool) -> f32 {
    let time = now(ui);
    let (value, running) = ui.data_mut(|d| {
        let mode = d
            .get_temp::<MotionMode>(Id::new("panel_motion_mode"))
            .unwrap_or(MotionMode::Instant);
        let a =
            d.get_temp_mut_or_insert_with(key.with("disclosure"), || PanelAnimation::at_rest(open));
        if a.target() != open {
            a.toggle(time, mode);
        }
        if mode != MotionMode::Full {
            a.finish();
        }
        (a.openness(time) as f32, a.is_running(time))
    });
    if running {
        ui.ctx().request_repaint();
    }
    value
}

pub(super) fn arrow(
    ui: &Ui,
    id: Id,
    open: bool,
    center: egui::Pos2,
    size: f32,
    color: egui::Color32,
) -> f32 {
    let amount = openness(ui, id, open);
    let points = arrow_points(amount, center, size);
    ui.painter().add(egui::Shape::convex_polygon(
        points,
        color,
        egui::Stroke::NONE,
    ));
    amount
}

pub(super) fn arrow_points(amount: f32, center: egui::Pos2, size: f32) -> Vec<egui::Pos2> {
    let turn = egui::emath::Rot2::from_angle(amount * std::f32::consts::FRAC_PI_2);
    [(-0.5, -1.), (0.75, 0.), (-0.5, 1.)]
        .into_iter()
        .map(|(x, y)| center + turn * egui::vec2(x * size, y * size))
        .collect()
}

/// The persistent slot owns the transition, not the newly selected tab.
pub(super) fn switch(ui: &mut Ui, slot: Id, front: DockerTab) {
    transition(ui, slot.with("panel_switch"), front);
}

/// Fade the new list in place after an insertion or removal. No stale
/// row remains interactive, even on the first frame after a deletion.
pub(super) fn rows(ui: &mut Ui, owner: Id, count: usize) {
    transition(ui, owner.with("row_count"), count);
}

fn transition<T: Copy + Eq + Send + Sync + 'static>(ui: &mut Ui, slot: Id, front: T) {
    let time = now(ui);
    let (value, running) = ui.data_mut(|d| {
        let mode = d
            .get_temp::<MotionMode>(Id::new("panel_motion_mode"))
            .unwrap_or(MotionMode::Instant);
        let (last, a) = d.get_temp_mut_or_insert_with(slot, || {
            (front, PanelAnimation::at_rest(true))
        });
        if *last != front {
            *last = front;
            *a = PanelAnimation::at_rest(false);
            a.expand(time, mode);
        }
        if mode != MotionMode::Full {
            a.finish();
        }
        (a.openness(time) as f32, a.is_running(time))
    });
    if running {
        ui.multiply_opacity(0.55 + 0.45 * value);
        ui.ctx().request_repaint();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn list_changes_fade_at_the_final_size_and_respect_reduced_motion() {
        let ctx = crate::theme::ui_context();
        let frame = |time, count, mode| {
            let mut state = None;
            let mut out = ctx.run_ui(egui::RawInput {
                time: Some(time),
                ..Default::default()
            }, |ui| {
                ui.data_mut(|d| d.insert_temp(Id::new("panel_motion_mode"), mode));
                rows(ui, Id::new("paint_rows"), count);
                let rect = ui.allocate_exact_size(egui::vec2(180., 28.), egui::Sense::click()).0;
                state = Some((ui.opacity(), rect));
            });
            out.textures_delta.clear();
            state.unwrap()
        };
        let (opacity, rect) = frame(0., 1, MotionMode::Full);
        assert_eq!(opacity, 1.);
        let added = frame(0.2, 2, MotionMode::Full);
        assert!(added.0 < 1.);
        assert_eq!(added.1, rect);
        assert_eq!(frame(0.4, 2, MotionMode::Full), (1., rect));
        assert!(frame(0.5, 1, MotionMode::Full).0 < 1.);
        assert_eq!(frame(0.52, 1, MotionMode::Reduced), (1., rect));
    }

    #[test]
    fn stacked_pages_keep_independent_transitions() {
        let ctx = crate::theme::ui_context();
        for _ in 0..3 {
            let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
                ui.data_mut(|d| d.insert_temp(Id::new("panel_motion_mode"), MotionMode::Full));
                for (lower, tab) in [(false, DockerTab::Objects), (true, DockerTab::Properties)] {
                    let mut page = ui.new_child(egui::UiBuilder::new());
                    switch(&mut page, ui.id().with(("column", 0u8, lower)), tab);
                    assert_eq!(page.opacity(), 1.);
                }
            });
            out.textures_delta.clear();
        }
    }

    #[test]
    fn panel_motion_reverses_without_reflow_and_respects_reduction() {
        assert_eq!(preference(false, false, true), MotionMode::Reduced);
        assert_eq!(preference(false, true, false), MotionMode::Reduced);
        assert_eq!(preference(true, false, false), MotionMode::Instant);
        let ctx = crate::theme::ui_context();
        let draw = |time: f64, tab: DockerTab, open: bool, reduce: bool| {
            let mut sample = None;
            let mut out = ctx.run_ui(
                egui::RawInput {
                    time: Some(time),
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(180., 160.),
                    )),
                    ..Default::default()
                },
                |ui| {
                    ui.data_mut(|d| {
                        d.insert_temp(
                            Id::new("panel_motion_mode"),
                            preference(false, reduce, false),
                        )
                    });
                    switch(ui, Id::new("slot"), tab);
                    let v = openness(ui, Id::new("row"), open);
                    let rect = ui
                        .allocate_exact_size(egui::vec2(170., 22.), egui::Sense::click())
                        .0;
                    assert!(rect.right() <= 180.);
                    sample = Some((v, ui.opacity(), rect));
                },
            );
            out.textures_delta.clear();
            sample.unwrap()
        };
        let a = draw(0., DockerTab::Objects, false, false);
        let b = draw(0.1, DockerTab::Properties, true, false);
        let c = draw(0.175, DockerTab::Properties, true, false);
        let d = draw(0.175, DockerTab::Properties, false, false);
        assert_eq!(a.0, 0.);
        assert_eq!(a.1, 1.);
        assert_eq!(a.2, c.2);
        assert!(b.1 < c.1 && c.1 < 1.);
        assert!((c.0 - 0.875).abs() < 0.001);
        assert_eq!(c.0, d.0);
        assert_eq!(draw(0.2, DockerTab::Objects, false, true), (0., 1., a.2));
        assert_eq!(draw(0.21, DockerTab::Properties, true, true), (1., 1., a.2));
    }
}
