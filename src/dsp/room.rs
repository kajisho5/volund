//! 残響

use super::motion::Turn;
use super::time::Head;
use super::{FIRST_RATE, MEMORY, Moving, Part, Pole, TAIL, within};
use crate::effect::{Context, GRID, MAX_CHANNELS, Setup};
use crate::memory::Buffer;
use std::f64::consts::PI;

/// 残響。16 本の遅れを互いに混ぜ合わせて、部屋の響きを作る。返るのは、響きだけ。
///
/// 長さを変えても、響きの大きさはほとんど変わらない。だから、長さと量を別々に決められる
pub struct Reverb {
    rate: f64,
    // 入口
    wait: Buffer<[f32; MAX_CHANNELS]>, // 始まりまでの間
    wait_at: usize,
    wait_head: Head,
    smear: Buffer<[f32; SMEARS]>,
    smear_long: [usize; SMEARS],
    // 部屋
    lines: Buffer<[f32; LINES]>,
    at: usize,
    long: [f32; LINES], // 今の長さと、移る先の長さ（サンプル）
    next: [f32; LINES],
    mix: f32,
    size: f32,
    step: f32,
    sizing: Moving,
    turn: Turn,
    sway: [f32; MOVING],
    sway_step: [f32; MOVING],
    depth: f64,
    // 1 周ごとに減らす量
    seconds: [f64; 3], // 低い・まん中・高い
    goal: Fades,
    now: Fades,
    now_step: Fades,
    then: Fades, // 格子の終わりでの now
    pull: [f32; 2],
    corner: [f64; 2],
    low_z: [f32; LINES],
    high_z: [f32; LINES],
    cut: Pole,
    fresh: bool,
    old: (f32, [f64; 2], [f64; 3]), // 減らす量を、いつの設定から計算したか
}
/// 1 本ごとの倍率。まん中、低い所を足す量、高い所に残す量、出口
type Fades = [[f32; LINES]; 4];
const LINES: usize = 16;
const MOVING: usize = 4; // 長さをゆっくり揺らす遅れの数。初めの 4 本
const SMEARS: usize = 8; // 左右で 4 段ずつ
const SHORTEST: f64 = 0.021; // 秒。size が 1 のとき
const LONGEST: f64 = 0.083;
const MOST: f64 = 2.0; // size の上限
const WAIT: f64 = 0.5; // 秒
const SWAY: f64 = 0.0012; // 秒。揺れの幅の上限
const SMEAR: [f64; SMEARS] = [0.0047, 0.0036, 0.0127, 0.0093, 0.0043, 0.0039, 0.0115, 0.0101];
const HOLD: f32 = 0.62;

impl Default for Reverb {
    fn default() -> Self {
        Reverb {
            rate: FIRST_RATE, wait: Buffer::default(), wait_at: 0, wait_head: Head::at(0.0), smear: Buffer::default(), smear_long: [1; SMEARS],
            lines: Buffer::default(), at: 0, long: [1.0; LINES], next: [1.0; LINES], mix: 0.0, size: 0.0, step: 0.0, sizing: Moving::default(),
            turn: Turn::default(), sway: [0.0; MOVING], sway_step: [0.0; MOVING], depth: 0.0,
            seconds: [1.0; 3], goal: [[0.0; LINES]; 4], now: [[0.0; LINES]; 4], now_step: [[0.0; LINES]; 4], then: [[0.0; LINES]; 4], pull: [0.0; 2], corner: [250.0, 5000.0],
            low_z: [0.0; LINES], high_z: [0.0; LINES], cut: Pole::default(), fresh: true, old: (0.0, [0.0; 2], [0.0; 3]),
        }
    }
}

/// n 以上の、いちばん小さい素数。長さどうしに約数がないと、響きが固まらない
fn prime(n: usize) -> usize {
    let is = |n: usize| n > 1 && (2..).take_while(|k| k * k <= n).all(|k| !n.is_multiple_of(k));
    (n.max(2)..).find(|n| is(*n)).unwrap_or(n)
}
/// 16 個を、互いに全部混ぜる。強さの合計は変わらない（アダマール行列）
#[inline]
fn blend(v: &mut [f32; LINES]) {
    for half in [1, 2, 4, 8] {
        let old = *v;
        for i in 0..LINES {
            v[i] = if i & half == 0 { old[i] + old[i | half] } else { old[i ^ half] - old[i] };
        }
    }
    v.iter_mut().for_each(|v| *v *= 0.25);
}

