//! Interpret one existing probe. Only a successful check proves all three steps.
use super::{tr, App, Failure, Jump, Outcome, PanelArea, Row, Ui};

const PASS: &str = "conn.cap_state_passed";
const FAIL: &str = "conn.cap_state_failed";
const UNKNOWN: &str = "conn.diag_unknown";
const STOP: &str = "conn.diag_stopped";
const WAIT: &str = "conn.cap_state_unchecked";

#[derive(Debug, PartialEq)]
struct Report {
    steps: [&'static str; 3],
    advice: Option<&'static str>,
}

fn report(result: Option<&Outcome>, running: bool, area: Option<PanelArea>) -> Report {
    let (steps, advice) = match result {
        _ if running => (["conn.cap_checking", WAIT, WAIT], None),
        None => {
            let steps = match area {
                Some(PanelArea::Key) => [UNKNOWN, FAIL, STOP],
                Some(PanelArea::Url) => [FAIL, STOP, STOP],
                Some(PanelArea::Model | PanelArea::Capabilities) => [UNKNOWN, UNKNOWN, STOP],
                _ => [WAIT, WAIT, WAIT],
            };
            (steps, Some("conn.diag_settings"))
        }
        Some(Outcome::Unchecked) => ([WAIT; 3], Some("conn.diag_start")),
        Some(Outcome::Passed { .. }) => ([PASS; 3], None),
        Some(Outcome::Unsupported(_)) => (
            [UNKNOWN, UNKNOWN, "conn.cap_state_unsupported"],
            Some("conn.diag_model"),
        ),
        Some(Outcome::Failed(problem)) => match problem {
            Failure::Unauthorized => ([PASS, FAIL, STOP], Some(problem.key())),
            Failure::Transport(_) | Failure::Timeout => {
                ([UNKNOWN, STOP, STOP], Some(problem.key()))
            }
            Failure::NotFound => ([PASS, UNKNOWN, STOP], Some(problem.key())),
            Failure::Config(_) => return report(None, false, area),
            Failure::RateLimited { .. } | Failure::Http { .. } | Failure::BadResponse => {
                ([PASS, UNKNOWN, STOP], Some(problem.key()))
            }
        },
    };
    Report { steps, advice }
}

fn body(ui: &mut Ui, report: Report) {
    let names = ["conn.diag_address", "conn.diag_key", "conn.diag_capability"];
    for (i, (name, state)) in names.into_iter().zip(report.steps).enumerate() {
        ui.add(egui::Label::new(format!("{}. {} · {}", i + 1, tr(name), tr(state))).wrap());
    }
    if let Some(key) = report.advice {
        ui.add(egui::Label::new(tr(key)).wrap());
    }
}

pub(super) fn show(ui: &mut Ui, app: &App, row: Row) {
    egui::CollapsingHeader::new(tr("conn.diag_title"))
        .id_salt(("channel_diagnostics", row.channel))
        .show(ui, |ui| {
            let panel = &app.assistant_capabilities;
            let result = row.probe.map(|cap| panel.outcome(cap));
            let running = row.probe.is_some_and(|cap| panel.is_running(cap));
            let area = match row.issue {
                Some((_, Jump::Field(_, area))) => Some(area),
                Some((_, Jump::Checks)) => Some(PanelArea::Capabilities),
                _ => None,
            };
            body(ui, report(result, running, area));
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn address_and_key_failures_stop_later_steps() {
        let timeout = Outcome::Failed(Failure::Timeout);
        let rejected = Outcome::Failed(Failure::Unauthorized);
        assert_eq!(
            report(Some(&timeout), false, None).steps,
            [UNKNOWN, STOP, STOP]
        );
        assert_eq!(
            report(Some(&rejected), false, None).steps,
            [PASS, FAIL, STOP]
        );
        assert_eq!(
            report(None, false, Some(PanelArea::Key)).steps,
            [UNKNOWN, FAIL, STOP]
        );
        assert_eq!(
            report(None, false, Some(PanelArea::Url)).steps,
            [FAIL, STOP, STOP]
        );
        let limited = Outcome::Failed(Failure::RateLimited {
            retry_after_secs: Some(5),
        });
        assert_eq!(
            report(Some(&limited), false, None).steps,
            [PASS, UNKNOWN, STOP]
        );
    }

    #[test]
    fn reopening_preserves_results_and_running_hides_previous_success() {
        let passed = Outcome::Passed {
            text: true,
            tools: false,
            model: None,
        };
        let ctx = crate::theme::ui_context();
        for width in [180., 340.] {
            let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
                ui.set_width(width);
                let current = report(Some(&passed), false, None);
                assert_eq!(current.steps, [PASS; 3]);
                body(ui, current);
                body(ui, report(Some(&Outcome::Unchecked), false, None));
                assert!(ui.min_rect().width() <= width + 1.);
            });
            out.textures_delta.clear();
        }
        assert_eq!(
            report(Some(&passed), true, None).steps,
            ["conn.cap_checking", WAIT, WAIT]
        );
    }
}
