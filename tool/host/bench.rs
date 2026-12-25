//! 検査の作業台：同じ音、同じつまみの動きを、いろいろな条件でプラグインに通す

use super::look;
use super::plugin::{Block, CHANNELS, Done, Key, Module, Param, Plugin, Point, Stop, Transport};
use crate::text::say;
use super::watch::thread_time;
use std::cell::RefCell;
use std::ops::Range;
use std::path::PathBuf;
use std::rc::Rc;

/// 同じ種からは、どの OS でも同じ数が出る（splitmix64）
pub struct Random(u64);
impl Random {
    pub fn new(seed: u64) -> Self {
        Random(seed)
    }
    /// 0 以上 1 未満
    pub fn unit(&mut self) -> f64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let z = self.0;
        let z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        let z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        ((z ^ (z >> 31)) >> 11) as f64 / (1_u64 << 53) as f64
    }
    pub fn below(&mut self, n: usize) -> usize {
        (self.unit() * n as f64) as usize
    }
}

#[derive(Clone, Default)]
pub struct Sound {
    pub channels: Vec<Vec<f32>>,
}
impl Sound {
    pub fn silence(channels: usize, frames: usize) -> Self {
        Sound { channels: vec![vec![0.0; frames]; channels] }
    }
    /// 平均 −20 dBFS（最大 −15 dBFS）の雑音
    pub fn noise(channels: usize, frames: usize, seed: u64) -> Self {
        let mut r = Random::new(seed);
        let mut channel = || -> Vec<f32> { (0..frames).map(|_| ((r.unit() * 2.0 - 1.0) * 0.173_205_08) as f32).collect() };
        Sound { channels: (0..channels).map(|_| channel()).collect() }
    }
    pub fn frames(&self) -> usize {
        self.channels.first().map_or(0, Vec::len)
    }
    /// 後ろにつなぐ
    pub fn add(&mut self, next: &Sound) {
        self.channels.iter_mut().zip(&next.channels).for_each(|(x, next)| x.extend(next));
    }
    /// 有限でない値があれば ∞
    pub fn peak(&self, part: Range<usize>) -> f32 {
        let part = part.start.min(self.frames())..part.end.min(self.frames());
        let all = self.channels.iter().flat_map(|x| &x[part.clone()]);
        all.fold(0.0, |top, x| if x.is_finite() { top.max(x.abs()) } else { f32::INFINITY })
    }
    pub fn top(&self) -> f32 {
        self.peak(0..self.frames())
    }
    fn part(&self, at: usize, frames: usize) -> [&[f32]; CHANNELS] {
        std::array::from_fn(|c| self.channels.get(c).map_or(&[][..], |x| &x[at..at + frames]))
    }
}

/// いちばん短い音符と、いちばん長い音符（秒）
const NOTE: (f64, f64) = (0.06, 0.56);

