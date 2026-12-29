//! Explicit targets for local instructions only.
pub(crate) mod review;
use super::{App, SequenceError, ShapeId};
use crate::assistant::{
    batch, guard,
    snapshot::{object_snapshot, SelectionSnapshot},
};
use crate::i18n::tr;
use crate::ui::tips::RichTip;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum Scope {
    #[default]
    Selection,
    Page,
    Layer,
    Document,
}

impl Scope {
    fn key(self) -> &'static str {
        match self {
            Self::Selection => "assistant.scope_selection",
            Self::Page => "assistant.scope_page",
            Self::Layer => "assistant.scope_layer",
            Self::Document => "assistant.scope_document",
        }
    }

    fn layers(self, app: &App) -> impl Iterator<Item = &tracedraw_core::Layer> {
        let active = if self == Self::Layer {
            // Drawing can fall back to another writable layer. An instruction
            // must respect a hidden or locked pick and let snapshot refuse it.
            app.picked_layer
                .filter(|id| app.page_layers().iter().any(|l| l.id == *id))
                .or_else(|| app.active_layer())
        } else {
            None
        };
        app.doc()
            .pages
            .iter()
            .filter(move |p| self == Self::Document || p.id == app.page)
            .flat_map(|p| p.layers.iter())
            .filter(move |l| !l.guides && (self != Self::Layer || Some(l.id) == active))
    }

    pub(super) fn count(self, app: &App) -> usize {
        if self == Self::Selection {
            return app.selection.len();
        }
        self.layers(app).map(|l| l.shapes.len()).sum()
    }

    pub(crate) fn ids(self, app: &App) -> Vec<ShapeId> {
        if self == Self::Selection {
            return app.selection.clone();
        }
        self.layers(app)
            .flat_map(|l| l.shapes.iter().map(|s| s.id))
            .take(batch::MAX_TARGETS + 1)
            .collect()
    }

    pub(crate) fn snapshot(self, app: &App) -> Result<SelectionSnapshot, SequenceError> {
        let ids = self.ids(app);
        if ids.len() > batch::MAX_TARGETS {
            return Err(SequenceError::TooManyTargets);
        }
        // check_ids resolves layers on the active page. Check every owning
        // layer as well, including those on other pages. Never skip blockers.
        if ids.is_empty()
            || self
                .layers(app)
                .any(|l| !l.shapes.is_empty() && (l.locked || !l.visible))
        {
            return Err(SequenceError::Blocked);
        }
        let locked = app.locked_ids();
        if ids.iter().any(|id| locked.contains(id))
            || !guard::check_ids(app, &ids, &guard::GuardPolicy::default()).can_apply()
        {
            return Err(SequenceError::Blocked);
        }
        let objects = app
            .doc()
            .shapes_on_page(&ids)
            .into_iter()
            .map(|s| s.as_ref().map(object_snapshot))
            .collect::<Option<Vec<_>>>()
            .ok_or(SequenceError::Blocked)?;
        Ok(SelectionSnapshot {
            instance: app.engine.instance(),
            revision: app.engine.revision(),
            page: app.page,
            objects,
        })
    }
}

fn choose(app: &mut App, scope: Scope) {
    if app.assistant_panel.scope == scope && app.assistant_panel.review.is_none() {
        return;
    }
    super::cancel_pending(app);
    app.assistant_panel.last_batch = None;
    app.assistant_panel.scope = scope;
}

