//! Where the numbers of `[[saved]]` are kept for saving and loading (docs/spec.md 6.6). The product reads its own copy, in Params.
//! The audio thread goes in only if nobody is inside. If somebody is, it tries again in the next block

use crate::glue::SavedInfo;
use crate::runtime::room::{Guest, Room};

pub(crate) struct Vault {
    info: &'static [SavedInfo],
    room: Room<Chest>,
}

pub(crate) struct Chest {
    pub now: Vec<f32>, // all of them in a row, in the order of the info
    pub count: u32,    // goes up by 1 with every change
    pub loaded: bool,  // a loaded state that the audio thread has not taken yet. What the product keeps meanwhile is dropped
    pub chosen: bool,  // the same for the rows of a sound that was chosen
}

/// The numbers before anything is kept
pub(crate) fn defaults(info: &[SavedInfo]) -> Vec<f32> {
    info.iter().flat_map(|one| std::iter::repeat_n(one.default, one.count)).collect()
}

/// Lays the rows that are part of a sound over the others
pub(crate) fn lay(info: &[SavedInfo], to: &mut [f32], all: &[f32]) {
    let rows = info.iter().flat_map(|one| std::iter::repeat_n(one.preset, one.count));
    to.iter_mut().zip(all).zip(rows).filter(|(_, preset)| *preset).for_each(|((to, x), _)| *to = *x);
}

impl Vault {
    /// None for a product without `[[saved]]`
    pub(crate) fn new(info: &'static [SavedInfo]) -> Option<Self> {
        (!info.is_empty()).then(|| Vault { info, room: Room::new(Chest { now: defaults(info), count: 0, loaded: false, chosen: false }) })
    }
    #[cfg(test)]
    pub(crate) fn spots(&self) -> Vec<usize> {
        self.room.spots()
    }
    /// From the audio thread. None if somebody is inside
    pub(crate) fn try_open(&self) -> Option<Guest<'_, Chest>> {
        self.room.try_enter()
    }
    /// From the other threads
    pub(crate) fn open(&self) -> Option<Guest<'_, Chest>> {
        self.room.enter()
    }
    /// All numbers, and how often they have changed. Not from the audio thread
    pub(crate) fn copy(&self) -> (Vec<f32>, u32) {
        self.open().map_or_else(|| (defaults(self.info), 0), |chest| (chest.now.clone(), chest.count))
    }
    /// Puts in only the rows that are part of a sound. Not from the audio thread
    pub(crate) fn fill(&self, all: &[f32]) {
        if let Some(mut chest) = self.open() {
            lay(self.info, &mut chest.now, all);
            (chest.count, chest.chosen) = (chest.count.wrapping_add(1), true);
        }
    }
    /// Puts in what was loaded, or the defaults if there was nothing. Not from the audio thread
    pub(crate) fn load(&self, all: Option<Vec<f32>>) {
        if let Some(mut chest) = self.open() {
            chest.now = all.unwrap_or_else(|| defaults(self.info));
            (chest.count, chest.loaded) = (chest.count.wrapping_add(1), true);
        }
    }
}