impl Reverb {
    /// 音を始める前に呼ぶ
    pub fn prepare(&mut self, s: &Setup) {
        let count = |seconds: f64| (seconds * s.rate).ceil() as usize;
        self.rate = s.rate;
        self.wait = s.buffer(count(WAIT) + 2);
        self.smear = s.buffer((count(0.013) + 2).next_power_of_two());
        self.smear_long = SMEAR.map(|seconds| prime(count(seconds)));
        self.lines = s.buffer((count(LONGEST * MOST + SWAY) + 64).next_power_of_two());
        self.step = (1.0 / (0.12 * s.rate)) as f32;
        self.cut.prepare(s);
        self.cut.high_pass(20.0);
        self.size = 0.0;
        self.old.0 = 0.0;
        self.now_step = [[0.0; LINES]; 4];
        self.wait(0.0);
        self.tone(1.0, 250.0, 0.5, 5000.0);
        self.reset();
    }
    /// 始まりまでの間（ミリ秒）。0〜500
    pub fn wait(&mut self, milliseconds: f32) {
        self.wait_head.to((within(milliseconds, 0.0, 500.0) * 0.001 * self.rate).round().min(WAIT * self.rate));
    }
    /// 低い音と高い音の長さ。`low` は、`low_hz` より下の長さがまん中の何倍か。`high` は、`high_hz` より上。0.1〜2
    pub fn tone(&mut self, low: f32, low_hz: f32, high: f32, high_hz: f32) {
        (self.seconds[0], self.seconds[2]) = (within(low, 0.1, 2.0), within(high, 0.1, 2.0));
        self.corner = [within(low_hz, 20.0, 20000.0), within(high_hz, 20.0, 20000.0)];
    }
    /// `control()` で毎回呼ぶ。60 dB 下がるまでの長さ（秒。0.1〜60）、部屋の大きさ（0.2〜2）、揺れ（0〜1。響きの金属っぽさが消える）
    pub fn set(&mut self, cx: &Context, seconds: f32, size: f32, motion: f32) {
        if self.lines.is_empty() {
            return; // prepare() の前
        }
        self.seconds[1] = within(seconds, 0.1, 60.0);
        let size = within(size, 0.2, MOST as f32) as f32;
        self.sizing.note(!self.fresh && (self.mix != 0.0 || size != self.size));
        if self.mix == 0.0 && size != self.size {
            self.size = size;
            self.next = std::array::from_fn(|i| {
                // 並びを散らして、どの本数を取っても、長さが偏らないようにする
                let place = (i * 7 % LINES) as f64 / (LINES - 1) as f64;
                prime((SHORTEST * (LONGEST / SHORTEST).powf(place) * f64::from(size) * self.rate) as usize) as f32
            });
            if self.fresh { self.long = self.next } else { self.mix = f32::MIN_POSITIVE }
        }
        let fresh = std::mem::replace(&mut self.fresh, false);
        self.depth = within(motion, 0.0, 1.0) * 0.5 * SWAY * self.rate;
        self.turn.run(cx, 0.31, self.rate);
        let ends = self.turn.ends();
        for i in 0..MOVING {
            let [from, to] = ends.map(|look| {
                // 1 本ごとに、速さの比を変える。どれも整数の比なので、曲の位置だけで決まる
                let speed = (i + 2) as f64;
                look.of(|turn| (0.5 - 0.5 * ((turn * speed + 0.25 * i as f64) * 2.0 * PI).cos()) * self.depth) as f32
            });
            (self.sway[i], self.sway_step[i]) = (from, (to - from) / GRID as f32);
        }
        self.fade();
        // 倍率は、0.02 秒の時定数で近づける。格子の間は、直線でつなぐ
        let near = (1.0 - (-(GRID as f64) / (0.02 * self.rate)).exp()) as f32;
        self.now = if fresh { self.goal } else { self.then };
        for (kind, goal) in self.goal.iter().enumerate() {
            for (i, goal) in goal.iter().enumerate() {
                let (now, far) = (self.now[kind][i], goal - self.now[kind][i]);
                let then = if far.abs() < 1e-5 { *goal } else { now + far * near };
                (self.then[kind][i], self.now_step[kind][i]) = (then, (then - now) / GRID as f32);
            }
        }
    }
    /// 1 周ごとに減らす量を、長さから決める
    fn fade(&mut self) {
        let now = (self.size, self.corner, self.seconds);
        if now == self.old {
            return;
        }
        self.old = now;
        let [low, even, high] = self.seconds;
        let mut kept = 0.0;
        for i in 0..LINES {
            let seconds = f64::from(self.next[i]) / self.rate;
            let gain = |all: f64| 10.0_f64.powf(-3.0 * seconds / all);
            self.goal[0][i] = gain(even) as f32;
            self.goal[1][i] = (gain(even * low) / gain(even) - 1.0) as f32;
            self.goal[2][i] = (gain(even * high) / gain(even)) as f32;
            kept += gain(even) * gain(even);
        }
        self.pull = self.corner.map(|hz| (1.0 - (-2.0 * PI * (hz / self.rate).min(0.45)).exp()) as f32);
        // 響きの強さの合計が、長さで変わらないように
        self.goal[3] = [0.35 * (1.0 - kept / LINES as f64).max(1e-6).sqrt() as f32; LINES];
    }
    /// 1 サンプル進める
    #[inline]
    pub fn next(&mut self, x: [f32; MAX_CHANNELS]) -> [f32; MAX_CHANNELS] {
        if self.lines.is_empty() {
            return [0.0; MAX_CHANNELS]; // prepare() の前
        }
        let at = self.at.wrapping_add(1);
        self.at = at;
        // 始まりまでの間
        let count = self.wait.len();
        self.wait_at = if self.wait_at + 1 == count { 0 } else { self.wait_at + 1 };
        let (wait, wait_at) = (&mut self.wait, self.wait_at);
        wait[wait_at] = x;
        let wait_step = self.step;
        let mut heads = [self.wait_head; MAX_CHANNELS];
        let mut v: [f32; MAX_CHANNELS] = std::array::from_fn(|c| {
            heads[c].read(wait_step, |back| {
                let back = back as usize;
                wait[if back <= wait_at { wait_at - back } else { wait_at + count - back }][c]
            })
        });
        self.wait_head = heads[0];
        // ぼかす。左右で 4 段ずつの全域通過
        let mask = self.smear.len() - 1;
        let mut put = [0.0; SMEARS];
        for (i, put) in put.iter_mut().enumerate() {
            let v = &mut v[i / 4];
            let old = self.smear[at.wrapping_sub(self.smear_long[i]) & mask][i];
            *put = *v + old * HOLD;
            *v = old - *put * HOLD;
        }
        self.smear[at & mask] = put;
        // 部屋を 1 周してきた音
        let mask = self.lines.len() - 1;
        let lines = &self.lines;
        let read = |i: usize, long: f32| -> f32 {
            let pick = |back: usize| lines[at.wrapping_sub(back) & mask][i];
            if i >= MOVING {
                return pick(long as usize);
            }
            let long = long + self.sway[i];
            let whole = long as usize;
            let t = long - whole as f32;
            let [a, b, d, e] = [pick(whole - 1), pick(whole), pick(whole + 1), pick(whole + 2)];
            (((0.5 * (e - a) + 1.5 * (b - d)) * t + (a - 2.5 * b + 2.0 * d - 0.5 * e)) * t + 0.5 * (d - a)) * t + b
        };
        let mut room: [f32; LINES] = std::array::from_fn(|i| read(i, self.long[i]));
        if self.mix > 0.0 {
            for i in 0..LINES {
                room[i] += (read(i, self.next[i]) - room[i]) * self.mix;
            }
            self.mix += self.step;
            if self.mix >= 1.0 {
                (self.long, self.mix) = (self.next, 0.0);
            }
        }
        let _ = self.turn.next(0); // 使うのは頭と終わりだけ。進めておく
        for (sway, step) in self.sway.iter_mut().zip(self.sway_step) {
            *sway += step;
        }
        let mut out = [0.0_f32; MAX_CHANNELS];
        for i in 0..LINES {
            // 左右で符号の並びを変えると、広がる
            let v = room[i] * self.now[3][i];
            out[0] += if i & 1 == 0 { v } else { -v };
            out[1] += if i & 2 == 0 { v } else { -v };
        }
        // 高さごとに減らす
        let [even, low, high, _] = &self.now;
        for i in 0..LINES {
            self.low_z[i] += (room[i] - self.low_z[i]) * self.pull[0];
            let v = room[i] + self.low_z[i] * low[i];
            self.high_z[i] += (v - self.high_z[i]) * self.pull[1];
            room[i] = (self.high_z[i] + (v - self.high_z[i]) * high[i]) * even[i];
        }
        for (now, step) in self.now.iter_mut().zip(&self.now_step) {
            for i in 0..LINES {
                now[i] += step[i];
            }
        }
        blend(&mut room);
        for i in 0..LINES {
            // 左を偶数の列へ、右を奇数の列へ。符号は、行列の列と重ならない並び
            let sign = if (0b0110_1001_1100_0011 >> i) & 1 == 0 { 1.0 } else { -1.0 };
            room[i] += v[i & 1] * sign;
        }
        self.lines[at & mask] = room;
        [self.cut.next(0, out[0]), self.cut.next(1, out[1])]
    }
    fn long(&self, fall: f64) -> f64 {
        let [low, even, high] = self.seconds;
        let slowest = even * low.max(high).max(1.0);
        let first = self.wait_head.goal() / self.rate + 0.05 + LONGEST * f64::from(self.size.max(0.2));
        first + slowest * fall / (3.0 * std::f64::consts::LN_10) * 1.05
    }
}
impl Part for Reverb {
    fn reset(&mut self) {
        self.wait.fill([0.0; MAX_CHANNELS]);
        self.smear.fill([0.0; SMEARS]);
        self.lines.fill([0.0; LINES]);
        (self.wait_at, self.at, self.low_z, self.high_z) = (0, 0, [0.0; LINES], [0.0; LINES]);
        self.wait_head = Head::at(self.wait_head.goal());
        (self.long, self.mix, self.fresh) = (self.next, 0.0, true);
        (self.turn, self.sizing) = (Turn::default(), Moving::default());
        self.cut.reset();
    }
    fn tail(&self) -> f64 {
        self.long(TAIL) + self.cut.tail().min(0.1)
    }
    fn memory(&self) -> f64 {
        let moving = self.turn.memory(self.rate).max(self.wait_head.memory(self.rate)).max(self.sizing.seconds(self.rate));
        self.long(MEMORY) + self.cut.memory() + moving + 0.4
    }
}
