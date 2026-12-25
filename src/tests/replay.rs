//! 2 回目から計算しない（docs/spec.md 8.3）。
//! いつも計算するものと、覚えた音を返すものに同じことをさせて、音を比べる

use super::*;
use crate::dsp::{Echo, Part};
use crate::runtime::core::make;
use crate::runtime::engine::{Engine, Io, Place};
use crate::runtime::replay::{Plan, Replay, Use, WORTH};
use std::f64::consts::TAU;
use std::sync::LazyLock;
use std::time::Duration;

const RATE: f64 = 48000.0;
static KEEP: PluginInfo = PluginInfo { replay: true, ..info(false) };
static KEEP_SIDE: PluginInfo = PluginInfo { replay: true, ..info(true) };

/// 製品の音が、そのまま出る設定
fn defaults() -> Vec<f64> {
    let zero_db = |p: &ParamInfo| if p.unit == "dB" { p.to_host(0.0) } else { 0.5 };
    let mut values: Vec<_> = INFO.params.iter().map(|p| if p.steps.is_empty() { zero_db(p) } else { 0.0 }).collect();
    values[MIX as usize - 1] = 1.0;
    values
}

// ---- 製品 -------------------------------------------------------------------

thread_local! { static CALLS: Cell<usize> = const { Cell::new(0) }; } // 製品が呼ばれた格子の数（途中で切れたものも 1 と数える）

/// つまみで明るさが変わる残響。EVERY サンプルごとに繰り返す。83 なら、音の記憶は約 30 ms
#[derive(Default)]
struct Room<const EVERY: usize = 83> {
    line: [Buffer<f32>; 2],
    dull: [f32; 2],
    bright: f32,
    back: f32,
    at: usize,
    rate: f64,
}
impl<const EVERY: usize> Effect for Room<EVERY> {
    type Params = Params;
    fn prepare(&mut self, _: &Params, s: &Setup) {
        self.line = [0; 2].map(|_| s.buffer(EVERY));
        self.rate = s.rate;
    }
    fn reset(&mut self) {
        self.line.iter_mut().for_each(|line| line.fill(0.0));
        self.dull = [0.0; 2];
        self.at = 0;
    }
    fn control(&mut self, p: &Params, _: &Context) {
        self.bright = 0.4 + 0.6 * p.level.now();
        self.back = if p.mode == Mode::B { -0.4 } else { 0.4 };
    }
    fn process(&mut self, p: &Params, b: &mut Block) {
        CALLS.set(CALLS.get() + 1);
        for i in 0..b.frames() {
            for c in 0..b.channels() {
                let (x, y) = b.io(c);
                let old = &mut self.line[c][self.at];
                self.dull[c] += self.bright * (*old - self.dull[c]);
                *old = (x[i] * p.gain.gain(i) + self.back * self.dull[c]).tanh();
                y[i] = *old;
            }
            self.at = (self.at + 1) % EVERY;
        }
    }
    fn tail(&self, p: &Params) -> f64 {
        self.memory(p)
    }
    fn memory(&self, _: &Params) -> f64 {
        18.0 * EVERY as f64 / self.rate // 1 回で 8 dB。18 回で 143 dB
    }
}

/// 残響に付け足すもの
trait Twist: Default + Send + 'static {
    const TIMES: usize = 1; // 同じ計算を何回するか
    const LATENCY: usize = 0;
    const MEMORY: Option<f64> = None;
    fn prepare(&mut self, _: &Setup) {}
    fn reset(&mut self) {}
    fn control(&mut self, _: &Params, _: &Context) {}
    /// 残響の音は、もう b.output() に入っている
    fn process(&mut self, _: &Params, _: &mut Block) {}
}
#[derive(Default)]
struct With<T, const EVERY: usize = 83>(Room<EVERY>, T);
impl<T: Twist, const EVERY: usize> Effect for With<T, EVERY> {
    type Params = Params;
    fn prepare(&mut self, p: &Params, s: &Setup) {
        self.0.prepare(p, s);
        self.1.prepare(s);
    }
    fn reset(&mut self) {
        self.0.reset();
        self.1.reset();
    }
    fn control(&mut self, p: &Params, cx: &Context) {
        self.0.control(p, cx);
        self.1.control(p, cx);
    }
    fn process(&mut self, p: &Params, b: &mut Block) {
        (0..T::TIMES).for_each(|_| self.0.process(p, b));
        self.1.process(p, b);
    }
    fn latency(&self, _: &Params) -> usize {
        T::LATENCY
    }
    fn tail(&self, p: &Params) -> f64 {
        self.memory(p)
    }
    fn memory(&self, p: &Params) -> f64 {
        T::MEMORY.unwrap_or_else(|| self.0.memory(p))
    }
}

