//! E128 (#444): the Fangcun Assistant's first-use coach marks.
//!
//! When the panel is opened for the first time a small bubble beside each
//! key block explains it and points to the next one: the instruction box,
//! the isolated preview, the history timeline and the connection manager.
//! 「下一步」 walks through the steps, 「跳过」 and the last step's
//! 「完成」 hide the guide for good, and the panel's replay entry shows
//! it again. Nothing else in the panel changes while the guide runs.

use crate::app::App;
use crate::i18n::tr;
use crate::theme::Tokens;
use crate::ui::btn_icons::Ib;
use egui::{Color32, Label, Margin, RichText, Sense, Stroke, Ui, Vec2};

/// One step of the guide: which block the bubble sits beside and the
/// language key of its text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CoachStep {
    /// Where the bubble is drawn, matched by the `show_after` call sites
    /// in the assistant panel.
    pub anchor_hint: &'static str,
    /// The language key of the step's text.
    pub text_key: &'static str,
}

/// The guide's steps, in order.
pub const COACH_STEPS: [CoachStep; 4] = [
    CoachStep {
        anchor_hint: "instruction",
        text_key: "coach.step1",
    },
    CoachStep {
        anchor_hint: "preview",
        text_key: "coach.step2",
    },
    CoachStep {
        anchor_hint: "history",
        text_key: "coach.step3",
    },
    CoachStep {
        anchor_hint: "connections",
        text_key: "coach.step4",
    },
];

/// The guide's progress. It lives in the settings (`coach_step`,
/// `coach_done`) and is only moved by the bubble's buttons and the
/// replay entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct CoachState {
    /// The step now shown, 1-based; 0 = the guide has not started.
    pub step: u8,
    /// The guide was finished or skipped and stays hidden.
    pub done: bool,
}

impl CoachState {
    /// The progress kept in the settings.
    pub fn from_settings(settings: &crate::settings::Settings) -> Self {
        Self {
            step: settings.coach_step,
            done: settings.coach_done,
        }
    }

    /// Write the progress back into the settings.
    pub fn save(&self, settings: &mut crate::settings::Settings) {
        settings.coach_step = self.step;
        settings.coach_done = self.done;
    }

    /// The 1-based number of the step to show, if the guide is running.
    pub fn active(&self) -> Option<usize> {
        if self.done || self.step == 0 {
            return None;
        }
        let index = self.step as usize;
        (index <= COACH_STEPS.len()).then_some(index)
    }

    /// The step the bubble now shows, if any.
    pub fn current(&self) -> Option<&'static CoachStep> {
        self.active().map(|index| &COACH_STEPS[index - 1])
    }

    /// 「下一步」; on the last step it is 「完成」 and hides the guide.
    pub fn advance(&mut self) {
        match self.active() {
            Some(index) if index < COACH_STEPS.len() => self.step = (index + 1) as u8,
            _ => self.finish(),
        }
    }

    /// The guide is over and never shows again.
    pub fn finish(&mut self) {
        self.step = 0;
        self.done = true;
    }

    /// 「跳过」: the guide hides at once, like finishing it.
    pub fn skip(&mut self) {
        self.finish();
    }

    /// 重播引导: the guide starts over at its first step.
    pub fn replay(&mut self) {
        self.done = false;
        self.step = 1;
    }
}

/// Starts the guide on the panel's first use. Called every frame the
/// assistant panel is open; a finished or skipped guide stays hidden.
pub fn ensure_started(app: &mut App) {
    if !app.settings.coach_done && app.settings.coach_step == 0 {
        app.settings.coach_step = 1;
    }
}

/// The bubble of the current step, drawn beside the block `hint` names.
/// A call site whose hint is not the current step's anchor draws nothing.
pub fn show_after(app: &mut App, ui: &mut Ui, hint: &str) {
    let Some(step) = CoachState::from_settings(&app.settings).current() else {
        return;
    };
    if step.anchor_hint != hint {
        return;
    }
    bubble(app, ui, step);
}

/// The panel's replay entry: a small dim 「重播引导」 button that shows
/// the guide's first step again.
pub fn replay_button(app: &mut App, ui: &mut Ui) {
    let response = ui.add(
        Ib::with_text(
            "coach.replay",
            RichText::new(tr("coach.replay"))
                .color(Tokens::text_dim())
                .size(11.5),
        )
        .min_size(Vec2::new(0.0, 26.0)),
    );
    if response.clicked() {
        let mut state = CoachState::from_settings(&app.settings);
        state.replay();
        state.save(&mut app.settings);
    }
}