/// 弾く音符。音の鳴っている所で、和音になるように重ねて押し、鳴り終わる所で全部離す。
/// 時刻は、ブロックにも格子にも合わせない。秒で決めてからサンプルに直すので、どのレートでも同じ曲になる
pub fn phrase(sound: &Sound, rate: f64) -> Vec<Key> {
    const QUIET: usize = 64; // これだけ続けて 0 なら、無音
    const NOTES: [u8; 7] = [0, 3, 5, 7, 10, 12, 15];
    let (mut r, mut all, mut at) = (Random::new(77), Vec::new(), 0);
    // 音の終わりまで押している鍵も、最後のサンプルで離す。離さないと、続きを無音で流す検査で、鳴りっぱなしになる
    let last = sound.frames().saturating_sub(1);
    let is_loud = |i: usize| sound.channels.iter().any(|x| x[i] != 0.0);
    while let Some(start) = (at..sound.frames()).find(|&i| is_loud(i)) {
        let mut end = start + 1;
        while let Some(next) = (end..sound.frames().min(end + QUIET)).find(|&i| is_loud(i)) {
            end = next + 1;
        }
        let sample = |seconds: f64| start + (seconds * rate).round() as usize;
        let mut time = 0.0; // start から数えた秒
        let mut held: Vec<(f64, u8)> = Vec::new(); // 離す時刻と、鍵
        while sample(time) < end {
            // 乱数は、弾かない回でも同じ数だけ使う
            let key = 41 + NOTES[r.below(NOTES.len())] + 12 * r.below(3) as u8;
            let [force, long, wait] = [0.25 + 0.75 * r.unit(), NOTE.0 + (NOTE.1 - NOTE.0) * r.unit(), 0.03 + 0.12 * r.unit()];
            if sample(time) < last && !held.iter().any(|one| one.1 == key) {
                all.push(Key { time: sample(time), key, force: force as f32 });
                held.push((time + long, key));
            }
            time += wait;
            held.retain(|&(off, key)| {
                let over = off <= time;
                if over {
                    all.push(Key { time: sample(off).min(end).min(last), key, force: 0.0 });
                }
                !over
            });
        }
        all.extend(held.into_iter().map(|(_, key)| Key { time: end.min(last), key, force: 0.0 }));
        at = end;
    }
    all.sort_by_key(|key| (key.time, key.force > 0.0)); // 同じ時刻なら、離すのが先
    all
}

pub fn decibels(x: f64) -> f64 {
    20.0 * x.max(1e-12).log10()
}

#[derive(Clone, Copy)]
pub struct Knot {
    pub time: usize,
    pub value: f64,
}
/// つまみの動き。点のあいだは直線。飛ぶ所は、隣り合う 2 サンプルに点を置く
#[derive(Clone)]
pub struct Curve {
    pub param: usize,
    pub knots: Vec<Knot>,
}
impl Curve {
    pub fn new<const N: usize>(param: usize, knots: [(usize, f64); N]) -> Self {
        Curve { param, knots: knots.map(|(time, value)| Knot { time, value }).into() }
    }
    /// `next` は、`time` より後の、最初の折れ目
    fn between(&self, next: usize, time: usize) -> f64 {
        let Some(before) = next.checked_sub(1) else { return self.knots[0].value };
        let a = self.knots[before];
        let Some(b) = self.knots.get(next) else { return a.value };
        a.value + (b.value - a.value) * (time - a.time) as f64 / (b.time - a.time) as f64
    }
    fn at(&self, time: usize) -> f64 {
        self.between(self.knots.partition_point(|knot| knot.time <= time), time)
    }
}

pub type Values = Vec<f64>;