/// 長さをつまみで変えるディレイ。短くしている間も、古い音を取っておく
#[derive(Default)]
struct Tape {
    line: [Buffer<f32>; 2],
    bright: f32,
    every: usize,
    at: usize,
    rate: f64,
}
impl Tape {
    const LONG: usize = 1000;
}
impl Effect for Tape {
    type Params = Params;
    fn prepare(&mut self, p: &Params, s: &Setup) {
        self.line = [0; 2].map(|_| s.buffer(Self::LONG));
        self.rate = s.rate;
        self.every = if p.mode == Mode::B { 700 } else { 83 };
    }
    fn reset(&mut self) {
        self.line.iter_mut().for_each(|line| line.fill(0.0));
        self.at = 0;
    }
    fn control(&mut self, p: &Params, _: &Context) {
        self.bright = 0.4 + 0.6 * p.level.now();
        self.every = if p.mode == Mode::B { 700 } else { 83 };
    }
    fn process(&mut self, p: &Params, b: &mut Block) {
        CALLS.set(CALLS.get() + 1);
        for i in 0..b.frames() {
            for c in 0..b.channels() {
                let (x, y) = b.io(c);
                self.line[c][self.at] = x[i] * p.gain.gain(i);
                y[i] = self.line[c][self.at] + self.bright * self.line[c][(self.at + Self::LONG - self.every) % Self::LONG];
            }
            self.at = (self.at + 1) % Self::LONG;
        }
    }
    fn tail(&self, p: &Params) -> f64 {
        self.memory(p)
    }
    fn memory(&self, _: &Params) -> f64 {
        self.every as f64 / self.rate
    }
}

/// 700 サンプル遅れて出てくる
#[derive(Default)]
struct Later {
    wait: [Buffer<f32>; 2],
    next: usize,
}
impl Twist for Later {
    const LATENCY: usize = 700;
    fn prepare(&mut self, s: &Setup) {
        self.wait = [0; 2].map(|_| s.buffer(Self::LATENCY));
    }
    fn reset(&mut self) {
        self.wait.iter_mut().for_each(|wait| wait.fill(0.0));
        self.next = 0;
    }
    fn process(&mut self, _: &Params, b: &mut Block) {
        for i in 0..b.frames() {
            for c in 0..b.channels() {
                std::mem::swap(&mut b.output(c)[i], &mut self.wait[c][self.next]);
            }
            self.next = (self.next + 1) % Self::LATENCY;
        }
    }
}

/// サイドチェーンが鳴ると、小さくなる
#[derive(Default)]
struct Ducked {
    key: f32,
}
impl Twist for Ducked {
    fn reset(&mut self) {
        self.key = 0.0;
    }
    fn process(&mut self, _: &Params, b: &mut Block) {
        for i in 0..b.frames() {
            let now = [0, 1].iter().filter_map(|c| b.side(*c)).map(|side| side[i].abs()).sum::<f32>();
            self.key += if now > self.key { 0.2 } else { 0.02 } * (now - self.key);
            for c in 0..b.channels() {
                b.output(c)[i] /= 1.0 + 4.0 * self.key;
            }
        }
    }
}

/// 音の大きさを、格子ごとに変える
fn turn(volume: f32, b: &mut Block) {
    for c in 0..b.channels() {
        b.output(c).iter_mut().for_each(|y| *y *= volume);
    }
}

/// 曲の拍に合わせて揺れる
#[derive(Default)]
struct Swung(f32);
impl Twist for Swung {
    fn control(&mut self, _: &Params, cx: &Context) {
        let t = cx.transport();
        self.0 = if t.playing { 0.6 + 0.4 * (TAU * t.beat).sin() as f32 } else { 1.0 };
    }
    fn process(&mut self, _: &Params, b: &mut Block) {
        turn(self.0, b);
    }
}

/// 曲の速さで音が変わる
#[derive(Default)]
struct Synced(f32);
impl Twist for Synced {
    fn control(&mut self, _: &Params, cx: &Context) {
        self.0 = if cx.transport().tempo > 100.0 { 1.0 } else { 0.5 };
    }
    fn process(&mut self, _: &Params, b: &mut Block) {
        turn(self.0, b);
    }
}

