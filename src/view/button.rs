//! 窓のボタン。指の所から墨が広がり、離すと落ちる。長押しと進み具合は、枠の上を回る線で見せる

use crate::view::kit::{poured, rim};
use crate::view::line::{Area, Point, at};
use crate::view::motion::{Pose, Spring};
use crate::view::piece::{Phase, Touch, far};
use crate::view::sheet::{FAINT, INK, NAME, Sheet, Side, THIN};

const HOLD: f32 = 0.9; // 長押しで、線が 1 周する秒数
const RIM: f32 = 5.0; // 回る線の太さ
const SPILL: f32 = 24.0; // 押したまま、これだけ外へ出たら取りやめ
const DONE: f32 = 0.995; // 進み具合が、ここまで来たら終わり

/// 押し方。`volund.toml` の `[[action]]` に `look = "hold"` のように書いて選ぶ
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Feel {
    /// 押して、離したときに決まる
    Press,
    /// 線が 1 周するまで押し続けると決まる
    Hold,
}

/// ボタンの中の墨
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Ink {
    Dry,
    /// 指の所から、左右に広がる
    Open,
    /// 取りやめた。指の所へ戻る
    Close,
    /// 終わった。下から満ちる
    Rise,
    /// 下へ落ちる
    Fall,
}

/// ボタン 1 つの、動いている様子
pub(crate) struct Button {
    name: &'static str,
    feel: Feel,
    area: Area,
    down: bool, // 押している。長押しは、決まったら離したことにする
    ink: Ink,
    from: f32, // 押した所の、横の場所
    ends: Pose, // 墨の、左右の端
    top: Spring, // 墨の、上の端
    lap: f32, // 長押しで、線が回った割合
    goal: f32, // 製品が見せた進み具合
    way: Spring,
}

impl Button {
    pub(crate) fn new(name: &'static str, feel: Feel, area: Area) -> Self {
        let still = Spring::new(0.0);
        Button { name, feel, area, down: false, ink: Ink::Dry, from: area.x0, ends: Pose::default(), top: still, lap: 0.0, goal: 0.0, way: still }
    }

    fn open(&mut self, x: f32) {
        self.from = x.clamp(self.area.x0, self.area.x1);
        (self.ink, self.ends, self.top) = (Ink::Open, Pose::at((self.from, self.from)), Spring::new(self.area.y0));
    }
    fn rise(&mut self) {
        (self.ink, self.ends, self.top) = (Ink::Rise, Pose::at((self.area.x0, self.area.x1)), Spring::new(self.area.y1));
    }

    /// 決まったら true。長押しは、ここでなく `step` で決まる
    pub(crate) fn touch(&mut self, touch: &Touch) -> bool {
        match touch.phase {
            Phase::Down => {
                self.down = true;
                if self.feel == Feel::Press {
                    self.open(touch.at.x);
                }
            }
            Phase::Move if !self.area.grown(SPILL).has(touch.at) => self.leave(),
            Phase::Up => {
                if !self.area.grown(SPILL).has(touch.at) {
                    self.leave();
                }
                return std::mem::take(&mut self.down) && self.feel == Feel::Press;
            }
            Phase::Leave => self.leave(),
            _ => {}
        }
        false
    }
    /// 取りやめる
    pub(crate) fn leave(&mut self) {
        if std::mem::take(&mut self.down) && self.ink == Ink::Open {
            self.ink = Ink::Close;
        }
    }
    /// Enter で押した。決まったら true。長押しは、線が 1 人で回り始める
    pub(crate) fn enter(&mut self) -> bool {
        match self.feel {
            Feel::Press => self.open((self.area.x0 + self.area.x1) * 0.5),
            Feel::Hold => self.down = true,
        }
        self.feel == Feel::Press
    }

