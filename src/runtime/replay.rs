//! 2 回目から計算しない（docs/spec.md 8.3）。
//! 曲の同じ所で、直前の音と設定が前と同じなら、製品を呼ばずに、覚えた音を返す。その間、製品は停めておく。
//! 違ったら、停めた所の続きか、直前の音を計算して今の位置に追いつき、なめらかに移る

use crate::effect::{GRID, MAX_CHANNELS, Transport};
use crate::memory::NoMemory;
use crate::runtime::core::Core;
use crate::runtime::hint::fetch;
use crate::runtime::knobs::Change;
use crate::runtime::print::{Chain, SALT, Stamp, mix, print_of};
use crate::runtime::reels::{Cabinet, Given, History, Moment, NOWHERE, Note, Past, REEL, REST, Reel, Seat, Supply, Warehouse};
use std::cell::Cell;
use std::sync::Arc;
use std::time::Instant;

/// 1 格子の計算がこの秒数より短い製品は、覚えても得が少ない
pub(crate) const WORTH: f64 = 0.8e-6;

const PROOF: i64 = 8; // 何格子続けて音が合えば、覚えた音を信用するか
const SPARE: i64 = 64; // 見通しの余裕。次のブロックが長くなると、計算に戻るのに要る格子が増える
const STRANGE: i64 = 4096; // 指紋は同じなのに音が違う格子が、これだけたまったら使うのをやめる
const LONGEST: f64 = 30.0; // memory() がこの秒数より長い製品には使わない
const SHARE: f64 = 0.3; // 追いつく計算に使ってよい、音の長さに対する割合
const FADE_SECONDS: f64 = 0.005;
const HOLD_SECONDS: f64 = 10.0; // 見る長さを短くするまでに待つ時間
const PROMISE: f64 = 0.020; // 変えてから、新しい音に移り終わるまで
const LONG_PROMISE: f64 = 0.200; // 同じく、memory() が 1 秒を超える製品
const SAME: f32 = 1e-6; // 覚えた音と同じとみなす差（−120 dB）
const CLOSE: f32 = 1e-5; // memory() の秒数が足りているとみなす差（−100 dB）
const TOO_FAR: i64 = 1 << 24; // 音の記憶が長すぎて、追いつけない

