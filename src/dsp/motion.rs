//! 揺れと乱数。曲の位置で決まるので、同じ所は、どこから再生しても同じになる

use super::{FIRST_RATE, MEMORY, Moving, Part, TAIL, within};
use crate::effect::{Context, GRID, MAX_CHANNELS, Setup};
use std::f64::consts::PI;

/// 揺れの進み具合。1 が 1 周で、曲の頭から数え続ける。
///
/// 速さが動いている間は、今の所から続ける。速さが落ち着いたら、曲の位置で決まる所へ、短い間に移る。
/// だから、速さが落ち着いていれば、覚えておくのは 0.2 秒だけでよい。動いている間は、動き始めから
#[derive(Clone, Debug)]
pub(super) struct Turn {
    at: [f64; MAX_CHANNELS],
    goal: [f64; MAX_CHANNELS], // 曲の位置で決まる所
    head: f64,                 // 格子の頭での goal
    step: f64,
    still: f64, // 速さが落ち着いてからの秒数
    moving: Moving,
    mix: [f64; MAX_CHANNELS], // at から goal へ、どこまで移ったか
    mix_step: f64,
    fresh: bool,
}
impl Default for Turn {
    fn default() -> Self {
        Turn { at: [0.0; MAX_CHANNELS], goal: [0.0; MAX_CHANNELS], head: 0.0, step: 0.0, still: 0.0, moving: Moving::default(), mix: [0.0; MAX_CHANNELS], mix_step: 0.0, fresh: true }
    }
}
const SETTLE: f64 = 0.1; // 秒。速さがこれだけ動かなければ、落ち着いたとみなす
const MOVE: f64 = 0.05; // 秒。移るのにかける時間

/// 1 サンプルでの進み具合。移っている間は 2 つある
#[derive(Clone, Copy)]
pub(super) struct Look {
    at: f64,
    goal: f64,
    mix: f64,
}
impl Look {
    /// 移る前の進み具合
    #[inline]
    pub(super) fn now(self) -> f64 {
        self.at
    }
    /// 今の進み具合と、移る先の進み具合
    pub(super) fn places(self) -> (f64, f64) {
        (self.at, self.goal)
    }
    /// 移った分だけ、混ぜる
    #[inline]
    pub(super) fn between(self, now: f64, goal: f64) -> f64 {
        now + (goal - now) * self.mix
    }
    #[inline]
    pub(super) fn of(self, wave: impl Fn(f64) -> f64) -> f64 {
        let now = wave(self.at);
        if self.mix > 0.0 { now + (wave(self.goal) - now) * self.mix } else { now }
    }
}

impl Turn {
    const MEMORY: f64 = 0.2;
    /// 今の所を決めている、いちばん古い時までの秒数
    pub(super) fn memory(&self, rate: f64) -> f64 {
        Self::MEMORY + self.moving.seconds(rate)
    }

    /// 格子の頭で 1 回。`goal` は曲の位置で決まる所、`step` は 1 サンプルで進む分
    pub(super) fn head(&mut self, goal: f64, step: f64, rate: f64) {
        let near = |a: f64, b: f64| (a - b).abs() < 1e-5;
        let grid = GRID as f64;
        if self.fresh || near(self.at[0], goal) {
            (self.fresh, self.still, self.at) = (false, 0.0, [goal; MAX_CHANNELS]);
        } else if near(self.head + self.step * grid, goal) && self.step == step {
            self.still += grid / rate;
            if self.still >= SETTLE + MOVE {
                (self.still, self.at) = (0.0, [goal; MAX_CHANNELS]);
            }
        } else {
            self.still = 0.0;
        }
        self.moving.note(self.at[0] != goal);
        (self.goal, self.head, self.step) = ([goal; MAX_CHANNELS], goal, step);
        let [now, then] = [0.0, grid / rate].map(|on| ((self.still + on - SETTLE) / MOVE).clamp(0.0, 1.0));
        (self.mix, self.mix_step) = ([now; MAX_CHANNELS], (then - now) / grid);
    }
    /// 1 サンプル進める
    #[inline]
    pub(super) fn next(&mut self, c: usize) -> Look {
        let look = Look { at: self.at[c], goal: self.goal[c], mix: self.mix[c] };
        self.at[c] += self.step;
        self.goal[c] += self.step;
        self.mix[c] += self.mix_step;
        look
    }
    /// 今の格子の、頭と終わりでの進み具合
    pub(super) fn ends(&self) -> [Look; 2] {
        [0.0, GRID as f64].map(|on| Look { at: self.at[0] + self.step * on, goal: self.goal[0] + self.step * on, mix: self.mix[0] + self.mix_step * on })
    }
    /// 1 サンプルで進む分
    pub(super) fn step(&self) -> f64 {
        self.step
    }
    /// 1 秒に `hz` 周
    pub(super) fn run(&mut self, cx: &Context, hz: f64, rate: f64) {
        let step = hz / rate;
        self.head(cx.grid() as f64 * GRID as f64 * step, step, rate);
    }
}

