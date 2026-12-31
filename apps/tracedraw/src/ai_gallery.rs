//! The gallery of the results of AI Generate (#179).
//!
//! The pictures themselves stay in `ai_image.rs`; this module holds the
//! gallery's own state: which picture is compared with the one shown,
//! whether the enlarged window is open, how far it is zoomed in, and
//! the parameters the pictures were made with, so a picture can be
//! made again with the same settings.
//!
//! Nothing here touches the drawing: previewing, comparing, enlarging
//! and throwing a picture away change no document and make no undo
//! step. Making a picture again only fills the panel: nothing is sent
//! and nothing is billed until the user presses Generate.

use std::cell::RefCell;
use std::sync::Arc;

use crate::ai_image::{
    Aspect, GenImage, ImageGenMode, ImageProvider, ImageResolution, Mode, SourceImage, VectorEngine,
};
use crate::app::App;

pub(crate) mod history;

/// The parameters a picture was made with, so it can be made again the
/// same way.
#[derive(Debug, Clone, PartialEq)]
pub struct GenParams {
    /// What the panel was doing.
    pub mode: Mode,
    /// How Create vectors made its curves.
    pub vector_engine: VectorEngine,
    /// The picture service.
    pub provider: ImageProvider,
    /// Whether the service is one of the user's own (an address of the
    /// user's rather than a known service).
    pub custom: bool,
    /// The address of the service, as the user has it.
    pub endpoint: String,
    /// The picture model.
    pub model: String,
    /// The picture's shape.
    pub aspect: Aspect,
    /// The resolution asked for.
    pub resolution: ImageResolution,
    /// How many pictures the order asked for.
    pub count: u8,
    /// How the pictures of one order were sent.
    pub gen_mode: ImageGenMode,
    /// How many pictures went in one round.
    pub per_round: u8,
    /// The style chosen (none when there is none).
    pub style: Option<usize>,
    /// The palette chosen (none when there is none).
    pub palette: Option<usize>,
    /// The words of Create.
    pub prompt: String,
    /// The words of Remix.
    pub remix_prompt: String,
    /// The order's avoidance instructions, including an intentionally empty field.
    pub negative_prompt: String,
    /// The picture the order used as its reference (Remix needs one).
    pub source: Option<SourceImage>,
}

impl Default for GenParams {
    fn default() -> Self {
        GenParams {
            mode: Mode::default(),
            vector_engine: VectorEngine::default(),
            provider: ImageProvider::default(),
            custom: false,
            endpoint: String::new(),
            model: String::new(),
            aspect: Aspect::default(),
            resolution: ImageResolution::default(),
            count: 1,
            gen_mode: ImageGenMode::default(),
            per_round: 1,
            style: None,
            palette: None,
            prompt: String::new(),
            remix_prompt: String::new(),
            negative_prompt: String::new(),
            source: None,
        }
    }
}

/// The gallery of the results.
#[derive(Debug)]
pub struct Gallery {
    /// The parameters the pictures now in the list were made with.
    pub batch: GenParams,
    /// The parameters of the order that is on its way (none when no
    /// order is running).
    order: Option<GenParams>,
    /// Identity of the picture batch seen on the last sync.
    picture_batch: u64,
    /// A mark of each picture in the list, to tell one list of
    /// pictures from another.
    marks: Vec<u64>,
    // Derived pictures share their source's parameters, including any large reference.
    restored: Vec<Option<Arc<GenParams>>>,
    /// Follow the source of a pending upscale through discards, even for identical PNGs.
    pub(crate) upscale_source: Option<usize>,
    /// The picture the one shown is compared with.
    pub compare: Option<usize>,
    /// The enlarged window is open.
    pub enlarged: bool,
    /// How much bigger the enlarged picture is than its window.
    pub zoom: f32,
    /// A note under the pictures, for what just happened: the key of
    /// its words.
    note: Option<&'static str>,
}

impl Default for Gallery {
    fn default() -> Self {
        Gallery {
            batch: GenParams::default(),
            order: None,
            picture_batch: 0,
            marks: Vec::new(),
            restored: Vec::new(),
            upscale_source: None,
            compare: None,
            enlarged: false,
            zoom: 1.0,
            note: None,
        }
    }
}

impl Gallery {
    // Identical PNGs may come from different orders.
    pub(crate) fn params_for(&self, index: usize) -> GenParams {
        self.restored
            .get(index)
            .and_then(Option::as_deref)
            .unwrap_or(&self.batch)
            .clone()
    }

    pub(crate) fn restored(&mut self, image: &GenImage, params: GenParams) {
        self.append(image, Some(Arc::new(params)));
    }

    pub(crate) fn upscaled(&mut self, image: &GenImage, source: usize) {
        let params = self.restored.get(source).cloned().flatten();
        self.append(image, params);
    }

    fn append(&mut self, image: &GenImage, params: Option<Arc<GenParams>>) {
        self.restored.resize(self.marks.len(), None);
        self.restored.push(params);
        self.marks.push(picture_mark(image));
        self.compare = None;
    }