/// The bubble itself: a rounded card with an accent border, the step's
/// text, and 「下一步」/「完成」 with 「跳过」 beside it.
fn bubble(app: &mut App, ui: &mut Ui, step: &'static CoachStep) {
    let accent = Tokens::accent();
    let state = CoachState::from_settings(&app.settings);
    let is_last = state.active() == Some(COACH_STEPS.len());
    let text = tr(step.text_key);
    egui::Frame::new()
        .fill(Tokens::panel())
        .stroke(Stroke::new(1.5, accent))
        .corner_radius(10.0)
        .inner_margin(Margin::same(12))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 7.0;
                dot(ui, accent);
                ui.add(
                    Label::new(RichText::new(text.as_str()).color(Tokens::text()).size(12.0))
                        .wrap(),
                );
            });
            ui.add_space(8.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                let next_key = if is_last { "coach.done" } else { "coach.next" };
                let next_clicked = accent_button(ui, next_key, tr(next_key)).clicked();
                let skip_clicked = ui
                    .add(
                        Ib::with_text("coach.skip", tr("coach.skip"))
                            .min_size(Vec2::new(0.0, 30.0)),
                    )
                    .clicked();
                let mut state = CoachState::from_settings(&app.settings);
                if next_clicked {
                    state.advance();
                }
                if skip_clicked {
                    state.skip();
                }
                state.save(&mut app.settings);
            });
        });
}

/// A small primary button in the panel's accent: tinted fill, accent
/// outline and bold accent text.
fn accent_button(ui: &mut Ui, key: &str, text: impl Into<String>) -> egui::Response {
    let label = RichText::new(text.into())
        .color(crate::theme::link_color())
        .font(crate::theme::bold(12.5));
    let fill = tint(Tokens::accent(), 34);
    let hover = tint(Tokens::accent(), 68);
    let stroke = Stroke::new(1.25, Tokens::accent());
    ui.scope(|ui| {
        let widgets = &mut ui.visuals_mut().widgets;
        widgets.inactive.weak_bg_fill = fill;
        widgets.inactive.bg_fill = fill;
        widgets.inactive.bg_stroke = stroke;
        widgets.inactive.corner_radius = egui::CornerRadius::same(9);
        widgets.hovered.weak_bg_fill = hover;
        widgets.hovered.bg_fill = hover;
        widgets.hovered.bg_stroke = stroke;
        widgets.hovered.corner_radius = egui::CornerRadius::same(9);
        widgets.active.weak_bg_fill = hover;
        widgets.active.bg_fill = hover;
        widgets.active.bg_stroke = stroke;
        widgets.active.corner_radius = egui::CornerRadius::same(9);
        ui.add(Ib::with_text(key, label).min_size(Vec2::new(0.0, 30.0)))
    })
    .inner
}

/// A small coloured status dot.
fn dot(ui: &mut Ui, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(9.0, 9.0), Sense::hover());
    ui.painter().circle_filled(rect.center(), 3.5, color);
}

/// A colour token at partial opacity.
fn tint(ink: Color32, alpha: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(ink.r(), ink.g(), ink.b(), alpha)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::App;

    #[test]
    fn the_guide_starts_at_the_first_step_and_advances_to_done() {
        let mut state = CoachState::default();
        assert!(state.current().is_none(), "the guide waits to be started");
        state.replay();
        assert_eq!(state.current().map(|s| s.text_key), Some("coach.step1"));
        state.advance();
        assert_eq!(state.current().map(|s| s.text_key), Some("coach.step2"));
        state.advance();
        state.advance();
        assert_eq!(state.current().map(|s| s.text_key), Some("coach.step4"));
        assert_eq!(state.active(), Some(COACH_STEPS.len()));
        // The last step's button is 「完成」 and hides the guide.
        state.advance();
        assert!(state.done);
        assert_eq!(state.step, 0);
        assert!(state.current().is_none());
    }

    #[test]
    fn skipping_hides_the_guide_until_it_is_replayed() {
        let mut state = CoachState {
            step: 2,
            done: false,
        };
        assert_eq!(state.current().map(|s| s.anchor_hint), Some("preview"));
        state.skip();
        assert!(state.done);
        assert!(state.current().is_none());
        state.replay();
        assert!(!state.done);
        assert_eq!(state.step, 1);
        assert_eq!(state.current().map(|s| s.anchor_hint), Some("instruction"));
    }

    #[test]
    fn the_settings_round_trip_the_state_and_start_the_guide_once() {
        let mut app = App::headless();
        assert!(!app.settings.coach_done);
        assert_eq!(app.settings.coach_step, 0);
        ensure_started(&mut app);
        assert_eq!(app.settings.coach_step, 1);
        ensure_started(&mut app);
        assert_eq!(app.settings.coach_step, 1, "the guide starts only once");
        // Finishing the guide keeps it hidden even when the panel reopens.
        let mut state = CoachState::from_settings(&app.settings);
        for _ in 0..COACH_STEPS.len() {
            state.advance();
        }
        state.save(&mut app.settings);
        assert!(app.settings.coach_done);
        assert_eq!(app.settings.coach_step, 0);
        ensure_started(&mut app);
        assert!(app.settings.coach_done);
        assert_eq!(app.settings.coach_step, 0);
    }

    #[test]
    fn every_step_has_a_unique_anchor_and_its_own_language_key() {
        let mut anchors = COACH_STEPS.map(|step| step.anchor_hint);
        anchors.sort_unstable();
        let unique = anchors.windows(2).all(|pair| pair[0] != pair[1]);
        assert!(unique, "{anchors:?}");
        for step in COACH_STEPS {
            assert!(step.text_key.starts_with("coach.step"), "{step:?}");
        }
    }
}
