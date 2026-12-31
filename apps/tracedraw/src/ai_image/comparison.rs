//! The Create panel keeps its model choices separate from the last approved
//! pair. Editing a draft never relabels results or changes service settings.
use super::{sizing, App, GenImage, ImageProvider, ImageResolution, ImageSession, Mode, MAX_COUNT};
use crate::ai_features::NegativePrompt;
use crate::ai_gallery::{self, GenParams};
use crate::ai_image_result::ImageSource;
use crate::ai_model_compare::{CompareSession, Side, SideState, MAX_NAME_CHARS};

type Scope = Option<(ImageProvider, String)>;

#[derive(Default)]
pub(crate) struct Comparison {
    enabled: bool,
    scope: Scope,
    pub(crate) a: Choice,
    pub(crate) b: Choice,
    pub(crate) last: Option<Box<Run>>,
}

#[derive(Default)]
pub(crate) struct Choice {
    pub(crate) model: String,
    pub(crate) resolution: ImageResolution,
}

pub(crate) struct Preview {
    pub(crate) image: GenImage,
    pub(crate) texture: Option<egui::TextureHandle>,
    source: ImageSource,
}

pub(crate) struct Group {
    pub(crate) pictures: Vec<Preview>,
    resolution: ImageResolution,
    size: sizing::SizePlan,
}

pub(crate) struct Run {
    pub(crate) session: CompareSession,
    pub(crate) different_sizes: bool,
    pub(crate) mock: bool,
    scope: Scope,
    params: GenParams,
    seed: Option<u64>,
    seed_locked: bool,
    negative: NegativePrompt,
    references: Vec<super::SourceImage>,
    a: Group,
    b: Group,
}

impl Run {
    pub(crate) fn group_mut(&mut self, side: Side) -> &mut Group {
        match side {
            Side::A => &mut self.a,
            Side::B => &mut self.b,
        }
    }

    pub(super) fn size(&self, side: Side) -> &sizing::SizePlan {
        match side {
            Side::A => &self.a.size,
            Side::B => &self.b.size,
        }
    }
}

impl ImageSession {
    pub(crate) fn comparing(&self) -> bool {
        self.mode == Mode::Create && self.compare.enabled
    }

    pub(crate) fn image_groups(&self) -> u8 {
        if self.comparing() { 2 } else { 1 }
    }

    pub(crate) fn toggle_comparison(&mut self) {
        if self.busy() {
            return;
        }
        self.compare.enabled = !self.compare.enabled;
        if let Some(run) = &mut self.compare.last {
            if self.compare.enabled {
                run.session.turn_on();
            } else {
                run.session.turn_off();
            }
        }
    }

    pub(super) fn keep_comparison(&mut self, side: Side, image: GenImage, source: ImageSource) {
        let Some(run) = &mut self.compare.last else { return };
        let n = run.session.side(side).result_count();
        if n >= usize::from(run.params.count.clamp(1, MAX_COUNT)) {
            return;
        }
        if run.session.add_result(side, &format!("{}-{n}", side.id())).is_ok() {
            run.group_mut(side).pictures.push(Preview { image, texture: None, source });
            self.made += 1;
        }
    }
}

impl App {
    fn comparison_scope(&self) -> Scope {
        if self.settings.ai.mock {
            return None;
        }
        self.ai_image_prefs().map(|prefs| (prefs.provider, prefs.endpoint()))
    }

    /// Use the active service only. If it supplies a list, neither stale
    /// selections nor a built-in fallback may override that list.
    pub(crate) fn comparison_models(&self) -> Vec<String> {
        let mut models = if self.settings.ai.mock {
            vec!["mock-a".to_owned(), "mock-b".to_owned()]
        } else if !self.ai_image_listed_models().is_empty() {
            self.ai_image_listed_models().to_vec()
        } else if let Some(prefs) = self.ai_image_prefs().filter(|p| !p.endpoint.is_empty()) {
            vec![prefs.model()]
        } else {
            self.ai_image_model_choices()
        };
        models.retain(|model| valid_name(model));
        models
    }

    // Do not rebuild the model menu on every frame or while polling.
    fn comparison_model_ready(&self, model: &str) -> bool {
        if !valid_name(model) {
            return false;
        }
        if self.settings.ai.mock {
            return matches!(model, "mock-a" | "mock-b");
        }
        let listed = self.ai_image_listed_models();
        if !listed.is_empty() {
            return listed.iter().any(|id| id == model);
        }
        self.ai_image_prefs().is_some_and(|prefs| {
            prefs.model() == model
                || (prefs.endpoint.is_empty() && prefs.provider.preset_models().contains(&model))
        })
    }

    pub(crate) fn sync_comparison(&mut self) {
        let scope = self.comparison_scope();
        if self.ai_image.compare.scope == scope && !self.ai_image.compare.a.model.is_empty() {
            return;
        }
        let models = self.comparison_models();
        let current = self.ai_image_prefs().map(|p| p.model()).unwrap_or_default();
        let a = models.iter().find(|m| **m == current).or_else(|| models.first());
        let b = models.iter().find(|m| Some(*m) != a);
        let compare = &mut self.ai_image.compare;
        compare.scope = scope;
        compare.a.model = a.cloned().unwrap_or_default();
        compare.a.resolution = if self.settings.ai.mock {
            ImageResolution::K1
        } else {
            self.ai_image.resolution
        };
        compare.b.model = b.cloned().unwrap_or_default();
        compare.b.resolution = ImageResolution::K1;
    }