/// 揺れの形
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Wave {
    /// なめらかな波
    #[default]
    Sine,
    /// まっすぐ上がって、まっすぐ下がる
    Triangle,
    /// まっすぐ上がって、すぐ戻る
    Rise,
    /// すぐ上がって、まっすぐ下がる
    Fall,
    /// 上と下だけ
    Square,
    /// 1 周ごとに、でたらめな高さへ跳ぶ
    Steps,
    /// でたらめな高さの間を、なめらかに動く
    Drift,
}
impl Wave {
    /// `turn` 周の所の値。−1〜1
    #[inline]
    fn at(self, turn: f64) -> f64 {
        let whole = turn.floor();
        let x = turn - whole;
        let random = |n: f64| unit(scatter(n as i64 as u64 ^ 0x5EED));
        match self {
            Wave::Sine => (x * 2.0 * PI).sin(),
            Wave::Triangle => 1.0 - 4.0 * ((x + 0.75) % 1.0 - 0.5).abs(),
            Wave::Rise => 2.0 * x - 1.0,
            Wave::Fall => 1.0 - 2.0 * x,
            Wave::Square => if x < 0.5 { 1.0 } else { -1.0 },
            Wave::Steps => random(whole),
            Wave::Drift => {
                let (a, b) = (random(whole), random(whole + 1.0));
                a + (b - a) * (x * x * (3.0 - 2.0 * x))
            }
        }
    }
}

/// ゆっくりした揺れ（LFO）。つまみや音を、時間で動かす
#[derive(Clone, Debug)]
pub struct Lfo {
    /// 揺れの形
    pub wave: Wave,
    /// 右を左よりどれだけ先に進めるか。0.25 で 4 分の 1 周
    pub spread: f32,
    turn: Turn,
    rate: f64,
}
impl Default for Lfo {
    fn default() -> Self {
        Lfo { wave: Wave::Sine, spread: 0.0, turn: Turn::default(), rate: FIRST_RATE }
    }
}
impl Lfo {
    /// 形を決めて作る
    pub fn new(wave: Wave) -> Self {
        Lfo { wave, ..Lfo::default() }
    }
    /// 音を始める前に呼ぶ
    pub fn prepare(&mut self, s: &Setup) {
        self.rate = s.rate;
    }
    /// 1 秒に `hz` 周の速さで動かす。`control()` で毎回呼ぶ
    pub fn run(&mut self, cx: &Context, hz: f32) {
        self.turn.run(cx, within(hz, 0.0, 1000.0), self.rate);
    }
    /// `beats` 拍で 1 周の速さで、曲の拍に合わせて動かす。`control()` で毎回呼ぶ。テンポが分からなければ 120 とみなす
    pub fn run_beats(&mut self, cx: &Context, beats: f32) {
        let (t, beats) = (cx.transport(), within(beats, 1.0 / 64.0, 4096.0));
        let step = if t.tempo > 0.0 { t.tempo } else { 120.0 } / 60.0 / self.rate / beats;
        // 拍の端数の、ごく小さな揺れを落とす
        let goal = if t.playing && t.tempo > 0.0 { (t.beat * 1_048_576.0).round() / 1_048_576.0 / beats } else { cx.grid() as f64 * GRID as f64 * step };
        self.turn.head(goal, step, self.rate);
    }
    /// 1 サンプル進める。−1〜1
    #[inline]
    pub fn next(&mut self, c: usize) -> f32 {
        let (wave, ahead) = (self.wave, f64::from(self.spread) * c as f64);
        self.turn.next(c).of(|turn| wave.at(turn + ahead)) as f32
    }
}
impl Part for Lfo {
    fn reset(&mut self) {
        self.turn = Turn::default();
    }
    fn tail(&self) -> f64 {
        0.0
    }
    fn memory(&self) -> f64 {
        self.turn.memory(self.rate)
    }
}

