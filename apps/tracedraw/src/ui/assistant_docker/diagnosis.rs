//! Only stable keys cross the boundary between service errors and the card.
use crate::assistant::{
    error_notes::{classify, ErrorKind},
    panel_input::Notice,
};
use crate::i18n::tr;
use crate::theme::Tokens;
use crate::ui::panel_components::SectionCard;
use egui::{Label, RichText, Ui};

struct Card {
    icon: &'static str,
    reason: &'static str,
    advice: &'static str,
}

fn service_card(raw: &str) -> Card {
    use ErrorKind::*;
    // The client also sends translated transport errors without an HTTP code.
    let kind = if raw.starts_with(&tr("ai.error_timeout")) {
        Timeout
    } else if raw.starts_with(&crate::i18n::trf("ai.error_key", &[("status", "403")])) {
        // The translated 403 explanation also mentions an API key (an auth needle).
        classify("403")
    } else if raw.starts_with(&crate::i18n::trf(
        "ai.error_not_found",
        &[("status", "404")],
    )) {
        BadRequest
    } else if raw.starts_with(&crate::i18n::trf("ai.error_busy", &[("status", "529")])) {
        ServerError
    } else if raw == tr("ai.connection_lost")
        || tr("ai.network_error")
            .split_once("{e}")
            .is_some_and(|(prefix, suffix)| {
                !prefix.is_empty() && raw.starts_with(prefix) && raw.ends_with(suffix)
            })
    {
        Network
    } else {
        classify(raw)
    };
    let icon = match kind {
        Auth | Forbidden => "[x]",
        RateLimited | Timeout => "[...]",
        Quota => "[0]",
        Network => "[~]",
        BadRequest => "[/]",
        ServerError => "⚠",
        Unknown => "?",
    };
    Card {
        icon,
        reason: kind.key(),
        advice: kind.advice_key(),
    }
}

impl Card {
    fn details(&self) -> String {
        format!(
            "{}
{}
{}
{}",
            tr(self.reason),
            tr(self.advice),
            self.reason,
            tr("aiui.err_log_hint")
        )
    }

    fn show(&self, ui: &mut Ui) {
        SectionCard::frame().show(ui, |ui| {
            ui.add(
                Label::new(
                    RichText::new(format!("{} {}", self.icon, tr(self.reason)))
                        .strong()
                        .color(Tokens::error()),
                )
                .wrap(),
            );
            ui.add(Label::new(format!("• {}", tr(self.advice))).wrap());
            egui::CollapsingHeader::new(tr("font_manager.details"))
                .id_salt(("diagnosis", self.reason))
                .show(ui, |ui| {
                    ui.add(Label::new(self.reason).wrap());
                    ui.add(Label::new(tr("aiui.err_log_hint")).wrap());
                });
        });
    }
}

pub(in crate::ui) fn service(ui: &mut Ui, raw: &str) -> String {
    let card = service_card(raw);
    card.show(ui);
    card.details()
}

pub(super) fn local(ui: &mut Ui, notice: Notice) {
    if let Some(reason) = notice.key() {
        let icon = match notice {
            Notice::Unparsed(_) | Notice::ObjectSizeUnsupported => "[/]",
            Notice::FollowUpInvalid => "↻",
            _ => "⚠",
        };
        Card {
            icon,
            reason,
            advice: "aiui.err_local_advice",
        }
        .show(ui);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifier_drives_safe_reasons_advice_and_copy_text() {
        use ErrorKind::*;
        for (message, expected) in [
            ("401", Auth),
            ("403", Forbidden),
            ("429", RateLimited),
            ("402", Quota),
            ("408", Timeout),
            ("dns", Network),
            ("400", BadRequest),
            ("503", ServerError),
            ("opaque", Unknown),
        ] {
            let card = service_card(&format!(
                "{message} token=private-value https://internal.invalid"
            ));
            assert_eq!(card.reason, expected.key());
            assert_eq!(card.advice, expected.advice_key());
            let details = card.details();
            assert!(!details.contains("private-value"));
            assert!(!details.contains("internal.invalid"));
        }
    }

    #[test]
    fn translated_failures_fit_narrow_panels() {
        for lang in ["en", "zh-CN"] {
            crate::i18n::with_thread_language(lang, || {
                assert_eq!(
                    service_card(&tr("ai.error_timeout")).reason,
                    ErrorKind::Timeout.key()
                );
                let denied = crate::i18n::trf("ai.error_key", &[("status", "403")]);
                assert_eq!(service_card(&denied).reason, ErrorKind::Forbidden.key());
                let ctx = crate::theme::ui_context();
                for width in [180., 340.] {
                    let mut output = ctx.run_ui(Default::default(), |ui| {
                        ui.set_max_width(width);
                        service(ui, "429 private-value");
                        local(ui, Notice::FollowUpInvalid);
                        assert!(ui.min_rect().width() <= width + 1.);
                    });
                    output.textures_delta.clear();
                }
            });
        }
    }
}
