//! 窓のボタン。持っているのは、押した場所と 3 つの時計だけ。形は `beat` の式が決める

use crate::view::beat::{Beat, Look};
use crate::view::line::{Area, at};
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

/// ボタン 1 つの、動いている様子
pub(crate) struct Button {
    name: &'static str,
    feel: Feel,
    look: &'static Look,
    down: bool, // 押している。長押しは、決まったら離したことにする
    beat: Beat,
    lap: f32, // 長押しが進んだ割合
    goal: f32, // 製品が見せた進み具合
    way: Spring,
}

impl Button {
    pub(crate) fn new(name: &'static str, look: &'static Look, feel: Feel, area: Area) -> Self {
        Button { name, feel, look, down: false, beat: Beat::still(area), lap: 0.0, goal: 0.0, way: Spring::new(0.0) }
    }

    fn press(&mut self, x: f32, y: f32) {
        let Beat { area, .. } = self.beat;
        let start = self.beat.push(0.0, 0.0, 0.05).clamp(0.0, 1.0);
        self.down = true;
        self.beat = Beat { from: at(x.clamp(area.x0, area.x1), y.clamp(area.y0, area.y1)), held: 1.0e-4, start, gone: -1.0, fired: false, full: -1.0, ..self.beat };
    }
    /// 終わりまで来た
    fn finish(&mut self) {
        (self.lap, self.down) = (0.0, false);
        self.beat = Beat { held: 0.0, start: 0.0, gone: -1.0, fired: false, full: 0.0, ..self.beat };
    }

    /// 決まったら true。長押しは、ここでなく `step` で決まる
    pub(crate) fn touch(&mut self, touch: &Touch) -> bool {
        let out = !self.beat.area.grown(SPILL).has(touch.at);
        match touch.phase {
            Phase::Down => self.press(touch.at.x, touch.at.y),
            Phase::Move if out => self.leave(),
            Phase::Up if out => self.leave(),
            Phase::Up => {
                self.beat.fired = self.down && self.feel != Feel::Hold && self.lap <= 0.0;
                self.down = false;
                return self.beat.fired;
            }
            Phase::Leave => self.leave(),
            _ => {}
        }
        false
    }
    /// 取りやめる
    pub(crate) fn leave(&mut self) {
        self.down = false;
    }
    /// Enter で押した。決まったら true。長押しは、線が 1 人で進み始める
    pub(crate) fn enter(&mut self) -> bool {
        let Area { x0, y0, x1, y1 } = self.beat.area;
        self.press((x0 + x1) * 0.5, (y0 + y1) * 0.5);
        if self.feel != Feel::Hold {
            (self.down, self.beat.fired) = (false, true);
        }
        self.beat.fired
    }

    /// 製品が見せた進み具合。1 まで来てから下がると、終わったことにする
    pub(crate) fn hear(&mut self, shown: &[f32]) {
        for x in shown.iter().filter(|x| !x.is_nan()).map(|x| x.clamp(0.0, 1.0)) {
            if self.goal >= DONE && x < DONE {
                self.way = Spring::new(0.0);
                self.finish();
            }
            self.goal = x;
        }
    }

    /// 時間を進める。戻り値は、絵が変わったかと、長押しが決まったか
    pub(crate) fn step(&mut self, seconds: f32) -> (bool, bool) {
        let mut moving = self.way.go(self.goal, 0.05, 0.002, seconds);
        let before = self.lap;
        if self.down && self.beat.held >= self.feel.wait() {
            self.lap += seconds / HOLD;
        } else {
            self.lap = (self.lap - seconds * (1.2 + 3.0 * self.lap)).max(0.0);
        }
        let done = self.lap >= 1.0;
        if done {
            self.finish();
        }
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
            moving |= b.held < 0.35 || !self.down;
            b.held += seconds;
            if !self.down && b.held >= LEAST {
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
