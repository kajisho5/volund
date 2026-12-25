//! 音を遅らせて作る部品

use super::motion::Turn;
use super::{FIRST_RATE, MEMORY, Moving, Part, Pole, TAIL, within};
use crate::effect::{Context, GRID, MAX_CHANNELS, Setup};
use crate::memory::Buffer;
use std::f64::consts::PI;

/// 音を遅らせる。サンプルの間の長さも、なめらかに読める
#[derive(Default)]
pub struct Delay {
    line: [Buffer<f32>; MAX_CHANNELS],
    at: [usize; MAX_CHANNELS],
    longest: usize,
    rate: f64,
}
impl Delay {
    /// 音を始める前に呼ぶ。`longest` は、いちばん長い遅れ（秒）
    pub fn prepare(&mut self, s: &Setup, longest: f64) {
        self.rate = s.rate;
        self.longest = (longest.clamp(0.0, 600.0) * s.rate).ceil() as usize;
        self.line = std::array::from_fn(|c| if c < s.channels { s.buffer((self.longest + 4).next_power_of_two()) } else { Buffer::default() });
        self.at = [0; MAX_CHANNELS];
    }
    /// 1 サンプル書いて、時間を 1 つ進める
    #[inline]
    pub fn write(&mut self, c: usize, x: f32) {
        let line = &mut self.line[c];
        let at = self.at[c].wrapping_add(1);
        self.at[c] = at;
        let mask = line.len().wrapping_sub(1);
        if let Some(to) = line.get_mut(at & mask) {
            *to = x;
        }
    }
    #[inline]
    fn old(&self, c: usize, samples: usize) -> f32 {
        let line = &self.line[c];
        line.get(self.at[c].wrapping_sub(samples) & line.len().wrapping_sub(1)).copied().unwrap_or(0.0)
    }
    /// `samples` 前に書いた音。0 なら、いちばん新しいもの。小数なら、間を 3 次の曲線でつなぐ
    #[inline]
    pub fn read(&self, c: usize, samples: f64) -> f32 {
        let samples = if samples >= 0.0 { samples.min(self.longest as f64) } else { 0.0 };
        let whole = samples as usize;
        let t = (samples - whole as f64) as f32;
        let (b, d) = (self.old(c, whole), self.old(c, whole + 1));
        if t == 0.0 {
            return b;
        }
        let (a, e) = (self.old(c, whole.saturating_sub(1)), self.old(c, whole + 2));
        // a・b・d・e の順に古くなる。b と d の間を、傾きがつながる 3 次の曲線（エルミート）で
        let (one, two, three) = (0.5 * (d - a), a - 2.5 * b + 2.0 * d - 0.5 * e, 0.5 * (e - a) + 1.5 * (b - d));
        ((three * t + two) * t + one) * t + b
    }
    /// 書いて、`samples` 前の音を読む
    #[inline]
    pub fn next(&mut self, c: usize, x: f32, samples: f64) -> f32 {
        self.write(c, x);
        self.read(c, samples)
    }
}
impl Part for Delay {
    fn reset(&mut self) {
        self.line.iter_mut().for_each(|line| line.fill(0.0));
        self.at = [0; MAX_CHANNELS];
    }
    fn tail(&self) -> f64 {
        self.longest as f64 / self.rate.max(1.0)
    }
    fn memory(&self) -> f64 {
        (self.longest + 4) as f64 / self.rate.max(1.0)
    }
}

/// `seconds` ごとに `back` 倍で繰り返すものが、`fall` だけ下がるまでの秒数
pub(super) fn repeats(seconds: f64, back: f64, fall: f64) -> f64 {
    let back = back.abs();
    if back < 1e-6 { seconds } else if back >= 1.0 { f64::INFINITY } else { seconds * (1.0 + (fall / -back.ln()).ceil()) }
}

