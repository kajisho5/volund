//! `volund.toml` の `look` に書ける見た目の一覧。製品に入るのは、使ったものだけ

pub use crate::view::dial::{CENTRE, COIL, DOCK, Dial, HAND, LINE, NOTCH, STRING, SWELL, UNCURL, VERNIER};
pub use crate::view::gait::{BOUNCE, CHASE, DENT, DROP, GATHER, GRAINS, Gait, INCHWORM, PLUCK, ROLL, SURGE, SWIM, WAVEFORM};
pub use crate::view::latch::{CHECK, LEVER, Latch, POLARITY, POWER, SLIDE};
use crate::view::{dial, gait, latch};

/// 部品の見た目
#[derive(Clone, Copy, Debug)]
pub enum Look {
    /// 並べた名前の下の線の動き
    Gait(Gait),
    /// 回す・引く部品
    Dial(Dial),
    /// 入り切り
    Latch(Latch),
}

const COUNT: usize = gait::ALL.len() + dial::ALL.len() + latch::ALL.len();

/// `look` に書ける名前の全部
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

/// その名前の見た目
pub fn find(name: &str) -> Option<Look> {
    (0..COUNT).map(nth).find(|one| one.0 == name).map(|one| one.1)
}

impl Look {
    /// この段階のつまみで使えるか。連続する値なら、`steps` は空。名前が横に並びきらないものは、並べる見た目では見せられない
    pub fn suits(&self, steps: &[&str]) -> bool {
        match self {
            Look::Gait(_) => !steps.is_empty() && gait::fits(steps),
            Look::Dial(dial) if dial.steps => steps.len() > 1 && !is_switch(steps),
            Look::Dial(_) => steps.is_empty(),
            Look::Latch(_) => is_switch(steps),
        }
    }
}

/// 段階が Off と On だけなら、切り替えになる
pub fn is_switch(steps: &[&str]) -> bool {
    *steps == ["Off", "On"]
}
