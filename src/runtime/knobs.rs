//! つまみ：届いた変化を格子の頭で効かせ、なめらかにつなぐ（docs/spec.md 7.2）

use crate::effect::GRID;
use crate::glue::ParamInfo;
use crate::memory::Number;
use crate::runtime::board::Socket;

const TINY: f64 = 1e-6; // ホスト値の差がこれより小さければ、急な変化とはみなさない
const SAME_SLOPE: f64 = 0.1; // 傾きの違いがこの割合までなら、1 本の線とみなす

// ---- 届いた変化 -------------------------------------------------------------

/// 1 つのつまみに、前の格子の頭から届いた変化
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Change {
    pub knob: u32,
    pub jump: bool,  // つながずに、すぐその値にする
    pub goal: f64,   // つまみが指しているホスト値
    pub moved: f64,  // ホストが線で送ってきた動きのうち、いちばん長い線が動いた量
    pub length: f64, // その長さ（サンプル）
}
// SAFETY: 全部のビットが 0 なら、default() と同じ値
unsafe impl Number for Change {}

/// 届いた変化を、次の格子の頭まで集めておく
#[derive(Default)]
pub(crate) struct Inbox {
    seats: Vec<Wish>,
    changes: Vec<Change>, // つまみ 1 つにつき 1 つまで。初めに全部の場所を取ってあるので、あとから増えない
}

struct Wish {
    info: &'static ParamInfo,
    wanted: f64,       // 最後に指されたホスト値
    at: Option<usize>, // 届いた変化が、changes の何番目か
    line: (f64, f64),  // 今つながっている線の、動いた量と長さ
}

impl Inbox {
    pub(crate) fn add(&mut self, info: &'static ParamInfo) {
        self.seats.push(Wish { info, wanted: info.tidy_host(info.default_host()), at: None, line: (0.0, 0.0) });
        self.changes.reserve_exact(self.seats.len());
    }

    fn change(&mut self, i: usize) -> &mut Change {
        let seat = &mut self.seats[i];
        let at = *seat.at.get_or_insert_with(|| {
            seat.line = (0.0, 0.0);
            self.changes.push(Change { knob: i as u32, goal: seat.wanted, ..Change::default() });
            self.changes.len() - 1
        });
        &mut self.changes[at]
    }

    pub(crate) fn set(&mut self, i: usize, x: f64) {
        let seat = &mut self.seats[i];
        let x = seat.info.tidy_host(x);
        if x != seat.wanted {
            seat.wanted = x;
            self.change(i).goal = x;
        }
    }

    /// set() までの動きのうち、ホストが線で送ってきた区間。
    /// 同じ傾きが続いているあいだは 1 本の線とみなし、次の格子の頭までで、いちばん長い線を覚えておく
    pub(crate) fn along(&mut self, i: usize, moved: f64, samples: f64) {
        if moved == 0.0 {
            return;
        }
        self.change(i);
        let line = &mut self.seats[i].line;
        if (moved * line.1 - line.0 * samples).abs() <= SAME_SLOPE * (line.0 * samples).abs() {
            *line = (line.0 + moved, line.1 + samples);
        } else {
            *line = (moved, samples);
        }
        let line = *line;
        let c = self.change(i);
        if line.1 > c.length {
            (c.moved, c.length) = line;
        }
    }

    pub(crate) fn jump(&mut self, i: usize, x: f64) {
        let seat = &mut self.seats[i];
        let x = seat.info.tidy_host(x);
        seat.wanted = x;
        let c = self.change(i);
        c.goal = x;
        c.jump = true;
    }

    pub(crate) fn wanted(&self, i: usize) -> f64 {
        self.seats[i].wanted
    }

    #[inline]
    pub(crate) fn changes(&self) -> &[Change] {
        &self.changes
    }

    #[inline]
    pub(crate) fn clear(&mut self) {
        if !self.changes.is_empty() {
            self.forget();
        }
    }

    fn forget(&mut self) {
        for c in &self.changes {
            self.seats[c.knob as usize].at = None;
        }
        self.changes.clear();
    }
}