#[derive(Clone)]
pub struct Take {
    pub input: Sound,
    pub side: Sound, // 空なら、サイドチェーンはつながっていない
    pub keys: Vec<Key>, // 弾く音符。時刻の順
    pub curves: Vec<Curve>,
    pub from: i64,                             // 曲の中の、始める所（サンプル）
    pub transport: Rc<dyn Fn(i64) -> Transport>, // 曲の中の位置 → ホストが教える値
}
impl Take {
    /// 一部分。つまみは、全体の始めの値から、その場所の値へ飛ぶ
    pub fn part(&self, part: Range<usize>) -> Take {
        let start = part.start;
        let part = start..part.end.min(self.input.frames());
        let cut = |sound: &Sound| Sound { channels: sound.channels.iter().map(|x| x[part.clone()].to_vec()).collect() };
        let curves = self.curves.iter().map(|whole| {
            let mut curve = Curve::new(whole.param, [(0, whole.knots[0].value), (1, whole.at(start + 1))]);
            let rest = whole.knots.iter().filter(|knot| knot.time > start + 1);
            curve.knots.extend(rest.map(|knot| Knot { time: knot.time - start, value: knot.value }));
            curve
        });
        // 始めの所で押さえていた鍵は、そこで押し直す
        let mut keys: Vec<Key> = Vec::new();
        for key in self.keys.iter().filter(|key| key.time < part.end) {
            if key.time >= start {
                keys.push(Key { time: key.time - start, ..*key });
            } else if key.force > 0.0 {
                keys.push(Key { time: 0, ..*key });
            } else {
                keys.retain(|held| held.key != key.key);
            }
        }
        Take { input: cut(&self.input), side: cut(&self.side), keys, curves: curves.collect(), from: self.from + start as i64, transport: self.transport.clone() }
    }
    /// `part` の間、つまみを `value` に留める。`normal` は、動きのないつまみの、ふだんの値
    pub fn hold(&mut self, param: usize, normal: f64, part: Range<usize>, value: f64) {
        let place = self.curves.iter().position(|curve| curve.param == param).unwrap_or_else(|| {
            self.curves.push(Curve::new(param, [(0, normal)]));
            self.curves.len() - 1
        });
        let curve = &mut self.curves[place];
        let (start, end) = (part.start, part.end.max(part.start + 2));
        let held = [(start, curve.at(start)), (start + 1, value), (end, value), (end + 1, curve.at(end + 1))];
        let mut after = curve.knots.clone();
        after.retain(|knot| knot.time > end + 1);
        curve.knots.retain(|knot| knot.time < start);
        curve.knots.extend(held.map(|(time, value)| Knot { time, value }));
        curve.knots.append(&mut after);
    }
}

#[derive(Clone)]
pub struct Setting {
    pub name: String,
    pub values: Values,
}

#[derive(Clone)]
pub struct Options {
    pub rate: f64,
    pub mix: Option<u32>,   // Mix のつまみの番号
    pub frame: Vec<u32>,    // 共通の枠のつまみの番号
    pub limit: Option<f64>, // ゆるめた基準（temper.allow）
    pub songs: PathBuf,       // 前のバージョンの曲の記録があるフォルダ
    pub out: PathBuf,         // 新しい記録を書くフォルダ
    pub new: Option<String>,  // 新しく記録するバージョン
    pub actions: Vec<String>, // 窓のボタンの id。窓と同じ並び
    pub look: look::Wish,     // 描く画面
}

// ---- つまみの動きを、形式ごとの決まりで届ける -------------------------------

const GRID: usize = 32;
const PHASE: i64 = 3; // 製品の格子の頭とは、わざとずらす

struct Track<'a> {
    curve: &'a Curve,
    next: usize, // まだ過ぎていない、最初の折れ目
    sent: f64,
}
impl Track<'_> {
    fn send(&mut self, time: usize, value: f64, block: &Range<usize>, out: &mut Vec<Point>) {
        out.push(Point { time: time - block.start, param: self.curve.param, value });
        self.sent = value;
    }
    /// VST3：折れ目の点と、ブロックの最後のサンプルでの値
    fn lines(&mut self, block: &Range<usize>, out: &mut Vec<Point>) {
        while let Some(knot) = self.curve.knots.get(self.next).filter(|knot| knot.time < block.end) {
            self.next += 1;
            self.send(knot.time, knot.value, block, out);
        }
        if !block.is_empty() {
            let last = self.curve.between(self.next, block.end - 1);
            if last != self.sent {
                self.send(block.end - 1, last, block, out);
            }
        }
    }
    /// CLAP：32 サンプルごとの値。長さ 0 のブロックでも、ちょうどその時刻なら届ける
    fn steps(&mut self, block: &Range<usize>, shift: usize, out: &mut Vec<Point>) {
        let mut grid = (block.start + shift).next_multiple_of(GRID) - shift;
        while grid < block.end || grid == block.start {
            while self.curve.knots.get(self.next).is_some_and(|knot| knot.time <= grid) {
                self.next += 1;
            }
            let now = self.curve.between(self.next, grid);
            if now != self.sent {
                self.send(grid, now, block, out);
            }
            grid += GRID;
        }
    }
}