/// 入力と関係なく揺れる
#[derive(Default)]
struct Wobble(f64);
impl Twist for Wobble {
    fn process(&mut self, _: &Params, b: &mut Block) {
        for i in 0..b.frames() {
            self.0 += 0.0002;
            for c in 0..b.channels() {
                b.output(c)[i] *= (1.0 + 0.3 * self.0.sin()) as f32;
            }
        }
    }
}

/// 本当の記憶より短い memory() を答える
#[derive(Default)]
struct Liar;
impl Twist for Liar {
    const MEMORY: Option<f64> = Some(0.0005);
}

/// つまみを自分で動かす
#[derive(Default)]
struct Writer(usize);
impl Twist for Writer {
    fn process(&mut self, p: &Params, b: &mut Block) {
        self.0 += 1;
        if self.0 == 300 {
            b.write(&p.level, 0.25);
        }
    }
}

/// たまに壊れた値を出す
#[derive(Default)]
struct Broken;
impl Twist for Broken {
    fn process(&mut self, _: &Params, b: &mut Block) {
        if b.input(0)[0] > 0.39 {
            b.output(0)[0] = f32::NAN;
        }
    }
}

/// 1 回の計算を 40 回繰り返す、重い製品
#[derive(Default)]
struct Heavy;
impl Twist for Heavy {
    const TIMES: usize = 40;
}

// ---- エンジン ---------------------------------------------------------------

fn always() -> Plan {
    Plan { usage: Use::Always, cost: 0.0, pace: 24, reels: 0, direct: true }
}
fn never() -> Plan {
    Plan { usage: Use::Never, ..Plan::default() }
}

struct Deck {
    engine: Engine,
    calls: usize,
}
impl Deck {
    fn new<E: Effect>(plan: Plan, info: &'static PluginInfo) -> Self {
        let mut engine = Engine::new(info, make::<E>());
        engine.plan(plan);
        engine.prepare(RATE, 2, false, &defaults()).unwrap();
        Deck { engine, calls: 0 }
    }
    fn spared(&self) -> u64 {
        self.engine.replay().map_or(0, Replay::spared)
    }
    fn is_working(&self) -> bool {
        self.engine.replay().is_some_and(Replay::is_working)
    }
    fn run(&mut self, place: &Place, input: [&[f32]; 2], side: Option<[&[f32]; 2]>, mut out: [&mut [f32]; 2]) {
        let frames = input[0].len();
        let (input, side) = (input.map(<[f32]>::as_ptr), side.map(|x| x.map(<[f32]>::as_ptr)));
        let out = out.each_mut().map(|x| x.as_mut_ptr());
        // SAFETY: どれも frames 個あり、この関数が終わるまで動かない
        let io = unsafe { Io::new(&input, side.as_ref().map_or(&[], |x| &x[..]), &out) };
        CALLS.set(0);
        self.engine.place(place);
        self.engine.begin_block(frames);
        let mut at = 0;
        while at < frames {
            at = self.engine.run(&io, at, frames);
            while self.engine.next_write().is_some() {}
        }
        self.calls += CALLS.take();
    }
    /// 曲の頭から、128 ずつ再生する
    fn play(&mut self, tempo: f64, input: &Audio, out: &mut Audio) {
        for at in (0..input.len()).step_by(128) {
            let range = at..input.len().min(at + 128);
            let transport = Transport { playing: true, tempo, beat: at as f64 / 24000.0, ..Transport::default() };
            let part = |c: usize| &input.0[c][range.clone()];
            self.run(&Place { transport, sample: Some(at as i64), has_bar: false }, [part(0), part(1)], None, out.0.each_mut().map(|x| &mut x[range.clone()]));
        }
    }
}

/// 曲。位置から決まる音なので、何度再生しても同じになる。take を変えると、別の演奏になる。どれも 1 秒で 1 周する
fn song(at: i64, frames: usize, take: usize) -> Audio {
    static TAKES: LazyLock<[Audio; 4]> = LazyLock::new(|| {
        [0, 1, 2, 3].map(|take| {
            Audio::make(48000, |c, i| {
                let t = i as f64 / RATE;
                let tone = (TAU * (180 + 40 * c + 25 * take) as f64 * t).sin() * (-(t % 0.25) * 12.0).exp();
                0.4 * tone + 0.05 * (TAU * 3000.0 * t).sin()
            })
        })
    });
    Audio(TAKES[take].0.each_ref().map(|x| (0..frames).map(|i| x[(at as usize + i) % 48000]).collect()))
}