/// 記憶を使うか
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Use {
    Never,
    WhenHeavy,
    Always,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Plan {
    pub usage: Use,
    pub cost: f64,    // 1 格子の計算にかかる秒数。Engine::weigh() で量っておく
    pub pace: i64,    // 1 格子の間に、何格子ぶん計算し直してよいか。0 なら、時間を計って決める
    pub reels: usize, // 何巻きまで持ってよいか。0 なら、倉庫番が決める（direct のときだけ効く）
    pub direct: bool, // 倉庫番のスレッドを使わず、その場でメモリを用意する（試験用）
}

impl Default for Plan {
    fn default() -> Self {
        Plan { usage: Use::WhenHeavy, cost: 0.0, pace: 0, reels: 0, direct: false }
    }
}

/// 入力が無音のとき、計算を休んでよいか。`Ask` なら、製品の memory() で決める
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Rest {
    Ask,
    Wait,
    Now,
}

/// 今の格子に届いた音。上から順に、入力のチャンネル、サイドチェーンのチャンネル
#[repr(C, align(64))]
pub(crate) struct Rows(pub [[f32; GRID]; MAX_CHANNELS * 2]);

/// 計算した音
#[derive(Clone, Copy)]
#[repr(C, align(64))]
struct Fresh([[f32; GRID]; MAX_CHANNELS]);

/// 今の音の出どころ
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Source {
    Core, // 計算
    Tape, // 覚えた音
    Old,  // 追いつくまでの、前の音
}

/// 覚えた道の続き
#[derive(Clone, Copy)]
struct Trail {
    grid: i64,
    stamp: Stamp,
    id: u32,
}
const LOST: Trail = Trail { grid: NOWHERE, stamp: Stamp::EMPTY, id: 0 };

/// 覚えた 1 格子の居場所
#[derive(Clone, Copy, PartialEq, Eq)]
struct Slot {
    seat: Seat,
    at: usize,
}

/// 製品が止まっている所
#[derive(Clone, Copy)]
struct Park {
    before: Stamp,
    after: Stamp,
    print: u64,
    n: i64,    // 格子の通し番号
    to: usize, // 格子の何番目か
}
const NO_PARK: Park = Park { before: Stamp::EMPTY, after: Stamp::EMPTY, print: 0, n: 0, to: 0 };

#[derive(Clone, Copy)]
struct Visit {
    place: i64,
    time: i64,
}

pub(crate) struct Replay {
    rate: f64,
    channels: usize,
    lanes: usize,
    plan: Plan,
    cost: f64,  // 1 格子の計算にかかる秒数
    reach: i64, // つまみの今の値に影響する、いちばん古い変化までの格子の数
    on: bool,
    active: bool,
    misled: bool,
    spared: u64,

    // 倉庫番との受け渡し
    supply: Arc<Supply>,
    given: Given, // direct のときだけ使う
    keeper: Option<Arc<Warehouse>>,

    // 過ぎた格子の輪。n が今の格子の通し番号で、oldest から今までが、今の音に影響する
    history: Option<Box<History>>,
    n: i64,
    oldest: i64,
    index: usize,
    changed: u32,
    now: Moment, // 今の格子
    chain: Chain,
    seconds: f64, // 製品が最後に答えた音の記憶と、遅延と、それに要る格子の数
    latency: usize,
    asks: i64,
    need: i64,   // 何格子前までを見るか。古いほうの reach 個は、つまみの動きにしか影響しない
    recent: i64, // need より短くて済むようになってからの、いちばん長い長さと、過ぎた格子の数
    calm: i64,
    usable: bool, // 追いつく計算が、約束の時間に収まるか
    begins: bool, // 次に開く格子が、始まりになるか
    marked: bool,
    thin: bool, // 範囲が、まだ足りない
    called: bool, // 計算に戻ったら、やめる
    open: bool,
    sealed: bool,
    targets: u64,     // つまみの目標の指紋
    goals: Vec<f64>,  // つまみの今の目標
    before: Vec<f64>, // oldest の直前の目標
    then: Vec<f64>,   // さかのぼった所の目標

    // 覚えた音
    cabinet: Cabinet,
    visits: Vec<Visit>, // 曲のどこを、いつ通ったか
    place: i64,         // 今の場所
    since: Option<i64>, // 前に通ってからの時間。初めてなら None
    last: Option<Slot>, // 1 つ前の格子
    timed: u64,         // 時間を量る番を数える。64 格子に 1 回

    // 音の流れ
    source: Source,
    slot: Option<Slot>,  // 今の格子の音。前に通った道から見当を付けたもの
    found: Option<Slot>, // 同じく、届いたものを確かめて見つけたもの
    old: Option<Slot>,
    heard: Option<Slot>, // 今出した音。計算したものなら None
    ahead_trail: Trail, // 見通した先
    trail: Trail,       // 間に鳴らす音の続き
    ahead: i64,         // この先、同じ音が来れば覚えた音で行ける格子の数
    endless: bool,      // 休みに入るところまで続いている
    agree: i64,
    strange: i64,
    here: Park, // 終わった格子
    park: Park, // 製品を停めた所。ここにまた来たら、計算し直さずに続きを計算できる
    chasing: bool,
    told: bool,
    doubt: bool,
    short: bool,  // 追いついている間に、見る長さが伸びた
    played: bool, // 間に鳴らす音を、もう出した
    at: i64,      // 追いつきで次に計算する格子
    right: i64,   // 正しい音になる最初の格子
    allow: i64,
    near: i64,
    budget: f64,
    fade: usize,
    fade_len: usize,

    rows: Rows,
    fresh: Fresh,
}

fn place_of(grid: i64) -> i64 {
    grid.div_euclid(REEL as i64)
}
fn seat_of(grid: i64) -> usize {
    grid.rem_euclid(REEL as i64) as usize
}
fn grid_of(reel: &Reel, at: usize) -> i64 {
    reel.place * REEL as i64 + at as i64
}
fn trail_of(note: &Note) -> Trail {
    Trail { grid: note.next, stamp: note.after, id: note.next_id }
}

/// 計算の端数で指紋が変わらないように、細かい桁を落とす
fn rounded(v: f64, scale: f64) -> u64 {
    (v * scale).round() as i64 as u64
}
const FINE: f64 = 4_294_967_296.0;
fn print_of_goal(knob: usize, goal: f64) -> u64 {
    mix(rounded(goal, FINE) ^ SALT[0], (knob as u64 + 1).wrapping_mul(SALT[1]))
}

/// 1 格子に届いた音を、製品に通す。`out` の長さだけ計算する
#[inline]
fn compute(core: &mut Core, channels: usize, rows: &[[f32; GRID]], side_on: bool, out: [&mut [f32]; MAX_CHANNELS], from: usize) {
    let frames = out[0].len();
    let lane = |first: usize| -> [&[f32]; MAX_CHANNELS] { std::array::from_fn(|c| if c < channels { &rows[first + c][from..from + frames] } else { &[][..] }) };
    let side = side_on.then(|| lane(channels));
    core.process(lane(0), side, out, from);
}

impl Fresh {
    /// `from` から `to` までの場所
    fn part(&mut self, channels: usize, from: usize, to: usize) -> [&mut [f32]; MAX_CHANNELS] {
        let [l, r] = &mut self.0;
        [&mut l[from..to], if channels > 1 { &mut r[from..to] } else { &mut [] }]
    }
    fn whole(&self) -> [&[f32]; MAX_CHANNELS] {
        [&self.0[0], &self.0[1]]
    }
}

impl Drop for Replay {
    fn drop(&mut self) {
        if let Some(keeper) = &self.keeper {
            keeper.leave(&self.supply);
        }
    }
}

// ---- 始まりと終わり ---------------------------------------------------------

impl Replay {
    /// メインスレッド。製品の prepare() と reset() が済んでから作る
    pub(crate) fn new(core: &Core, rate: f64, channels: usize, sidechain: bool, plan: Plan) -> Result<Self, NoMemory> {
        let lanes = if sidechain { channels * 2 } else { channels };
        let knobs = core.knobs.len();
        let transport = Transport::default();
        let now = Moment { before: Stamp::EMPTY, grid: NOWHERE, count: 0, transport, past: Past::default(), from: 0, to: 0, side_on: false, whole: false };
        let mut r = Replay {
            rate, channels, lanes, plan, cost: plan.cost.max(1e-9), reach: core.knobs.reach() as i64,
            on: true, active: false, misled: false, spared: 0,
            supply: Arc::new(Supply::new(rate, channels, lanes, knobs, core.shown().len())), given: Given::default(), keeper: None,
            history: None, n: 0, oldest: 0, index: 0, changed: 0, now, chain: Chain::default(),
            seconds: -1.0, latency: 0, asks: 0, need: 0, recent: 0, calm: 0,
            usable: false, begins: false, marked: false, thin: true, open: false, sealed: false,
            targets: 0, goals: vec![0.0; knobs], before: vec![0.0; knobs], then: vec![0.0; knobs],
            cabinet: Cabinet::new(), visits: vec![Visit { place: NOWHERE, time: 0 }; 4096], place: NOWHERE, since: None, last: None, timed: 0,
            called: false, source: Source::Core, slot: None, found: None, old: None, heard: None, ahead_trail: LOST, trail: LOST, ahead: 0, endless: false, agree: 0, strange: 0,
            here: NO_PARK, park: NO_PARK, chasing: false, told: false, doubt: false, short: false, played: false,
            at: 0, right: 0, allow: 0, near: 1, budget: 0.0, fade: 0, fade_len: ((rate * FADE_SECONDS) as usize).max(1),
            rows: Rows([[0.0; GRID]; MAX_CHANNELS * 2]), fresh: Fresh([[0.0; GRID]; MAX_CHANNELS]),
        };
        r.measure(core);
        if r.usable {
            r.history = Some(Box::new(History::new(r.room(), lanes, knobs)?));
        }
        if !plan.direct {
            match Warehouse::open() {
                Ok(keeper) => {
                    keeper.join(Arc::clone(&r.supply));
                    r.keeper = Some(keeper);
                }
                Err(_) => r.on = false, // 倉庫番のスレッドを作れない。覚えずに、いつもどおり計算する
            }
        }
        r.begin_block(GRID);
        r.restart(core);
        Ok(r)
    }

    /// 音の記憶が `seconds` 秒、遅延が `latency` のとき、何格子前まで見れば、今の音を作り直せるか
    fn needed(&self, seconds: f64, latency: usize) -> i64 {
        if seconds.is_nan() || seconds >= LONGEST {
            return TOO_FAR;
        }
        self.reach + (seconds.max(0.0) * self.rate / GRID as f64).ceil() as i64 + latency.div_ceil(GRID) as i64 + 2 + PROOF
    }

    /// 輪に、何格子ぶんの場所を取るか
    fn room(&self) -> usize {
        (self.need + self.need / 4 + 16) as usize
    }

    /// 製品の設定が変わったかもしれない。見る長さを決め直す。設定で短くなっても、しばらくは長いほうに合わせておく。
    /// 長かったときの音がまだ残っているし、また長くなったとき、その間の古い音を読む製品もあるため（ディレイなど）
    fn measure(&mut self, core: &Core) {
        let (seconds, latency) = (core.memory(), core.latency());
        if !(seconds == self.seconds && latency == self.latency) {
            (self.seconds, self.latency) = (seconds, latency);
            self.asks = self.needed(seconds, latency);
        }
        let now = self.asks;
        if now >= self.need {
            if now > self.need && !self.chain.is_marked() {
                // 古い格子は、もう外してしまった
                (self.thin, self.short) = (true, true);
                if self.open {
                    self.now.whole = false;
                }
            }
            self.need = now;
            (self.recent, self.calm) = (0, 0);
        } else {
            self.recent = self.recent.max(now);
            self.calm += 1;
            if self.calm > self.need.max((HOLD_SECONDS * self.rate / GRID as f64) as i64) {
                self.need = self.recent;
                (self.recent, self.calm) = (0, 0);
            }
        }
        self.usable = self.need < TOO_FAR;
        if !self.usable || self.plan.usage == Use::Always {
            return;
        }
        let promise = if (self.work() * GRID as i64) as f64 <= self.rate { PROMISE } else { LONG_PROMISE };
        self.usable = self.work() as f64 * self.cost / SHARE + FADE_SECONDS <= promise;
    }

    /// 追いつくために、音を計算し直す格子の数
    fn work(&self) -> i64 {
        self.need - self.reach
    }

    /// 1 格子の計算にかかった時間。ほかの仕事に割り込まれて長く見えることがあるので、短いほうを信じる
    #[inline(never)]
    fn learn(&mut self, seconds: f64) {
        self.cost += (seconds - self.cost) * if seconds < self.cost { 0.25 } else { 0.05 };
    }

    fn fits(&self) -> bool {
        self.history.as_ref().is_some_and(|h| h.len() as i64 >= self.need + 4)
    }

    fn ready(&mut self) -> bool {
        if !self.on || !self.usable {
            return false;
        }
        if self.fits() {
            return true;
        }
        self.supply.ask_history(self.room());
        if self.plan.direct {
            self.supply.serve(&mut self.given, self.supply.quota());
        }
        false
    }

    /// 製品を reset() した。それより前の音は、もう関係ない
    pub(crate) fn restart(&mut self, core: &Core) {
        self.source = Source::Core;
        (self.chasing, self.doubt, self.endless, self.open) = (false, false, false, false);
        (self.fade, self.agree, self.ahead) = (0, 0, 0);
        (self.last, self.slot, self.found, self.old) = (None, None, None, None);
        self.trail = LOST;
        self.park = NO_PARK;
        self.begins = true;
        self.marked = core.knobs.arrived();
        self.need = 0; // 前の音はもう関係ないので、今の設定の長さから始める
        self.measure(core);
        self.active = self.ready();
    }

    /// 計算を休むか、Bypass になった
    pub(crate) fn leave(&mut self, core: &mut Core, rests: bool) {
        if !self.active {
            return;
        }
        if rests && let Some(last) = self.last {
            self.lead(last, REST, 0);
        }
        if self.chasing {
            core.knobs.settle(|i| self.goals[i]);
        }
        self.source = Source::Core;
        (self.chasing, self.open) = (false, false);
        self.fade = 0;
        self.last = None;
    }

    /// もう使わない
    #[inline(never)]
    fn stop(&mut self, core: &mut Core) {
        (self.on, self.called) = (false, false);
        self.supply.ask_reels(false);
        if self.chasing || self.source != Source::Core {
            // 製品は過去にいるので、空の状態から続ける
            core.reset();
            core.knobs.settle(|i| self.goals[i]);
            self.source = Source::Core;
            self.chasing = false;
            self.fade = 0;
        }
        if self.fade == 0 {
            (self.active, self.open) = (false, false);
        }
    }

    /// もう使わない。つなぎの途中でも、すぐにやめる
    pub(crate) fn quit(&mut self, core: &mut Core) {
        self.fade = 0;
        self.stop(core);
    }

    /// 製品が、押されたボタンのように、音とつまみのほかで変わる。覚えた音は、もう使えない。
    /// 音が途切れないように、計算に追いついてからやめる。まだなら false
    pub(crate) fn come_back(&mut self, core: &mut Core) -> bool {
        if self.active && (self.chasing || self.source != Source::Core) {
            self.called = true;
            return false;
        }
        self.stop(core);
        true
    }

    fn pace(&self) -> i64 {
        if self.plan.pace > 0 {
            return self.plan.pace;
        }
        (SHARE * GRID as f64 / self.rate / self.cost).clamp(2.0, 4096.0) as i64
    }

    pub(crate) fn begin_block(&mut self, frames: usize) {
        let (grids, pace) = (frames.div_ceil(GRID).min(4096) as i64, self.pace());
        self.allow = pace * grids.max(1);
        self.budget = SHARE * frames as f64 / self.rate;
        self.near = self.work() / (pace - 1).max(1) + 2 * grids + PROOF;
    }

    // ---- 試験と検査のため ----

    /// 計算せずに返した格子の数
    pub(crate) fn spared(&self) -> u64 {
        self.spared
    }
    #[cfg(test)]
    pub(crate) fn is_working(&self) -> bool {
        self.on
    }
    /// memory() の秒数より前の音が、まだ残っていた
    #[cfg(test)]
    pub(crate) fn is_misled(&self) -> bool {
        self.misled
    }

    // ---- 今の様子 ----

    /// 今の格子に届いた音
    #[inline]
    pub(crate) fn rows(&self) -> &Rows {
        &self.rows
    }
    /// それを入れる所
    #[inline]
    /// 今出した音のときに、製品が窓に見せた値。音がなければ None
    pub(crate) fn shown(&self, core: &Core, i: usize) -> Option<f32> {
        match self.heard {
            Some(s) => self.cabinet.reel(s.seat).shown(s.at).get(i).copied(),
            None if self.source == Source::Old => None,
            None => core.shown().get(i).map(Cell::get),
        }
    }
    pub(crate) fn rows_mut(&mut self) -> &mut Rows {
        &mut self.rows
    }

    pub(crate) fn rest(&self) -> Rest {
        if !self.active {
            return Rest::Ask;
        }
        match self.source {
            Source::Core if self.fade == 0 => Rest::Ask,
            // 前に通ったとき、ここで休んだか
            Source::Tape if self.last.is_some_and(|s| self.note(s).next == REST) => Rest::Now,
            _ => Rest::Wait,
        }
    }

    pub(crate) fn tail(&self, core: &Core) -> f64 {
        match self.slot {
            Some(slot) if self.source == Source::Tape => f64::from(self.note(slot).tail),
            _ => core.tail(),
        }
    }
}

// ---- 過ぎた格子 -------------------------------------------------------------

/// `n` 番目の格子が、輪の何番目か。`index` は `now` 番目のもの
fn index_of(index: usize, now: i64, n: i64, len: usize) -> usize {
    let back = (now - n) as usize;
    if index >= back { index - back } else { index + len - back }
}

impl Replay {
    fn history(&self) -> &History {
        self.history.as_ref().expect("輪がないまま動いている")
    }
    fn index_of(&self, n: i64) -> usize {
        index_of(self.index, self.n, n, self.history().len())
    }
    fn past(&self, n: i64) -> Past {
        self.history().pasts[self.index_of(n)]
    }
    /// 製品を停めてからの格子だけ
    fn moment(&self, n: i64) -> Moment {
        if n == self.n { self.now } else { self.history().moments[self.index_of(n)] }
    }
    fn window(&self) -> i64 {
        self.n - self.oldest + 1
    }

    /// 次の音から、新しい格子。このあと rows() に、届いた音を入れる
    pub(crate) fn turn(&mut self, core: &mut Core) {
        if self.open {
            self.open = false;
            if !self.sealed {
                // 途中で切れた
                self.seal(core);
                if self.source == Source::Core {
                    let fresh = self.fresh;
                    self.record(core, fresh.whole());
                } else if self.source == Source::Tape && !self.follow() {
                    self.stray(core);
                }
            }
            if self.source != Source::Core {
                self.keep();
            }
            self.n += 1;
            self.index = if self.index + 1 == self.history().len() { 0 } else { self.index + 1 };
        }
        if self.active && self.source == Source::Core && self.fade == 0 && !(self.on && self.usable && self.fits()) {
            self.active = false;
        }
        if !self.active {
            self.prepare_again();
        }
    }

    #[inline(never)]
    fn prepare_again(&mut self) {
        if self.on && self.usable {
            if let Some(history) = self.supply.history() {
                if let Some(old) = self.history.replace(history) {
                    self.supply.return_history(old);
                }
                self.index = 0;
            }
            if self.ready() {
                // 途中からなので、範囲がたまるまでは覚えない
                (self.active, self.begins) = (true, true);
                self.marked = false;
                self.last = None;
            }
        } else if !self.on && self.supply.can_return() && let Some(oldest) = self.cabinet.oldest() {
            self.supply.return_reel(self.cabinet.take(oldest));
        }
    }

    /// 製品を停めている間に届いたものは、追いつくときに使うので、取っておく
    fn keep(&mut self) {
        let history = self.history.as_mut().expect("輪がないまま動いている");
        history.moments[self.index] = self.now;
        history.rows_mut(self.index).copy_from_slice(&self.rows.0[..self.lanes]);
        let next = if self.index + 1 == history.len() { 0 } else { self.index + 1 };
        fetch(&history.moments[next..=next]);
        fetch(history.rows(next));
    }

    /// つまみの変化を置く場所を空ける
    #[inline(never)]
    fn make_room(&mut self, core: &mut Core, changes: usize) {
        let (size, changes) = (self.history().changes.len() as u32, changes as u32);
        let at = self.changed & (size - 1);
        if at + changes > size {
            self.changed = self.changed.wrapping_add(size - at); // 1 格子の分は、続けて置く
        }
        while self.oldest < self.n && self.changed.wrapping_add(changes).wrapping_sub(self.past(self.oldest).changes) > size {
            if self.source != Source::Core {
                if !self.chasing {
                    self.start_chase(core);
                }
                self.chase(core, true);
            }
            self.drop_oldest();
            self.thin = true;
        }
    }

    /// 今の格子を始める。`with_changes` なら、届いているつまみの変化を、この格子で効かせる
    fn open(&mut self, core: &mut Core, from: usize, grid: i64, t: &Transport, with_changes: bool) {
        if self.begins {
            self.begins = false;
            self.oldest = self.n;
            self.targets = 0;
            for (i, (goal, before)) in self.goals.iter_mut().zip(&mut self.before).enumerate() {
                *goal = core.knobs.goal(i);
                *before = *goal;
                self.targets = self.targets.wrapping_add(print_of_goal(i, *goal));
            }
            self.chain = if self.marked { Chain::start_from(mix(self.targets ^ SALT[2], SALT[3])) } else { Chain::start() };
            self.thin = !self.marked;
        }
        let seen = core.grid();
        let count = if with_changes { core.inbox.changes().len() } else { 0 };
        (self.now.before, self.now.whole) = (self.chain.stamp(), !self.thin);
        if count > 0 {
            self.make_room(core, count); // 追いつく計算をすることがある。そのとき、今の格子の before と whole も見る
            core.count(seen);
        }
        self.now = Moment {
            before: self.chain.stamp(), whole: !self.thin, grid, count: seen, transport: *t, from: from as u8, to: from as u8, side_on: false,
            past: Past { print: 0, changes: self.changed, count: count as u32 },
        };
        if count > 0 {
            let history = self.history.as_mut().expect("輪がないまま動いている");
            let at = self.changed as usize & (history.changes.len() - 1);
            history.changes[at..at + count].copy_from_slice(core.inbox.changes());
            self.changed = self.changed.wrapping_add(count as u32);
            for c in core.inbox.changes() {
                let knob = c.knob as usize;
                self.targets = self.targets.wrapping_add(print_of_goal(knob, c.goal)).wrapping_sub(print_of_goal(knob, self.goals[knob]));
                self.goals[knob] = c.goal;
            }
            core.inbox.clear();
        }
        self.open = true;
        self.sealed = false;
        if grid != NOWHERE && place_of(grid) != self.place {
            self.visit(place_of(grid));
        }
    }

    fn print_of(&self, core: &Core, m: &Moment) -> u64 {
        let mut h = self.targets ^ SALT[4];
        for c in self.history().changes_of(m.past) {
            let which = (u64::from(c.knob) * 2 + u64::from(c.jump)).wrapping_mul(SALT[2]).wrapping_add(SALT[3]);
            h = mix(h ^ rounded(c.goal, FINE), which) ^ mix(rounded(c.moved, FINE) ^ SALT[0], rounded(c.length, 1024.0) ^ SALT[1]);
        }
        if core.asked() {
            // 曲の位置で音が変わる製品
            let t = &m.transport;
            let part = |v: f64| rounded(v, 1_048_576.0);
            h = mix(h ^ part(t.beat), part(t.bar) ^ SALT[1]);
            h = mix(h ^ part(t.tempo), u64::from(t.numerator * 512 + t.denominator * 2 + u32::from(t.playing)) ^ SALT[2]);
        }
        if core.counted() {
            h = mix(h ^ m.count as u64, SALT[1] ^ SALT[3]);
        }
        let (from, to) = (m.from as usize, m.to as usize);
        if (from, to) != (0, GRID) {
            h = mix(h ^ (from * 64 + to) as u64, SALT[3]);
        }
        let lanes = if m.side_on { self.lanes } else { self.channels };
        self.rows.0[..lanes].iter().fold(h, |h, row| print_of(&row[from..to], h))
    }

    /// 格子の中身が全部そろった。指紋を作り、もう影響しない古い格子を外す
    fn seal(&mut self, core: &Core) {
        let print = self.print_of(core, &self.now);
        self.now.past.print = print;
        let index = self.index;
        self.history.as_mut().expect("輪がないまま動いている").pasts[index] = self.now.past;
        self.chain.add(print);
        self.sealed = true;
        self.found = match self.slot {
            _ if self.source != Source::Tape => None,
            Some(slot) if self.note(slot).print == print => Some(slot),
            _ => self.exact(&self.now).0,
        };
        self.trim();
        self.here = Park { before: self.now.before, after: self.chain.stamp(), print, n: self.n, to: self.now.to as usize };
    }

    fn trim(&mut self) {
        while self.window() > self.need {
            self.drop_oldest();
        }
        if self.window() >= self.history().len() as i64 - 1 {
            self.drop_oldest();
            self.thin = true;
        } else if self.window() >= self.need {
            self.thin = false;
        }
    }

    fn drop_oldest(&mut self) {
        let p = self.past(self.oldest);
        self.oldest += 1;
        self.chain.drop_oldest(p.print);
        if p.count > 0 {
            let history = self.history.as_ref().expect("輪がないまま動いている");
            carry(&mut self.before, history.changes_of(p));
        }
    }

    /// つまみを、`n` 番目の格子に入る前の状態に戻す
    fn rewind(&mut self, core: &mut Core, n: i64) {
        let from = self.oldest.max(n - self.reach.max(1)); // これより前の動きは、値に影響しない
        self.then.copy_from_slice(&self.before);
        let history = self.history.as_ref().expect("輪がないまま動いている");
        let changes = |n: i64| history.changes_of(history.pasts[index_of(self.index, self.n, n, history.len())]);
        for k in self.oldest..from {
            carry(&mut self.then, changes(k));
        }
        core.knobs.settle(|i| self.then[i]);
        for k in from..n {
            core.knobs.advance(changes(k));
        }
    }
}

/// つまみの目標を、変化のあとのものにする
fn carry(goals: &mut [f64], changes: &[Change]) {
    for c in changes {
        goals[c.knob as usize] = c.goal;
    }
}

// ---- 覚えた音 ---------------------------------------------------------------

impl Replay {
    #[inline]
    fn note(&self, s: Slot) -> &Note {
        &self.cabinet.reel(s.seat).notes[s.at]
    }
    fn trail(&self, s: Slot) -> Trail {
        trail_of(self.note(s))
    }
    fn grid(&self, s: Slot) -> i64 {
        grid_of(self.cabinet.reel(s.seat), s.at)
    }
    /// ここから、どこへ行ったか
    fn lead(&mut self, s: Slot, grid: i64, id: u32) {
        let note = &mut self.cabinet.reel_mut(s.seat).notes[s.at];
        (note.next, note.next_id) = (grid, id);
    }

    /// 覚えた道の続き。同じところから枝分かれしていれば、前に通ったほうを選ぶ
    fn find(&self, t: Trail) -> Option<Slot> {
        if t.grid == NOWHERE || t.grid == REST {
            return None;
        }
        let at = seat_of(t.grid);
        let mut best: Option<(Seat, &Reel)> = None;
        for (seat, r) in self.cabinet.at(place_of(t.grid)) {
            if r.notes[at].before == t.stamp && best.is_none_or(|(_, b)| r.id == t.id || (b.id != t.id && r.used > b.used)) {
                best = Some((seat, r));
            }
        }
        best.map(|(seat, _)| Slot { seat, at })
    }

    /// 同じものが届いたときに覚えたものと、なかったときに新しく書ける所
    fn exact(&self, m: &Moment) -> (Option<Slot>, Option<Slot>) {
        if m.grid == NOWHERE || !m.whole {
            return (None, None);
        }
        let at = seat_of(m.grid);
        let (mut found, mut empty) = (None, None::<(Seat, i64)>);
        for (seat, r) in self.cabinet.at(place_of(m.grid)) {
            let note = &r.notes[at];
            if note.before == m.before && note.print == m.past.print {
                found = Some(Slot { seat, at });
            } else if note.before.is_empty() && empty.is_none_or(|(_, used)| r.used > used) {
                empty = Some((seat, r.used));
            }
        }
        (found, empty.map(|(seat, _)| Slot { seat, at }))
    }

    /// 前は途中で切れた格子を、今度は切れずに進んでいる。同じところから始まって、`end` まで音があるもの
    fn longer(&self, s: Slot, end: usize) -> Option<Slot> {
        let like = self.note(s);
        let fits = |note: &Note| note.before == like.before && note.from == like.from && note.to as usize >= end;
        let reels = self.cabinet.at(self.cabinet.reel(s.seat).place).filter(|(_, r)| fits(&r.notes[s.at]));
        newest(reels).map(|seat| Slot { seat, at: s.at })
    }

    fn any(&self, grid: i64) -> Option<Slot> {
        if grid == NOWHERE {
            return None;
        }
        let at = seat_of(grid);
        newest(self.cabinet.at(place_of(grid)).filter(|(_, r)| !r.notes[at].before.is_empty())).map(|seat| Slot { seat, at })
    }

    #[inline(never)]
    fn visit(&mut self, place: i64) {
        self.place = place;
        let len = self.visits.len();
        let v = &mut self.visits[place as u64 as usize % len];
        self.since = (v.place == place).then(|| self.n - v.time);
        *v = Visit { place, time: self.n };
    }

    /// 表から外す
    fn take(&mut self, seat: Seat) -> Box<Reel> {
        for s in [&mut self.last, &mut self.slot, &mut self.found, &mut self.old, &mut self.heard] {
            if s.is_some_and(|s| s.seat == seat) {
                *s = None;
            }
        }
        self.cabinet.take(seat)
    }

    /// 新しい 1 巻き。もらえなければ None
    #[inline(never)]
    fn blank(&mut self, place: i64) -> Option<Seat> {
        self.supply.ask_reels(true);
        if self.plan.direct {
            self.supply.serve(&mut self.given, if self.plan.reels > 0 { self.plan.reels } else { 4096 });
        }
        let quota = self.supply.quota();
        while self.cabinet.len() > quota && self.supply.can_return() && let Some(oldest) = self.cabinet.oldest() {
            let old = self.take(oldest);
            self.supply.return_reel(old);
        }
        let ways = self.cabinet.at(place).count();
        let reel = if ways >= Cabinet::WAYS {
            let oldest = self.cabinet.at(place).min_by_key(|(_, r)| r.used).map(|(seat, _)| seat);
            oldest.map(|seat| self.take(seat))
        } else if self.cabinet.is_full(place) {
            self.cabinet.oldest_at(place).map(|seat| self.take(seat))
        } else if self.cabinet.len() < quota {
            self.supply.reel()
        } else {
            // 同じ所を回っていて全部は入りきらないなら、次に使うのがいちばん遠いのは、この場所。先に覚えた分を残す
            let oldest = self.cabinet.oldest().filter(|&seat| self.since.is_none_or(|since| self.n - self.cabinet.reel(seat).used >= since));
            oldest.map(|seat| self.take(seat))
        };
        // 席が空いていることは確かめてあるので、置けないことはない
        self.cabinet.put(reel?, place, self.n).ok()
    }

    /// 1 格子を覚える。`room` は、exact() が返した所
    fn store(&mut self, core: &Core, room: Option<Slot>, m: &Moment, after: Stamp, sound: [&[f32]; MAX_CHANNELS]) -> Option<Slot> {
        let s = match room {
            Some(room) => room,
            None => Slot { seat: self.blank(place_of(m.grid))?, at: seat_of(m.grid) },
        };
        let reel = self.cabinet.reel_mut(s.seat);
        let (next, next_id, tail) = (m.grid + 1, reel.id, core.tail() as f32);
        reel.notes[s.at] = Note { before: m.before, after, print: m.past.print, next, next_id, tail, from: m.from, to: m.to };
        self.write(core, s, m, sound);
        Some(s)
    }

    fn write(&mut self, core: &Core, s: Slot, m: &Moment, sound: [&[f32]; MAX_CHANNELS]) {
        for (kept, now) in self.cabinet.reel_mut(s.seat).shown_mut(s.at).iter_mut().zip(core.shown()) {
            *kept = now.get();
        }
        let (from, to) = (m.from as usize, m.to as usize);
        for (c, sound) in sound.iter().take(self.channels).enumerate() {
            let kept = self.cabinet.reel_mut(s.seat).sound_mut(c, s.at);
            if (from, to) == (0, GRID) {
                kept.copy_from_slice(sound);
            } else {
                kept[..from].fill(0.0);
                kept[from..to].copy_from_slice(&sound[from..to]);
                kept[to..].fill(0.0);
            }
        }
    }

    /// この格子を通った。見通していた道のとおりなら、残りが 1 つ減る。違う道に来たら、見通し直す
    fn pass(&mut self, s: Slot) {
        let reel = self.cabinet.reel(s.seat);
        let (grid, id) = (grid_of(reel, s.at), reel.id);
        let mut foreseen = false;
        if let Some(last) = self.last {
            let note = self.note(last);
            foreseen = note.next == grid && note.next_id == id;
            self.lead(last, grid, id);
        }
        self.cabinet.touch(s.seat, self.n);
        self.last = Some(s);
        if s.at + 1 < REEL {
            // 次の格子でも、この巻きを使うはず
            let reel = self.cabinet.reel(s.seat);
            fetch(&reel.notes[s.at + 1..=s.at + 1]);
            fetch(reel.sheets(s.at + 1));
        }
        if foreseen && self.ahead > 0 {
            self.ahead -= 1;
        } else {
            self.look_from(s);
        }
    }

    fn is_near(&self, s: Slot, m: &Moment, sound: [&[f32]; MAX_CHANNELS], tolerance: f32) -> bool {
        let (mut most, mut peak) = (0.0_f32, 1.0_f32);
        let reel = self.cabinet.reel(s.seat);
        let range = m.from as usize..m.to as usize;
        for (c, sound) in sound.iter().take(self.channels).enumerate() {
            for (new, kept) in sound[range.clone()].iter().zip(&reel.sound(c, s.at)[range.clone()]) {
                most = most.max((new - kept).abs());
                peak = peak.max(kept.abs());
            }
        }
        most <= tolerance * peak
    }

    /// 前はここから別の所へ飛んだとして、今度はまっすぐ進んでも、計算に戻るまでの音を出せるか
    fn is_covered(&self, mut s: Slot) -> bool {
        let note = self.note(s);
        if note.to as usize == GRID && note.next == self.grid(s) + 1 {
            return true; // 前も、まっすぐ進んだ
        }
        for _ in 0..self.near + SPARE {
            let note = self.note(s);
            if note.next == REST || (note.before == self.park.before && note.print == self.park.print) {
                return true; // 休みに入るか、停めた製品の続きを計算できる
            }
            let next = if (note.to as usize) < GRID {
                self.longer(s, GRID)
            } else {
                self.find(Trail { grid: self.grid(s) + 1, stamp: note.after, id: note.next_id })
            };
            let Some(next) = next else { return false };
            s = next;
        }
        true
    }

    /// この先を、前に通った道に沿って少しずつ調べる。道が長く続いていると分かるまでは、計算をやめない
    #[inline(never)]
    fn look(&mut self, steps: i64) {
        let far = 2 * (self.work() + self.near) + PROOF;
        for _ in 0..steps {
            if self.endless || self.ahead >= far {
                return;
            }
            if self.ahead_trail.grid == REST {
                self.endless = true;
                return;
            }
            let Some(s) = self.find(self.ahead_trail).filter(|&s| self.is_covered(s)) else { return };
            self.ahead_trail = self.trail(s);
            self.ahead += 1;
        }
    }

    fn look_from(&mut self, s: Slot) {
        self.ahead_trail = self.trail(s);
        self.ahead = 0;
        self.endless = false;
    }
}

/// いちばん最近使ったもの
fn newest<'a>(reels: impl Iterator<Item = (Seat, &'a Reel)>) -> Option<Seat> {
    let mut best: Option<(Seat, i64)> = None;
    for (seat, r) in reels {
        if best.is_none_or(|(_, used)| r.used > used) {
            best = Some((seat, r.used));
        }
    }
    best.map(|(seat, _)| seat)
}