    /// 製品が見せた進み具合。1 まで来てから下がると、終わったことにして、墨で満たす
    pub(crate) fn hear(&mut self, shown: &[f32]) {
        for x in shown.iter().filter(|x| !x.is_nan()).map(|x| x.clamp(0.0, 1.0)) {
            if self.goal >= DONE && x < DONE {
                self.way = Spring::new(0.0);
                self.rise();
            }
            self.goal = x;
        }
    }

    /// 時間を進める。戻り値は、絵が変わったかと、長押しが決まったか
    pub(crate) fn step(&mut self, seconds: f32) -> (bool, bool) {
        let mut moving = self.way.go(self.goal, 0.05, 0.002, seconds);
        let before = self.lap;
        if self.down && self.feel == Feel::Hold {
            self.lap += seconds / HOLD;
        } else {
            self.lap = (self.lap - seconds * (1.2 + 3.0 * self.lap)).max(0.0);
        }
        let done = self.lap >= 1.0;
        if done {
            (self.lap, self.down) = (0.0, false);
            self.rise();
        }
        moving |= self.lap != before;
        let Area { x0, y0, x1, y1 } = self.area;
        // 広がったまま押している間だけは、止まった絵
        moving |= !matches!(self.ink, Ink::Dry | Ink::Open);
        match self.ink {
            Ink::Dry => {}
            Ink::Open => {
                moving |= self.ends.step_at((x0, x1), (0.03, 0.03), 0.05, seconds) || !self.down;
                // 広がりきるまでは落とさない。速く押しても、押したことが見える
                let ends = self.ends.ends();
                if !self.down && ends.1 - ends.0 > (x1 - x0) * 0.86 {
                    self.ink = Ink::Fall;
                }
            }
            Ink::Close => {
                if !self.ends.step_at((self.from, self.from), (0.03, 0.03), 0.3, seconds) {
                    self.ink = Ink::Dry;
                }
            }
            Ink::Rise => {
                self.ends.step_at((x0, x1), (0.03, 0.03), 0.05, seconds);
                if !self.top.go(y0, 0.03, 0.3, seconds) {
                    self.ink = Ink::Fall;
                }
            }
            Ink::Fall => {
                self.ends.step_at((x0, x1), (0.03, 0.03), 0.05, seconds);
                if !self.top.go(y1, 0.05, 0.3, seconds) {
                    self.ink = Ink::Dry;
                }
            }
        }
        (moving, done)
    }

    pub(crate) fn draw(&self, to: &mut Sheet, focus: bool) {
        let area = self.area;
        let mid = at((area.x0 + area.x1) * 0.5, (area.y0 + area.y1) * 0.5);
        to.frame(area, THIN, FAINT);
        let (x0, x1) = self.ends.ends();
        let ink = if self.ink == Ink::Dry { Area { x1: area.x0, ..area } } else { Area { x0, x1, y0: self.top.at, y1: area.y1 } };
        poured(to, ink, |to, shade| to.fitted(self.name, at(mid.x, mid.y + 5.0), NAME, shade, Side::Middle, area.x1 - area.x0 - 14.0));
        let way = self.way.at.max(self.lap);
        if way > 0.0 {
            // 1 辺ずつ引いて、曲がる所は太さの半分だけ延ばす。どの角も、四角く埋まる
            let points = rim(area.grown(-RIM * 0.5), 0.0, way.min(1.0));
            for (i, side) in points.windows(2).enumerate() {
                let (a, b) = (side[0], side[1]);
                let half = RIM * 0.5 / far(a, b).max(0.01);
                let past = |a: Point, b: Point, on: bool| if on { at(b.x + (b.x - a.x) * half, b.y + (b.y - a.y) * half) } else { b };
                to.line(past(b, a, i > 0), past(a, b, i + 2 < points.len()), RIM, INK);
            }
        }
        if focus {
            let x = area.x0 - 9.0;
            to.line(at(x, mid.y - 7.0), at(x, mid.y + 7.0), 3.0, INK);
        }
    }
}
