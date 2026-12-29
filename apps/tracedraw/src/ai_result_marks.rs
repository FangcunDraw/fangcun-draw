//! Drawing-local UI marks for generated pictures (#422). The native writer
//! adds the marks to its private copy. The live document used by scripts,
//! remote saves and generation requests never receives the local archive.
use crate::ai_result_favorites::{FavoriteError, FavoriteStore};
use crate::app::App;
use crate::i18n::tr;
use sha2::{Digest, Sha256};
use std::borrow::Cow;
use std::collections::BTreeMap;
use tracedraw_core::{Command, Document, ShapeId, ShapeKind};

const KEY: &str = "org.fangcundraw.local.result-marks.v1";

/// The exact PNG identifies a picture independently of sorting, removal
/// of a neighbour and the provider. A new encoding is a different result.
pub(crate) fn picture_id(png: &[u8]) -> String {
    format!("{:x}", Sha256::digest(png))
}

fn valid_id(id: &str) -> bool {
    id.len() == 64 && id.bytes().all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Edit {
    Star,
    Rate(u8),
}

#[derive(Default)]
pub(crate) struct ResultMarks {
    pub bin: crate::ai_recycle::Bin,
    pub store: FavoriteStore,
    pub only_favorites: bool,
    /// The native document already owns these pixels. Keep references only.
    pub placed: BTreeMap<String, ShapeId>,
    pub history: crate::ai_gallery::history::History,
}

impl ResultMarks {
    /// Extract our one validated record before opening a local native
    /// drawing. Unknown, malformed and duplicate keys stay untouched.
    pub fn take_local(doc: &mut Document) -> Self {
        let mut records = doc.data.iter().filter(|(key, _)| key == KEY);
        let Some((_, json)) = records.next() else {
            return Self::default();
        };
        let mut store = FavoriteStore::new();
        if records.next().is_some()
            || store.import_json(json).is_err()
            || store.entries().iter().any(|e| !valid_id(&e.id))
        {
            return Self::default();
        }
        doc.data.retain(|(key, _)| key != KEY);
        let mut placed = BTreeMap::new();
        // Match bitmaps once at load, including grouped pictures. Avoid
        // decoding or copying any pixels, and avoid recursion on file data.
        if !store.is_empty() {
            let mut pending: Vec<_> = doc.all_layers().flat_map(|l| &l.shapes).collect();
            while let Some(shape) = pending.pop() {
                match &shape.kind {
                    ShapeKind::Group { children } => pending.extend(children),
                    ShapeKind::Bitmap { png, .. } => {
                        let id = picture_id(png.as_ref());
                        if store.contains(&id) {
                            placed.insert(id, shape.id);
                            if placed.len() == store.len() {
                                break;
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
        Self {
            store,
            placed,
            bin: Default::default(),
            only_favorites: false,
            history: Default::default(),
        }
    }

    /// Only the local native save path calls this. Preserve every other
    /// document property and avoid copying drawings with no marks.
    pub fn include_in_save(&self, doc: &mut Cow<'_, Document>) -> Result<(), String> {
        if self.store.is_empty() {
            return Ok(());
        }
        if doc.data.iter().any(|(key, _)| key == KEY) {
            return Err(tr("aigen.marks_unavailable"));
        }
        let mut data = doc.data.clone();
        data.push((KEY.to_owned(), self.store.export_json()));
        Command::SetDocumentData { data }
            .apply(doc.to_mut())
            .map_err(|e| e.to_string())
    }
}

impl App {
    pub(crate) fn can_mark_result(&self) -> bool {
        self.has_document()
            && self.saving.as_ref().is_none_or(|job| job.state.0 != self.engine.instance())
            && !self.doc().data.iter().any(|(key, _)| key == KEY)
    }

    /// Ratings are independent from the star. Repeating the selected
    /// number removes the rating without changing the result or its prompt.
    pub(crate) fn mark_result(&mut self, id: &str, edit: Edit) {
        if !self.can_mark_result() || !valid_id(id) {
            self.status = tr("aigen.marks_unavailable");
            return;
        }
        let store = &mut self.ai_result_marks.store;
        let result = match edit {
            Edit::Star => store.toggle_favorite(id).map(|_| ()),
            Edit::Rate(n) if store.rating(id) == Some(n) => store.clear_rating(id),
            Edit::Rate(n) => store.set_rating(id, n),
        };
        match result {
            Ok(()) => self.engine.mark_unsaved(),
            Err(FavoriteError::TooManyEntries) => self.status = tr("aigen.marks_full"),
            Err(_) => self.status = tr("aigen.marks_unavailable"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ai_image::GenImage;

    #[test]
    fn equal_headers_and_sizes_do_not_confuse_the_marks_or_edit_the_results() {
        let first = GenImage { meta: Default::default(), png: vec![7; 30], width: 4, height: 4 };
        let mut second = first.clone();
        second.png[29] = 9;
        let a = picture_id(&first.png);
        let b = picture_id(&second.png);
        assert_ne!(a, b);
        let mut app = App::headless();
        app.ai_image.results = vec![first, second];
        app.ai_image.prompt = "private prompt".into();
        let images = app.ai_image.results.clone();
        let before = app.doc().to_json().unwrap();
        let undo = app.engine.undo_len();
        app.mark_result(&b, Edit::Star);
        app.mark_result(&b, Edit::Rate(5));
        assert_eq!(app.ai_result_marks.store.rating(&b), Some(5));
        assert!(!app.ai_result_marks.store.contains(&a));
        assert_eq!(app.ai_image.results, images);
        assert_eq!(app.ai_image.prompt, "private prompt");
        assert!(app.ai_image.sent.is_empty());
        assert_eq!(app.doc().to_json().unwrap(), before);
        assert_eq!(app.engine.undo_len(), undo);
        assert!(app.engine.is_dirty());
        app.ai_image.results.remove(0);
        assert!(app.ai_result_marks.store.is_favorite(&picture_id(&app.ai_image.results[0].png)));
        app.mark_result(&b, Edit::Rate(5));
        assert_eq!(app.ai_result_marks.store.rating(&b), None);
        assert!(app.ai_result_marks.store.is_favorite(&b));
        app.mark_result(&b, Edit::Star);
        assert!(app.ai_result_marks.store.is_empty());
        let mut copy = Cow::Borrowed(app.doc());
        app.ai_result_marks.include_in_save(&mut copy).unwrap();
        assert!(matches!(copy, Cow::Borrowed(_)));
    }

    #[test]
    fn the_same_image_is_marked_per_drawing_and_shared_between_its_windows() {
        let mut app = App::headless();
        let id = picture_id(b"same");
        let a = app.active_doc;
        app.mark_result(&id, Edit::Star);
        app.ai_result_marks.only_favorites = true;
        app.open_document(Document::default(), None);
        let b = app.active_doc;
        assert!(!app.ai_result_marks.only_favorites);
        assert!(!app.ai_result_marks.store.contains(&id));
        app.mark_result(&id, Edit::Rate(2));
        app.switch_document(a);
        assert!(app.ai_result_marks.only_favorites);
        assert!(app.ai_result_marks.store.is_favorite(&id));
        assert_eq!(app.ai_result_marks.store.rating(&id), None);
        app.switch_document(b);
        assert!(!app.ai_result_marks.store.is_favorite(&id));
        app.new_window();
        assert_eq!(app.ai_result_marks.store.rating(&id), Some(2));
        app.mark_result(&id, Edit::Rate(4));
        app.close_active_document();
        assert_eq!(app.ai_result_marks.store.rating(&id), Some(4));
        app.close_active_document();
        assert_eq!(app.ai_result_marks.store.rating(&id), None);
        assert!(app.ai_result_marks.store.is_favorite(&id));
    }

    #[test]
    fn local_archive_keeps_unplaced_marks_and_leaves_other_document_data_alone() {
        let mut app = App::headless();
        let id = picture_id(b"private picture");
        let other = vec![("plugin".to_owned(), "kept".to_owned())];
        app.run(Command::SetDocumentData { data: other.clone() });
        app.ai_image.prompt = "private prompt".into();
        app.mark_result(&id, Edit::Star);
        app.mark_result(&id, Edit::Rate(3));
        let mut copy = Cow::Borrowed(app.doc());
        app.ai_result_marks.include_in_save(&mut copy).unwrap();
        let json = copy.to_json().unwrap();
        assert!(json.contains(KEY) && json.contains(&id));
        assert!(!json.contains("private prompt") && !json.contains("private picture"));
        // The live document is what the remote writer serializes.
        assert_eq!(app.doc().data, other);
        assert!(!app.doc().to_json().unwrap().contains(&id));
        let mut local = Document::from_json(&json).unwrap();
        let marks = ResultMarks::take_local(&mut local);
        assert_eq!(marks.store, app.ai_result_marks.store);
        assert!(marks.placed.is_empty());
        assert_eq!(local.data, other);
    }

    #[test]
    fn foreign_or_damaged_records_are_never_overwritten() {
        for rows in [
            vec![(KEY.to_owned(), "not JSON".to_owned())],
            vec![(KEY.to_owned(), FavoriteStore::new().export_json()); 2],
        ] {
            let mut doc = Document::default();
            doc.data.clone_from(&rows);
            assert!(ResultMarks::take_local(&mut doc).store.is_empty());
            assert_eq!(doc.data, rows);
            let mut app = App::headless();
            app.open_document(doc, None);
            app.mark_result(&picture_id(b"new"), Edit::Star);
            assert!(app.ai_result_marks.store.is_empty());
            assert_eq!(app.doc().data, rows);
        }
    }
}