// ---- つまみ -----------------------------------------------------------------

#[derive(Default)]
pub(crate) struct Knobs {
    slots: Vec<Slot>,
    moving: Vec<usize>, // 初めに全部の場所を取ってある
    past: Vec<u32>,
    base: usize, // 値の並びの頭が、格子の何番目か
}

struct Slot {
    info: &'static ParamInfo,
    socket: Socket,
    width: f64,  // 急な変化を、何格子かけてつなぐか（端数もある）。0 なら、すぐ動かす
    span: usize, // それを切り上げた数
    past: usize, // つないでいる間の、過ぎた span 格子の目標。Knobs::past の何番目からか。0〜1 を整数にして入れる
    sum: u64,    // そのうち、新しいほうから window 個の合計
    window: usize, // 0 なら、つなぐ途中のものはない
    at: usize,     // 次に書く所
    calm: usize,   // 急な変化が最後に来てからの、格子の数
    still: usize,  // 目標が最後に動いてからの、格子の数
    x: f64,        // 今のホスト値（なめらかにつないだ途中）
    goal: f64,     // つまみが指しているホスト値
    aim: f64,      // 上を、人が読む単位に直した値
    shown: f64,    // 製品に見せている、つまみが指す値
    last: f64,     // 前の格子の頭での目標
    end: f64,      // この格子の終わりの値
    gain_end: f64, // この格子の終わりのゲイン（dB のとき）
    moved: f64,    // この格子の Change にあったもの
    length: f64,
    moving: bool,
    fresh: bool,
}

impl Knobs {
    /// # Safety
    /// `socket` の元の `Board` は、この `Knobs` のメソッドを呼ぶ間、生きていて、貸し出されていないこと
    pub(crate) unsafe fn add(&mut self, info: &'static ParamInfo, socket: Socket) {
        let mut s = Slot {
            info, socket, width: 0.0, span: 0, past: 0, sum: 0, window: 0, at: 0, calm: 0, still: 0,
            x: 0.0, goal: 0.0, aim: 0.0, shown: 0.0, last: 0.0, end: 0.0, gain_end: 1.0, moved: 0.0, length: 0.0,
            moving: false, fresh: true,
        };
        s.aim(info.tidy_host(info.default_host()));
        s.jump();
        self.slots.push(s);
        self.moving.reserve_exact(self.slots.len());
    }

    pub(crate) fn prepare(&mut self, rate: f64) {
        let mut all = 0;
        for s in &mut self.slots {
            s.width = if s.socket.is_range() { (rate * f64::from(s.info.smooth_ms) * 0.001 / GRID as f64).max(0.0) } else { 0.0 };
            s.span = s.width.ceil() as usize;
            s.past = all;
            all += s.span;
            (s.window, s.at, s.sum) = (0, 0, 0);
        }
        self.past.clear();
        self.past.resize(all, 0);
    }