/// 同じことを 2 台にさせて、音を比べる
struct Pair {
    calc: Deck,
    keep: Deck,
    forks: Vec<i64>, // 前に、入力かつまみを変えた場所。次に通るときは、前と同じに進むという見込みが外れることがある
    turned: bool,
    take: Option<usize>,
    key: Option<usize>, // サイドチェーンに入れる演奏
    tempo: f64,
    total: i64,
    changed: i64,
    worst: f64, // 変えた直後を除いた、いちばん大きな差と、その場所
    worst_at: i64,
    all: f64, // 変えた直後も含めた差
}
impl Pair {
    const GRACE: i64 = 1200; // 25 ms：移り終わるまでの 20 ms と、残響に残る 5 ms

    fn new<E: Effect>(plan: Plan) -> Self {
        Self::of::<E>(plan, &KEEP)
    }
    fn of<E: Effect>(plan: Plan, info: &'static PluginInfo) -> Self {
        Pair {
            calc: Deck::new::<E>(never(), info), keep: Deck::new::<E>(plan, info), forks: Vec::new(), turned: false, take: Some(0), key: None,
            tempo: 120.0, total: 0, changed: -100_000, worst: 0.0, worst_at: -1, all: 0.0,
        }
    }

    /// 曲の at から frames サンプルを、block ずつ再生する
    fn play(&mut self, at: i64, frames: usize, block: usize) {
        self.play_take(at, frames, block, 0);
    }
    fn play_take(&mut self, at: i64, frames: usize, block: usize, take: usize) {
        for done in (0..frames).step_by(block) {
            self.step(at + done as i64, block.min(frames - done), Some(take), true);
        }
    }
    fn stopped(&mut self, frames: usize, block: usize) {
        for done in (0..frames).step_by(block) {
            self.step(0, block.min(frames - done), None, false);
        }
    }
    fn set(&mut self, param: u32, x: f64) {
        self.move_to(param, x);
        self.turn();
    }
    fn move_to(&mut self, param: u32, x: f64) {
        self.calc.engine.set(param as usize - 1, x);
        self.keep.engine.set(param as usize - 1, x);
    }
    /// ホストが線で送ってきた
    fn line(&mut self, param: u32, from: f64, to: f64, samples: f64) {
        for deck in [&mut self.calc, &mut self.keep] {
            deck.engine.along(param as usize - 1, to - from, samples);
        }
        self.move_to(param, to);
    }
    /// 前と違うことをした
    fn turn(&mut self) {
        self.note();
        self.turned = true;
    }
    fn note(&mut self) {
        self.changed = self.total;
    }

    fn step(&mut self, at: i64, frames: usize, take: Option<usize>, playing: bool) {
        if playing {
            if self.turned || take != self.take {
                self.forks.push(at);
            }
            (self.turned, self.take) = (false, take);
            for fork in &self.forks {
                if (at..at + frames as i64).contains(fork) {
                    self.changed = self.changed.max(self.total + fork - at);
                }
            }
        }
        let part = |which| if take.is_some() { song(at, frames, which) } else { Audio::new(frames) };
        let (input, side) = (part(take.unwrap_or(0)), self.key.map(part));
        fn slices(x: &Audio) -> [&[f32]; 2] {
            x.0.each_ref().map(|x| &x[..])
        }
        let transport = Transport { playing, tempo: self.tempo, beat: at as f64 / RATE * self.tempo / 60.0, ..Transport::default() };
        let place = Place { transport, sample: Some(at), has_bar: false };
        let [a, b] = [&mut self.calc, &mut self.keep].map(|deck| {
            let mut out = Audio::new(frames);
            deck.run(&place, slices(&input), side.as_ref().map(slices), out.0.each_mut().map(|x| &mut x[..]));
            out
        });
        for i in 0..frames {
            let d = [0, 1].map(|c| f64::from((a.0[c][i] - b.0[c][i]).abs())).into_iter().fold(0.0, f64::max);
            self.all = self.all.max(d);
            if self.total - self.changed > Self::GRACE && d > self.worst {
                (self.worst, self.worst_at) = (d, self.total);
            }
            self.total += 1;
        }
    }
    fn worst_db(&self) -> f64 {
        20.0 * (self.worst + 1e-12).log10()
    }
    fn all_db(&self) -> f64 {
        20.0 * (self.all + 1e-12).log10()
    }
}

// ---- 試験 -------------------------------------------------------------------