// ---- 音の流れ ---------------------------------------------------------------

impl Replay {
    /// 格子の頭。つまみが動いたら true
    pub(crate) fn head(&mut self, core: &mut Core, from: usize, grid: i64, t: &Transport) -> bool {
        if !self.active {
            let moved = core.knobs.take(&mut core.inbox);
            core.control();
            self.measure(core);
            return moved;
        }
        self.open(core, from, grid, t, true);
        if self.source == Source::Core && !self.called && self.leap(from) {
            self.source = Source::Tape;
        }
        let mut moved = false;
        if !self.chasing {
            moved = core.knobs.advance(self.history().changes_of(self.now.past));
            if self.source == Source::Core {
                // 覚えた音を返している間は、製品を呼ばない
                core.control();
                self.measure(core);
            }
        }
        if self.source == Source::Tape {
            let id = self.last.map_or(0, |s| self.note(s).next_id);
            let before = self.now.before;
            let slot = if self.now.whole { self.find(Trail { grid, stamp: before, id }) } else { None };
            self.slot = slot.filter(|&s| self.note(s).from as usize == from);
            if self.slot.is_some() {
                if !self.chasing && self.called {
                    self.start_chase(core);
                } else if !self.chasing && !self.endless && self.ahead <= self.near {
                    self.look(self.near + 1 - self.ahead);
                    if !self.endless && self.ahead <= self.near {
                        self.start_chase(core); // 覚えた道がもうすぐ終わる。音が続いているうちに、先に追いつく
                    }
                }
            } else if !self.chasing && self.now.whole && !self.park.after.is_empty() && before == self.park.after {
                self.resume();
                core.control();
                self.measure(core);
                moved = true;
            } else {
                self.stray(core);
            }
        } else if self.source == Source::Old || self.fade > 0 {
            self.follow_old();
        }
        if self.chasing {
            self.chase(core, false);
            if self.at == self.n {
                self.arrive(core, from);
            }
        }
        if self.chasing {
            return self.source == Source::Tape;
        }
        moved | std::mem::take(&mut self.told)
    }