    pub(crate) fn len(&self) -> usize {
        self.slots.len()
    }
    pub(crate) fn info(&self, i: usize) -> &'static ParamInfo {
        self.slots[i].info
    }
    pub(crate) fn goal(&self, i: usize) -> f64 {
        self.slots[i].goal
    }

    /// この格子の終わりでの値
    #[cfg(test)]
    pub(crate) fn end(&self, i: usize) -> f64 {
        self.slots[i].end
    }

    /// 今の値に影響する、いちばん古い変化までの格子の数
    pub(crate) fn reach(&self) -> usize {
        3 * self.slots.iter().map(|s| s.span).max().unwrap_or(0)
    }

    /// 全部が目標の値に着いていて、つなぐ途中のものがない
    pub(crate) fn arrived(&self) -> bool {
        self.moving.iter().map(|&i| &self.slots[i]).all(|s| {
            // SAFETY: add() の約束どおり、値の置き場は貸し出されていない
            !s.socket.is_range() || (s.window == 0 && s.end == s.aim && unsafe { s.socket.knob() }.flat)
        })
    }

    /// 届いた変化も、動いている途中のものもない
    #[inline]
    pub(crate) fn is_calm(&self, inbox: &Inbox) -> bool {
        inbox.changes().is_empty() && self.moving.is_empty()
    }
    /// 格子の頭。どれかの値が前の格子と違うか、まだ動いている途中なら true
    #[inline(always)]
    pub(crate) fn advance(&mut self, changes: &[Change]) -> bool {
        if changes.is_empty() && self.moving.is_empty() {
            return false;
        }
        self.turn(changes);
        true
    }

    /// 届いた変化は、受け取って空にする
    #[inline(always)]
    pub(crate) fn take(&mut self, inbox: &mut Inbox) -> bool {
        let moved = self.advance(inbox.changes());
        inbox.clear();
        moved
    }

    fn turn(&mut self, changes: &[Change]) {
        self.base = 0;
        for c in changes {
            let i = c.knob as usize;
            let s = &mut self.slots[i];
            if c.goal != s.goal {
                s.aim(c.goal);
            }
            (s.moved, s.length) = (c.moved, c.length);
            if c.jump {
                s.jump();
            }
            self.touch(i);
        }
        let Knobs { slots, moving, past, .. } = self;
        moving.retain(|&i| {
            let s = &mut slots[i];
            s.moving = s.step(past);
            s.moving
        });
    }

    fn touch(&mut self, i: usize) {
        let s = &mut self.slots[i];
        if !s.moving {
            s.moving = true;
            self.moving.push(i);
        }
    }

    /// 今すぐこの値にする。次の格子の頭で、全部を「変わった」と知らせる
    pub(crate) fn settle(&mut self, host_value: impl Fn(usize) -> f64) {
        for (i, s) in self.slots.iter_mut().enumerate() {
            s.aim(host_value(i));
            s.jump();
        }
        self.tell_all(true);
    }

    /// 全部を「変わった」と知らせる。今すぐか、次の格子の頭で
    pub(crate) fn tell_all(&mut self, at_next: bool) {
        for i in 0..self.slots.len() {
            let s = &mut self.slots[i];
            s.fresh = at_next;
            // SAFETY: add() の約束どおり、値の置き場は貸し出されていない
            unsafe { s.socket.knob() }.changed = true;
            self.touch(i);
        }
    }

    /// 次に計算する区切りが、格子の何番目から始まるか。動いている値の並びの頭を、そこに合わせる
    #[inline]
    pub(crate) fn offset(&mut self, from: usize) {
        if from != self.base {
            self.shift(from);
        }
    }

    fn shift(&mut self, from: usize) {
        if let Some(by) = from.checked_sub(self.base) {
            for &i in &self.moving {
                // SAFETY: add() の約束どおり、値の置き場は貸し出されていない
                unsafe { self.slots[i].socket.shift(by) };
            }
        }
        self.base = from;
    }
}

impl Slot {
    fn aim(&mut self, host_value: f64) {
        self.goal = host_value;
        self.aim = self.info.to_plain(host_value);
    }

    /// 1 つ進める。次の格子でも見る必要があれば true
    fn step(&mut self, past: &mut [u32]) -> bool {
        // SAFETY: Knobs::add() の約束どおり、値の置き場は貸し出されていない
        let knob = unsafe { self.socket.knob() };
        let mut changed = std::mem::take(&mut self.fresh);

        if !self.socket.is_range() {
            let index = self.goal as usize;
            changed |= index != knob.index;
            knob.index = index;
            knob.changed = changed;
            self.x = self.goal;
            return changed;
        }

        let mut from = self.end;
        if self.window > 0 || self.last != self.goal {
            self.x = self.approach(past);
        }
        self.length = 0.0;
        let to = if self.x == self.goal { self.aim } else { self.info.to_plain(self.x) };
        if self.span == 0 {
            from = to;
        }
        changed |= from as f32 != knob.now || self.aim != self.shown;
        self.shown = self.aim;
        self.end = to;
        knob.target = self.aim as f32;
        knob.changed = changed;
        // SAFETY: 上と同じ。knob は、もう使わない
        unsafe { self.socket.fill(from, to) };
        if self.socket.is_level() {
            let gain = if from == to && !changed { self.gain_end } else { self.info.plain_to_gain(to) };
            // SAFETY: 上と同じ
            unsafe { self.socket.fill_gains(if self.span == 0 { gain } else { self.gain_end }, gain) };
            self.gain_end = gain;
        }
        changed || self.window > 0 || from != to
    }

