//! Name-only preview, restricted to editable page results.
use crate::{
    app::App,
    i18n::tr,
    ui::{btn_icons::Ib, dialogs::FindReplaceState, tips::RichTip},
};
use egui::Ui;
use tracedraw_core::{Command, ShapeId};

pub(super) fn matches(app: &App, st: &FindReplaceState) -> Vec<ShapeId> {
    rows(app, st).into_iter().map(|row| row.0).collect()
}

fn rows(app: &App, st: &FindReplaceState) -> Vec<(ShapeId, String, String)> {
    if st.find.trim().is_empty() {
        return vec![];
    }
    let hits: std::collections::HashSet<_> =
        crate::export::find_shapes(app, &st.find, 1, false, false)
            .into_iter()
            .collect();
    let locked = app.locked_ids();
    let Ok(page) = app.doc().page(app.page) else {
        return vec![];
    };
    page.layers
        .iter()
        .filter(|l| l.visible && !l.locked && !l.guides)
        .flat_map(|l| l.shapes.iter())
        .filter(|s| hits.contains(&s.id) && s.visible && !locked.contains(&s.id))
        .map(|s| {
            (
                s.id,
                crate::ui::dockers::kind_name(&s.kind),
                s.name.clone().unwrap_or_default(),
            )
        })
        .collect()
}
fn apply(app: &mut App, ids: &[ShapeId], name: &str) {
    let name = name.trim();
    if name.is_empty() || ids.is_empty() {
        return;
    }
    let cmds: Vec<_> = ids
        .iter()
        .map(|&shape| Command::SetShapeName {
            shape,
            name: Some(name.to_owned()),
        })
        .collect();
    if let Err(err) = app.engine.run_batch("Rename Objects", &cmds) {
        app.status = err.to_string();
    }
}
pub(super) fn show(app: &mut App, ui: &mut Ui, st: &mut FindReplaceState) {
    egui::CollapsingHeader::new(tr("docker.rename_matches")).show(ui, |ui| {
        let key = egui::Id::new(("object_new_name", app.engine.instance(), app.page));
        let mut name = ui.data(|d| d.get_temp::<String>(key)).unwrap_or_default();
        ui.add(egui::Label::new(tr("docker.rename_hint")).wrap());
        if ui
            .add(
                egui::TextEdit::singleline(&mut name)
                    .char_limit(256)
                    .desired_width(ui.available_width())
                    .hint_text(tr("dialog.replace_with")),
            )
            .changed()
        {
            ui.data_mut(|d| d.insert_temp(key, name.clone()));
        }
        let items = rows(app, st);
        st.results = items.iter().map(|r| r.0).collect();
        let mut changes = Vec::new();
        let mut target = None;
        egui::ScrollArea::vertical()
            .id_salt(key.with("matches"))
            .max_height(230.)
            .show(ui, |ui| {
                for (index, (id, kind, old)) in items.iter().enumerate() {
                    ui.push_id(*id, |ui| {
                        let label = format!("{} · {kind} · {old}", index + 1);
                        if ui
                            .selectable_label(app.selection.contains(id), label.as_str())
                            .rich_tip(&label)
                            .clicked()
                        {
                            app.select(vec![*id]);
                            app.zoom_to_selection();
                        }
                        if !name.trim().is_empty() && old != name.trim() {
                            changes.push(*id);
                            ui.add(
                                egui::Label::new(format!(
                                    "{} {}",
                                    tr("dialog.replace_with"),
                                    name.trim()
                                ))
                                .wrap(),
                            );
                            if ui
                                .add(Ib::new("dialog.replace").small())
                                .rich_tip(tr("dialog.replace"))
                                .clicked()
                            {
                                target = Some(*id);
                            }
                        }
                        ui.separator();
                    });
                }
            });
        if let Some(id) = target {
            apply(app, &[id], &name);
        } else if !changes.is_empty()
            && ui
                .add(Ib::new("dialog.replace_all"))
                .rich_tip(tr("dialog.replace_all"))
                .clicked()
        {
            apply(app, &changes, &name);
        }
    });
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn name_and_type_results_preview_without_mutation_and_undo_together() {
        let mut app = App::headless();
        let mut ids = vec![];
        for x in [0., 30.] {
            let shape = app
                .new_shape(tracedraw_core::ShapeKind::Rect {
                    rect: tracedraw_core::Rect::new(x, 0., x + 10., 10.),
                    radius: 0.,
                    corners: None,
                })
                .unwrap();
            app.run(Command::SetShapeName {
                shape,
                name: Some("Poster".into()),
            });
            ids.push(shape);
        }
        let saved = serde_json::to_vec(app.doc()).unwrap();
        let mut st = FindReplaceState {
            find: "Poster".into(),
            kind: 1,
            ..Default::default()
        };
        // Text-only switches are hidden in object mode.
        st.match_case = true;
        st.whole_word = true;
        st.find = "post".into();
        let hits = matches(&app, &st);
        assert_eq!(hits.len(), 2);
        assert!(ids.iter().all(|id| hits.contains(id)));
        st.find = "  ".into();
        assert!(matches(&app, &st).is_empty());
        st.find = "Poster".into();
        let found = rows(&app, &st);
        assert_eq!(found.len(), 2);
        st.find = found[0].1.clone();
        assert_eq!(rows(&app, &st).len(), 2);
        assert_eq!(serde_json::to_vec(app.doc()).unwrap(), saved);
        apply(&mut app, &ids, "New");
        for id in &ids {
            assert_eq!(
                app.doc().find_shape(*id).unwrap().name.as_deref(),
                Some("New")
            );
        }
        app.undo();
        assert_eq!(serde_json::to_vec(app.doc()).unwrap(), saved);
        apply(&mut app, &ids[..1], "Single");
        assert_eq!(
            app.doc().find_shape(ids[1]).unwrap().name.as_deref(),
            Some("Poster")
        );
    }
}
