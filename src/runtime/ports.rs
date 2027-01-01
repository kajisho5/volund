//! The outputs after the first one and the side-chains after the first one (`[[output]]` and `[[sidechain]]`; docs/spec.md 5.8)

use crate::effect::{GRID, MAX_CHANNELS};
use crate::runtime::samples::{LOUD, bits_of, has_broken};
use std::ptr::{null, null_mut};

/// Besides the main output
pub(crate) const MAX_OUTPUTS: usize = 15;
/// Besides the first side-chain
pub(crate) const MAX_SIDES: usize = 3;

/// Where the host wants the sound of one output. Both null if it is switched off. In mono, the second is null
pub(crate) type Place = [*mut f32; MAX_CHANNELS];

/// Where the host put the sound of one side-chain, and how many channels it has. 0 if nothing is connected
#[derive(Clone, Copy)]
pub(crate) struct Source {
    pub at: [*const f32; MAX_CHANNELS],
    pub channels: usize,
}
impl Source {
    pub(crate) const NOTHING: Self = Source { at: [null(); MAX_CHANNELS], channels: 0 };
}

/// The buses after the main output and the first side-chain, as the engine takes them
pub(crate) struct Further {
    pub outs: [Place; MAX_OUTPUTS],
    pub sides: [Source; MAX_SIDES],
}
impl Further {
    pub(crate) const NOTHING: Self = Further { outs: [[null_mut(); MAX_CHANNELS]; MAX_OUTPUTS], sides: [Source::NOTHING; MAX_SIDES] };

    /// Output number `i` after the main one. If the host gives no place for a channel, or one that is in use already, the output counts as switched off.
    /// `main` is where the main output goes
    pub(crate) fn out(&mut self, i: usize, to: &[*mut f32], channels: usize, main: &[*mut f32], frames: usize) {
        let mut place = [null_mut(); MAX_CHANNELS];
        for c in 0..channels {
            let Some(&at) = to.get(c).filter(|at| !at.is_null()) else { return };
            let mut taken = main.iter().chain(self.outs.as_flattened()).chain(&place).filter(|other| !other.is_null());
            if taken.any(|other| other.addr().abs_diff(at.addr()) < frames * size_of::<f32>()) {
                return;
            }
            place[c] = at;
        }
        self.outs[i] = place;
    }
    pub(crate) fn side(&mut self, i: usize, from: &[*const f32]) {
        let at = std::array::from_fn(|c| from.get(c).copied().unwrap_or(null()));
        self.sides[i] = Source { at, channels: from.len().min(MAX_CHANNELS) };
    }
}

/// What arrived on one side-chain in this cell
pub(crate) type Heard = [[f32; GRID]; MAX_CHANNELS];

/// What the product sees of them in one stretch
#[derive(Clone, Copy)]
pub(crate) struct Ports<'a> {
    outs: &'a [Place],
    at: usize,
    channels: usize,
    frames: usize,
    heard: &'a [Heard],
    connected: u32,
    phase: usize,
}

impl<'a> Ports<'a> {
    /// The stretch is `frames` samples from `at` in the block, and from `phase` in the cell
    ///
    /// # Safety
    /// Pointers in `outs` that are not null can be written over the stretch. None of these places overlaps another one or the main output
    pub(crate) unsafe fn new(outs: &'a [Place], heard: &'a [Heard], connected: u32, channels: usize, [at, phase, frames]: [usize; 3]) -> Self {
        Ports { outs, at, channels, frames, heard, connected, phase }
    }

    /// None if the host has this output switched off
    ///
    /// # Safety
    /// Nothing else borrows the sound of this output
    #[inline]
    pub(crate) unsafe fn out<'b>(&self, port: usize, channel: usize) -> Option<&'b mut [f32]>
    where
        'a: 'b,
    {
        let at = self.outs.get(port)?.get(channel).filter(|at| !at.is_null())?;
        // SAFETY: as promised in new(), and by the caller
        Some(unsafe { std::slice::from_raw_parts_mut(at.add(self.at), self.frames) })
    }
    /// None if nothing is connected
    #[inline]
    pub(crate) fn side(&self, port: usize, channel: usize) -> Option<&'a [f32]> {
        if self.connected >> port & 1 == 0 {
            return None;
        }
        self.heard.get(port)?.get(channel).map(|row| &row[self.phase..self.phase + self.frames])
    }

    /// The channels of one output, for the frame. Empty if it is switched off
    unsafe fn both<'b>(&self, port: usize) -> [&'b mut [f32]; MAX_CHANNELS]
    where
        'a: 'b,
    {
        // SAFETY: two channels are two places. The rest is as the caller promised
        std::array::from_fn(|c| unsafe { self.out(port, c) }.unwrap_or_default())
    }
    /// Shows every output that is switched on, one after another
    ///
    /// # Safety
    /// Nothing else borrows the sound of these outputs
    pub(crate) unsafe fn each(&self, mut visit: impl FnMut(&mut [&mut [f32]])) {
        for port in 0..self.outs.len() {
            // SAFETY: one at a time, and the rest is as the caller promised
            let mut out = unsafe { self.both(port) };
            if !out[0].is_empty() {
                visit(&mut out[..self.channels]);
            }
        }
    }
    /// # Safety
    /// As for [`Ports::each`]
    pub(crate) unsafe fn silence(&self) {
        // SAFETY: as the caller promised
        unsafe { self.each(|out| out.iter_mut().for_each(|x| x.fill(0.0))) };
    }
    /// Is there no broken value in any of them?
    ///
    /// # Safety
    /// As for [`Ports::each`]
    pub(crate) unsafe fn is_fine(&self) -> bool {
        let mut fine = true;
        // SAFETY: as the caller promised
        unsafe { self.each(|out| fine &= out.iter().all(|x| bits_of(x) < LOUD || !has_broken(x))) };
        fine
    }
}