#[test]
fn 記憶_同じ所を頭から_2_回再生すると_2_回目はほとんど計算せず_1_ビットも違わない() {
    let mut t = Pair::new::<Room>(always());
    for pass in 0..3 {
        t.stopped(9600, 256);
        (t.keep.calls, t.all) = (0, 0.0);
        t.play(1010, 80128, 256);
        assert_eq!(t.all, 0.0, "{pass} 回目");
        t.play(1010 + 80128, 15872, 256); // 覚えた音が終わる手前で、続きを計算できるように追いつく
        assert!(t.all_db() < -140.0, "{pass} 回目に {} dB", t.all_db());
        if pass == 0 {
            assert!(t.keep.calls >= 3000);
        } else {
            assert!(t.keep.calls < 200, "{} 格子も計算した", t.keep.calls); // 始まりの 8 格子と、終わりに備えて追いつく分
        }
    }
    assert!(t.keep.spared() > 5900);
}

#[test]
fn 記憶_同じ所を繰り返すと_3_周目からは_1_度も計算しない() {
    for block in [64, 100, 480, 1024] {
        for (from, length) in [(48000, 48000), (1010, 50001), (77, 12345)] {
            let mut t = Pair::new::<Room>(always());
            t.play(from, length, block);
            t.note();
            t.play(from, length, block);
            t.keep.calls = 0;
            (0..3).for_each(|_| t.play(from, length, block));
            assert_eq!(t.keep.calls, 0, "{length} サンプルを {block} ずつ");
            assert!(t.worst_db() < -120.0, "{length} サンプルを {block} ずつで {} dB", t.worst_db());
        }
    }
}

#[test]
fn 記憶_繰り返しを抜けてまっすぐ先へ進んでも途切れない() {
    for length in [48000, 50001, 12345] {
        let mut t = Pair::new::<Room>(always());
        for _ in 0..2 {
            t.play(1010, length, 128);
            t.note();
        }
        (0..3).for_each(|_| t.play(1010, length, 128));
        t.keep.calls = 0;
        t.play(1010, length, 128);
        assert_eq!(t.keep.calls, 0);
        t.play(1010 + length as i64, 20000, 128);
        assert!(t.worst_db() < -120.0, "{length} サンプルで {} dB", t.worst_db());
    }
}

#[test]
fn 記憶_飛ばずに進んだ先で覚えた音がすぐに尽きるときは先に計算へ戻る() {
    for more in [64, 77, 320] {
        let mut t = Pair::new::<Room>(Plan { pace: 12, ..always() });
        let mut pass = |to: usize| {
            t.play(0, to, 128);
            t.note();
            t.play(24000, 8000, 128);
            t.note();
        };
        pass(12000 + more); // 12000 の先は、ここまでしか覚えていない
        (0..6).for_each(|_| pass(12000));
        t.play(0, 16000, 128);
        assert!(t.keep.spared() > 1000);
        assert!(t.worst_db() < -110.0, "{more}：{} サンプル目で {} dB", t.worst_at, t.worst_db());
    }
}

#[test]
fn 記憶_覚えた音に移ってすぐに外れたら止めておいた製品の続きを計算する() {
    // 計算し直すと 28 格子。移ってから 10 格子なら、続きを計算するほうが早く、前の音のなごりも残らない
    let mut t = Pair::new::<Room>(always());
    t.play(0, 48000, 32);
    t.keep.calls = 0;
    let mut at = 0;
    while t.keep.spared() < 10 {
        t.play(at, 32, 32); // 覚えた音で 10 格子
        at += 32;
    }
    let before = t.keep.calls;
    t.set(LEVEL, 0.9);
    t.play(at, 32, 32);
    assert!(t.keep.calls - before <= 11, "{}", t.keep.calls - before); // 抜けていた 10 格子と、今の格子
    t.play(at + 32, 256, 32);
    t.all = 0.0;
    t.play(at + 288, 9600, 32); // つなぎ（5 ms）のあとは、1 ビットも違わない
    assert_eq!(t.all, 0.0);
}

#[test]
fn 記憶_つまみを触ると_20ms_で新しい音に移り同じ所をもう一度通ればまた覚える() {
    let mut t = Pair::new::<Room>(always());
    (0..3).for_each(|_| t.play(0, 48000, 128));
    t.play(0, 20000, 128);
    t.set(LEVEL, 0.9);
    t.play(20000, 28000, 128);
    assert!(t.worst_db() < -120.0);
    assert!(t.all_db() < 0.0);
    t.keep.calls = 0;
    (0..3).for_each(|_| t.play(0, 48000, 128));
    assert!(t.worst_db() < -120.0);
    assert!(t.keep.calls < 2000);
    t.keep.calls = 0;
    t.play(0, 48000, 128);
    assert_eq!(t.keep.calls, 0);
}