    /// 格子の途中で、休みから戻る。restart() のあとに呼ぶ
    pub(crate) fn wake(&mut self, core: &mut Core, from: usize, grid: i64, t: &Transport, side_on: bool) {
        if self.active {
            self.open(core, 0, grid, t, false); // この格子の間に届いたつまみの変化は、次の格子で効かせる
        }
        core.control();
        let side_on = side_on && self.lanes > self.channels;
        if self.active {
            self.now.side_on = side_on;
            self.now.to = from as u8;
        }
        if from == 0 {
            return;
        }
        for row in &mut self.rows.0[..if side_on { self.lanes } else { self.channels }] {
            row[..from].fill(0.0);
        }
        compute(core, self.channels, &self.rows.0, side_on, self.fresh.part(self.channels, 0, from), 0);
    }

    /// `out` は、使うチャンネルだけに長さがある
    pub(crate) fn process(&mut self, core: &mut Core, mut out: [&mut [f32]; MAX_CHANNELS], from: usize, side_on: bool) {
        let side_on = side_on && self.lanes > self.channels;
        if !self.active {
            compute(core, self.channels, &self.rows.0, side_on, out, from);
            if self.on && core.wrote() {
                self.stop(core);
            }
            return;
        }
        let end = from + out[0].len();
        let last = end == GRID;
        if self.now.to == self.now.from {
            self.now.side_on = side_on; // サイドチェーンのつなぎ方は、格子ごとに決める
        } else if self.now.side_on && !side_on {
            for row in &mut self.rows.0[self.channels..self.lanes] {
                row[from..end].fill(0.0);
            }
        }
        self.now.to = end as u8;
        if last {
            self.seal(core);
        }

        let mut start = from;
        if self.source == Source::Tape {
            // 格子の中身が全部そろっていれば、確かめてから返す。途中なら先に返し、そろったときに確かめる
            if !last && let Some(slot) = self.slot && (self.note(slot).to as usize) < end {
                self.slot = self.longer(slot, end).or(self.slot);
            }
            let goes = if last { self.follow() } else { self.slot.is_some_and(|s| self.note(s).to as usize >= end) };
            if goes {
                self.heard = if last { self.last } else { self.slot };
                self.play(self.heard, out, from);
                return;
            }
            if let Some(parked) = self.parked_in(core, from, end) {
                // 停めた所までは覚えた音で、その先を計算する
                let (first, to) = (self.now.from as usize, self.park.to);
                self.play(Some(parked), out.each_mut().map(|x| if x.is_empty() { &mut [][..] } else { &mut x[..to - from] }), from);
                let reel = self.cabinet.reel(parked.seat);
                for (c, fresh) in self.fresh.0.iter_mut().take(self.channels).enumerate() {
                    fresh[first..to].copy_from_slice(&reel.sound(c, parked.at)[first..to]);
                }
                start = to;
                self.resume();
            } else {
                self.stray(core);
                self.chase(core, false);
                if self.at == self.n {
                    self.arrive(core, from);
                }
            }
        }
        if self.source == Source::Old {
            self.play(self.old, out, from);
            self.heard = self.old;
            self.played = true;
            return;
        }
        self.heard = None;

        let mut timer = None;
        if last && start == 0 && self.plan.pace == 0 {
            timer = (self.timed.is_multiple_of(64)).then(Instant::now);
            self.timed += 1;
        }
        let mut rest = out.each_mut().map(|x| if x.is_empty() { &mut [][..] } else { &mut x[start - from..] });
        compute(core, self.channels, &self.rows.0, self.now.side_on, rest.each_mut().map(|x| &mut **x), start);
        if let Some(timer) = timer {
            self.learn(timer.elapsed().as_secs_f64());
        }
        if self.on && core.wrote() {
            // つまみを自分で動かす製品は、呼ばないと動きが変わる
            self.stop(core);
            return;
        }
        if last && start == 0 && self.fade == 0 {
            // 1 格子をひと続きに計算した
            self.record(core, rest.each_ref().map(|x| &**x));
            return;
        }
        if self.now.whole {
            for (fresh, new) in self.fresh.0.iter_mut().zip(&rest).take(self.channels) {
                fresh[start..end].copy_from_slice(new);
            }
        }
        if self.fade > 0 {
            self.blend(rest, start);
        }
        if last {
            let fresh = self.fresh;
            self.record(core, fresh.whole());
        }
    }

