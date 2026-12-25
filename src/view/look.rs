//! The list of the looks that can be written in `look` in `volund.toml`. Only the ones used go into the product

pub use crate::view::dial::{CENTRE, COIL, DOCK, Dial, HAND, LINE, NOTCH, STRING, SWELL, UNCURL, VERNIER};
pub use crate::view::gait::{BOUNCE, CHASE, DENT, DROP, GATHER, GRAINS, Gait, INCHWORM, PLUCK, ROLL, SURGE, SWIM, WAVEFORM};
pub use crate::view::latch::{CHECK, LEVER, Latch, POLARITY, POWER, SLIDE};
use crate::view::{dial, gait, latch};

/// The look of a part
#[derive(Clone, Copy, Debug)]
pub enum Look {
    /// The movement of the line under names side by side
    Gait(Gait),
    /// Parts that are turned or dragged
    Dial(Dial),
    /// On and off
    Latch(Latch),
}

const COUNT: usize = gait::ALL.len() + dial::ALL.len() + latch::ALL.len();

/// All the names that can be written in `look`
pub const NAMES: &[&str] = &{
    let mut names = [""; COUNT];
    let mut i = 0;
    while i < COUNT {
        names[i] = nth(i).0;
        i += 1;
    }
    names
};

const fn nth(i: usize) -> (&'static str, Look) {
    let (gaits, dials) = (gait::ALL.len(), gait::ALL.len() + dial::ALL.len());
    if i < gaits {
        (gait::ALL[i].0, Look::Gait(gait::ALL[i].1))
    } else if i < dials {
        (dial::ALL[i - gaits].0, Look::Dial(dial::ALL[i - gaits].1))
    } else {
        (latch::ALL[i - dials].0, Look::Latch(latch::ALL[i - dials].1))
    }
}

/// The look with that name
pub fn find(name: &str) -> Option<Look> {
    (0..COUNT).map(nth).find(|one| one.0 == name).map(|one| one.1)
}

impl Look {
    /// Does it work for a knob with these steps? `steps` is empty for a continuous value. Names that do not fit side by side cannot use a look that does so
    pub fn suits(&self, steps: &[&str]) -> bool {
        match self {
            Look::Gait(_) => !steps.is_empty() && gait::fits(steps),
            Look::Dial(dial) if dial.steps => steps.len() > 1 && !is_switch(steps),
            Look::Dial(_) => steps.is_empty(),
            Look::Latch(_) => is_switch(steps),
        }
    }
}

/// If the steps are just Off and On, it becomes a switch
pub fn is_switch(steps: &[&str]) -> bool {
    *steps == ["Off", "On"]
}