#[test]
fn 記憶_入ってくる音が変わっても_20ms_で新しい音に移る() {
    let mut t = Pair::new::<Room>(always());
    (0..3).for_each(|_| t.play(0, 48000, 128));
    assert!(t.keep.spared() > 1000);
    t.play(0, 20000, 128);
    t.note();
    t.play_take(20000, 28000, 128, 1);
    t.note();
    t.play(0, 48000, 128);
    assert!(t.worst_db() < -120.0, "{} dB", t.worst_db());
}

#[test]
fn 記憶_自動化の線が付いた所も覚える() {
    let mut t = Pair::new::<Room>(always());
    for pass in 0..5 {
        match pass {
            1 => t.note(),
            3 => t.keep.calls = 0,
            _ => {}
        }
        let mut before = 0.2;
        for at in (0..48000).step_by(480) {
            let now = 0.2 + 0.6 * (f64::from(at) / 9000.0).sin().abs();
            if at == 0 { t.set(LEVEL, now) } else { t.line(LEVEL, before, now, 480.0) }
            before = now;
            t.play(at.into(), 480, 480);
        }
    }
    assert_eq!(t.keep.calls, 0);
    assert!(t.worst_db() < -120.0, "{} dB", t.worst_db());
}

#[test]
fn 記憶_つまみが動き続けている途中で追いついても値がずれない() {
    for lines in [false, true] {
        let mut t = Pair::new::<Gain>(Plan { pace: 12, ..always() }); // 音の記憶がない製品
        for pass in 0..4 {
            let mut before = 0.0;
            for k in 0..1500 {
                // 格子 1 つごとに、点か線が届く
                let x = f64::from(k);
                let now = 0.55 + 0.4 * (x * 0.011).sin() * (x * 0.0037 + 1.0).sin();
                if lines && k > 0 { t.line(GAIN, before, now, 32.0) } else { t.move_to(GAIN, now) }
                before = now;
                if k % 400 == 200 {
                    t.note();
                }
                t.play_take((k * 32).into(), 32, 32, if k % 400 >= 200 { pass } else { 0 }); // 途中で、違う音に変わる
            }
        }
        assert!(t.keep.spared() > 700, "{}", t.keep.spared());
        assert!(t.worst_db() < -140.0, "{} dB", t.worst_db());
    }
}

/// でたらめに触る。返した格子の数を返す
fn shake<E: Effect>(seed: u64, info: &'static PluginInfo) -> u64 {
    let mut dice = Dice(seed);
    let plan = Plan { pace: 12 + dice.below(40) as i64, reels: if dice.below(3) == 0 { 6 } else { 0 }, ..always() };
    let (mut t, mut at) = (Pair::of::<E>(plan, info), 0);
    for _ in 0..90 {
        let block = [32, 64, 128, 480, 37, 1024, 1 + dice.below(300)][dice.below(7)];
        if info.sidechain && dice.below(4) == 0 {
            t.key = [None, Some(0), Some(1)][dice.below(3)];
            t.turn();
        }
        if dice.below(8) == 0 {
            t.tempo = [120.0, 97.0][dice.below(2)];
            t.turn();
        }
        match dice.below(12) {
            0 => t.set(LEVEL, dice.unit()),
            1 => t.set(GAIN, 0.7 + 0.2 * dice.unit()),
            2 => t.set(MODE, dice.below(2) as f64),
            3 => {
                t.note();
                t.stopped(1 + dice.below(9000), block);
                t.note();
            }
            4 => {
                t.set(BYPASS, 1.0);
                t.play(at, 3000, block);
                at += 3000;
                t.set(BYPASS, 0.0);
            }
            5 => {
                t.note();
                at = dice.below(40000) as i64;
            }
            6 => {
                t.note();
                t.play_take(at, 2000 + dice.below(4000), block, 1);
                t.note();
            }
            _ => {
                // 同じ所を、何度か繰り返す
                let (from, length) = (dice.below(4) * 8000 + 5, 8000 + dice.below(2) * 4000);
                t.note();
                for _ in 0..4 {
                    t.play(from as i64, length, block);
                    t.note();
                }
                at = (from + length) as i64;
            }
        }
        let more = 1000 + dice.below(4000);
        t.play(at, more, block);
        at += more as i64;
    }
    let which = format!("{}、種 {seed}", std::any::type_name::<E>());
    assert!(t.worst_db() < -110.0, "{which}：いちばん違ったのは {} サンプル目で {} dB", t.worst_at, t.worst_db());
    assert!(!t.keep.engine.replay().unwrap().is_misled(), "{which}");
    t.keep.spared()
}