    /// An order starts: its parameters are kept for the pictures that
    /// come, so they can be made again the same way.
    pub fn begin_order(&mut self, params: GenParams) {
        self.order = Some(params);
    }

    /// Keep the gallery with the pictures in the list: the pictures
    /// that are new carry the parameters of the order that asked for
    /// them, and a comparison with a picture that is gone ends.
    pub fn sync(&mut self, app: &App) {
        let busy = app.ai_image.busy();
        let empty = app.ai_image.results.is_empty();
        let marks: Vec<u64> = app.ai_image.results.iter().map(picture_mark).collect();
        if busy && empty && self.order.is_none() {
            // An order is running that the gallery did not see start
            // (it began in a menu): it takes the parameters of the
            // panel as it is now.
            self.order = Some(panel_params(app));
        }
        // A locked seed can reproduce the entire list between syncs.
        // An order rejected before generation starts still owns no pictures.
        let new_batch = self.picture_batch != app.ai_image.picture_batch;
        let changed = marks != self.marks;
        self.picture_batch = app.ai_image.picture_batch;
        if changed || (new_batch && self.order.is_some()) {
            // A/B previews advance the batch without replacing the gallery.
            self.upscale_source = None;
            let was_empty = self.marks.is_empty();
            self.restored.clear();
            self.marks = marks;
            self.compare = None;
            if !empty {
                if let Some(params) = self.order.take() {
                    // An order was waiting: its pictures carry its
                    // parameters.
                    self.batch = params;
                } else if was_empty {
                    // The first pictures of a list that was empty
                    // before, from an order the gallery did not see
                    // start (a menu): they take the parameters of the
                    // panel as it is.
                    self.batch = panel_params(app);
                }
                // Otherwise more pictures of the list that is there:
                // they keep the parameters they were made with.
            }
        }
        if !busy {
            // The order is over: its parameters go, and the next order
            // takes the panel's.
            self.order = None;
        }
        // A step or a discard can move the other picture into the main view.
        let count = app.ai_image.results.len();
        if let Some(c) = self.compare {
            if c >= count || c == self.select(app.ai_image.result_index, count) {
                self.compare = None;
            }
        }
    }

    /// The picture to show: the one asked for, or the last one when it
    /// is gone.
    pub fn select(&self, asked: usize, count: usize) -> usize {
        index_or_last(asked, count).unwrap_or(0)
    }

    /// The picture before or after the one shown, for stepping through
    /// the results.
    pub fn step(&self, shown: usize, delta: i32, count: usize) -> usize {
        let (before, after) = neighbours(shown, count);
        if delta < 0 {
            before.unwrap_or(shown)
        } else {
            after.unwrap_or(shown)
        }
    }

    /// Compare the picture shown with another one: the same picture is
    /// not a comparison.
    pub fn set_compare(&mut self, other: usize, shown: usize, count: usize) -> Option<usize> {
        if other >= count || other == shown {
            self.compare = None;
            return None;
        }
        self.compare = Some(other);
        Some(other)
    }

    /// Another picture is shown now: the comparison with it is no
    /// comparison.
    pub fn shown_changed(&mut self, shown: usize) {
        if self.compare == Some(shown) {
            self.compare = None;
        }
    }

    /// Throw a picture away: the list loses it, the picture shown moves
    /// to one that is still there and the comparison follows.
    pub fn discard(&mut self, thrown: usize, shown: usize, count: usize) -> Option<usize> {
        if thrown >= count {
            return None;
        }
        // The list loses the picture too, so the next look does not
        // take it for a new one.
        if thrown < self.marks.len() {
            self.marks.remove(thrown);
            if thrown < self.restored.len() {
                self.restored.remove(thrown);
            }
        }
        for slot in [&mut self.compare, &mut self.upscale_source] {
            match *slot {
                Some(i) if i == thrown => *slot = None,
                Some(i) if i > thrown => *slot = Some(i - 1),
                _ => {}
            }
        }
        index_after_discard(shown, thrown, count)
    }

    /// How much bigger the enlarged picture is than its window.
    pub fn set_zoom(&mut self, zoom: f32) {
        self.zoom = zoom.clamp(0.25, 4.0);
    }

    /// The note under the pictures, and then no note: it shows once.
    pub fn take_note(&mut self) -> Option<&'static str> {
        self.note.take()
    }

    /// Say what just happened under the pictures.
    pub fn set_note(&mut self, key: &'static str) {
        self.note = Some(key);
    }
}

/// The picture to show: the one asked for, or the last one when it is
/// gone.
pub fn index_or_last(asked: usize, count: usize) -> Option<usize> {
    if count == 0 {
        None
    } else {
        Some(asked.min(count - 1))
    }
}

/// The picture to show after another one is thrown away: the same one
/// when it is still there, the one before it when the last one goes.
pub fn index_after_discard(shown: usize, thrown: usize, count: usize) -> Option<usize> {
    if count <= 1 || thrown >= count {
        return None;
    }
    let left = count - 1;
    let s = if thrown < shown { shown - 1 } else { shown };
    Some(s.min(left - 1))
}

