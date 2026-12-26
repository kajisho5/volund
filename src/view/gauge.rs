//! How measured values are shown. Chosen by writing something like `look = "peak"` in a `[[readout]]` of `volund.toml`. Only those used go into the product

pub use crate::view::kit::change::{DIFFERENCE, GHOST, OVERLAY, RESIDUE, TRANSFER};
pub use crate::view::kit::meter::{CORRELATION, HISTORY, LADDER, LEVEL, LOUDNESS, NEEDLE, NOTES, PEAK, REDUCTION, SCOPE, SPECTROGRAM, SPECTRUM, STAGE, SWELL, TRACE};
pub use crate::view::kit::show::{
    BARS, MIRROR, WAVE, ROLL, RAIN, CONTOURS, RIVERS, SIDES, PHASE, HABITS, SCORE, CHORD, STRINGS, CORONA, BLOOM, MATRIX, FLOW, AIR, BEATS, MOIRE, SWING,
    DRIFT, MOON, WATERFALL, TERRAIN, SPHERE, TORUS, BLOCKS, TUNNEL, HELIX, SPIKES, RIPPLE, SPEAKER, RIBBON, VORTEX, SHELL, LATHE, CAROUSEL, GROOVE,
    LATTICE, STRANDS, SPRING, GYRO, CUBE, ROOM, DOME, ORBIT, TIE, FADERS, MARBLE, PLUME, SWARM, CAUSTICS, AURORA, BEAMS, BEADS, POOL, FIRE, BOLT, SMOKE, SAND, GRASS,
    GLASS, ANVIL, BREATH, TIDE, WIRE, EMBER,
};
use crate::glue::{Reading, ReadoutInfo};
use crate::view::kit::more;
pub use crate::view::kit::more::one;
use crate::view::piece::Piece;
use crate::view::sheet::Sheet;
use std::fmt;

/// What it can show
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reads {
    /// Sound
    Sound,
    /// The sound going in and the sound coming out
    Change,
    /// How far the level was turned down
    Drop,
    /// A value set by the product
    Value,
}

impl Reads {
    /// What the base measures from the sound. The product hands over nothing
    pub const fn is_heard(self) -> bool {
        matches!(self, Reads::Sound | Reads::Change)
    }
}

/// The unit of the value, the ends of the scale, and the width to draw in
#[derive(Clone, Copy, Debug)]
pub struct Scale {
    pub unit: &'static str,
    pub min: f32,
    pub max: f32,
    /// The width including the space on the left and right. Only the broad ones use it
    pub wide: f32,
}

/// One way of showing
#[derive(Clone, Copy)]
pub struct Gauge {
    pub name: &'static str,
    pub reads: Reads,
    /// The left and right ends of what is drawn
    pub area: (f32, f32),
    /// Makes it. For anything but sound, one value per grid cell arrives in place of the left sound
    pub make: fn(&Scale) -> Box<dyn Piece>,
}

/// Takes the place of every look in a build without a window
pub static NOTHING: Gauge = Gauge { name: "", reads: Reads::Sound, area: (0.0, 0.0), make: |_| Box::new(Nothing) };
struct Nothing;
impl Piece for Nothing {
    fn size(&self) -> (f32, f32) {
        (0.0, 0.0)
    }
    fn draw(&self, _: &mut Sheet) {}
}

impl fmt::Debug for Gauge {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(self.name)
    }
}

impl Gauge {
    /// Is it broad enough to spread into the empty columns?
    pub fn is_broad(&self) -> bool {
        self.area.1 - self.area.0 > 300.0
    }
    /// Makes the part. `room` is the width available for what is drawn
    pub fn gauge(&self, readout: &ReadoutInfo, room: f32) -> Box<dyn Piece> {
        let (min, max) = match readout.reading {
            Reading::Input | Reading::Output | Reading::Change => (0.0, 0.0),
            Reading::Drop { max, .. } => (0.0, max),
            Reading::Value { min, max, .. } => (min, max),
        };
        (self.make)(&Scale { unit: readout.unit, min, max, wide: room + self.area.0 * 2.0 })
    }
    /// Can it show this?
    pub fn suits(&self, reading: Reading) -> bool {
        self.reads == match reading {
            Reading::Input | Reading::Output => Reads::Sound,
            Reading::Change => Reads::Change,
            Reading::Drop { .. } => Reads::Drop,
            Reading::Value { .. } => Reads::Value,
        }
    }
}

/// What goes into the tables of the spec. The first of each kind is the standard one
pub const BASE: &[&Gauge] = &[
    &PEAK, &SWELL, &NEEDLE, &LADDER, &LOUDNESS, &SPECTRUM, &SPECTROGRAM, &HISTORY, &SCOPE, &CORRELATION, &STAGE, &NOTES, // sound
    // Graphs
    &BARS, &MIRROR, &WAVE, &ROLL, &RAIN, &CONTOURS, &RIVERS, &SIDES, &PHASE, &HABITS, &SCORE, &CHORD, &STRINGS, &CORONA, &BLOOM, &MATRIX, &FLOW, &AIR,
    &BEATS, &MOIRE, &SWING, &DRIFT, &MOON,
    // Solids
    &WATERFALL, &TERRAIN, &SPHERE, &TORUS, &BLOCKS, &TUNNEL, &HELIX, &SPIKES, &RIPPLE, &SPEAKER, &RIBBON, &VORTEX, &SHELL, &LATHE, &CAROUSEL, &GROOVE,
    &LATTICE, &STRANDS, &SPRING, &GYRO, &CUBE, &ROOM, &DOME, &ORBIT, &TIE, &FADERS,
    // Water, fire and air
    &MARBLE, &PLUME, &SWARM, &CAUSTICS, &AURORA, &BEAMS, &BEADS, &POOL, &FIRE, &BOLT, &SMOKE, &SAND, &GRASS,
    &GLASS, &ANVIL, &BREATH, &TIDE, &WIRE, &EMBER, // pictures made for one synth
    &OVERLAY, &DIFFERENCE, &TRANSFER, &GHOST, &RESIDUE, // before and after
    &REDUCTION, // how far it was turned down
    &TRACE, &LEVEL, // value
];

/// All of them
pub const ALL: &[&Gauge] = &{
    let mut all = [BASE[0]; BASE.len() + more::GAUGES.len()];
    let mut i = 0;
    while i < all.len() {
        all[i] = if i < BASE.len() { BASE[i] } else { more::GAUGES[i - BASE.len()] };
        i += 1;
    }
    all
};

/// All the names
pub const NAMES: &[&str] = &{
    let mut names = [""; ALL.len()];
    let mut i = 0;
    while i < ALL.len() {
        names[i] = ALL[i].name;
        i += 1;
    }
    names
};

/// From the name
pub fn find(name: &str) -> Option<&'static Gauge> {
    ALL.iter().find(|gauge| gauge.name == name).copied()
}