    /// 届いたものが、覚えた道と合っているか
    fn follow(&mut self) -> bool {
        let Some(found) = self.found else { return false };
        self.spared += 1;
        self.pass(found);
        self.look(32);
        true
    }

    /// 計算した 1 格子を覚える。前に覚えたものと続けて合い、その先も長く続いていれば、計算をやめて覚えた音に移る
    fn record(&mut self, core: &mut Core, sound: [&[f32]; MAX_CHANNELS]) {
        let m = self.now;
        if !self.on || !m.whole || m.grid == NOWHERE {
            self.last = None;
            self.agree = 0;
            return;
        }
        let s = match self.exact(&m) {
            (None, room) => {
                self.agree = 0;
                self.store(core, room, &m, self.here.after, sound)
            }
            (Some(s), _) if self.is_near(s, &m, sound, SAME) => {
                self.agree += 1;
                self.strange = (self.strange - 1).max(0);
                Some(s)
            }
            (Some(s), _) => {
                // 入力と設定だけでは決まらない音（揺れ、乱数）
                self.agree = 0;
                self.write(core, s, &m, sound);
                self.strange += 1;
                if self.strange > STRANGE {
                    self.stop(core);
                    return;
                }
                Some(s)
            }
        };
        let Some(s) = s else {
            self.last = None;
            return;
        };
        self.pass(s);
        if self.agree < PROOF {
            return;
        }
        self.look(32);
        if self.called || self.fade > 0 || (!self.endless && self.ahead < 2 * (self.work() + self.near) + PROOF) {
            return;
        }
        self.source = Source::Tape;
        self.park = self.here;
    }