/// The picture before and the one after the one shown.
pub fn neighbours(shown: usize, count: usize) -> (Option<usize>, Option<usize>) {
    let before = shown.checked_sub(1).filter(|i| *i < count);
    let after = if shown + 1 < count {
        Some(shown + 1)
    } else {
        None
    };
    (before, after)
}

/// A mark of one picture: how big it is and how its bytes look. Two
/// pictures with the same mark are the same picture.
pub fn picture_mark(r: &GenImage) -> u64 {
    const P: u64 = 0x100_0000_01b3;
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    h = h.wrapping_mul(P).wrapping_add(r.png.len() as u64);
    h = h.wrapping_mul(P).wrapping_add(r.width as u64);
    h = h.wrapping_mul(P).wrapping_add(r.height as u64);
    for b in r.png.iter().take(16) {
        h = h.wrapping_mul(P).wrapping_add(*b as u64);
    }
    h
}

/// The parameters of the panel as it is now.
pub fn panel_params(app: &App) -> GenParams {
    let prefs = app.ai_image_prefs();
    GenParams {
        mode: app.ai_image.mode,
        vector_engine: app.ai_image.vector_engine,
        provider: prefs.as_ref().map(|p| p.provider).unwrap_or_default(),
        custom: matches!(
            app.settings.ai.image_support(),
            crate::ai::ImageSupport::Custom { .. }
        ),
        endpoint: app.settings.ai.endpoint.clone(),
        model: prefs.as_ref().map(|p| p.model()).unwrap_or_default(),
        aspect: app.ai_image.aspect,
        resolution: app.ai_image.resolution,
        count: app.ai_image.count,
        gen_mode: app.ai_image.gen_mode,
        per_round: app.ai_image.per_round,
        style: app.ai_image.style,
        palette: app.ai_image.palette,
        prompt: app.ai_image.prompt.clone(),
        remix_prompt: app.ai_image.remix_prompt.clone(),
        negative_prompt: app.ai_image.negative_prompt.text.clone(),
        source: app.ai_image.source.clone(),
    }
}

/// Fill the panel with the parameters a picture was made with, so it
/// can be made again the same way. Nothing is sent and nothing is
/// billed: the user presses Generate, and only then does a request go
/// out.
pub fn fill_panel(app: &mut App, params: &GenParams) {
    // A single result carries only its actual source. Keep extra thumbnails
    // if they already agree with it. Full history stores its own list.
    if params.mode == Mode::Create && app.ai_image.references.first() != params.source.as_ref() {
        app.ai_image.references = params.source.iter().cloned().collect();
    }
    restore_settings(app, params);
}

fn restore_settings(app: &mut App, params: &GenParams) {
    // A pending picker belongs to the previous draft, even when restoring
    // another Create order in the same drawing with the same provider.
    app.ai_image.cancel_reference_pick();
    app.ai_image.mode = params.mode;
    app.ai_image.vector_engine = params.vector_engine;
    app.ai_image.prompt = params.prompt.clone();
    app.ai_image.remix_prompt = params.remix_prompt.clone();
    app.ai_image
        .negative_prompt
        .text
        .clone_from(&params.negative_prompt);
    app.ai_image.aspect = params.aspect;
    app.ai_image.resolution = params.resolution;
    app.ai_image.count = params.count;
    app.ai_image.gen_mode = params.gen_mode;
    app.ai_image.per_round = params.per_round;
    app.ai_image.style = params.style;
    app.ai_image.palette = params.palette;
    app.ai_image.source = params.source.clone();
    // A custom address and the built-in OpenAI service use the same
    // image adapter, but they must never share credentials.
    if params.custom {
        if !params.endpoint.trim().is_empty() {
            let prefs = &mut app.settings.ai;
            let before = (prefs.provider, prefs.endpoint());
            prefs.provider = crate::ai::Provider::OpenAiCompatible;
            prefs.endpoint.clone_from(&params.endpoint);
            if before != (prefs.provider, prefs.endpoint()) {
                app.ai_forget_service();
            }
        }
    } else {
        // This checks the actual service, not just the adapter enum.
        app.ai_image_set_provider(params.provider);
    }
    if !params.model.trim().is_empty() {
        app.settings.ai.image_model = params.model.clone();
    }
}

/// Throw a picture away: it leaves the list in memory, and the file it
/// came from, on the disk, is left alone. The picture shown moves to
/// one that is still there. The new index of the picture shown is
/// returned.
pub fn throw_away(app: &mut App, index: usize) -> Option<usize> {
    let count = app.ai_image.results.len();
    if index >= count {
        return None;
    }
    let shown = app.ai_image.result_index;
    let (params, after) = gallery_mut(|g| {
        g.sync(app);
        (g.params_for(index), g.discard(index, shown, count))
    });
    let image = app.ai_image.results.remove(index);
    app.ai_result_marks.bin.push(image, params);
    app.ai_image.result_index = after.unwrap_or(0);
    after
}

thread_local! {
    /// The gallery of this session.
    static GALLERY: RefCell<Gallery> = RefCell::new(Gallery::default());
}

