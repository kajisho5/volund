//! 窓のボタン。持っているのは、押した場所と 3 つの時計だけ。形は `beat` の式が決める

use crate::view::beat::{Beat, Look};
use crate::view::line::{Area, Point, at};
use crate::view::motion::Spring;
use crate::view::piece::{Phase, Touch};
use crate::view::sheet::{INK, Sheet};

const HOLD: f32 = 0.9; // 長押しが決まるまでの秒数
const SPILL: f32 = 24.0; // 押したまま、これだけ外へ出たら取りやめ
const DONE: f32 = 0.995; // 進み具合が、ここまで来たら終わり
const LEAST: f32 = 0.055; // 速く押しても、これだけは沈めてから離す（秒）。押したことが目に見える
const AFTER: f32 = 1.0; // 終わったあとの動きの長さ（秒）

/// 押し方
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Feel {
    /// 押して、離したときに決まる
    Press,
    /// 最後まで押し続けると決まる
    Hold,
    /// すぐ離せば決まり、押し続けても決まる。部品の一覧で、両方の動きを見せるため
    Either,
}

impl Feel {
    /// 押してから、長押しの線が進み始めるまでの秒数
    fn wait(self) -> f32 {
        match self {
            Feel::Press => f32::INFINITY,
            Feel::Hold => 0.0,
            Feel::Either => 0.32,
        }
    }
}

/// 押され方。どの場面で何をするかは、全部 [`next`] に書いてある
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Push {
    /// 離れている
    Rest,
    /// 指で押している
    Down,
    /// 指で押し続けて、長押しの線が進んでいる
    Filling,
    /// Enter で始めた長押しの線が、1 人で進んでいる
    Alone,
}
/// 起こること
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Turn {
    Down,
    Enter,
    /// 長押しの線が進み始めるまで、押し続けた
    Wait,
    /// ボタンの上で離した
    Up,
    /// 外へ出た、取り上げられた、Escape を押した
    Lost,
    /// 長押しの線が、終わりまで来た
    Full,
    /// 製品の作業が終わった
    Done,
}
/// すること
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Do {
    Nothing,
    /// 沈み始める
    Sink,
    /// 沈んで、すぐ決まる
    Tap,
    /// 決まる
    Fire,
    /// 決まって、終わりの動きを見せる
    Complete,
    /// 終わりの動きだけを見せる
    Finish,
}

/// 全部のマス。様子や出来事を足すと、そのマスを全部決めるまで、組み立てが通らない
pub(crate) const fn next(push: Push, feel: Feel, turn: Turn) -> (Push, Do) {
    use Feel::{Either, Hold, Press};
    use Push::{Alone, Down, Filling, Rest};
    match (turn, push, feel) {
        (Turn::Down, Rest | Down | Filling | Alone, Press | Hold | Either) => (Down, Do::Sink),

        (Turn::Enter, Rest, Press | Either) => (Rest, Do::Tap),
        (Turn::Enter, Rest, Hold) => (Alone, Do::Sink),
        (Turn::Enter, Down | Filling | Alone, Press | Hold | Either) => (push, Do::Nothing),

        (Turn::Wait, Down, Hold | Either) => (Filling, Do::Nothing),
        (Turn::Wait, Down, Press) => (Down, Do::Nothing),
        (Turn::Wait, Rest | Filling | Alone, Press | Hold | Either) => (push, Do::Nothing),

        (Turn::Up, Down, Press | Either) => (Rest, Do::Fire),
        (Turn::Up, Down, Hold) => (Rest, Do::Nothing),
        (Turn::Up, Filling, Press | Hold | Either) => (Rest, Do::Nothing),
        (Turn::Up, Rest | Alone, Press | Hold | Either) => (push, Do::Nothing),

        (Turn::Lost, Rest | Down | Filling | Alone, Press | Hold | Either) => (Rest, Do::Nothing),

        (Turn::Full, Filling | Alone, Press | Hold | Either) => (Rest, Do::Complete),
        (Turn::Full, Rest | Down, Press | Hold | Either) => (push, Do::Nothing),

        (Turn::Done, Rest, Press | Hold | Either) => (Rest, Do::Finish),
        // 押している途中なら、その押しを消さない
        (Turn::Done, Down | Filling | Alone, Press | Hold | Either) => (push, Do::Nothing),
    }
}

/// ボタン 1 つの、動いている様子
pub(crate) struct Button {
    name: &'static str,
    feel: Feel,
    look: &'static Look,
    push: Push,
    beat: Beat,
    lap: f32, // 長押しが進んだ割合
    goal: f32, // 製品が見せた進み具合
    way: Spring,
}

impl Button {
    pub(crate) fn new(name: &'static str, look: &'static Look, feel: Feel, area: Area) -> Self {
        Button { name, feel, look, push: Push::Rest, beat: Beat::still(area), lap: 0.0, goal: 0.0, way: Spring::new(0.0) }
    }