    /// 製品を停めた所が、今の格子の `from` から `end` までの間にあれば、そこまでの音
    #[inline(never)]
    fn parked_in(&self, core: &Core, from: usize, end: usize) -> Option<Slot> {
        let (park, mut m) = (&self.park, self.now);
        if self.chasing || park.before.is_empty() || park.to < from || park.to >= end || !m.whole || park.to <= m.from as usize || m.before != park.before {
            return None;
        }
        m.to = park.to as u8;
        m.past.print = self.print_of(core, &m);
        if m.past.print == park.print { self.exact(&m).0 } else { None }
    }

    /// 繰り返しの終わりから始まりへ飛んだとき。飛んだ先も覚えていれば、製品をここに停めて、すぐ覚えた音に移る。
    /// 次にここへ来て、飛ばずに進むことになったら、停めた所から続きを計算する
    fn leap(&mut self, from: usize) -> bool {
        if self.agree < PROOF || self.fade > 0 || !self.on || !self.now.whole {
            return false;
        }
        let Some(last) = self.last else { return false };
        let note = self.note(last);
        if self.now.grid == self.grid(last) + 1 && note.to as usize == GRID {
            return false;
        }
        let there = self.find(Trail { grid: self.now.grid, stamp: self.now.before, id: note.next_id });
        let Some(s) = there.filter(|&s| self.note(s).from as usize == from) else { return false };
        self.park = self.here;
        self.look_from(s);
        self.look(self.near + SPARE);
        if self.endless || self.ahead > self.near + SPARE / 2 {
            return true;
        }
        self.park = NO_PARK;
        false
    }

