//! 音声スレッドで動く部分：格子、休み、共通の枠（docs/spec.md 7 章）

use crate::effect::{GRID, MAX_CHANNELS, Note, Transport};
use crate::glue::{PluginInfo, Reading};
use crate::memory::NoMemory;
use crate::runtime::board::Socket;
use crate::runtime::core::{Body, Core, Lanes};
use crate::runtime::frame::Frame;
use crate::runtime::keys::{Event, Keys, Message, Wheels};
use crate::runtime::reels::NOWHERE;
use crate::runtime::replay::{Plan, Replay, Rest, Rows, Use, WORTH};
use crate::runtime::samples::{LOUD, average, bits_of, copy_bits, has_broken, read_bits, remove_broken};
use crate::runtime::wire::Wire;
use std::cell::Cell;
use std::sync::Arc;

const FOREVER: f64 = 3600.0; // これより長い残響は「ずっと続く」
const FARTHEST: u64 = 1 << 60; // 曲の位置として、ありえない大きさ
const FAR_BEAT: f64 = 1.0e9; // 同じく、拍で
const LONGEST_LATENCY: f64 = 10.0; // 秒
const NOTES: usize = 512; // 1 サンプルの間に溜められる音符の数
const MOST: usize = 2048; // 知らせ 1 つから出る音符の、いちばん多い数（全部の鍵を離したとき）
const NEAR_BAR: f64 = 1.0e-6; // 計算の誤差で、小節の頭のわずかに手前になることがある（拍）

/// ホストから渡された、1 ブロックの音の場所。チャンネルごとのポインターで、ないものは null
pub(crate) struct Io<'a> {
    input: &'a [*const f32],
    side: &'a [*const f32],
    output: &'a [*mut f32],
}

impl<'a> Io<'a> {
    /// # Safety
    /// null でないポインターからは、この `Io` で `Engine::run()` する範囲まで読める（`output` は書ける）こと。
    /// `output` どうしは重ならないこと。`input` と `output` は、同じ場所でもよい
    pub(crate) unsafe fn new(input: &'a [*const f32], side: &'a [*const f32], output: &'a [*mut f32]) -> Self {
        Io { input, side, output }
    }

    /// 出力の `at` から `frames` 個
    ///
    /// # Safety
    /// `new()` で約束した範囲の中で、同じ場所を 2 つ同時に借りないこと
    #[inline]
    unsafe fn out<'b>(&self, channel: usize, at: usize, frames: usize) -> Option<&'b mut [f32]>
    where
        'a: 'b,
    {
        let x = *self.output.get(channel)?;
        // SAFETY: 呼ぶ側の約束どおり
        (!x.is_null()).then(|| unsafe { std::slice::from_raw_parts_mut(x.add(at), frames) })
    }
}

/// ホストが教えた、曲の中の位置
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Place {
    pub transport: Transport,
    pub sample: Option<i64>, // 曲の頭から数えたサンプル
    pub has_bar: bool,       // transport.bar が分かっているか
}

/// 音を始められない理由
#[derive(Debug)]
pub(crate) enum Trouble {
    NoMemory,
    TooLate, // latency() が長すぎる
}

