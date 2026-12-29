//! Session-only discarded pictures. ResultMarks moves with its drawing and
//! writes only its favourites to the local file.
use crate::ai_gallery::GenParams;
use crate::ai_image::{GenImage, ResultFilter, MAX_RESULTS};
use crate::app::App;
use std::collections::VecDeque;

pub(crate) const LIMIT: usize = 8;
const BYTE_LIMIT: usize = 64 * 1024 * 1024;

pub(crate) struct Removed {
    pub image: GenImage,
    params: GenParams,
}

#[derive(Default)]
pub(crate) struct Bin {
    pub items: VecDeque<Removed>,
    pub confirming: bool,
}

impl Bin {
    pub(crate) fn push(&mut self, image: GenImage, params: GenParams) {
        self.confirming = false;
        self.items.push_front(Removed { image, params });
        // Keep the newest picture even when it has a large remix source.
        while self.items.len() > LIMIT
            || (self.items.len() > 1
                && self.items.iter().fold(0usize, |sum, entry| {
                    sum.saturating_add(entry.image.png.len())
                        .saturating_add(entry.params.source.as_ref().map_or(0, |src| src.png.len()))
                }) > BYTE_LIMIT)
        {
            self.items.pop_back();
        }
    }
}

impl App {
    pub(crate) fn restore_image(&mut self, index: usize) -> bool {
        if self.ai_image.busy() || self.ai_image.results.len() >= MAX_RESULTS {
            return false;
        }
        let Some(item) = self.ai_result_marks.bin.items.remove(index) else {
            return false;
        };
        self.ai_result_marks.bin.confirming = false;
        self.ai_image.result_index = self.ai_image.results.len();
        crate::ai_gallery::gallery_mut(|g| {
            g.sync(self);
            g.restored(&item.image, item.params);
        });
        self.ai_image.results.push(item.image);
        self.ai_image.result_filter = ResultFilter::Ok;
        self.ai_result_marks.only_favorites = false;
        true
    }
}