    /// 停めておいた所から、続きを計算する
    #[inline(never)]
    fn resume(&mut self) {
        self.source = Source::Core;
        self.park = NO_PARK;
        self.agree = 0;
    }

    fn play(&self, s: Option<Slot>, out: [&mut [f32]; MAX_CHANNELS], from: usize) {
        for (c, out) in out.into_iter().take(self.channels).enumerate() {
            match s {
                Some(s) => {
                    let n = out.len();
                    out.copy_from_slice(&self.cabinet.reel(s.seat).sound(c, s.at)[from..from + n]);
                }
                None => out.fill(0.0),
            }
        }
    }

    /// 覚えた道から外れた。追いつくまでは、前の音を続ける
    #[inline(never)]
    fn stray(&mut self, core: &mut Core) {
        self.source = Source::Old;
        self.played = false;
        self.old = self.slot;
        self.trail = self.old.or(self.last).map_or(LOST, |s| self.trail(s));
        if self.old.is_none() {
            self.follow_old();
        }
        self.last = None;
        if !self.chasing {
            self.start_chase(core);
        }
    }

    /// 間に鳴らす音：前の道の続き。曲の別の所へ飛んだなら、そこで覚えた別の音
    #[inline(never)]
    fn follow_old(&mut self) {
        let grid = self.now.grid;
        let mut s = self.find(self.trail);
        if s.is_none_or(|s| self.grid(s) != grid) {
            s = self.any(grid).or(s);
        }
        self.old = s;
        if let Some(s) = s {
            self.trail = self.trail(s);
            self.cabinet.touch(s.seat, self.n);
        }
    }