    pub(crate) fn comparison_blocker(&self) -> Option<&'static str> {
        let compare = &self.ai_image.compare;
        if !self.ai_image_ready() || !self.has_document() || compare.scope != self.comparison_scope() {
            return Some("aiui.not_ready");
        }
        if compare.a.model == compare.b.model || compare.b.model.is_empty() {
            return Some("ai.compare.need_two");
        }
        for option in [&compare.a, &compare.b] {
            if !self.comparison_model_ready(&option.model) {
                return Some("ai.compare.need_two");
            }
            if let Some((provider, _)) = &compare.scope {
                if !sizing::supports_tier(*provider, &option.model, option.resolution) {
                    return sizing::plan(*provider, &option.model, self.ai_aspect(), option.resolution).err();
                }
            }
        }
        None
    }

    pub(super) fn prepare_comparison(&mut self) -> Result<(), &'static str> {
        if let Some(key) = self.comparison_blocker() {
            return Err(key);
        }
        let compare = &self.ai_image.compare;
        let build = |choice: &Choice| {
            let size = match &compare.scope {
                Some((provider, _)) => {
                    sizing::plan(*provider, &choice.model, self.ai_aspect(), choice.resolution)?
                }
                None => {
                    let aspect = self.ai_aspect();
                    let (w, h) = aspect.mock_dimensions();
                    sizing::SizePlan {
                        ratio: aspect.ratio(),
                        tier: None,
                        pixels: Some(format!("{w}x{h}")),
                        notice: None,
                    }
                }
            };
            let dimensions = size.pixels.as_deref().or(size.tier).unwrap_or(choice.resolution.value());
            let state = SideState::from_pairs(
                &choice.model,
                &[("aigen.aspect", size.ratio), ("aigen.resolution", dimensions)],
                true,
            ).map_err(|_| "ai.compare.need_two")?;
            Ok::<_, &'static str>((state, Group {
                resolution: choice.resolution,
                size,
                pictures: Vec::new(),
            }))
        };
        let (left, a) = build(&compare.a)?;
        let (right, b) = build(&compare.b)?;
        let session = CompareSession::from_panel(&self.ai_image.prompt, left, right)
            .map_err(|_| "ai.compare.prompt_invalid")?;
        let different_sizes = !session.param_diffs().is_empty();
        self.ai_image.compare.last = Some(Box::new(Run {
            session,
            different_sizes,
            mock: self.settings.ai.mock,
            scope: compare.scope.clone(),
            params: ai_gallery::panel_params(self),
            seed: self.ai_image.seed,
            seed_locked: self.ai_image.seed_locked,
            negative: self.ai_image.negative_prompt.clone(),
            references: self.ai_image.references.clone(),
            a,
            b,
        }));
        Ok(())
    }

    pub(crate) fn can_continue_comparison(&self, side: Side) -> bool {
        let Some(run) = &self.ai_image.compare.last else { return false };
        let state = run.session.side(side);
        self.ai_image.comparing()
            && !self.ai_image.busy()
            && !self.ai_image.picking_references()
            && self.ai_image_ready()
            && self.has_document()
            && run.mock == self.settings.ai.mock
            && run.scope == self.comparison_scope()
            && !state.results().is_empty()
            && self.comparison_model_ready(state.model())
    }

    /// Copy only on an explicit choice. Both groups remain available when
    /// comparison is reopened. No request, placement or provider switch.
    pub(crate) fn continue_comparison(&mut self, side: Side) -> bool {
        if !self.can_continue_comparison(side) {
            return false;
        }
        let Some(run) = &mut self.ai_image.compare.last else { return false };
        run.session.set_ready(side, true);
        if run.session.choose(side).is_err() {
            return false;
        }
        let Ok(selected) = run.session.start_chosen() else { return false };
        let mut params = run.params.clone();
        let group = run.group_mut(side);
        params.resolution = group.resolution;
        let images: Vec<_> = group.pictures.iter().map(|p| p.image.clone()).collect();
        let sources: Vec<_> = group.pictures.iter().map(|p| p.source).collect();
        if !run.mock {
            params.model = selected.model().to_owned();
            self.settings.ai.image_model.clone_from(&params.model);
        }
        self.ai_image.seed = run.seed;
        self.ai_image.seed_locked = run.seed_locked;
        self.ai_image.negative_prompt.clone_from(&run.negative);
        self.ai_image.references.clone_from(&run.references);
        self.ai_image.prompt = selected.prompt().to_owned();
        self.ai_image.aspect = params.aspect;
        self.ai_image.resolution = params.resolution;
        self.ai_image.count = params.count;
        self.ai_image.gen_mode = params.gen_mode;
        self.ai_image.per_round = params.per_round;
        self.ai_image.style = params.style;
        self.ai_image.palette = params.palette;
        self.ai_image.source.clone_from(&params.source);
        self.ai_image.results = images;
        self.ai_image.result_index = 0;
        if !self.ai_image.result_filter.shows_pictures() {
            self.ai_image.result_filter = super::ResultFilter::All;
        }
        self.ai_image.made = self.ai_image.results.len();
        self.ai_image.errors.clear();
        self.ai_image.outcome = None;
        self.ai_image.status = super::ImageStatus::Done(self.ai_image.results.len());
        self.ai_image.toggle_comparison();
        self.ai_candidates.clear();
        let candidate = crate::ai_candidates::current_params(self);
        for (picture, source) in self.ai_image.results.iter().zip(sources) {
            self.ai_candidates.push_made(picture, source, candidate.clone());
        }
        ai_gallery::gallery_mut(|gallery| {
            *gallery = ai_gallery::Gallery::default();
            gallery.begin_order(params);
            gallery.sync(self);
        });
        true
    }
}

fn valid_name(model: &str) -> bool {
    !model.is_empty()
        && model.trim() == model
        && model.chars().nth(MAX_NAME_CHARS).is_none()
        && !model.chars().any(char::is_control)
}
