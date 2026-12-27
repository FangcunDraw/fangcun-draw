//! Freeze the reviewed targets and reject stale confirmations.
use super::{tr, trf, App, Dialog};
use tracedraw_core::{PageId, ShapeId};

#[derive(Debug, Clone, PartialEq)]
enum Target {
    Clear(PageId, Vec<ShapeId>),
    Range(usize, usize),
    Tabs(Vec<PageId>),
    Batch(Vec<PageId>),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Removal {
    source: (u64, u64),
    pub(super) title: String,
    pub(super) body: String,
    target: Target,
}
impl Removal {
    fn ask(app: &mut App, target: Target, title: &str, body: String) {
        app.dialog = Dialog::ConfirmRemoval(Box::new(Self {
            source: (app.engine.instance(), app.engine.revision()),
            title: tr(title),
            body,
            target,
        }));
    }
    pub(super) fn current(&self, app: &App) -> bool {
        self.source == (app.engine.instance(), app.engine.revision())
            && match &self.target {
                Target::Clear(page, ids) => *page == app.page && *ids == app.selection,
                Target::Batch(ids) => *ids == app.batch_pages(),
                _ => true,
            }
    }
    pub(super) fn apply(&self, app: &mut App) {
        if !self.current(app) {
            return;
        }
        match &self.target {
            Target::Clear(..) => app.delete_selection(),
            Target::Range(a, b) => app.delete_pages(*a, *b),
            Target::Tabs(ids) => app.delete_picked_pages(ids),
            Target::Batch(_) => app.delete_chosen_pages(),
        }
    }
}

pub(crate) fn delete_or_confirm(app: &mut App) {
    // A single-object deletion remains the regular editing command.
    if let Some(page) = app.doc().page(app.page).filter(|_| app.selection.len() > 1) {
        let selected: std::collections::HashSet<_> = app.selection.iter().copied().collect();
        let mut shapes = page.layers.iter().flat_map(|l| &l.shapes).peekable();
        if shapes.peek().is_some() && shapes.all(|s| selected.contains(&s.id)) {
            let body = trf("danger.clear", &[("count", &selected.len().to_string())]);
            Removal::ask(
                app,
                Target::Clear(app.page, app.selection.clone()),
                "menu.edit.delete",
                body,
            );
            return;
        }
    }
    app.delete_selection();
}

pub(crate) fn confirm_pages(
    app: &mut App,
    ids: Vec<PageId>,
    range: Option<(usize, usize)>,
    batch: bool,
) {
    let mut count = 0;
    let selected: std::collections::HashSet<_> = ids.iter().copied().collect();
    let mut numbers = Vec::new();
    for (i, p) in app.doc().pages.iter().enumerate() {
        if selected.contains(&p.id) {
            numbers.push((i + 1).to_string());
            count += p.layers.iter().map(|l| l.shapes.len()).sum::<usize>();
        }
    }
    if numbers.is_empty() || numbers.len() >= app.doc().pages.len() {
        app.status = tr("pages.batch_not_all");
        return;
    }
    let pages = if let Some((a, b)) = range {
        format!("{} - {}", a + 1, b + 1)
    } else {
        numbers.join(", ")
    };
    let body = trf(
        "danger.pages",
        &[("pages", &pages), ("count", &count.to_string())],
    );
    let target = if let Some((a, b)) = range {
        Target::Range(a, b)
    } else if batch {
        Target::Batch(ids)
    } else {
        Target::Tabs(ids)
    };
    Removal::ask(app, target, "dialog.delete_page", body);
}

#[test]
fn removal_inventory() {
    let mut app = App::headless();
    app.add_page();
    let page = app.page;
    confirm_pages(&mut app, vec![page], None, false);
    let Dialog::ConfirmRemoval(request) = app.dialog.clone() else {
        panic!()
    };
    assert_eq!(app.doc().pages.len(), 2);
    assert!(request.body.contains('0'));
    crate::batch_shot::render("489", 320., 280., |ui| {
        super::modal_template::danger(ui.ctx(), &request.title, &request.body, "menu.edit.delete");
    });
    app.add_page();
    request.apply(&mut app);
    assert_eq!(app.doc().pages.len(), 3);
    confirm_pages(&mut app, vec![page], None, false);
    let Dialog::ConfirmRemoval(request) = app.dialog.clone() else {
        panic!()
    };
    request.apply(&mut app);
    assert_eq!(app.doc().pages.len(), 2);
    for (source, guard) in [
        (include_str!("../window_bars.rs"), "confirm_pages"),
        (include_str!("../../page_batch.rs"), "confirm_pages"),
        (include_str!("../../interaction.rs"), "delete_or_confirm"),
        (include_str!("../dialogs.rs"), "modal_template::danger"),
    ] {
        assert!(source.contains(guard));
    }
}