/// 数を、でたらめに見える別の数にする
#[inline]
fn scatter(x: u64) -> u64 {
    let x = x.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    let x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^ (x >> 31)
}
/// −1〜1
#[inline]
fn unit(x: u64) -> f64 {
    (x >> 11) as f64 * (2.0 / (1_u64 << 53) as f64) - 1.0
}

/// 乱数。曲の位置で決まるので、同じ所ではいつも同じ値になる
#[derive(Clone, Debug, Default)]
pub struct Random {
    seed: u64,
    state: [u64; MAX_CHANNELS],
}
impl Random {
    /// `seed` が違えば、別の並びになる
    pub fn new(seed: u32) -> Self {
        Random { seed: scatter(seed.into()), state: [0; MAX_CHANNELS] }
    }
    /// 曲の位置に合わせる。`control()` で毎回呼ぶ
    pub fn follow(&mut self, cx: &Context) {
        let start = scatter(self.seed ^ cx.grid() as u64);
        self.state = [start, scatter(start ^ 1)];
    }
    /// 次の値。−1〜1。左右は別の並び
    #[inline]
    pub fn next(&mut self, c: usize) -> f32 {
        self.state[c] = self.state[c].wrapping_add(0x9E37_79B9_7F4A_7C15);
        unit(scatter(self.state[c])) as f32
    }
}
impl Part for Random {
    fn reset(&mut self) {
        self.state = [0; MAX_CHANNELS];
    }
    fn tail(&self) -> f64 {
        0.0
    }
    fn memory(&self) -> f64 {
        0.0
    }
}

/// 雑音。曲の位置で決まるので、何度書き出しても同じ音になる
#[derive(Clone, Debug, Default)]
pub struct Noise {
    random: Random,
    pull: [f64; STEPS],
    gain: [f64; STEPS],
    z: [[f64; STEPS]; MAX_CHANNELS],
}
const STEPS: usize = 8;
const LOWEST: f64 = 4.0; // Hz
impl Noise {
    /// `seed` が違えば、別の雑音になる
    pub fn new(seed: u32) -> Self {
        Noise { random: Random::new(seed), ..Noise::default() }
    }
    /// 音を始める前に呼ぶ
    pub fn prepare(&mut self, s: &Setup) {
        for (i, (pull, gain)) in self.pull.iter_mut().zip(&mut self.gain).enumerate() {
            let hz = LOWEST * 4.0_f64.powi(i as i32);
            *pull = 1.0 - (-2.0 * PI * hz / s.rate).exp();
            *gain = (s.rate / hz).sqrt() * 0.05; // 高さが 4 倍になるごとに、強さが 4 分の 1 になる並び
        }
    }
    /// 曲の位置に合わせる。`control()` で毎回呼ぶ
    pub fn follow(&mut self, cx: &Context) {
        self.random.follow(cx);
    }
    /// どの高さも同じ強さ（ホワイト）。−1〜1
    #[inline]
    pub fn white(&mut self, c: usize) -> f32 {
        self.random.next(c)
    }
    /// 1 オクターブごとに同じ強さ（ピンク）。耳には、高い音も低い音も同じくらいに聞こえる
    #[inline]
    pub fn pink(&mut self, c: usize) -> f32 {
        let x = f64::from(self.random.next(c));
        let mut sum = 0.0;
        for ((z, pull), gain) in self.z[c].iter_mut().zip(&self.pull).zip(&self.gain) {
            *z += (x - *z) * pull;
            sum += *z * gain;
        }
        sum as f32
    }
}
impl Part for Noise {
    fn reset(&mut self) {
        self.random.reset();
        self.z = [[0.0; STEPS]; MAX_CHANNELS];
    }
    fn tail(&self) -> f64 {
        TAIL / (2.0 * PI * LOWEST)
    }
    fn memory(&self) -> f64 {
        MEMORY / (2.0 * PI * LOWEST)
    }
}