impl From<NoMemory> for Trouble {
    fn from(_: NoMemory) -> Self {
        Trouble::NoMemory
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum State {
    Running,
    Bypassed,
    Silent,
}

/// つまみの置き場所
#[derive(Clone, Copy)]
enum Home {
    Effect(usize),
    Frame(usize),
}

#[repr(C, align(64))]
struct Spare([[f32; GRID]; MAX_CHANNELS]);

pub(crate) struct Engine {
    core: Core,
    frame: Frame,
    homes: Vec<Home>,
    params: Vec<usize>, // 製品のつまみが、全体の何番目のパラメータか
    sidechain: bool,
    can_replay: bool,
    plan: Plan,

    rate: f64,
    beats_per_sample: f64,
    channels: usize,
    phase: usize,
    quiet: u32,
    state: State,
    grid_quiet: bool,
    side_on: bool,
    sounded: bool,
    broken: bool,  // 製品が壊れた値を出した。次の格子の頭まで無音にする
    cut: bool,     // 曲の位置が飛んだ。格子の途中でも、次の音から新しい格子にする
    placed: bool,  // 曲の位置が分かっているか
    trusted: bool, // それを信用できるか
    bar: f64,      // 1 小節の長さ（拍）。小節の頭が分からなければ、とても大きい数
    song: i64,     // 次の音の、曲の中の位置
    count: i64,    // 曲の位置が分からないときに製品へ見せる、格子の番号
    transport: Transport, // 次の音での値
    stale: bool,          // 製品に見せている位置が、上と大きく違う。次の格子の頭で、全部を写す
    tail: f64,
    tail_tempo: f64, // tail を読んだときのテンポ
    faults: u32,

    rows: Rows, // 今の格子に届いた音。replay があるときは、そちらのものを使う
    spare: Spare,
    replay: Option<Box<Replay>>, // 2 回目から計算しない。軽い製品では使わない
    wire: Option<Arc<Wire>>,     // 窓に音と値を届ける線
    watched: bool,               // このブロックを、窓が見ているか
    drop: Option<usize>,         // 音量を下げた分の、初めのもの
    presses: Box<[u8]>,          // ボタンごとの、まだ製品に届けていない回数
    pressing: bool,              // それがあるか
    handed: bool,                // この格子で届けた
    keys: Option<Keys>,          // 音符を受け取る製品だけ
    notes: Vec<Note>,            // まだ製品に届けていない音符。次の音のすぐ前に届ける。場所は、初めに取ってある
    noted: bool,                 // それがあるか
    sounding: u32,               // 離したと製品にまだ伝えていない鍵の数。0 でなければ休まない
    #[cfg(test)]
    pub(crate) short: [u32; 2], // 短い手順で進めた格子と、計算しないで進めた格子の数
}

const _: () = assert!(GRID.is_power_of_two()); // 下の 2 つは、ビットの操作で求める

/// 曲の頭から数えた格子の、何番目か
#[inline]
fn in_grid(sample: i64) -> usize {
    sample as usize % GRID
}
/// 曲の頭から数えて、何番目の格子か。頭より前なら負
#[inline]
fn grid_of(sample: i64) -> i64 {
    sample >> GRID.ilog2()
}

impl Engine {
    pub(crate) fn new(info: &'static PluginInfo, body: (Box<dyn Body>, Vec<Socket>)) -> Self {
        let (mut core, mut frame) = (Core::new(body, info), Frame::new());
        let drop = info.readouts.iter().find(|r| matches!(r.reading, Reading::Drop { .. })).and_then(|r| r.reading.slot());
        let (mut homes, mut params) = (Vec::new(), Vec::new());
        for (i, p) in info.params.iter().enumerate() {
            homes.push(match p.slot {
                Some(slot) => {
                    params.push(i);
                    Home::Effect(core.add(p, slot))
                }
                None => Home::Frame(frame.add(p)),
            });
        }
        Engine {
            core, frame, homes, params, sidechain: info.sidechain, can_replay: info.replay && !info.notes, plan: Plan::default(),
            rate: 48000.0, beats_per_sample: 0.0, channels: 2, phase: 0, quiet: 0, state: State::Running,
            grid_quiet: true, side_on: false, sounded: false, broken: false, cut: false, placed: false, trusted: true,
            bar: 0.0, song: 0, count: -1, transport: Transport::default(), stale: false, tail: 0.0, tail_tempo: 0.0, faults: 0,
            rows: Rows([[0.0; GRID]; MAX_CHANNELS * 2]), spare: Spare([[0.0; GRID]; MAX_CHANNELS]), replay: None,
            wire: None, watched: false, drop, presses: vec![0; info.actions.len()].into(), pressing: false, handed: false,
            keys: info.notes.then(Keys::new), notes: Vec::with_capacity(if info.notes { NOTES + 1 + MOST } else { 0 }), noted: false, sounding: 0,
            #[cfg(test)]
            short: [0; 2],
        }
    }
    /// 窓に音と値を届ける
    pub(crate) fn connect(&mut self, wire: Option<Arc<Wire>>) {
        self.wire = wire;
    }

    pub(crate) fn latency(&self) -> usize {
        self.core.latency()
    }
    /// 次の prepare() から効く
    pub(crate) fn plan(&mut self, plan: Plan) {
        self.plan = plan;
    }
    /// 1 格子の計算にかかる秒数を、試しの音を通して量る。
    /// 学習した値などが変わってしまうことがあるので、このために作った 1 個でだけ呼ぶ
    pub(crate) fn weigh(&mut self) -> f64 {
        self.core.weigh(WORTH, self.sidechain)
    }
    /// 使っていなければ None
    pub(crate) fn replay(&self) -> Option<&Replay> {
        self.replay.as_deref()
    }
    /// 秒
    pub(crate) fn tail(&self) -> f64 {
        self.tail
    }
    /// 秒
    pub(crate) fn memory(&self) -> f64 {
        self.core.memory()
    }
    /// 壊れた値が出た回数。聞いたら 0 に戻る
    pub(crate) fn take_faults(&mut self) -> u32 {
        std::mem::take(&mut self.faults)
    }

    // ---- つまみ ----

    /// 次の格子の頭から効く
    pub(crate) fn set(&mut self, param: usize, x: f64) {
        match self.homes[param] {
            Home::Effect(i) => self.core.inbox.set(i, x),
            Home::Frame(i) => self.frame.inbox.set(i, x),
        }
    }
    /// set() までの動きのうち、ホストが線で送ってきた区間
    pub(crate) fn along(&mut self, param: usize, moved: f64, samples: f64) {
        match self.homes[param] {
            Home::Effect(i) => self.core.inbox.along(i, moved, samples),
            Home::Frame(i) => self.frame.inbox.along(i, moved, samples),
        }
    }
    /// 読み込んだとき。次の格子の頭で、つながずにその値にする
    pub(crate) fn jump(&mut self, host_values: &[f64]) {
        for (home, x) in self.homes.iter().zip(host_values) {
            match *home {
                Home::Effect(i) => self.core.inbox.jump(i, *x),
                Home::Frame(i) => self.frame.inbox.jump(i, *x),
            }
        }
    }
    /// 製品が write() した値で、もう効くものがあるか
    #[inline]
    pub(crate) fn has_writes(&self) -> bool {
        self.phase == 0 && self.core.has_writes()
    }
    /// 製品が write() した値。（何番目のパラメータか、ホスト値）。なくなったら None
    pub(crate) fn next_write(&mut self) -> Option<(usize, f64)> {
        let (knob, x) = self.core.next_write()?;
        Some((self.params[knob], x))
    }

    // ---- ボタン ----

    /// 押された。次の格子の頭で、製品に届く。計算していない間の分は、次に計算するときに届く
    pub(crate) fn press(&mut self, button: usize) {
        self.presses[button] = self.presses[button].saturating_add(1);
        self.pressing = true;
    }
    pub(crate) fn heeded(&self) -> u32 {
        self.core.heeded()
    }
    /// まだ届いていないボタン。1 つに 1 ビット
    pub(crate) fn waiting(&self) -> u32 {
        self.presses.iter().enumerate().map(|(i, &n)| u32::from(n > 0) << i).sum()
    }
    /// 押された分を、すぐあとの control() で 1 回ずつ届ける。覚えた音を返している間は、先に計算へ戻る
    #[cold]
    fn hand_over(&mut self) {
        if let Some(replay) = &mut self.replay
            && !replay.come_back(&mut self.core)
        {
            return;
        }
        self.core.press(self.waiting());
        self.presses.iter_mut().for_each(|n| *n = n.saturating_sub(1));
        self.pressing = self.waiting() != 0;
        self.handed = true;
    }

    // ---- 音符 ----

    /// 次の音のすぐ前に、製品に届く
    pub(crate) fn note(&mut self, message: Message) {
        if self.keys.is_none() {
            return;
        }
        self.core.wheels().take(message, self.rate);
        if self.notes.len() > NOTES {
            self.tell_notes(); // 1 サンプルの間に、これほどは来ない。それでもなくさないように、先に届ける
        }
        let bypass = self.state == State::Bypassed;
        let Some(keys) = &mut self.keys else { return };
        keys.take(message, bypass, |note| self.notes.push(note));
        self.sounding = keys.sounding();
        self.noted = !self.notes.is_empty();
    }
    #[cold]
    fn tell_notes(&mut self) {
        if self.state == State::Silent {
            self.wake();
        }
        if self.state != State::Running {
            return self.forget_notes(Event::Bypass);
        }
        self.notes.drain(..).for_each(|note| self.core.note(&note));
        self.noted = false;
    }
    /// 製品の音も消したとき。押していた鍵を忘れる
    fn forget_notes(&mut self, event: Event) {
        self.notes.clear();
        if let Some(keys) = &mut self.keys {
            keys.all(event, self.state == State::Bypassed);
            (self.noted, self.sounding) = (false, keys.sounding());
        }
    }

    // ---- 始まり ----

    /// メインスレッド
    pub(crate) fn prepare(&mut self, rate: f64, channels: usize, offline: bool, host_values: &[f64]) -> Result<(), Trouble> {
        crate::math::choose();
        self.replay = None;
        self.rate = rate;
        self.channels = channels;
        self.beats_per_sample = 0.0;
        self.transport = Transport::default();
        self.stale = true;
        self.jump(host_values);
        self.core.knobs.prepare(rate);
        self.frame.knobs.prepare(rate);
        self.settle();
        self.core.prepare(rate, channels, offline);
        if self.core.latency() as f64 > rate * LONGEST_LATENCY {
            return Err(Trouble::TooLate);
        }
        self.frame.prepare(rate, channels, self.core.latency());
        if let Some(wire) = &self.wire {
            wire.prepare(rate, self.core.latency());
        }
        let worth = match self.plan.usage {
            Use::Never => false,
            Use::WhenHeavy => self.plan.cost >= WORTH,
            Use::Always => true,
        };
        self.core.reset();
        self.core.start_over(); // Replay::new() が、残る長さを聞く
        if self.can_replay && !offline && worth {
            self.replay = Some(Box::new(Replay::new(&self.core, rate, channels, self.sidechain, self.plan)?));
        }
        self.reset();
        Ok(())
    }

    /// 届いた変化も、つなぐ途中の動きも、今すぐ目標の値にする
    fn settle(&mut self) {
        for (inbox, knobs) in [(&mut self.core.inbox, &mut self.core.knobs), (&mut self.frame.inbox, &mut self.frame.knobs)] {
            knobs.settle(|i| inbox.wanted(i));
            inbox.clear();
        }
    }

    pub(crate) fn reset(&mut self) {
        self.settle();
        self.core.start_over();
        if let Some(replay) = &mut self.replay {
            replay.restart(&self.core);
        }
        self.frame.reset();
        (self.phase, self.quiet, self.count) = (0, 0, -1);
        (self.grid_quiet, self.trusted) = (true, true);
        (self.cut, self.placed, self.broken) = (false, false, false);
        self.state = if self.frame.is_resting() { State::Bypassed } else { State::Running };
        if self.keys.is_some() {
            self.forget_notes(Event::Stop);
            *self.core.wheels() = Wheels::default();
        }
        self.read_tail();
    }

    fn read_tail(&mut self) {
        self.tail_tempo = self.transport.tempo;
        let tail = self.replay.as_ref().map_or_else(|| self.core.tail(), |r| r.tail(&self.core));
        self.tail = tail.max(0.0); // NaN も 0 になる
    }

    // ---- 曲の位置 ----

    /// 次に run() する音の、曲の中の位置。
    /// 再生している間、格子は曲の頭から数える。同じ所を何度再生しても、同じ区切りで計算するため。
    /// 位置が飛んだら、そこで新しい格子を始める
    #[inline]
    pub(crate) fn place(&mut self, p: &Place) {
        // ホストが変な値を渡しても、製品には届けない
        let finite = |v: f64| if v.abs() < FAR_BEAT { v } else { 0.0 };
        let t = &p.transport;
        let meter = (1..=64).contains(&t.numerator) && (1..=64).contains(&t.denominator);
        let t = Transport {
            playing: t.playing,
            tempo: if t.tempo >= 1.0 && t.tempo <= 1000.0 { t.tempo } else { 0.0 },
            beat: finite(t.beat),
            bar: finite(t.bar),
            numerator: if meter { t.numerator } else { 4 },
            denominator: if meter { t.denominator } else { 4 },
        };
        self.transport = t;
        self.beats_per_sample = if t.playing { t.tempo / 60.0 / self.rate } else { 0.0 };
        self.bar = if p.has_bar && t.playing { 4.0 * f64::from(t.numerator) / f64::from(t.denominator) } else { 2.0 * FAR_BEAT };

        self.locate(p.sample.filter(|s| t.playing && s.unsigned_abs() <= FARTHEST));

        // 次の音から新しい格子なら、製品に見せる分もここで書く。書いたばかりの値を head() で読んで写すと、CPU が待たされる
        self.stale = self.replay.is_some() || (self.phase != 0 && !self.cut);
        if !self.stale {
            self.core.place(&t);
        }
    }

    #[inline]
    fn locate(&mut self, sample: Option<i64>) {
        let Some(sample) = sample else {
            self.placed = false;
            self.trusted = true;
            return;
        };
        // 1 格子より小さいずれは、ホストの丸めとみなして数え続ける。
        // 続けて 2 回飛んだときは、位置を信用せず、また普通に進むようになるまで待つ
        let first = !self.placed;
        let steady = !first && (sample - self.song).abs() < GRID as i64;
        if !steady {
            self.song = sample;
        }
        if (steady || self.trusted) && (!steady || self.phase != in_grid(self.song)) {
            self.cut = self.cut || self.phase != 0 || in_grid(self.song) != 0;
            self.phase = in_grid(self.song);
        }
        self.placed = true;
        self.trusted = first || steady;
    }

    /// `time` 以降の、最初の格子の頭
    pub(crate) fn next_head(&self, at: usize, time: usize) -> usize {
        if self.cut && time <= at {
            return at;
        }
        let first = at + (GRID - self.phase) % GRID;
        if time <= first { first } else { first + (time - first).div_ceil(GRID) * GRID }
    }

    /// 次の音の格子が、曲の頭から数えて何番目か。曲の位置と格子がそろっていなければ NOWHERE
    fn grid(&self) -> i64 {
        if !self.placed || self.phase != in_grid(self.song) {
            return NOWHERE;
        }
        grid_of(self.song)
    }

    // ---- 格子の頭 ----

    /// `quiet` 個の格子のあいだ入力が無音なら、残っている音はもうない。
    /// 音が鳴り終わるまで格子ごとに確かめるので、切り上げ（ceil）を使わない。整数が x 以上なら、x を切り上げた数以上でもある
    #[inline]
    fn is_over(&self, quiet: u32, seconds: f64) -> bool {
        let s = seconds.max(0.0); // NaN も 0 になる
        s < FOREVER && f64::from(quiet) - (self.core.latency().div_ceil(GRID) + 1) as f64 >= s * self.rate / GRID as f64
    }
    fn quiet_for(&self, seconds: f64) -> bool {
        self.is_over(self.quiet, seconds)
    }
    /// [`Engine::is_calm`] で動いているとき、次の格子の頭で休みに入るか
    #[inline]
    fn rests_next(&self) -> bool {
        let quiet = self.quiet.saturating_add(1);
        self.grid_quiet && self.is_over(quiet, self.frame.memory()) && self.is_over(quiet, self.core.memory())
    }

    fn can_rest(&self) -> bool {
        match self.state {
            State::Silent => return false,
            State::Bypassed => return self.quiet_for(0.0),
            State::Running => {}
        }
        if !self.quiet_for(self.frame.memory()) {
            return false;
        }
        match self.replay.as_ref().map_or(Rest::Ask, |r| r.rest()) {
            Rest::Ask => self.quiet_for(self.core.memory()),
            Rest::Wait => false,
            Rest::Now => true,
        }
    }

    fn head(&mut self) {
        (self.cut, self.broken) = (false, false);
        self.quiet = if self.grid_quiet { self.quiet.saturating_add(1) } else { 0 };
        self.grid_quiet = true;
        self.cross_bar();
        if self.stale {
            self.core.place(&self.transport);
            self.stale = self.replay.is_some(); // 計算し直すときに、前の位置を見せることがある
        } else {
            self.core.advance(self.transport.beat, self.transport.bar);
        }
        let grid = self.number();
        let before = self.state;
        if self.quiet != 0 && self.can_rest() {
            self.state = State::Silent;
            self.frame.sleep();
        }

        let turned = self.frame.knobs.take(&mut self.frame.inbox);
        if self.frame.is_resting() && !self.frame.bypassed() {
            self.frame.woke();
        }
        if turned || self.frame.is_busy() {
            self.frame.grid();
        }
        if self.state != State::Silent {
            let returns = self.state == State::Bypassed;
            self.state = if self.frame.is_resting() { State::Bypassed } else { State::Running };
            if self.state == State::Bypassed && self.sounding | u32::from(self.noted) != 0 {
                self.forget_notes(Event::Bypass);
            }
            if returns && self.state == State::Running {
                self.core.knobs.tell_all(true);
                self.core.start_over();
                if let Some(replay) = &mut self.replay {
                    replay.restart(&self.core);
                }
            }
        }
        let running = self.state == State::Running;
        if running && self.pressing {
            self.hand_over();
        }
        let grid = if running && self.replay.is_some() { grid } else { NOWHERE };
        let moved = match &mut self.replay {
            Some(replay) if running => replay.head(&mut self.core, self.phase, grid, &self.transport),
            replay => {
                if let Some(replay) = replay
                    && before == State::Running
                {
                    replay.leave(&mut self.core, self.state == State::Silent);
                }
                let moved = self.core.knobs.take(&mut self.core.inbox); // 計算を休んでいても、つまみは進めておく
                if !running {
                    return;
                }
                self.core.control();
                moved
            }
        };
        if std::mem::take(&mut self.handed) {
            self.core.press(0);
        }
        if moved || self.transport.tempo != self.tail_tempo {
            self.read_tail();
        }
    }

    /// 音が戻った。休みに入った時点で音の記憶は −120 dB 以下なので、空の状態から始める。
    /// 格子の途中なら、頭までさかのぼって無音を入れ、区切り方が違っても同じ音にする
    #[inline(never)]
    fn wake(&mut self) {
        self.state = if self.frame.is_resting() { State::Bypassed } else { State::Running };
        if self.state == State::Bypassed {
            return;
        }
        self.core.knobs.tell_all(false);
        self.core.start_over();
        let grid = self.grid();
        if let Some(replay) = &mut self.replay {
            replay.restart(&self.core);
            replay.wake(&mut self.core, self.phase, grid, &self.transport, self.side_on);
            self.read_tail();
            return;
        }
        if self.pressing {
            self.hand_over();
        }
        self.core.control();
        if std::mem::take(&mut self.handed) {
            self.core.press(0);
        }
        self.read_tail();
        if self.phase == 0 {
            return;
        }
        let zeros = [0.0; GRID];
        let silent = std::array::from_fn(|c| if c < self.channels { &zeros[..self.phase] } else { &[][..] });
        let [l, r] = &mut self.spare.0;
        let out = [&mut l[..self.phase], if self.channels > 1 { &mut r[..self.phase] } else { &mut [] }];
        self.core.process(silent, self.side_on.then_some(silent), out, 0);
    }

    // ---- 音 ----

    /// 格子の `phase` 番目から `frames` 個を計算する。
    /// `CALM` は、[`Engine::is_calm`] で、動いていて、この格子の頭で休みに入らないとき。答えは変わらず、確かめることが減る
    #[inline]
    fn step<const CALM: bool>(&mut self, io: &Io, at: usize, phase: usize, frames: usize) {
        let starts = phase == 0 || self.cut;
        if !CALM
            && starts
            && let Some(replay) = &mut self.replay
        {
            replay.turn(&mut self.core);
        }
        // 鍵が押されている間は、入力がなくても休まない
        let sound = self.receive(io, at, phase, frames) | self.sounding | u32::from(self.noted);
        if CALM {
            self.calm_head();
        } else if starts {
            self.head();
        }
        if sound != 0 {
            self.grid_quiet = false;
            if !CALM && self.state == State::Silent {
                self.wake();
            }
        }
        if !CALM && self.noted {
            self.tell_notes();
        }
        self.piece::<CALM>(io, at, phase, frames);
        if !CALM && self.watched {
            self.tell(io, at, phase, frames);
        }
        self.pass(phase, frames);
    }
    /// 時間を進める
    #[inline(always)]
    fn pass(&mut self, phase: usize, frames: usize) {
        self.phase = if phase + frames < GRID { phase + frames } else { 0 };
        self.song += frames as i64;
        self.transport.beat += self.beats_per_sample * frames as f64;
    }
    /// 届いた音を写す。無音なら 0 を返す
    #[inline(always)]
    fn receive(&mut self, io: &Io, at: usize, phase: usize, frames: usize) -> u32 {
        let rows = match &mut self.replay {
            Some(replay) => replay.rows_mut(), // 過ぎた音を取っておく場所に、じかに受け取る
            None => &mut self.rows,
        };
        // 入力を写しながら、壊れた値と無音を調べる。写すので、ホストが入力と出力に同じ場所を渡してもよい
        let range = phase..phase + frames;
        let (input, side) = rows.0.split_at_mut(self.channels);
        // SAFETY: Io::new() の約束どおり、at から frames 個を読める
        let mut sound = unsafe { take(io.input, at, input, range.clone()) };
        self.side_on = !io.side.is_empty();
        if self.side_on {
            // SAFETY: 同じく
            sound |= unsafe { take(io.side, at, &mut side[..self.channels], range.clone()) };
            if self.channels == 1
                && let Some(&right) = io.side.get(1)
                && !right.is_null()
            {
                // SAFETY: 同じく
                sound |= unsafe { average(right.add(at), &mut side[0][range]) };
            }
        }
        sound
    }

    /// `from` から `to` まで計算する。着いた所を返す。
    /// 製品が write() した値が効く時刻に着いたら、そこでホストに伝えられるように、`to` の前でも止まる
    pub(crate) fn run(&mut self, io: &Io, from: usize, to: usize) -> usize {
        let mut at = from;
        while at < to {
            let frames = (GRID - self.phase).min(to - at);
            // ほとんどの格子では、何も起きない。そのときは、起きたことに備える処理を全部省く
            let mut done = 0;
            if frames == GRID && self.is_calm() {
                done = match self.state {
                    _ if self.noted => 0,
                    State::Silent => self.doze(io, at, to),
                    _ if self.pressing => 0,
                    _ => self.stride(io, at, to),
                };
            }
            if done == 0 {
                self.careful_step(io, at, frames);
                done = frames;
            }
            at += done;
            if self.has_writes() {
                break;
            }
        }
        at
    }
    /// 何が起きてもよい形で進める。run() に混ぜると、何も起きないときの分まで遅くなる
    #[inline(never)]
    fn careful_step(&mut self, io: &Io, at: usize, frames: usize) {
        self.step::<false>(io, at, self.phase, frames);
    }
    /// 次の格子の頭で、枠のつまみも、曲の位置の飛びも、記憶も、窓も、気にしなくてよい
    #[inline]
    fn is_calm(&self) -> bool {
        self.phase == 0 && !self.cut && !self.stale && !self.watched && self.replay.is_none() && self.frame.is_calm()
    }
    /// 動いているとき、[`Engine::is_calm`] のまま行ける格子を続けて進める。進めた長さを返す。
    /// 音が止んでから休みに入るまでの、響きが残っている間もここを通る
    #[inline]
    fn stride(&mut self, io: &Io, from: usize, to: usize) -> usize {
        let mut at = from;
        while to - at >= GRID && self.state == State::Running && !self.rests_next() {
            #[cfg(test)]
            (self.short[0] += 1);
            self.step::<true>(io, at, 0, GRID);
            at += GRID;
            if self.has_writes() {
                break;
            }
        }
        at - from
    }
    /// 休んでいるとき、無音の格子を続けて進める。進めた長さを返す
    #[inline(never)]
    fn doze(&mut self, io: &Io, from: usize, to: usize) -> usize {
        // SAFETY: Io::new() の約束どおり、`to` までを読める
        let silent = |at| io.input.iter().chain(io.side).all(|x| x.is_null() || unsafe { read_bits(x.add(at)) } == 0);
        let mut at = from;
        while to - at >= GRID && self.core.is_calm() && silent(at) {
            #[cfg(test)]
            (self.short[1] += 1);
            self.count += 1;
            self.pass(0, GRID); // 小節をまたいだ分は、次に音が来たときの head() が、まとめて数える
            at += GRID;
        }
        for c in 0..io.output.len() {
            // SAFETY: Io::new() の約束の範囲の中。1 つずつ借りる
            if let Some(out) = unsafe { io.out(c, from, at - from) } {
                out.fill(0.0);
            }
        }
        at - from
    }

    #[inline(always)]
    fn piece<const CALM: bool>(&mut self, io: &Io, at: usize, phase: usize, frames: usize) {
        for c in self.channels..io.output.len() {
            // SAFETY: Io::new() の約束の範囲の中。チャンネルごとに別の場所。すぐ下の 2 つも同じ
            if let Some(extra) = unsafe { io.out(c, at, frames) } {
                extra.fill(0.0);
            }
        }
        let Engine { core, frame, replay, rows, spare, channels, side_on, .. } = self;
        let (channels, side_on) = (*channels, *side_on);
        let [l, r] = &mut spare.0;
        // SAFETY: すぐ上と同じ
        let mut out = unsafe {
            [
                io.out(0, at, frames).unwrap_or(&mut l[..frames]),
                if channels > 1 { io.out(1, at, frames).unwrap_or(&mut r[..frames]) } else { &mut [] },
            ]
        };
        if !CALM && self.state == State::Silent {
            silence(&mut out);
            frame.rest(frames);
            return;
        }
        self.sounded = true;
        #[inline(always)]
        fn dry(rows: &Rows, channels: usize, phase: usize, frames: usize) -> Lanes<'_> {
            lanes(rows, 0, channels, phase, frames)
        }
        let late = !CALM && frame.is_late();
        if late {
            frame.delay(&dry(replay.as_ref().map_or(&*rows, |r| r.rows()), channels, phase, frames)[..channels]);
        }
        if !CALM && self.state == State::Bypassed {
            let input = dry(replay.as_ref().map_or(&*rows, |r| r.rows()), channels, phase, frames);
            for (c, out) in out.iter_mut().take(channels).enumerate() {
                out.copy_from_slice(if late { frame.delayed(c, frames) } else { input[c] });
            }
            return;
        }
        if !CALM && self.broken {
            silence(&mut out);
            frame.rest(frames);
            return;
        }
        match replay {
            Some(replay) if !CALM => replay.process(core, out.each_mut().map(|x| &mut **x), phase, side_on),
            _ => {
                let side = side_on.then(|| lanes(rows, channels, channels, phase, frames));
                core.process(dry(rows, channels, phase, frames), side, out.each_mut().map(|x| &mut **x), phase);
            }
        }
        let mut fine = is_fine(&out[..channels], frames);
        if !CALM && fine && !frame.is_idle() {
            let input = dry(replay.as_ref().map_or(&*rows, |r| r.rows()), channels, phase, frames);
            frame.apply(&mut out[..channels], (!late).then_some(&input[..channels]), phase);
            fine = is_fine(&out[..channels], frames);
        }
        if !fine {
            silence(&mut out);
            self.broke();
        }
    }

    /// 窓に、今の音と、製品が見せた値を届ける
    #[inline(never)]
    fn tell(&self, io: &Io, at: usize, phase: usize, frames: usize) {
        let Some(wire) = &self.wire else { return };
        let right = self.channels - 1; // モノなら、左と同じ
        let input = lanes(self.replay.as_ref().map_or(&self.rows, |r| r.rows()), 0, self.channels, phase, frames);
        wire.hear(0, input[0], input[right]);
        // SAFETY: Io::new() の約束の範囲の中。piece() が借りた分は、もう終わっている。左右は別の場所で、モノなら 1 つだけを読む
        let out = |c: usize| unsafe { io.out(c, at, frames) }.map_or(&self.spare.0[c][..frames], |x| &*x);
        let left = out(0);
        wire.hear(1, left, if right == 0 { left } else { out(right) });
        if phase + frames == GRID {
            wire.show(|i| self.shown(i));
        }
    }
    /// 製品が窓に見せた値。製品の音を出していなければ None
    fn shown(&self, i: usize) -> Option<f32> {
        if self.state != State::Running || self.broken {
            return None;
        }
        match &self.replay {
            Some(replay) => replay.shown(&self.core, i),
            None => self.core.shown().get(i).map(Cell::get),
        }
    }
    /// 今、音量をどれだけ下げているか（dB、プラス）。見せない製品なら None
    pub(crate) fn dropping(&self) -> Option<f32> {
        self.drop.map(|i| self.shown(i).unwrap_or(0.0))
    }

    /// 製品が壊れた値を出した。この格子の残りを無音にし、次の格子の頭から、空の状態でやり直す
    #[cold]
    fn broke(&mut self) {
        self.core.reset();
        if let Some(replay) = &mut self.replay {
            replay.quit(&mut self.core);
        }
        self.core.knobs.tell_all(true);
        self.broken = true;
        self.faults = self.faults.saturating_add(1);
    }

    /// ブロックの途中で、次の小節に入ったか
    #[inline(always)]
    fn cross_bar(&mut self) {
        let Transport { beat, bar, .. } = self.transport;
        if beat - bar >= self.bar - NEAR_BAR {
            let bar = bar + ((beat - bar + NEAR_BAR) / self.bar).floor() * self.bar;
            (self.transport.beat, self.transport.bar) = (beat.max(bar), bar);
        }
    }
    /// 格子の番号を、製品に教える
    #[inline(always)]
    fn number(&mut self) -> i64 {
        self.count += 1;
        let grid = self.grid();
        self.core.count(if grid == NOWHERE { self.count } else { grid });
        grid
    }
    /// head() のうち、[`Engine::is_calm`] で動いているときに要る分
    #[inline(always)]
    fn calm_head(&mut self) {
        self.broken = false;
        self.quiet = if self.grid_quiet { self.quiet.saturating_add(1) } else { 0 };
        self.grid_quiet = true;
        self.cross_bar();
        self.core.advance(self.transport.beat, self.transport.bar);
        self.number();
        let moved = self.core.knobs.take(&mut self.core.inbox);
        self.core.control();
        if moved || self.transport.tempo != self.tail_tempo {
            self.read_tail();
        }
    }
    pub(crate) fn begin_block(&mut self, frames: usize) {
        self.sounded = false;
        self.watched = self.wire.as_ref().is_some_and(|wire| wire.is_watched());
        if let Some(replay) = &mut self.replay {
            replay.begin_block(frames);
        }
    }
    /// 今は計算を休んでいる
    pub(crate) fn is_resting(&self) -> bool {
        self.state == State::Silent
    }
    /// begin_block() のあと、無音でない音を出したかもしれない
    pub(crate) fn has_sounded(&self) -> bool {
        self.sounded
    }
}

/// 足りないチャンネルには、最後のチャンネルを使う（モノのサイドチェーンなど）。無音なら 0 を返す
///
/// # Safety
/// `from` の null でないポインターからは、`at` から `range` の長さだけ読める
#[inline(always)]
unsafe fn take(from: &[*const f32], at: usize, rows: &mut [[f32; GRID]], range: std::ops::Range<usize>) -> u32 {
    let mut all = 0;
    for (c, row) in rows.iter_mut().enumerate() {
        let to = &mut row[range.clone()];
        let x = from.get(c).or(from.last()).copied().unwrap_or(std::ptr::null());
        if x.is_null() {
            to.fill(0.0);
            continue;
        }
        // SAFETY: 呼ぶ側の約束どおり
        let bits = unsafe { copy_bits(x.add(at), to) };
        if bits >= LOUD {
            remove_broken(to);
        }
        all |= bits;
    }
    all
}

/// `rows` の `first` 番目からの、チャンネルごとの音。使わないチャンネルは空
#[inline(always)]
fn lanes(rows: &Rows, first: usize, channels: usize, phase: usize, frames: usize) -> Lanes<'_> {
    let lane = |c: usize| &rows.0[c][phase..phase + frames];
    [lane(first), if channels > 1 { lane(first + 1) } else { &[] }]
}

#[inline(always)]
fn is_fine(out: &[&mut [f32]], frames: usize) -> bool {
    let mut all = 0;
    for x in out {
        all |= bits_of(&x[..frames]);
    }
    all < LOUD || !out.iter().any(|x| has_broken(x))
}

fn silence(out: &mut [&mut [f32]]) {
    for x in out {
        x.fill(0.0);
    }
}