#[test]
fn 記憶_でたらめに触ってもいつも計算するものと同じ音になる() {
    // 長く回すときは、乱数の最初の種を SEED、数を SEEDS で渡す
    let number = |name, default| std::env::var(name).map_or(default, |x| x.parse().unwrap());
    let (from, count) = (number("SEED", 1), number("SEEDS", 4));
    let mut spared = [0; 5];
    for seed in from..from + count {
        let now = [
            shake::<Room>(seed, &KEEP),
            shake::<Tape>(seed, &KEEP),
            shake::<With<Later>>(seed, &KEEP),
            shake::<With<Ducked>>(seed, &KEEP_SIDE),
            shake::<With<Swung>>(seed, &KEEP),
        ];
        spared.iter_mut().zip(now).for_each(|(all, now)| *all += now);
    }
    assert!(spared.iter().all(|x| *x > 4000 * count), "覚えた音が、あまり使われていない：{spared:?}");
}

#[test]
fn 記憶_曲の位置が分からないときと止まっているときは使わない() {
    let (mut deck, input) = (Deck::new::<Room>(always(), &KEEP), Audio::noise(4096));
    for pass in 0..6 {
        let (mut out, [l, r]) = (Audio::new(4096), &input.0);
        let transport = Transport { playing: pass % 2 == 0, tempo: 120.0, ..Transport::default() };
        deck.run(&Place { transport, sample: None, has_bar: false }, [l, r], None, out.0.each_mut().map(|x| &mut x[..]));
    }
    assert_eq!(deck.spared(), 0);
}

#[test]
fn 記憶_入力と設定だけでは決まらない音には使わない() {
    let mut t = Pair::new::<With<Wobble>>(always());
    (0..12).for_each(|_| t.play(0, 48000, 128));
    assert_eq!(t.keep.spared(), 0);
    assert_eq!(t.all, 0.0);
    assert!(!t.keep.is_working());
}

#[test]
fn 記憶_memory_が短すぎる製品は気づいたら使うのをやめる() {
    let mut t = Pair::new::<With<Liar, 830>>(always());
    (0..4).for_each(|_| t.play(0, 24000, 128));
    t.play(0, 12000, 128);
    t.set(LEVEL, 0.1);
    t.play(12000, 12000, 128);
    assert!(t.keep.engine.replay().unwrap().is_misled());
    assert!(!t.keep.is_working());
    t.play(0, 24000, 128);
    t.worst = 0.0; // 気づくまでの音は、違っていてもしかたがない
    t.play(0, 48000, 128);
    assert!(t.worst_db() < -100.0, "{} dB", t.worst_db());
}

#[test]
fn 記憶_曲の速さを読む製品は速さが変わったら計算し直す() {
    let (mut deck, input) = (Deck::new::<With<Synced>>(always(), &KEEP), song(0, 24000, 0));
    let mut level = |tempo| {
        let mut out = Audio::new(input.len());
        deck.play(tempo, &input, &mut out);
        (out.level_db(4800..24000), deck.spared())
    };
    (0..4).for_each(|_| _ = level(120.0));
    let ((fast, spared), (slow, _)) = (level(120.0), level(90.0));
    assert!(spared > 1000);
    assert!((fast - slow - 6.0206).abs() < 0.007, "{fast} dB と {slow} dB");
}

#[test]
fn 記憶_つまみを自分で動かす製品には使わない() {
    let mut t = Pair::new::<With<Writer>>(always());
    (0..4).for_each(|_| t.play(0, 24000, 128));
    assert!(!t.keep.is_working());
}

#[test]
fn 記憶_壊れた値を出す製品には使わずいつもと同じように無音にする() {
    let mut t = Pair::new::<With<Broken>>(always());
    (0..3).for_each(|_| t.play(0, 24000, 128));
    assert!(t.calc.engine.take_faults() > 0);
    assert!(t.keep.engine.take_faults() > 0);
    assert!(!t.keep.is_working());
    assert_eq!(t.all, 0.0);
}

#[test]
fn 記憶_置き場が足りなくても音は同じで入る分だけは使う() {
    let mut t = Pair::new::<Room>(Plan { reels: 5, ..always() }); // 5 巻き。0.43 秒ぶん
    t.play(0, 48000, 128);
    t.note();
    t.play(0, 48000, 128);
    let before = t.keep.spared();
    (0..4).for_each(|_| t.play(0, 48000, 128));
    assert!(t.worst_db() < -120.0, "{} dB", t.worst_db());
    assert!(t.keep.spared() - before > 4 * 300, "{}", t.keep.spared() - before);
}