struct Automation<'a> {
    draws_lines: bool,
    shift: usize,
    tracks: Vec<Track<'a>>,
}
impl<'a> Automation<'a> {
    /// `from` は、曲の中の位置。CLAP の値は、曲の決まった位置に届ける。途中から流しても、同じ所で同じ動きになる
    fn new(curves: &'a [Curve], draws_lines: bool, from: i64) -> Self {
        let tracks = curves.iter().map(|curve| Track { curve, next: 0, sent: curve.knots[0].value }).collect();
        Automation { draws_lines, shift: (from - PHASE).rem_euclid(GRID as i64) as usize, tracks }
    }
    fn collect(&mut self, block: &Range<usize>, out: &mut Vec<Point>) {
        out.clear();
        for track in &mut self.tracks {
            if self.draws_lines { track.lines(block, out) } else { track.steps(block, self.shift, out) }
        }
        out.sort_by_key(|point| point.time); // 同じ時刻なら、入れた順のまま
    }
}

// ---- 流す -------------------------------------------------------------------

pub fn play(p: &mut dyn Plugin, take: &Take) -> Done<Sound> {
    play_in(p, take, &[512])
}
/// `blocks` の長さを順に繰り返して流す
pub fn play_in(p: &mut dyn Plugin, take: &Take, blocks: &[usize]) -> Done<Sound> {
    timed(p, take, blocks).map(|(sound, _)| sound)
}
/// 出てきた音と、process() だけにかかった時間
pub fn timed(p: &mut dyn Plugin, take: &Take, blocks: &[usize]) -> Done<(Sound, u64)> {
    let total = take.input.frames();
    let mut out = Sound::silence(p.face().channels, total);
    let mut automation = Automation::new(&take.curves, p.draws_lines(), take.from);
    let (mut points, mut keys, mut spent, mut at) = (Vec::new(), Vec::new(), 0, 0);
    let mut left = &take.keys[..];
    for length in blocks.iter().cycle() {
        if at >= total {
            break;
        }
        let frames = (*length).min(total - at);
        automation.collect(&(at..at + frames), &mut points);
        let (now, later) = left.split_at(left.partition_point(|key| key.time < at + frames));
        keys.clear();
        keys.extend(now.iter().map(|key| Key { time: key.time - at, ..*key }));
        left = later;
        let mut output = <[&mut [f32]; CHANNELS]>::default();
        output.iter_mut().zip(&mut out.channels).for_each(|(to, x)| *to = &mut x[at..at + frames]);
        let block = Block {
            frames,
            input: take.input.part(at, frames),
            side: (!take.side.channels.is_empty()).then(|| take.side.part(at, frames)),
            output,
            points: &points,
            keys: &keys,
            transport: (take.transport)(take.from + at as i64),
        };
        let began = thread_time();
        p.process(block)?;
        spent += thread_time() - began;
        at += frames;
    }
    Ok((out, spent))
}

// ---- 作業台 -----------------------------------------------------------------