pub(crate) fn show(app: &mut App, ui: &mut egui::Ui, blocked: bool) {
    ui.add_enabled_ui(!blocked, |ui| {
        ui.horizontal_wrapped(|ui| {
            for scope in [Scope::Selection, Scope::Page, Scope::Layer, Scope::Document] {
                if ui
                    .selectable_label(
                        app.assistant_panel.review.is_none() && app.assistant_panel.scope == scope,
                        tr(scope.key()),
                    )
                    .rich_tip(tr("assistant.scope_hint"))
                    .clicked()
                {
                    choose(app, scope);
                }
            }
            review::chip(app, ui);
        });
    });
    review::controls(app, ui, blocked);
    let scope = app.assistant_panel.scope;
    ui.add(
        egui::Label::new(format!(
            "{} · {} ({})",
            tr("assistant.scope_local"),
            tr(scope.key()),
            scope.count(app)
        ))
        .wrap(),
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    fn rect(app: &mut App) -> ShapeId {
        app.new_shape(tracedraw_core::ShapeKind::Rect {
            rect: tracedraw_core::Rect::new(10., 10., 40., 30.),
            radius: 0.,
            corners: None,
        })
        .unwrap()
    }
    #[test]
    fn local_scopes_preserve_selection_and_cancel_stale_previews() {
        let mut app = App::headless();
        let first = rect(&mut app);
        app.add_page();
        let second = rect(&mut app);
        app.select(vec![]);
        assert!(Scope::Selection.ids(&app).is_empty());
        assert_eq!(Scope::Page.ids(&app), [second]);
        assert_eq!(Scope::Layer.ids(&app), [second]);
        assert_eq!(Scope::Document.ids(&app), [first, second]);
        choose(&mut app, Scope::Page);
        app.assistant_panel.input = "上移 3 毫米".into();
        assert!(matches!(
            super::super::submit(&mut app),
            super::super::SubmitOutcome::Previewed { .. }
        ));
        choose(&mut app, Scope::Document);
        assert!(app.assistant_sequence.is_none());
        let before = app.doc().shape_on_page(first).unwrap().bounds();
        app.assistant_panel.input = "上移 3 毫米".into();
        assert!(matches!(
            super::super::submit(&mut app),
            super::super::SubmitOutcome::Previewed { .. }
        ));
        assert_eq!(app.doc().shape_on_page(first).unwrap().bounds(), before);
        assert!(matches!(
            super::super::apply_current(&mut app),
            super::super::ApplyOutcome::Applied { count: 2, .. }
        ));
        assert!(app.selection.is_empty());
        assert_ne!(app.doc().shape_on_page(first).unwrap().bounds(), before);
        app.undo();
        assert_eq!(app.doc().shape_on_page(first).unwrap().bounds(), before);
    }
    #[test]
    fn picking_a_locked_or_hidden_layer_never_redirects_an_instruction() {
        use super::super::{apply_current, submit, ApplyOutcome, SubmitOutcome};
        use crate::assistant::batch::BatchError;
        use crate::ui::objects_docker::{new_layer, select_layer_row};
        use tracedraw_core::Command;

        for lock in [true, false] {
            let mut app = App::headless();
            let layer = app.active_layer().unwrap();
            let blocked = rect(&mut app);
            new_layer(&mut app);
            let writable = app.active_layer().unwrap();
            let target = rect(&mut app);
            app.run(if lock {
                Command::SetLayerLocked {
                    layer,
                    locked: true,
                }
            } else {
                Command::SetLayerVisible {
                    layer,
                    visible: false,
                }
            });
            app.select(Vec::new());
            choose(&mut app, Scope::Layer);
            assert_eq!(Scope::Layer.ids(&app), [target]);
            app.assistant_panel.input = "上移 3 毫米".into();
            assert!(matches!(submit(&mut app), SubmitOutcome::Previewed { .. }));
            let revision = app.engine.revision();

            select_layer_row(&mut app, layer, &[writable, layer], None, false, false);
            assert_eq!(app.active_layer(), Some(writable));
            assert_eq!(Scope::Layer.ids(&app), [blocked]);
            assert!(matches!(
                apply_current(&mut app),
                ApplyOutcome::Failed(BatchError::Stale)
            ));
            app.assistant_panel.input = "上移 3 毫米".into();
            assert!(matches!(
                submit(&mut app),
                SubmitOutcome::Failed(SequenceError::Blocked)
            ));
            assert!(app.assistant_sequence.is_none());
            assert_eq!(app.engine.revision(), revision);

            // A pick from the previous page no longer sets the scope.
            app.add_page();
            let next = rect(&mut app);
            assert_eq!(Scope::Layer.ids(&app), [next]);
        }
    }
    #[test]
    fn open_drawings_require_independent_previews_and_undo() {
        use super::super::{apply_current, submit, ApplyOutcome, SubmitOutcome};
        let mut app = App::headless();
        let first = rect(&mut app);
        let before = app.doc().shape_on_page(first).unwrap().bounds();
        app.new_window();
        app.new_document();
        rect(&mut app);
        let current = app.engine.instance();
        choose(&mut app, Scope::Page);
        review::begin(&mut app);
        app.assistant_panel.input = "上移 3 毫米".into();
        assert!(matches!(submit(&mut app), SubmitOutcome::Previewed { .. }));
        review::advance(&mut app);
        assert_eq!(app.engine.instance(), current);
        assert!(matches!(apply_current(&mut app), ApplyOutcome::Applied { count: 1, .. }));
        review::advance(&mut app);
        assert_ne!(app.engine.instance(), current);
        assert_eq!(app.doc().shape_on_page(first).unwrap().bounds(), before);
        assert!(app.assistant_sequence.is_some());
        assert!(matches!(apply_current(&mut app), ApplyOutcome::Applied { count: 1, .. }));
        assert_ne!(app.doc().shape_on_page(first).unwrap().bounds(), before);
        app.undo();
        assert_eq!(app.doc().shape_on_page(first).unwrap().bounds(), before);
        review::advance(&mut app);
        assert!(app.assistant_panel.review.is_none());
        app.switch_document(2);
        assert_eq!(app.assistant_panel.scope, Scope::Page);
    }

    #[test]
    fn manual_switch_drops_the_review_and_does_not_widen_scope() {
        let mut app = App::headless();
        rect(&mut app);
        app.new_document();
        rect(&mut app);
        review::begin(&mut app);
        let ctx = crate::theme::ui_context();
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            ui.set_width(180.);
            show(&mut app, ui, false);
            assert!(ui.min_rect().width() <= 181.);
        });
        out.textures_delta.clear();
        app.switch_document(0);
        app.switch_document(1);
        assert_eq!(app.assistant_panel.scope, Scope::Selection);
        assert!(app.assistant_panel.review.is_none());
    }

    #[test]
    fn narrow_scope_summary_wraps() {
        let mut app = App::headless();
        let ctx = crate::theme::ui_context();
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            ui.set_width(180.);
            show(&mut app, ui, false);
            assert!(ui.min_rect().width() <= 181.);
        });
        out.textures_delta.clear();
    }
}