#[test]
fn 記憶_ブロックの切り方が違っても覚えた音が使える() {
    let mut t = Pair::new::<Room>(always());
    t.play(0, 48000, 128);
    t.note();
    t.play(0, 48000, 480);
    t.keep.calls = 0;
    for block in [37, 1, 1024, 333, 64] {
        t.play(0, 48000, block);
    }
    assert_eq!(t.keep.calls, 0);
    assert!(t.worst_db() < -120.0, "{} dB", t.worst_db());
}

#[test]
fn 記憶_軽い製品では使わず重い製品では使い書き出し中は使わない() {
    let light = Deck::new::<Gain>(never(), &KEEP).engine.weigh();
    if !cfg!(debug_assertions) {
        assert!(light < WORTH, "{light} 秒"); // 最適化なしでは、どの製品も何倍も遅い
    }
    let when = |cost| Plan { cost, ..Plan::default() };
    assert!(Deck::new::<Gain>(when(light.min(WORTH * 0.99)), &KEEP).engine.replay().is_none());

    let cost = Deck::new::<With<Heavy>>(never(), &KEEP).engine.weigh();
    assert!(cost > WORTH, "{cost} 秒");
    let mut heavy = Deck::new::<With<Heavy>>(when(cost), &KEEP);
    assert!(heavy.engine.replay().is_some());
    heavy.engine.prepare(RATE, 2, true, &defaults()).unwrap();
    assert!(heavy.engine.replay().is_none());

    assert!(Deck::new::<With<Heavy>>(always(), &INFO).engine.replay().is_none()); // audio.replay = false
}

#[test]
fn 記憶_重さはサイドチェーンをつないで量る() {
    for (info, connected) in [(&KEEP, false), (&KEEP_SIDE, true)] {
        Deck::new::<Key>(never(), info).engine.weigh();
        assert_eq!(CONNECTED.get(), connected);
    }
}

#[test]
fn 記憶_音声スレッドではメモリを確保しない() {
    let mut deck = Deck::new::<Room>(Plan { usage: Use::Always, ..Plan::default() }, &KEEP);
    let (input, mut out, before) = (song(0, 24000, 0), Audio::new(24000), alloc::calls());
    for _ in 0..12 {
        std::thread::sleep(Duration::from_millis(60)); // 倉庫番が置き場を用意する
        let _guard = NoMemory::new();
        deck.play(120.0, &input, &mut out);
    }
    assert_eq!(alloc::calls(), before);
    assert!(deck.spared() >= 2000, "{}", deck.spared());
}

/// 残る長さが 5 秒を超える、こだま
#[derive(Default)]
struct Canyon(Echo);
impl Effect for Canyon {
    type Params = Params;
    fn prepare(&mut self, _: &Params, s: &Setup) {
        self.0.prepare(s, 0.5);
    }
    fn reset(&mut self) {
        self.0.reset();
    }
    fn control(&mut self, _: &Params, _: &Context) {
        self.0.set(0.32, 0.45, 1.0);
        self.0.tone(120.0, 5000.0);
    }
    fn process(&mut self, _: &Params, b: &mut Block) {
        for i in 0..b.frames() {
            let y = self.0.next([b.input(0)[i], b.input(1)[i]]);
            (0..2).for_each(|c| b.output(c)[i] = y[c]);
        }
    }
    fn tail(&self, _: &Params) -> f64 {
        self.0.tail()
    }
    fn memory(&self, _: &Params) -> f64 {
        self.0.memory()
    }
}

#[test]
fn 記憶_残る長さが_5_秒を超える部品でも_長い曲なら計算が減る() {
    const GRIDS: u64 = 20 * 1500;
    let mut t = Pair::new::<Canyon>(always());
    let saved = [0; 3].map(|_| {
        let before = t.keep.spared();
        [&mut t.calc, &mut t.keep].into_iter().for_each(|deck| deck.engine.reset()); // 前の響きが残っていると、その間は計算が要る
        t.play(0, GRIDS as usize * 32, 480);
        t.keep.spared() - before
    });
    assert!(saved[0] == 0 && saved[1..].iter().all(|n| *n > GRIDS * 97 / 100), "{saved:?}");
    assert!(t.all_db() < -140.0, "{} dB", t.all_db());
}

#[test]
fn 残る長さは_1_つめの音を通す前から_今の設定で答える() {
    let mut deck = Deck::new::<Canyon>(never(), &KEEP);
    assert!(deck.engine.tail() > 3.0, "{} 秒", deck.engine.tail());
    deck.engine.reset();
    assert!(deck.engine.tail() > 3.0, "{} 秒", deck.engine.tail());
}