#[derive(Clone)]
pub struct Bench<'a> {
    module: &'a dyn Module,
    pub options: Options,
    pub params: Vec<Param>,
    pub channels: usize,
    pub side_channels: usize,
    pub inputs: usize, // 音の入力。楽器なら 0
    pub notes: bool,
    pub mix: Option<usize>,
    pub bypass: Option<usize>,
    pub framed: Vec<bool>,   // 共通の枠のつまみか
    pub restarts: Vec<bool>, // 変えると作り直しになるつまみか
    written: RefCell<Vec<bool>>, // 空なら、まだ調べていない
}
impl<'a> Bench<'a> {
    pub fn new(module: &'a dyn Module, options: Options) -> Done<Self> {
        let mut p = module.create()?;
        let (params, channels, side_channels) = (p.face().params.clone(), p.face().channels, p.face().side_channels);
        let (inputs, notes) = (p.face().inputs, p.face().notes);
        let mut bench = Bench {
            module,
            channels,
            side_channels,
            inputs,
            notes,
            mix: params.iter().rposition(|p| Some(p.id) == options.mix),
            bypass: params.iter().rposition(|p| p.bypass),
            framed: params.iter().map(|p| options.frame.contains(&p.id)).collect(),
            restarts: vec![false; params.len()],
            written: RefCell::default(),
            options,
            params,
        };

        // 1 つずつ動かして、作り直しを頼まれるつまみを探す
        let values: Values = bench.params.iter().map(|p| p.initial).collect();
        p.set(&values);
        bench.start(&mut *p, bench.rate(), 64, false)?;
        for (i, &value) in values.iter().enumerate() {
            if bench.params[i].read_only {
                continue;
            }
            let mut take = bench.take(Sound::silence(channels, 64));
            take.curves = vec![Curve::new(i, [(0, value), (1, value), (2, if value < 0.5 { 1.0 } else { 0.0 })])];
            play(&mut *p, &take)?;
            if p.take_restart() {
                bench.restarts[i] = true;
                p.stop();
                p.set(&values);
                bench.start(&mut *p, bench.rate(), 64, false)?;
            }
        }
        drop(p);
        Ok(bench)
    }

    pub fn rate(&self) -> f64 {
        self.options.rate
    }
    /// この項目の基準
    pub fn limit(&self, normal: f64) -> f64 {
        self.options.limit.unwrap_or(normal)
    }
    pub fn is_relaxed(&self) -> bool {
        self.options.limit.is_some()
    }
    pub fn samples(&self, seconds: f64) -> usize {
        (seconds * self.rate()) as usize
    }
    /// 弾く音符の、いちばん長い秒数。音を入れる製品では 0
    pub fn longest_note(&self) -> f64 {
        if self.inputs == 0 { NOTE.1 } else { 0.0 }
    }
    pub fn seconds(&self, frames: usize) -> f64 {
        frames as f64 / self.rate()
    }
    /// 同じ製品を、別のレートで見る
    pub fn at(&self, rate: f64) -> Self {
        let mut other = self.clone();
        other.options.rate = rate;
        other
    }

