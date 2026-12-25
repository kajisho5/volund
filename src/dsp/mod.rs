//! 音の部品。製品の構造体の中に置いて、1 サンプルずつ通す。
//!
//! 使い方は、どれも同じ：`prepare()` で `部品.prepare(s)`、`reset()` で `部品.reset()`、`control()` で設定、`process()` で `next()`。
//! 遅延と、音の残る長さと、覚えている長さは、部品が今の設定から自分で答える（[`Part`]）。
//!
//! ```ignore
//! #[derive(Default)]
//! struct Warm {
//!     bend: Bend,
//!     cut: Filter,
//! }
//!
//! impl Effect for Warm {
//!     type Params = Params;
//!     fn prepare(&mut self, _: &Params, s: &Setup) {
//!         self.bend.prepare(s);
//!         self.cut.prepare(s);
//!     }
//!     fn reset(&mut self) {
//!         self.bend.reset();
//!         self.cut.reset();
//!     }
//!     fn control(&mut self, p: &Params, _: &Context) {
//!         self.cut.low_pass(p.tone.now(), 0.7);
//!     }
//!     fn process(&mut self, p: &Params, b: &mut Block) {
//!         for c in 0..b.channels() {
//!             let (x, y) = b.io(c);
//!             for i in 0..x.len() {
//!                 let bent = self.bend.next(c, x[i] * p.drive.gain(i), f32::tanh);
//!                 y[i] = self.cut.next(c, bent);
//!             }
//!         }
//!     }
//!     fn tail(&self, _: &Params) -> f64 {
//!         tail(&[&self.bend, &self.cut])
//!     }
//!     fn memory(&self, _: &Params) -> f64 {
//!         memory(&[&self.bend, &self.cut])
//!     }
//! }
//! ```

mod filter;
mod level;
mod measure;
mod motion;
mod over;
mod room;
mod shape;
mod stereo;
mod time;
mod voice;

use crate::effect::GRID;

pub use filter::{Dc, Filter, Ladder, Pole, Quadrature, Shift, Slope, Split};
pub use level::{Compressor, Follower, Gate, Limiter, Smooth, Transient};
pub use measure::{Fft, Loudness, Together, TruePeak};
pub use motion::{Lfo, Noise, Random, Wave};
pub use over::Oversample;
pub use room::Reverb;
pub use shape::{Bend, Crush, curve};
pub use stereo::{Widen, from_mid_side, pan, to_mid_side, width};
pub use time::{Chorus, Delay, Echo, Phaser, Pitch};
pub use voice::{Envelope, Osc, Voice, Voices};

/// どの部品にもあるもの
pub trait Part {
    /// 音の記憶を消す。このあとの音は、新しく作ったときと 1 ビットも違わない
    fn reset(&mut self);
    /// 遅延のサンプル数
    fn latency(&self) -> usize {
        0
    }
    /// 入力が止まってから 80 dB 下がるまでの秒数。今の設定での値
    fn tail(&self) -> f64;
    /// 今の音に影響する、いちばん古い音までの秒数（120 dB 下がるまで）
    fn memory(&self) -> f64;
}

/// 順に通す部品の、遅延の合計
pub fn latency(parts: &[&dyn Part]) -> usize {
    parts.iter().map(|part| part.latency()).sum()
}
/// 順に通す部品の、音が残る長さの合計（秒）。[`Effect::tail`](crate::Effect::tail) で返す
pub fn tail(parts: &[&dyn Part]) -> f64 {
    parts.iter().map(|part| part.tail()).sum()
}
/// 順に通す部品の、覚えている長さの合計（秒）。[`Effect::memory`](crate::Effect::memory) で返す
pub fn memory(parts: &[&dyn Part]) -> f64 {
    parts.iter().map(|part| part.memory()).sum()
}

const FIRST_RATE: f64 = 48000.0; // prepare() の前
const TAIL: f64 = 9.210_340_371_976_184; // 80 dB。10000 の自然対数
const MEMORY: f64 = 13.815_510_557_964_274; // 120 dB

/// 範囲に入れる。NaN は、いちばん小さい値に
#[inline]
fn within(x: f32, low: f32, high: f32) -> f64 {
    f64::from(if x >= low { x.min(high) } else { low })
}
/// 1 サンプルごとに r 倍（r の n 乗に、n の 1 次式を掛けたものまで）になるものが、`fall` だけ下がるまでの秒数
fn decay(r: f64, fall: f64, rate: f64) -> f64 {
    if r >= 1.0 {
        return f64::INFINITY;
    }
    if r <= 0.0 { 2.0 / rate } else { ((fall + (1.0 + 2.0 * fall).ln()) / -r.ln() + 2.0) / rate }
}
/// 時定数（ミリ秒）で近づくときの、1 サンプルの進み方
fn pull(milliseconds: f64, rate: f64) -> f64 {
    if milliseconds <= 0.0 { 1.0 } else { 1.0 - (-1000.0 / (milliseconds * rate)).exp() }
}

/// 着くまで曲がらない動き（読み口の移り、揺れのつなぎ）が、いつから続いているか。
/// 続いている間は、始まりからの全部が今の音を決めるので、その分だけ `memory()` を伸ばす
#[derive(Clone, Copy, Debug, Default)]
struct Moving {
    grids: u32,
}
impl Moving {
    /// 格子の頭で 1 回
    fn note(&mut self, moving: bool) {
        self.grids = if moving { self.grids.saturating_add(1) } else { 0 };
    }
    fn seconds(self, rate: f64) -> f64 {
        f64::from(self.grids) * GRID as f64 / rate.max(1.0)
    }
}