/// 長さを変えても、音の高さが揺れずに、短い間に移る読み口
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Head {
    now: f64,
    next: f64,
    mix: f32,
    fresh: bool,
    moving: Moving,
}
impl Head {
    pub(super) const SECONDS: f64 = 0.05;
    /// `samples` の所にある、まだ使っていない読み口。使う前に行き先が変われば、移らずに、すぐそこから始める
    pub(super) const fn at(samples: f64) -> Head {
        Head { now: samples, next: samples, mix: 0.0, fresh: true, moving: Moving { grids: 0 } }
    }
    /// 格子の頭で、行き先を決める。移っている途中なら、着いてから次へ向かう
    pub(super) fn to(&mut self, samples: f64) {
        if self.fresh {
            *self = Head::at(samples);
            return;
        }
        self.moving.note(self.mix != 0.0 || samples != self.now);
        if self.mix == 0.0 && samples != self.now {
            (self.next, self.mix) = (samples, f32::MIN_POSITIVE);
        }
    }
    /// 今の所を決めている、いちばん古い時までの秒数
    pub(super) fn memory(&self, rate: f64) -> f64 {
        Self::SECONDS + self.moving.seconds(rate)
    }
    /// 向かっている所
    pub(super) fn goal(&self) -> f64 {
        if self.mix > 0.0 { self.next } else { self.now }
    }
    #[inline]
    pub(super) fn read(&mut self, step: f32, read: impl Fn(f64) -> f32) -> f32 {
        self.fresh = false;
        let now = read(self.now);
        if self.mix == 0.0 {
            return now;
        }
        self.mix += step;
        if self.mix >= 1.0 {
            (self.now, self.mix) = (self.next, 0.0);
            return read(self.now);
        }
        now + (read(self.next) - now) * self.mix
    }
}

/// こだま。繰り返すたびに、高い音と低い音を少しずつ削れる。返るのは、こだまだけ
pub struct Echo {
    line: Delay,
    head: [Head; MAX_CHANNELS],
    low: Pole,
    high: Pole,
    cuts: [bool; 2], // 低いほうと高いほうを、削るか
    rate: f64,
    seconds: f64,
    back: f32,
    cross: f32,
    step: f32,
}
impl Default for Echo {
    fn default() -> Self {
        Echo {
            line: Delay::default(), head: [Head::at(0.0); MAX_CHANNELS], low: Pole::default(), high: Pole::default(),
            cuts: [false; 2], rate: FIRST_RATE, seconds: 0.25, back: 0.0, cross: 0.0, step: 0.001,
        }
    }
}
impl Echo {
    /// 音を始める前に呼ぶ。`longest` は、いちばん長い間隔（秒）
    pub fn prepare(&mut self, s: &Setup, longest: f64) {
        let both = Setup { channels: MAX_CHANNELS, ..s.clone() };
        self.line.prepare(&both, longest);
        self.low.prepare(s);
        self.high.prepare(s);
        self.rate = s.rate;
        self.step = (1.0 / (Head::SECONDS * s.rate)) as f32;
        self.tone(20.0, 20000.0);
        self.reset();
    }
    /// 間隔（秒）と、戻す量（0〜1）。`cross` は 0 でまっすぐ、1 で左右に跳ね返る
    pub fn set(&mut self, seconds: f32, feedback: f32, cross: f32) {
        self.seconds = within(seconds, 0.001, 600.0).min(self.line.tail()).max(1.0 / self.rate);
        self.back = within(feedback, 0.0, 0.99) as f32;
        self.cross = within(cross, 0.0, 1.0) as f32;
        self.head.iter_mut().for_each(|head| head.to((self.seconds * self.rate).round()));
    }
    /// 繰り返すたびに削る高さ（Hz）。`low` より下と、`high` より上。20 から 20000 までなら、どこも削らない
    pub fn tone(&mut self, low: f32, high: f32) {
        self.cuts = [low > 20.0, high < 20000.0];
        self.low.high_pass(low);
        self.high.low_pass(high);
    }
    /// 1 サンプル進める
    #[inline]
    pub fn next(&mut self, x: [f32; MAX_CHANNELS]) -> [f32; MAX_CHANNELS] {
        let line = &self.line;
        // 書く前に読むので、1 つ少なく
        let wet: [f32; MAX_CHANNELS] = std::array::from_fn(|c| self.head[c].read(self.step, |samples| line.read(c, samples - 1.0)));
        let back: [f32; MAX_CHANNELS] = std::array::from_fn(|c| {
            let v = if self.cuts[0] { self.low.next(c, wet[c]) } else { wet[c] };
            (if self.cuts[1] { self.high.next(c, v) } else { v }) * self.back
        });
        for c in 0..MAX_CHANNELS {
            // 跳ね返るときは、左から入れて、左右を行き来させる
            let straight = x[c] + back[c];
            let bounce = if c == 0 { 0.5 * (x[0] + x[1]) + back[1] } else { back[0] };
            self.line.write(c, straight + (bounce - straight) * self.cross);
        }
        wet
    }
}
impl Part for Echo {
    fn reset(&mut self) {
        self.line.reset();
        self.low.reset();
        self.high.reset();
        self.head = [Head::at((self.seconds * self.rate).round()); MAX_CHANNELS];
    }
    fn tail(&self) -> f64 {
        repeats(self.seconds, self.back.into(), TAIL) + Head::SECONDS + self.low.tail().min(0.1)
    }
    fn memory(&self) -> f64 {
        repeats(self.seconds, self.back.into(), MEMORY) + Head::SECONDS + self.head[0].memory(self.rate) + self.low.memory()
    }
}