    /// 起きたことに合わせて、押され方を変える。戻り値は、決まったか
    fn turn(&mut self, turn: Turn, at: Point) -> bool {
        let act;
        (self.push, act) = next(self.push, self.feel, turn);
        match act {
            Do::Nothing => {}
            Do::Sink => self.sink(at),
            Do::Tap => {
                self.sink(at);
                self.beat.fired = true;
            }
            Do::Fire => self.beat.fired = true,
            Do::Complete | Do::Finish => self.finish(),
        }
        matches!(act, Do::Tap | Do::Fire | Do::Complete)
    }
    fn sink(&mut self, Point { x, y }: Point) {
        let Beat { area, .. } = self.beat;
        let start = self.beat.push(0.0, 0.0, 0.05).clamp(0.0, 1.0);
        self.beat = Beat { from: at(x.clamp(area.x0, area.x1), y.clamp(area.y0, area.y1)), held: 1.0e-4, start, gone: -1.0, fired: false, full: -1.0, ..self.beat };
    }
    /// 終わりまで来た
    fn finish(&mut self) {
        self.lap = 0.0;
        self.beat = Beat { held: 0.0, start: 0.0, gone: -1.0, fired: false, full: 0.0, ..self.beat };
    }

    /// 決まったら true。長押しは、ここでなく `step` で決まる
    pub(crate) fn touch(&mut self, touch: &Touch) -> bool {
        let out = !self.beat.area.grown(SPILL).has(touch.at);
        let turn = match touch.phase {
            Phase::Down => Turn::Down,
            Phase::Up if !out => Turn::Up,
            Phase::Up | Phase::Leave => Turn::Lost,
            Phase::Move if out => Turn::Lost,
            Phase::Move | Phase::Over | Phase::Wheel => return false,
        };
        self.turn(turn, touch.at)
    }
    /// 取りやめる
    pub(crate) fn leave(&mut self) {
        self.turn(Turn::Lost, self.beat.from);
    }
    /// Enter で押した。決まったら true。長押しは、線が 1 人で進み始める
    pub(crate) fn enter(&mut self) -> bool {
        let Area { x0, y0, x1, y1 } = self.beat.area;
        self.turn(Turn::Enter, at((x0 + x1) * 0.5, (y0 + y1) * 0.5))
    }

    /// 製品が見せた進み具合。1 まで来てから下がると、終わったことにする
    pub(crate) fn hear(&mut self, shown: &[f32]) {
        for x in shown.iter().filter(|x| !x.is_nan()).map(|x| x.clamp(0.0, 1.0)) {
            if self.goal >= DONE && x < DONE {
                self.way = Spring::new(0.0);
                self.turn(Turn::Done, self.beat.from);
            }
            self.goal = x;
        }
    }

    /// 時間を進める。戻り値は、絵が変わったかと、長押しが決まったか
    pub(crate) fn step(&mut self, seconds: f32) -> (bool, bool) {
        let mut moving = self.way.go(self.goal, 0.05, 0.002, seconds);
        let before = self.lap;
        if self.push == Push::Down && self.beat.held >= self.feel.wait() {
            self.turn(Turn::Wait, self.beat.from);
        }
        if matches!(self.push, Push::Filling | Push::Alone) {
            self.lap += seconds / HOLD;
        } else {
            self.lap = (self.lap - seconds * (1.2 + 3.0 * self.lap)).max(0.0);
        }
        let done = self.lap >= 1.0 && self.turn(Turn::Full, self.beat.from);
        moving |= self.lap != before;
        let b = &mut self.beat;
        b.hold = self.lap > 0.0;
        b.way = self.way.at.max(self.lap).clamp(0.0, 1.0);
        if b.full >= 0.0 {
            b.full += seconds;
            if b.full > AFTER {
                b.full = -1.0;
            }
            moving = true;
        }
        if b.gone >= 0.0 {
            b.gone += seconds;
            moving = true;
            if b.gone > self.look.life {
                (b.held, b.start, b.gone, b.fired) = (0.0, 0.0, -1.0, false);
            }
        } else if b.held > 0.0 {
            // 沈みきって押している間だけは、止まった絵
            let down = self.push != Push::Rest;
            moving |= b.held < 0.35 || !down;
            b.held += seconds;
            if !down && b.held >= LEAST {
                b.gone = (b.held - LEAST).min(seconds);
                b.held -= b.gone;
            }
        }
        (moving, done)
    }

    pub(crate) fn draw(&self, to: &mut Sheet, focus: bool) {
        (self.look.draw)(&self.beat, self.name, to);
        if focus {
            let area = self.beat.area;
            let (x, y) = (area.x0 - 9.0, (area.y0 + area.y1) * 0.5);
            to.line(at(x, y - 7.0), at(x, y + 7.0), 3.0, INK);
        }
    }
}