/// Read the gallery of this session.
///
/// The borrow lives inside the call: a `Ref` cannot leave the
/// thread-local's `with` closure, so the work runs there.
pub fn gallery<T>(read: impl FnOnce(&Gallery) -> T) -> T {
    GALLERY.with(|g| read(&g.borrow()))
}

/// Put the gallery back as it was at the start: the tests use it.
#[cfg(test)]
pub fn reset() {
    GALLERY.with(|g| *g.borrow_mut() = Gallery::default());
}

/// Change the gallery of this session.
pub fn gallery_mut<T>(edit: impl FnOnce(&mut Gallery) -> T) -> T {
    GALLERY.with(|g| edit(&mut g.borrow_mut()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn discard_restore_and_limit_are_local_to_the_drawing() {
        use crate::ai_image::MAX_RESULTS;
        use crate::ai_recycle::LIMIT;
        let mut app = App::headless();
        let revision = app.engine.revision();
        for i in 0..=LIMIT {
            app.ai_image.results.push(picture(i as u32));
            throw_away(&mut app, 0);
        }
        assert_eq!(app.ai_result_marks.bin.items.len(), LIMIT);
        assert_eq!(
            app.ai_result_marks.bin.items.back().unwrap().image,
            picture(1)
        );
        assert!(!app.restore_image(LIMIT));
        assert!(app.restore_image(0));
        assert_eq!(app.ai_image.results, vec![picture(LIMIT as u32)]);
        assert_eq!(app.engine.revision(), revision);
        app.ai_image.usage.counts.requests = 3;
        app.ai_image.prompt = "drawing one".into();
        app.new_document();
        assert!(app.ai_result_marks.bin.items.is_empty());
        assert!(app.ai_image.results.is_empty());
        assert!(app.ai_image.prompt.is_empty());
        assert_eq!(app.ai_image.usage.counts.requests, 3);
        app.ai_image.usage.counts.requests += 1;
        app.switch_document(0);
        assert_eq!(app.ai_image.prompt, "drawing one");
        assert_eq!(app.ai_image.results, vec![picture(LIMIT as u32)]);
        app.ai_image.results.resize(MAX_RESULTS, picture(9));
        assert!(!app.restore_image(0));
        assert_eq!(app.ai_result_marks.bin.items.len(), LIMIT - 1);
        assert_eq!(app.ai_image.usage.counts.requests, 4);
        app.close_active_document();
        assert_eq!(app.ai_image.usage.counts.requests, 4);
        assert!(app.ai_result_marks.bin.items.is_empty());
    }
    #[test]
    fn restored_duplicates_keep_their_own_prompts() {
        let mut app = App::headless();
        app.ai_image.prompt = "first".into();
        app.ai_image.results.push(picture(1));
        throw_away(&mut app, 0);
        app.ai_image.prompt = "second".into();
        app.ai_image.results.push(picture(1));
        assert!(app.restore_image(0));
        gallery(|g| {
            assert_eq!(g.params_for(0).prompt, "second");
            assert_eq!(g.params_for(1).prompt, "first");
        });
        throw_away(&mut app, 0);
        assert_eq!(gallery(|g| g.params_for(0).prompt), "first");
    }

    #[test]
    fn upscaled_picture_shares_and_keeps_the_restored_parameters() {
        let mut g = Gallery::default();
        let params = GenParams {
            prompt: "restored".into(),
            ..Default::default()
        };
        g.restored(&picture(1), params);
        g.upscaled(&picture(2), 0);
        assert!(Arc::ptr_eq(
            g.restored[0].as_ref().unwrap(),
            g.restored[1].as_ref().unwrap()
        ));
        assert_eq!(g.discard(0, 1, 2), Some(0));
        assert_eq!(g.params_for(0).prompt, "restored");
    }

    fn picture(size: u32) -> GenImage {
        GenImage {
            meta: Default::default(),
            png: vec![7; size as usize],
            width: size,
            height: size,
        }
    }

    /// The picture shown is the one asked for, and the last one when
    /// the asked one is gone.
    #[test]
    fn the_picture_shown_is_the_asked_one_or_the_last_one() {
        assert_eq!(index_or_last(0, 3), Some(0));
        assert_eq!(index_or_last(2, 3), Some(2));
        assert_eq!(index_or_last(5, 3), Some(2));
        assert_eq!(index_or_last(0, 0), None);
        let g = Gallery::default();
        assert_eq!(g.select(1, 3), 1);
        assert_eq!(g.select(7, 3), 2);
        assert_eq!(g.select(0, 0), 0);
    }

    /// A picture thrown away leaves the list, and the picture shown
    /// moves to one that is still there.
    #[test]
    fn a_thrown_away_picture_leaves_the_list() {
        // The one before the shown one goes: the shown one steps back.
        assert_eq!(index_after_discard(2, 0, 3), Some(1));
        // The shown one itself goes: the one after it takes its place,
        // else the one before it.
        assert_eq!(index_after_discard(1, 1, 3), Some(1));
        assert_eq!(index_after_discard(2, 2, 3), Some(1));
        // A picture after the shown one goes: the shown one stays.
        assert_eq!(index_after_discard(0, 2, 3), Some(0));
        // The last one left goes: no picture is shown.
        assert_eq!(index_after_discard(0, 0, 1), None);
        // An index that is not there: nothing changes.
        assert_eq!(index_after_discard(0, 4, 3), None);
        // The picture leaves the list in memory, and nothing else.
        let mut app = App::headless();
        app.ai_image.results = vec![picture(10), picture(20)];
        app.ai_image.result_index = 1;
        assert_eq!(throw_away(&mut app, 0), Some(0));
        assert_eq!(app.ai_image.results.len(), 1);
        assert_eq!(app.ai_image.result_index, 0);
        // An index that is not there: nothing changes.
        assert_eq!(throw_away(&mut app, 5), None);
        assert_eq!(app.ai_image.results.len(), 1);
        assert_eq!(app.ai_image.result_index, 0);
    }

    /// The neighbours of the picture shown: the one before and the one
    /// after it, and none at the ends.
    #[test]
    fn stepping_walks_through_the_pictures() {
        assert_eq!(neighbours(0, 3), (None, Some(1)));
        assert_eq!(neighbours(1, 3), (Some(0), Some(2)));
        assert_eq!(neighbours(2, 3), (Some(1), None));
        assert_eq!(neighbours(0, 0), (None, None));
        let g = Gallery::default();
        assert_eq!(g.step(0, 1, 3), 1);
        assert_eq!(g.step(2, 1, 3), 2);
        assert_eq!(g.step(2, -1, 3), 1);
        assert_eq!(g.step(0, -1, 3), 0);
    }

    /// A comparison is between two different pictures.
    #[test]
    fn a_comparison_is_between_two_different_pictures() {
        let mut g = Gallery::default();
        assert_eq!(g.set_compare(1, 0, 3), Some(1));
        assert_eq!(g.compare, Some(1));
        // The same picture is no comparison.
        assert_eq!(g.set_compare(1, 1, 3), None);
        assert_eq!(g.compare, None);
        // A picture that is not there is no comparison.
        assert_eq!(g.set_compare(5, 0, 3), None);
        // Another picture is shown: a comparison with it is no
        // comparison.
        g.compare = Some(2);
        g.shown_changed(2);
        assert_eq!(g.compare, None);
    }

    #[test]
    fn stepping_onto_the_compared_picture_ends_the_comparison() {
        let mut app = App::headless();
        app.ai_image.results = vec![picture(10), picture(20), picture(30)];
        let mut g = Gallery::default();
        g.sync(&app);
        assert_eq!(g.set_compare(1, 0, 3), Some(1));
        app.ai_image.result_index = g.step(0, 1, 3);
        g.sync(&app);
        assert_eq!(g.compare, None);

        assert_eq!(g.set_compare(2, 1, 3), Some(2));
        app.ai_image.result_index = g.step(1, -1, 3);
        g.sync(&app);
        assert_eq!(g.compare, Some(2));

        // The panel clamps a stale selection to the last picture.
        app.ai_image.result_index = usize::MAX;
        g.sync(&app);
        assert_eq!(g.compare, None);
    }

    #[test]
    fn discarding_keeps_a_comparison_until_both_sides_show_the_same_picture() {
        let mut app = App::headless();
        app.ai_image.results = vec![picture(10), picture(20), picture(30)];
        app.ai_image.result_index = 1;
        reset();
        gallery_mut(|g| {
            g.sync(&app);
            assert_eq!(g.set_compare(2, 1, 3), Some(2));
        });

        // Removing the first picture shifts both sides together.
        assert_eq!(throw_away(&mut app, 0), Some(0));
        gallery_mut(|g| g.sync(&app));
        assert_eq!(gallery(|g| g.compare), Some(1));

        // Removing the picture shown leaves its comparison in its place.
        assert_eq!(throw_away(&mut app, 0), Some(0));
        gallery_mut(|g| g.sync(&app));
        assert_eq!(gallery(|g| g.compare), None);
        reset();
    }

    /// The pictures of an order carry the parameters they were made
    /// with, and a picture thrown away does not change them.
    #[test]
    fn the_pictures_keep_the_parameters_they_were_made_with() {
        let mut app = App::headless();
        let mut g = Gallery::default();
        let mut panel = GenParams::default();
        panel.prompt = "a fox".into();
        panel.aspect = Aspect::Wide169;
        // The order starts: its parameters are kept for the pictures.
        g.begin_order(panel.clone());
        // The first pictures arrive: they carry the order's parameters.
        app.ai_image.results = vec![picture(10), picture(20)];
        g.sync(&app);
        assert_eq!(g.batch.prompt, "a fox");
        assert_eq!(g.batch.aspect, Aspect::Wide169);
        // The panel changes, but the pictures keep their parameters.
        let mut other = panel.clone();
        other.prompt = "a cat".into();
        app.ai_image.prompt = "a cat".into();
        g.sync(&app);
        assert_eq!(g.batch.prompt, "a fox");
        // A picture is thrown away: the list is shorter, the parameters
        // stay.
        app.ai_image.results = vec![picture(10)];
        g.sync(&app);
        assert_eq!(g.batch.prompt, "a fox");
        // A new order: its pictures carry its parameters.
        g.begin_order(other.clone());
        app.ai_image.results = vec![picture(10), picture(30)];
        g.sync(&app);
        assert_eq!(g.batch.prompt, "a cat");
    }

    #[test]
    fn identical_pictures_use_the_new_orders_prompt_only_after_generation_starts() {
        let mut app = App::headless();
        let mut g = Gallery::default();
        let params = |prompt: &str| GenParams {
            prompt: prompt.into(),
            ..Default::default()
        };
        app.ai_image.picture_batch = 1;
        g.begin_order(params("first"));
        app.ai_image.results = vec![picture(10)];
        g.sync(&app);
        let copy = picture(10);
        g.restored(&copy, params("restored"));
        app.ai_image.results.push(copy);

        // Validation rejected this order. Both original prompts still apply.
        g.begin_order(params("rejected"));
        g.sync(&app);
        assert_eq!(g.params_for(0).prompt, "first");
        assert_eq!(g.params_for(1).prompt, "restored");

        // No empty grid was drawn between orders. Every picture matches.
        g.begin_order(params("second"));
        app.ai_image.picture_batch = 2;
        app.ai_image.results = vec![picture(10), picture(10)];
        g.sync(&app);
        app.ai_image.prompt = "edited".into();
        g.sync(&app);
        assert_eq!(g.params_for(0).prompt, "second");
        assert_eq!(g.params_for(1).prompt, "second");
    }

    /// The pictures of one order that come one after another all carry
    /// the parameters of that order.
    #[test]
    fn the_pictures_of_one_order_carry_its_parameters() {
        let mut app = App::headless();
        let mut g = Gallery::default();
        let mut panel = GenParams::default();
        panel.prompt = "a fox".into();
        g.begin_order(panel);
        // The first picture of the order arrives.
        app.ai_image.results = vec![picture(10)];
        g.sync(&app);
        assert_eq!(g.batch.prompt, "a fox");
        // The second one arrives: the parameters stay.
        app.ai_image.results = vec![picture(10), picture(20)];
        g.sync(&app);
        assert_eq!(g.batch.prompt, "a fox");
    }

    /// An order started elsewhere (a menu) still gives its pictures the
    /// parameters of the panel.
    #[test]
    fn an_order_from_elsewhere_keeps_the_parameters_of_the_panel() {
        let mut app = App::headless();
        app.ai_image.prompt = "from a menu".into();
        let mut g = Gallery::default();
        app.ai_image.results = vec![picture(10)];
        g.sync(&app);
        assert_eq!(g.batch.prompt, "from a menu");
    }

    /// An order that made nothing leaves the pictures as they were, and
    /// the next order takes the parameters of the panel.
    #[test]
    fn an_order_that_made_nothing_changes_nothing() {
        let mut app = App::headless();
        let mut g = Gallery::default();
        let mut panel = GenParams::default();
        panel.prompt = "a fox".into();
        g.begin_order(panel);
        // The order failed and made no picture.
        app.ai_image.results = Vec::new();
        g.sync(&app);
        assert_eq!(g.batch.prompt, "");
        // The next order takes the parameters of the panel.
        app.ai_image.prompt = "a cat".into();
        app.ai_image.results = vec![picture(10)];
        g.sync(&app);
        assert_eq!(g.batch.prompt, "a cat");
    }

    /// A picture thrown away takes its place in the comparison with it.
    #[test]
    fn a_thrown_away_picture_leaves_the_comparison() {
        let mut g = Gallery::default();
        g.compare = Some(2);
        // The picture compared with is the one thrown away: no
        // comparison is left.
        assert_eq!(g.discard(2, 0, 3), Some(0));
        assert_eq!(g.compare, None);
        // A picture before the one compared with goes: the comparison
        // follows, and the picture shown is the same one at its new
        // place.
        g.compare = Some(2);
        assert_eq!(g.discard(0, 1, 3), Some(0));
        assert_eq!(g.compare, Some(1));
    }

    /// The zoom of the enlarged picture stays within reach.
    #[test]
    fn the_zoom_stays_within_reach() {
        let mut g = Gallery::default();
        g.set_zoom(9.0);
        assert_eq!(g.zoom, 4.0);
        g.set_zoom(0.01);
        assert_eq!(g.zoom, 0.25);
        g.set_zoom(2.0);
        assert_eq!(g.zoom, 2.0);
    }

    #[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
    #[test]
    fn reusing_create_settings_rejects_a_late_reference_pick() {
        use crate::files::{test_pick, test_save};
        use std::path::PathBuf;

        let mut app = App::headless();
        let mut params = GenParams::default();
        fill_panel(&mut app, &params);
        test_pick::answer(vec![
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("testdata/progressive-rgb.jpg"),
        ]);
        app.ai_reference_from_file();
        assert!(app.ai_image.picking_references());

        let restored = SourceImage {
            png: include_bytes!("../testdata/palette.png").to_vec(),
            width: 8,
            height: 4,
            shape: None,
        };
        params.source = Some(restored.clone());
        fill_panel(&mut app, &params);
        assert!(!app.ai_image.picking_references());
        test_save::finish(&mut app);
        assert_eq!(app.ai_image.references, [restored]);
        assert_eq!(app.ai_image.source, params.source);
        assert!(app.ai_image.sent.is_empty());
    }

    #[test]
    fn reuse_shows_the_restored_create_reference_and_never_attaches_a_hidden_picture() {
        let mut app = App::headless();
        let picture = |width| SourceImage { width, height: 1, png: vec![], shape: None };
        app.ai_image.references = vec![picture(2), picture(3)];
        let mut params = GenParams {
            mode: Mode::Create,
            source: Some(picture(2)),
            ..Default::default()
        };
        fill_panel(&mut app, &params);
        assert_eq!(app.ai_image.references, [picture(2), picture(3)]);
        params.mode = Mode::Remix;
        params.source = Some(picture(4));
        fill_panel(&mut app, &params);
        assert_eq!(app.ai_image.references, [picture(2), picture(3)]);
        params.mode = Mode::Create;
        fill_panel(&mut app, &params);
        assert_eq!(app.ai_image.references, [picture(4)]);
        assert_eq!(app.ai_image.source, Some(picture(4)));
        params.source = None;
        fill_panel(&mut app, &params);
        assert!(app.ai_image.references.is_empty());
        assert!(app.ai_image.source.is_none());
        assert!(app.ai_image.sent.is_empty());
    }

    /// Making a picture again fills the panel and sends nothing: no
    /// request goes out and nothing is billed until the user presses
    /// Generate.
    #[test]
    fn making_a_picture_again_fills_the_panel_and_sends_nothing() {
        let mut app = App::headless();
        let params = GenParams {
            mode: Mode::Remix,
            provider: ImageProvider::OpenAi,
            model: "gpt-image-1".into(),
            aspect: Aspect::Wide169,
            resolution: ImageResolution::K2,
            count: 2,
            style: Some(1),
            palette: Some(2),
            prompt: "a fox".into(),
            remix_prompt: "make it a cat".into(),
            ..GenParams::default()
        };
        fill_panel(&mut app, &params);
        assert_eq!(app.ai_image.mode, Mode::Remix);
        assert_eq!(app.ai_image.prompt, "a fox");
        assert_eq!(app.ai_image.remix_prompt, "make it a cat");
        assert_eq!(app.ai_image.aspect, Aspect::Wide169);
        assert_eq!(app.ai_image.resolution, ImageResolution::K2);
        assert_eq!(app.ai_image.count, 2);
        assert_eq!(app.ai_image.style, Some(1));
        assert_eq!(app.ai_image.palette, Some(2));
        assert_eq!(app.settings.ai.image_model, "gpt-image-1");
        // The picture service of the panel follows the picture.
        let prefs = app.ai_image_prefs();
        assert!(prefs.is_some(), "the picture service is set up");
        assert_eq!(prefs.map(|p| p.provider), Some(ImageProvider::OpenAi));
        // Nothing was sent: the user presses Generate.
        assert!(app.ai_image.sent.is_empty());
        assert!(!app.ai_image.busy());
    }

    /// An address of the user's stays as it is: only a known service
    /// follows the picture.
    #[test]
    fn an_address_of_the_users_stays_as_it_is() {
        let mut app = App::headless();
        app.settings.ai.provider = crate::ai::Provider::OpenAiCompatible;
        app.settings.ai.endpoint = "http://my-box:9000/v1/chat/completions".into();
        app.settings.ai.image_model = "my-model".into();
        let params = GenParams {
            provider: ImageProvider::Gemini,
            custom: true,
            endpoint: "http://my-box:9000/v1/chat/completions".into(),
            model: "my-model".into(),
            ..GenParams::default()
        };
        fill_panel(&mut app, &params);
        assert_eq!(
            app.settings.ai.endpoint,
            "http://my-box:9000/v1/chat/completions"
        );
        assert_eq!(app.settings.ai.image_model, "my-model");
        // The service of the picture is not forced on the address of
        // the user: the address stays, so the service it names stays.
        let prefs = app.ai_image_prefs();
        assert_eq!(prefs.map(|p| p.provider), Some(ImageProvider::OpenAi));
    }

    #[test]
    fn restoring_a_custom_picture_never_carries_a_key_between_compatible_services() {
        let mut app = App::headless();
        app.settings.ai.provider = crate::ai::Provider::OpenAiCompatible;
        app.settings.ai.endpoint = "https://example.org/v1/chat/completions".into();
        app.settings.ai.image_model = "local-model".into();
        let custom = panel_params(&app);
        assert!(custom.custom);
        app.ai_image_set_provider(ImageProvider::OpenAi);
        let built_in = panel_params(&app);
        assert!(!built_in.custom);
        app.ai.key = "session-example".into();
        app.settings.ai.key = "saved-example".into();
        app.settings.ai.remember_key = true;
        app.ai.models.push("text-from-built-in".into());
        app.ai_image.models.push("image-from-built-in".into());
        app.ai_image.models_scope = app.ai_image_prefs().map(|p| (p.provider, p.endpoint()));
        app.ai_image.models_fallback = true;
        fill_panel(&mut app, &custom);
        assert_eq!(app.settings.ai.endpoint, custom.endpoint);
        assert_eq!(app.settings.ai.image_model, "local-model");
        assert!(app.ai.key.is_empty() && app.settings.ai.key.is_empty());
        assert!(!app.settings.ai.remember_key);
        assert!(app.ai.models.is_empty() && app.ai_image.models.is_empty());
        assert!(app.ai_image.models_scope.is_none() && !app.ai_image.models_fallback);

        // The same target keeps its key. The built-in target must not.
        app.ai.key = "custom-example".into();
        app.settings.ai.remember_key = true;
        fill_panel(&mut app, &custom);
        assert!(app.ai.key == "custom-example" && app.settings.ai.remember_key);
        fill_panel(&mut app, &built_in);
        assert_eq!(
            app.settings.ai.image_support(),
            crate::ai::ImageSupport::OpenAi
        );
        assert!(app.ai.key.is_empty() && !app.settings.ai.remember_key);
        assert!(app.ai.sent.is_empty() && app.ai_image.sent.is_empty());
    }

    /// A known service follows the picture it was made with.
    #[test]
    fn a_known_service_follows_the_picture() {
        let mut app = App::headless();
        app.settings.ai.provider = crate::ai::Provider::OpenAiCompatible;
        app.settings.ai.endpoint = crate::ai::PRESETS[2].2.to_string();
        app.settings.ai.image_model = "gemini-2.5-flash-image".into();
        let params = GenParams {
            provider: ImageProvider::OpenRouter,
            custom: false,
            endpoint: String::new(),
            model: "google/gemini-2.5-flash-image".into(),
            ..GenParams::default()
        };
        fill_panel(&mut app, &params);
        let prefs = app.ai_image_prefs();
        assert_eq!(prefs.map(|p| p.provider), Some(ImageProvider::OpenRouter));
        assert_eq!(app.settings.ai.image_model, "google/gemini-2.5-flash-image");
    }

    #[test]
    fn making_a_picture_again_restores_its_own_negative_prompt_even_when_empty() {
        let mut app = App::headless();
        app.ai_image.mode = Mode::Create;
        app.ai_image.prompt = "paper boats".into();
        let mut gallery = Gallery::default();
        for (size, negative) in [(10, "rain"), (11, "")] {
            app.ai_image.negative_prompt.text = negative.into();
            let expected = app.panel_prompt(Mode::Create);
            gallery.begin_order(panel_params(&app));
            app.ai_image.results = vec![picture(size)];
            app.ai_image.negative_prompt.text = "draft".into();
            app.ai_image.negative_prompt.expanded = true;
            gallery.sync(&app);
            fill_panel(&mut app, &gallery.params_for(0));
            assert_eq!(app.ai_image.negative_prompt.text, negative);
            assert!(app.ai_image.negative_prompt.expanded);
            assert_eq!(app.panel_prompt(Mode::Create), expected);
            assert!(app.ai_image.sent.is_empty());
        }
    }

    /// The parameters of the panel are the ones the panel shows.
    #[test]
    fn the_parameters_of_the_panel_are_the_ones_it_shows() {
        let mut app = App::headless();
        app.ai_image.prompt = "a fox".into();
        app.ai_image.remix_prompt = "a cat".into();
        app.ai_image.aspect = Aspect::Portrait23;
        app.ai_image.resolution = ImageResolution::K1;
        app.ai_image.count = 3;
        app.ai_image.style = Some(1);
        let params = panel_params(&app);
        assert_eq!(params.prompt, "a fox");
        assert_eq!(params.remix_prompt, "a cat");
        assert_eq!(params.aspect, Aspect::Portrait23);
        assert_eq!(params.resolution, ImageResolution::K1);
        assert_eq!(params.count, 3);
        assert_eq!(params.style, Some(1));
    }

    /// Two pictures of the same size and bytes have the same mark, and
    /// two different ones do not.
    #[test]
    fn the_mark_of_a_picture_tells_pictures_apart() {
        assert_eq!(picture_mark(&picture(10)), picture_mark(&picture(10)));
        assert_ne!(picture_mark(&picture(10)), picture_mark(&picture(11)));
    }

    #[test]
    fn throwing_away_a_picture_that_is_not_there_changes_nothing() {
        let mut app = App::headless();
        app.ai_image.results.push(picture(10));
        app.ai_image.result_index = 0;
        assert!(
            throw_away(&mut app, 5).is_none(),
            "there is no such picture"
        );
        assert_eq!(app.ai_image.results.len(), 1, "the picture stays");
        assert_eq!(app.ai_image.result_index, 0, "the picked one stays");
    }
}