/// 音を少し遅らせて揺らし、何人かで鳴らしているように広げる。遅れを短く、戻りを大きくすると、ジェット機のような音（フランジャー）になる。返るのは、揺らした音だけ
#[derive(Default)]
pub struct Chorus {
    line: Delay,
    turn: Turn,
    rate: f64,
    delay: f64,
    depth: f64,
    back: f32,
    voices: usize,
    level: f32,
    now: [[f64; VOICES]; MAX_CHANNELS], // 声ごとの遅れ（サンプル）と、1 サンプルでの動き
    step: [[f64; VOICES]; MAX_CHANNELS],
    last: [f32; MAX_CHANNELS],
}
/// 声の数の上限
const VOICES: usize = 4;
const LONGEST: f64 = 0.1; // 秒
impl Chorus {
    /// 音を始める前に呼ぶ
    pub fn prepare(&mut self, s: &Setup) {
        self.line.prepare(s, LONGEST);
        self.rate = s.rate;
    }
    /// `control()` で毎回呼ぶ。揺れる速さ（Hz）、遅れと揺れる幅（ミリ秒）、戻す量（−1〜1）、声の数（1〜4）
    pub fn set(&mut self, cx: &Context, hz: f32, delay: f32, depth: f32, feedback: f32, voices: usize) {
        self.turn.run(cx, within(hz, 0.0, 100.0), self.rate);
        let most = LONGEST * 1000.0;
        self.delay = within(delay, 0.0, most as f32) * 0.001 * self.rate;
        self.depth = within(depth, 0.0, most as f32) * 0.001 * self.rate;
        self.back = within(feedback, -0.98, 0.98) as f32;
        self.voices = voices.clamp(1, VOICES);
        self.level = (self.voices as f32).sqrt();
        let ends = self.turn.ends();
        for c in 0..MAX_CHANNELS {
            for voice in 0..self.voices {
                // 声ごとに、揺れの場所をずらす。左右も、その間に入れる。格子の間は、直線でつなぐ
                let ahead = (voice as f64 + 0.5 * c as f64) / self.voices as f64;
                let [from, to] = ends.map(|look| 1.0 + self.delay + self.depth * look.of(|turn| 0.5 - 0.5 * ((turn + ahead) * 2.0 * PI).cos()));
                (self.now[c][voice], self.step[c][voice]) = (from, (to - from) / GRID as f64);
            }
        }
    }
    /// 1 サンプル進める
    #[inline]
    pub fn next(&mut self, c: usize, x: f32) -> f32 {
        let _ = self.turn.next(c); // 使うのは頭と終わりだけ。進めておく
        self.line.write(c, x + self.last[c] * self.back);
        let mut sum = 0.0;
        for (now, step) in self.now[c][..self.voices].iter_mut().zip(&self.step[c]) {
            sum += self.line.read(c, *now);
            *now += step;
        }
        let mean = sum / self.voices as f32;
        self.last[c] = mean;
        mean * self.level
    }
    fn long(&self) -> f64 {
        ((self.delay + self.depth + 2.0) / self.rate.max(1.0)).min(2.0 * LONGEST)
    }
}
impl Part for Chorus {
    fn reset(&mut self) {
        self.line.reset();
        (self.turn, self.last) = (Turn::default(), [0.0; MAX_CHANNELS]);
    }
    fn tail(&self) -> f64 {
        repeats(self.long(), self.back.into(), TAIL)
    }
    fn memory(&self) -> f64 {
        repeats(self.long(), self.back.into(), MEMORY) + self.turn.memory(self.rate)
    }
}