    /// 製品を停めた所の続きを計算するか、空の状態から直前の音を計算し直すか、近いほうを選ぶ
    #[inline(never)]
    fn start_chase(&mut self, core: &mut Core) {
        self.at = self.park.n + 1;
        if self.n - self.at < self.work() {
            // 続きなら、ずっと計算していたときと同じ音になる
            self.right = self.at;
            self.rewind(core, self.at);
        } else {
            self.at = self.n - self.work() + 1;
            self.right = if self.thin { i64::MAX } else { self.at + self.work() - PROOF };
            core.reset();
            self.rewind(core, self.at);
            core.knobs.tell_all(true);
        }
        self.park = NO_PARK;
        self.chasing = true;
        (self.doubt, self.short) = (false, false);
    }

    #[inline(never)]
    fn chase(&mut self, core: &mut Core, now: bool) {
        if self.plan.pace > 0 {
            while self.at < self.n && (now || self.allow > 0) {
                self.again(core);
                self.allow -= 1;
            }
            return;
        }
        if self.at == self.n {
            return;
        }
        let (start, first) = (Instant::now(), self.at);
        while self.at < self.n {
            self.again(core);
            if !now && (self.at - first) % 4 == 0 && start.elapsed().as_secs_f64() >= self.budget {
                break;
            }
        }
        let spent = start.elapsed().as_secs_f64();
        self.budget -= spent;
        if self.at - first >= PROOF {
            self.learn(spent / (self.at - first) as f64);
        }
    }

    /// 過ぎた 1 格子を、もう一度計算する
    fn again(&mut self, core: &mut Core) {
        let n = self.at;
        self.at += 1;
        let m = self.moment(n);
        let history = self.history.as_ref().expect("輪がないまま動いている");
        core.knobs.advance(history.changes_of(m.past));
        core.place(&m.transport);
        core.count(m.count);
        core.control();
        let (from, to) = (m.from as usize, m.to as usize);
        let rows = history.rows(index_of(self.index, self.n, n, history.len()));
        compute(core, self.channels, rows, m.side_on, self.fresh.part(self.channels, from, to), from);
        self.measure(core);
        if n < self.right || !m.whole || self.short || m.grid == NOWHERE {
            return;
        }
        let fresh = self.fresh;
        match self.exact(&m) {
            (Some(s), _) => self.doubt |= !self.is_near(s, &m, fresh.whole(), CLOSE),
            (None, room) => {
                let next = self.moment(n + 1);
                if next.whole {
                    self.store(core, room, &m, next.before, fresh.whole());
                }
            }
        }
    }

    /// 1 つ前の格子の終わりまで追いついた。ここから先は、計算した音にする
    #[inline(never)]
    fn arrive(&mut self, core: &mut Core, from: usize) {
        let m = self.now;
        core.knobs.advance(self.history().changes_of(m.past));
        core.place(&m.transport);
        core.count(m.count);
        core.control();
        let first = m.from as usize;
        if from > first {
            compute(core, self.channels, &self.rows.0, m.side_on, self.fresh.part(self.channels, first, from), first);
        }
        self.fade = if self.source == Source::Old && self.played { self.fade_len } else { 0 };
        if self.source == Source::Tape {
            self.agree = PROOF; // 追いつきながら、覚えた音と合うことを確かめてある
        } else {
            self.agree = 0;
            self.last = None;
        }
        self.source = Source::Core;
        self.chasing = false;
        self.told = true;
        self.measure(core);
        if self.doubt {
            self.misled = true;
            self.stop(core);
        } else if core.wrote() {
            self.stop(core);
        }
    }

    #[inline(never)]
    fn blend(&mut self, out: [&mut [f32]; MAX_CHANNELS], from: usize) {
        let step = 1.0 / self.fade_len as f32;
        let frames = out[0].len();
        for (c, out) in out.into_iter().take(self.channels).enumerate() {
            let old = self.old.map(|s| &self.cabinet.reel(s.seat).sound(c, s.at)[from..]);
            for (i, y) in out.iter_mut().take(self.fade).enumerate() {
                let before = old.map_or(0.0, |old| old[i]);
                *y += (before - *y) * (self.fade - i) as f32 * step;
            }
        }
        self.fade = self.fade.saturating_sub(frames);
        if self.fade == 0 {
            self.old = None;
        }
    }
}
