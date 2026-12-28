//! Edit caller-owned values before the docker validates and previews the template.

use crate::app::App;
use crate::assistant::variables::{Variables, DEFAULT_N};
use crate::i18n::tr;
use crate::ui::tips::RichTip;
use egui::Ui;

pub(super) fn show(app: &mut App, ui: &mut Ui) {
    let input = &app.assistant_panel.input;
    if !input.contains('{') {
        return;
    }
    // A doubled opening brace is literal. Keep the third brace in `{{{n}}}`.
    let template = input.replace("{{", " ");
    let sampled = Variables::sample(app);
    let session = [
        (
            "{selection}",
            "assistant.variable_selection",
            sampled.selection,
        ),
        ("{page}", "assistant.variable_page", sampled.page),
        ("{pages}", "assistant.variable_pages", sampled.pages),
    ];
    if !template.contains("{mm}")
        && !template.contains("{n}")
        && !session.iter().any(|(name, _, _)| template.contains(*name))
    {
        return;
    }
    ui.label(tr("assistant.variables_title"));
    for (name, key, value) in session {
        if template.contains(name) {
            super::hint(ui, &format!("{} {name} = {value}", tr(key)));
        }
    }
    if template.contains("{mm}") {
        let caption = ui.label(format!("{} {{mm}}", tr("assistant.variable_mm")));
        ui.add(
            egui::TextEdit::singleline(&mut app.assistant_move.distance_text)
                .desired_width(72.0)
                .hint_text("3"),
        )
        .labelled_by(caption.id)
        .rich_tip(tr("assistant.variables_help"));
    }
    if template.contains("{n}") {
        ui.horizontal_wrapped(|ui| {
            let caption = ui.label(tr("assistant.variable_count"));
            let mut count = app.assistant_panel.variable_count.unwrap_or(DEFAULT_N);
            let edit = egui::DragValue::new(&mut count).range(1..=usize::MAX);
            if ui
                .add_sized([76.0, 28.0], edit)
                .labelled_by(caption.id)
                .rich_tip(tr("assistant.variable_help"))
                .changed()
            {
                app.assistant_panel.variable_count = Some(count);
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::Variables;
    use crate::assistant::variables::{interpolate, VarError};

    #[test]
    fn editor_preview_uses_the_shared_interpolator() {
        let vars = Variables::default().with_mm(2.5).with_n(4);
        assert_eq!(
            interpolate("上移 {mm} 毫米，重复 {n} 次", &vars).unwrap(),
            "上移 2.5 毫米，重复 4 次"
        );
    }

    #[test]
    fn editor_surfaces_unknown_variables() {
        assert_eq!(
            interpolate("{width}", &Variables::default()),
            Err(VarError::UnknownVariable("width".into()))
        );
    }
}
