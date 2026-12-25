//! 測った値の見せ方。`volund.toml` の `[[readout]]` に `look = "peak"` のように書いて選ぶ。使ったものだけが、製品に入る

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
use std::fmt;

/// 何を見せられるか
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reads {
    /// 音
    Sound,
    /// 入る音と、出る音
    Change,
    /// 音量を下げた分
    Drop,
    /// 製品が決めた値
    Value,
}

impl Reads {
    /// 土台が音から測るもの。製品は何も渡さない
    pub const fn is_heard(self) -> bool {
        matches!(self, Reads::Sound | Reads::Change)
    }
}

/// 値の単位と、目盛りの端、描く幅
#[derive(Clone, Copy, Debug)]
pub struct Scale {
    pub unit: &'static str,
    pub min: f32,
    pub max: f32,
    /// 左右の空きも入れた幅。横に広いものだけが使う
    pub wide: f32,
}

/// 見せ方 1 つ
#[derive(Clone, Copy)]
pub struct Gauge {
    pub name: &'static str,
    pub reads: Reads,
    /// 描いてある所の、左と右の端
    pub area: (f32, f32),
    /// 作る。音のほかは、左の音の所に、1 格子ごとの値が届く
    pub make: fn(&Scale) -> Box<dyn Piece>,
}

impl fmt::Debug for Gauge {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(self.name)
    }
}

impl Gauge {
    /// 横に広く、空いた列まで広げられるか
    pub fn is_broad(&self) -> bool {
        self.area.1 - self.area.0 > 300.0
    }
    /// 部品を作る。`room` は、描いてある所に使える幅
    pub fn gauge(&self, readout: &ReadoutInfo, room: f32) -> Box<dyn Piece> {
        let (min, max) = match readout.reading {
            Reading::Input | Reading::Output | Reading::Change => (0.0, 0.0),
            Reading::Drop { max, .. } => (0.0, max),
            Reading::Value { min, max, .. } => (min, max),
        };
        (self.make)(&Scale { unit: readout.unit, min, max, wide: room + self.area.0 * 2.0 })
    }
    /// これを見せられるか
    pub fn suits(&self, reading: Reading) -> bool {
        self.reads == match reading {
            Reading::Input | Reading::Output => Reads::Sound,
            Reading::Change => Reads::Change,
            Reading::Drop { .. } => Reads::Drop,
            Reading::Value { .. } => Reads::Value,
        }
    }
}

/// 仕様書の表に載せるもの。それぞれの種類の、初めのものが標準
pub const BASE: &[&Gauge] = &[
    &PEAK, &SWELL, &NEEDLE, &LADDER, &LOUDNESS, &SPECTRUM, &SPECTROGRAM, &HISTORY, &SCOPE, &CORRELATION, &STAGE, &NOTES, // 音
    // グラフ
    &BARS, &MIRROR, &WAVE, &ROLL, &RAIN, &CONTOURS, &RIVERS, &SIDES, &PHASE, &HABITS, &SCORE, &CHORD, &STRINGS, &CORONA, &BLOOM, &MATRIX, &FLOW, &AIR,
    &BEATS, &MOIRE, &SWING, &DRIFT, &MOON,
    // 立体
    &WATERFALL, &TERRAIN, &SPHERE, &TORUS, &BLOCKS, &TUNNEL, &HELIX, &SPIKES, &RIPPLE, &SPEAKER, &RIBBON, &VORTEX, &SHELL, &LATHE, &CAROUSEL, &GROOVE,
    &LATTICE, &STRANDS, &SPRING, &GYRO, &CUBE, &ROOM, &DOME, &ORBIT, &TIE, &FADERS,
    // 水・火・空気
    &MARBLE, &PLUME, &SWARM, &CAUSTICS, &AURORA, &BEAMS, &BEADS, &POOL, &FIRE, &BOLT, &SMOKE, &SAND, &GRASS,
    &GLASS, &ANVIL, &BREATH, &TIDE, &WIRE, &EMBER, // 1 台のための絵
    &OVERLAY, &DIFFERENCE, &TRANSFER, &GHOST, &RESIDUE, // 前と後
    &REDUCTION, // 下げた分
    &TRACE, &LEVEL, // 値
];

/// 全部
pub const ALL: &[&Gauge] = &{
    let mut all = [BASE[0]; BASE.len() + more::GAUGES.len()];
    let mut i = 0;
    while i < all.len() {
        all[i] = if i < BASE.len() { BASE[i] } else { more::GAUGES[i - BASE.len()] };
        i += 1;
    }
    all
};

/// 全部の名前
pub const NAMES: &[&str] = &{
    let mut names = [""; ALL.len()];
    let mut i = 0;
    while i < ALL.len() {
        names[i] = ALL[i].name;
        i += 1;
    }
    names
};

/// 名前から
pub fn find(name: &str) -> Option<&'static Gauge> {
    ALL.iter().find(|gauge| gauge.name == name).copied()
}
