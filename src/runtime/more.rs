//! The outputs and inputs beyond the main ones, `[[output]]` and `[[input]]` (docs/spec.md 5.8).
//! Only in products that have them

use crate::effect::{GRID, MAX_CHANNELS};
use std::ops::Range;
use std::ptr::{null, null_mut};

/// How many of each a product can have
pub(crate) const MOST: usize = 15;

// ---- the table of the design ----
//
// The code looks it up, and the figure in the design document (docs/design.md 7.10) is drawn from it.
// Nothing is put together with `_`, so a new case does not compile until every cell is decided

/// What the host does with one of the other outputs
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Reach {
    /// It takes the sound
    Used,
    /// It switched the output off, or gave no place to write to
    Unused,
}

/// What the product is doing
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Now {
    Sounding,
    Bypassed,
    /// It rests, or it gave a broken value
    Silent,
}

/// Where the sound for that output goes
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Goes {
    /// To the output itself
    Out,
    /// Into the main output, so that it is heard
    Main,
    /// There is none. The output is silent
    Nowhere,
}

pub(crate) const fn next(reach: Reach, now: Now) -> Goes {
    match (now, reach) {
        (Now::Sounding, Reach::Used) => Goes::Out,
        (Now::Sounding, Reach::Unused) => Goes::Main,
        (Now::Bypassed | Now::Silent, Reach::Used | Reach::Unused) => Goes::Nowhere,
    }
}

// ---- the places of the host ----

/// The places of one block, handed over by the host. Null where there is none.
/// With one channel where the product has two, or the other way round, the engine puts them together
#[derive(Clone, Copy)]
pub(crate) struct Places {
    pub inputs: [[*const f32; MAX_CHANNELS]; MOST],
    pub outputs: [[*mut f32; MAX_CHANNELS]; MOST],
    pub used: u32, // which of the outputs the host takes the sound of. One bit each. The others are filled with silence, if they have a place
}

impl Places {
    pub(crate) const NONE: Self = Places { inputs: [[null(); MAX_CHANNELS]; MOST], outputs: [[null_mut(); MAX_CHANNELS]; MOST], used: 0 };

    /// The host takes the sound of this output, and it is to be written there
    pub(crate) fn take(&mut self, output: usize, to: [*mut f32; MAX_CHANNELS]) {
        self.outputs[output] = to;
        self.used |= u32::from(!to[0].is_null()) << output;
    }
    pub(crate) fn reach(&self, output: usize) -> Reach {
        if self.used >> output & 1 != 0 { Reach::Used } else { Reach::Unused }
    }
}

// ---- the places of the product ----

/// One cell of sound, left and right
pub(crate) type Pair = [[f32; GRID]; MAX_CHANNELS];

/// The sound of one cell for each of them. The product reads and writes here, and the engine carries it
pub(crate) struct More {
    pub inputs: Box<[Pair]>,
    pub outputs: Box<[Pair]>,
    pub on: u32, // which of the inputs are connected. One bit each
}

/// What a `Block` lends to the product
pub(crate) struct Lent<'a> {
    pub inputs: &'a [Pair],
    pub on: u32,
    pub outputs: &'a mut [Pair],
}

impl More {
    /// None for a product that has neither
    pub(crate) fn new(inputs: usize, outputs: usize) -> Option<Box<Self>> {
        let pairs = |count| vec![[[0.0; GRID]; MAX_CHANNELS]; count].into_boxed_slice();
        (inputs + outputs > 0).then(|| Box::new(More { inputs: pairs(inputs), outputs: pairs(outputs), on: 0 }))
    }
    /// The product writes only to the outputs that sound, so all of them begin silent
    pub(crate) fn lend(&mut self, range: Range<usize>) -> Lent<'_> {
        self.outputs.iter_mut().flatten().for_each(|row| row[range.clone()].fill(0.0));
        Lent { inputs: &self.inputs, on: self.on, outputs: &mut self.outputs }
    }
    /// The first `frames` samples of the cell went by in silence
    pub(crate) fn hush(&mut self, frames: usize) {
        self.inputs.iter_mut().flatten().for_each(|row| row[..frames].fill(0.0));
    }
}