    /// つながずに、目標の値にする
    fn jump(&mut self) {
        (self.x, self.last) = (self.goal, self.goal);
        (self.shown, self.end) = (self.aim, self.aim);
        self.length = 0.0;
        (self.window, self.sum) = (0, 0);
        self.fresh = true;
        // SAFETY: Knobs::add() の約束どおり、値の置き場は貸し出されていない
        unsafe {
            let knob = self.socket.knob();
            knob.target = self.aim as f32;
            knob.index = self.goal as usize;
            self.socket.fill(self.aim, self.aim);
            if self.socket.is_level() {
                self.gain_end = self.info.plain_to_gain(self.aim);
                self.socket.fill_gains(self.gain_end, self.gain_end);
            }
        }
    }

    /// 目標に向けて 1 格子ぶん進め、格子の終わりでの値を返す。
    /// 線で送られてきた動きには、そのまま付いていく（遅れは 1 格子）。急に変わったら、平均でつなぐ
    fn approach(&mut self, past: &mut [u32]) -> f64 {
        let goal = self.goal;
        let step = goal - self.last;
        // 線として届いた分。全範囲を width 格子で動くより速い線は、急な変化とみなす
        let steady = if self.length > (GRID / 2) as f64 && self.moved * step > 0.0 {
            (self.moved.abs() / self.length * GRID as f64).min(1.0 / self.width)
        } else {
            0.0
        };
        let sudden = step.abs() > steady + TINY;
        let x = if self.span > 1 && (sudden || self.window > 0) { self.average(past, sudden) } else { goal };
        self.last = goal;
        x
    }

    /// 急に変わったあとは、過ぎた width 格子の目標の平均にする。1 回だけの変化なら、width 格子で着く直線になる。
    /// 急な変化が span 格子のあいだ来なければ、平均する長さを 1 格子ずつ縮めて、線に付いていく動きに戻る。
    /// 整数で足し引きするので、3 * span 格子より前のことは、今の値に少しも残らない（記憶が、これを当てにしている）
    fn average(&mut self, past: &mut [u32], sudden: bool) -> f64 {
        const ONE: f64 = 4_294_967_295.0;
        let whole = |x: f64| (x * ONE + 0.5) as u32;
        let (goal, span) = (self.goal, self.span);
        let past = &mut past[self.past..self.past + span];
        let back = |at: usize, n: usize| if at >= n { at - n } else { at + span - n }; // n 格子前
        if sudden {
            let before = whole(self.x); // 平均に入れる前の格子は、ずっと今の値だったことにする
            while self.window < span {
                self.window += 1;
                past[back(self.at, self.window)] = before;
                self.sum += u64::from(before);
            }
            self.calm = 0;
        }
        let now = whole(goal);
        self.sum += u64::from(now);
        self.sum -= u64::from(past[back(self.at, self.window)]);
        past[self.at] = now;
        self.at = if self.at + 1 < span { self.at + 1 } else { 0 };
        if !sudden {
            self.calm += 1;
            if self.calm >= span {
                self.sum -= u64::from(past[back(self.at, self.window)]);
                self.window -= 1;
            }
        }
        self.still = if goal == self.last { self.still + 1 } else { 0 };
        if self.still + 1 < self.window {
            let sum = self.sum as f64;
            if self.window < span {
                return sum / (ONE * self.window as f64);
            }
            // いちばん古い格子は、端数だけ入れる
            return (sum - (span as f64 - self.width) * f64::from(past[back(self.at, span)])) / (ONE * self.width);
        }
        (self.window, self.sum) = (0, 0); // 平均する全部が、今の目標になった
        goal
    }
}