    pub fn create(&self) -> Done<Box<dyn Plugin + 'a>> {
        self.module.create()
    }
    pub fn start(&self, p: &mut dyn Plugin, rate: f64, max_frames: usize, offline: bool) -> Done<()> {
        if !p.start(rate, max_frames, offline) {
            return Err(Stop::Refused(format!("start({rate})")));
        }
        p.take_restart();
        p.take_complaint();
        Ok(())
    }
    /// 新しく作り、設定を入れて始める
    pub fn ready(&self, values: &[f64]) -> Done<Box<dyn Plugin + 'a>> {
        self.ready_for(values, 4096, false)
    }
    pub fn ready_for(&self, values: &[f64], max_frames: usize, offline: bool) -> Done<Box<dyn Plugin + 'a>> {
        let mut p = self.create()?;
        p.set(values);
        self.start(&mut *p, self.rate(), max_frames, offline)?;
        Ok(p)
    }

    pub fn random(&self, r: &mut Random) -> Values {
        let one = |p: &Param| {
            let (dice, x) = (r.unit(), r.unit());
            match dice {
                _ if p.read_only || p.bypass => p.initial,
                _ if p.steps > 1 => (x * p.steps as f64).floor() / (p.steps - 1) as f64,
                ..0.1 => 0.0, // 端の値も混ぜる
                ..0.2 => 1.0,
                _ => x,
            }
        };
        self.params.iter().map(one).collect()
    }
    /// 初期設定と、乱数の設定を `count` 個。Bypass は切っておく
    pub fn settings(&self, count: u64) -> Vec<Setting> {
        let first = Setting { name: say!("初期設定", "default settings"), values: self.params.iter().map(|p| p.initial).collect() };
        let count = if self.params.is_empty() { 0 } else { count };
        let others = (1..=count).map(|i| Setting { name: say!("乱数の設定 {i}", "random settings {i}"), values: self.random(&mut Random::new(i)) });
        std::iter::once(first).chain(others).collect()
    }

    pub fn noise(&self, seconds: f64, seed: u64) -> Sound {
        Sound::noise(self.channels, self.samples(seconds), seed)
    }
    pub fn silence(&self, seconds: f64) -> Sound {
        Sound::silence(self.channels, self.samples(seconds))
    }
    pub fn take(&self, input: Sound) -> Take {
        self.take_from(input, 0)
    }
    /// 曲の `from` サンプル目から、テンポ 120 で流す。サイドチェーンの口があれば、別の雑音をつなぐ（入力が無音の所は、そちらも無音）。
    /// 音符を受け取る製品なら、入力の鳴っている所で弾き、無音になる所で全部離す
    pub fn take_from(&self, input: Sound, from: i64) -> Take {
        let mut side = Sound::noise(self.side_channels, input.frames(), 1000);
        for i in (0..side.frames()).filter(|i| input.channels.iter().all(|x| x[*i] == 0.0)) {
            side.channels.iter_mut().for_each(|x| x[i] = 0.0);
        }
        let rate = self.rate();
        let transport = move |at: i64| {
            let now = Transport { sample: at, ..Transport::default() };
            let (beat, meter) = (at as f64 / rate * now.tempo / 60.0, f64::from(now.numerator));
            Transport { beat, bar: (beat / meter).floor() * meter, ..now }
        };
        let keys = if self.notes { phrase(&input, rate) } else { Vec::new() };
        Take { input, side, keys, curves: Vec::new(), from, transport: Rc::new(transport) }
    }

    /// 製品が自分で値を決めるつまみ。初めに聞いたときに、試しに鳴らして調べる
    pub fn written(&self) -> Done<Vec<bool>> {
        if self.written.borrow().is_empty() && !self.params.is_empty() {
            *self.written.borrow_mut() = vec![false; self.params.len()];
            let mut found = vec![false; self.params.len()];
            for s in self.settings(3) {
                let mut take = self.take(self.noise(0.5, 1));
                take.curves = self.moves(&mut Random::new(7), &s.values, take.input.frames())?;
                let mut p = self.ready(&s.values)?;
                play(&mut *p, &take)?;
                found.iter_mut().zip(&self.params).enumerate().for_each(|(i, (found, param))| *found |= p.wrote(i) && !param.read_only);
            }
            *self.written.borrow_mut() = found;
        }
        Ok(self.written.borrow().clone())
    }
    /// 全部のつまみを、少しずつ動かす。製品が自分で決めるつまみは動かさない（ホストと製品のどちらが勝つかが、ブロックの長さで変わるため）
    pub fn moves(&self, r: &mut Random, from: &[f64], frames: usize) -> Done<Vec<Curve>> {
        const LEGS: usize = 6;
        let mine = self.written()?;
        let mut all = Vec::new();
        for (i, param) in self.params.iter().enumerate() {
            if param.read_only || !param.automate || self.restarts[i] || mine[i] {
                continue;
            }
            let mut curve = Curve::new(i, [(0, from[i])]);
            let mut old = from[i];
            for leg in 0..LEGS {
                let start = frames * leg / LEGS + 2 + r.below(frames / LEGS / 2);
                let end = start + 1 + r.below(frames / LEGS / 2 - 2);
                let next = match param.steps {
                    _ if param.bypass => f64::from(leg == 3),
                    0 => r.unit(),
                    steps => r.below(steps) as f64 / (steps - 1).max(1) as f64,
                };
                let end = if param.steps > 0 || leg % 2 == 1 { start + 1 } else { end }; // 飛ぶ動きと、直線の動きを交互に
                curve.knots.extend([Knot { time: start, value: old }, Knot { time: end, value: next }]);
                old = next;
            }
            all.push(curve);
        }
        Ok(all)
    }
}