/// いくつかの高さの音を打ち消して、その場所をゆっくり動かす。返るのは、波をずらした音だけ。元の音と半分ずつ混ぜると、打ち消しが見える
#[derive(Clone, Debug, Default)]
pub struct Phaser {
    turn: Turn,
    rate: f64,
    stages: usize,
    back: f64,
    slowest: f64,
    a: [f64; MAX_CHANNELS],
    step: [f64; MAX_CHANNELS],
    z: [[f64; STAGES]; MAX_CHANNELS],
    last: [f64; MAX_CHANNELS],
}
const STAGES: usize = 12;
impl Phaser {
    /// 音を始める前に呼ぶ
    pub fn prepare(&mut self, s: &Setup) {
        self.rate = s.rate;
    }
    /// `control()` で毎回呼ぶ。揺れる速さ（Hz）、動く範囲（Hz）、段の数（2〜12。2 つで 1 か所を打ち消す）、戻す量（−1〜1）
    pub fn set(&mut self, cx: &Context, hz: f32, low: f32, high: f32, stages: usize, feedback: f32) {
        self.turn.run(cx, within(hz, 0.0, 100.0), self.rate);
        self.stages = stages.clamp(1, STAGES);
        self.back = within(feedback, -0.95, 0.95);
        let [low, high] = [low, high].map(|hz| within(hz, 20.0, 20000.0).ln());
        let ends = self.turn.ends();
        let place = |hz: f64| {
            let g = (PI * (hz.exp() / self.rate).min(0.49)).tan();
            g / (1.0 + g)
        };
        for c in 0..MAX_CHANNELS {
            let [from, to] = ends.map(|look| {
                let swing = look.of(|turn| 0.5 - 0.5 * ((turn + 0.25 * c as f64) * 2.0 * PI).cos());
                place(low + (high - low) * swing)
            });
            // 格子の間は、直線でつなぐ
            (self.a[c], self.step[c]) = (from, (to - from) / GRID as f64);
        }
        self.slowest = place(low.min(high));
    }
    /// 1 サンプル進める
    #[inline]
    pub fn next(&mut self, c: usize, x: f32) -> f32 {
        let a = self.a[c];
        self.a[c] += self.step[c];
        let _ = self.turn.next(c); // 使うのは頭と終わりだけ。進めておく
        let mut v = f64::from(x) + self.last[c] * self.back;
        for z in &mut self.z[c][..self.stages] {
            let d = (v - *z) * a;
            let low = d + *z;
            *z = low + d;
            v = 2.0 * low - v;
        }
        self.last[c] = v;
        v as f32
    }
    fn long(&self, fall: f64) -> f64 {
        // いちばん低い所での 1 段の減り方。段が重なる分と、戻る分
        let pole = 1.0 - 2.0 * self.slowest;
        let one = super::decay(pole.max(0.0), fall, self.rate.max(1.0));
        let delay = 2.0 * self.stages as f64 * (1.0 / self.slowest.max(1e-6)) / self.rate.max(1.0);
        one * (1.0 + 0.25 * self.stages as f64) + repeats(delay, self.back, fall)
    }
}
impl Part for Phaser {
    fn reset(&mut self) {
        (self.turn, self.z, self.last) = (Turn::default(), [[0.0; STAGES]; MAX_CHANNELS], [0.0; MAX_CHANNELS]);
    }
    fn tail(&self) -> f64 {
        self.long(TAIL)
    }
    fn memory(&self) -> f64 {
        self.long(MEMORY) + self.turn.memory(self.rate)
    }
}

/// 音の高さを変える。長さは変わらない。2 つの読み口を、交代で使う。声や 1 本の楽器に向く。
/// 音は、0〜60 ミリ秒の間で動きながら遅れる。決まった遅延ではないので、`latency()` は 0 と答える
#[derive(Default)]
pub struct Pitch {
    line: Delay,
    turn: Turn,
    rate: f64,
    window: f64,
}
const WINDOW: f64 = 0.06; // 秒
impl Pitch {
    /// 音を始める前に呼ぶ
    pub fn prepare(&mut self, s: &Setup) {
        self.line.prepare(s, WINDOW + 0.001);
        (self.rate, self.window) = (s.rate, WINDOW * s.rate);
    }
    /// 上げる半音の数。マイナスなら下げる。`control()` で毎回呼ぶ
    pub fn set(&mut self, cx: &Context, semitones: f32) {
        let ratio = 2.0_f64.powf(within(semitones, -24.0, 24.0) / 12.0);
        let step = (1.0 - ratio) / self.window.max(1.0);
        self.turn.head(cx.grid() as f64 * GRID as f64 * step, step, self.rate);
    }
    /// 1 サンプル進める
    #[inline]
    pub fn next(&mut self, c: usize, x: f32) -> f32 {
        self.line.write(c, x);
        let (line, window) = (&self.line, self.window);
        self.turn.next(c).of(|turn| {
            let at = turn - turn.floor();
            let other = if at < 0.5 { at + 0.5 } else { at - 0.5 };
            // 読み口が跳ぶときは、音量が 0
            let gain = (at * PI).sin().powi(2);
            f64::from(line.read(c, 1.0 + at * window)) * gain + f64::from(line.read(c, 1.0 + other * window)) * (1.0 - gain)
        }) as f32
    }
}
impl Part for Pitch {
    fn reset(&mut self) {
        self.line.reset();
        self.turn = Turn::default();
    }
    fn tail(&self) -> f64 {
        WINDOW + 0.001
    }
    fn memory(&self) -> f64 {
        WINDOW + self.turn.memory(self.rate)
    }
}
