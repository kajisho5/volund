//! 標準の画面。つまみの一覧から、部品の並びと、その描き方を決める。寸法は等倍での画素

use crate::glue::{Curve, ParamInfo, PluginInfo};
use crate::runtime::inspect::Place;
use crate::runtime::taste::{CYCLE, Wave};
use crate::view::canvas::Mark;
use crate::view::font;
use crate::view::line::{Area, Point, at};
use crate::view::gait::{Ends, Walk};
use crate::view::motion::Leap;
use crate::view::sheet::{ALARM, BOLD, FAINT, INK, NAME, PLAIN, SOFT, Shade, Sheet, Side, THIN, TITLE, Theme, UNIT, VALUE, between};

pub(crate) const MARGIN: f32 = 28.0;
const WIDE: f32 = 98.0; // 部品 1 つの幅
const STEP: f32 = 126.0; // 次の部品までの幅
pub(crate) const HEAD: f32 = 58.0; // 製品の名前の行
const KNOB: f32 = 142.0; // つまみの行の高さ
const ROW: f32 = 58.0; // 選ぶものの行の高さ
const FOOT: f32 = 8.0;
const COLUMNS: usize = 6;
const RING: f32 = 46.0;

const REACH: f32 = 1.5 * std::f32::consts::PI * RING; // つまみの輪の長さ
const SLOT: f32 = 26.0; // 切り替えの線の長さ
const UNDER: f32 = 4.0; // 選んだものの下の線の太さ
const LABEL: f32 = 92.0; // つまみの、名前の行の頭

/// 描くときの、紙の側の決まり
#[derive(Clone, Copy)]
pub(crate) struct Paper {
    pub theme: Theme,
    pub zoom: f32,
    pub shift: Point, // 窓の形が合わないときに、まんなかへ寄せる分（等倍での画素）
}

/// 打っている途中の数
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Typing {
    pub part: usize,
    pub text: String,
    pub wrong: bool, // 読めない書き方だった
}

/// 値のほかに、部品の見た目を決めるもの
#[derive(Clone, Copy)]
pub(crate) struct Mood<'a> {
    pub focus: bool, // キーで動かす部品
    pub typing: Option<&'a Typing>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    Knob,
    /// 段階が 2 つで、Off と On
    Switch,
    /// 名前を並べて選ぶ
    Pick,
    /// 今のものだけを見せて、開いて選ぶ
    List,
}

/// 部品 1 つ
#[derive(Clone, Debug)]
pub(crate) struct Part {
    pub kind: Kind,
    pub param: usize, // `PluginInfo::params` の何番目か
    pub area: Area,
}

/// 部品 1 つの、動いている様子
pub(crate) enum Pose {
    /// 標準の線
    Leap(Leap),
    /// 設定で選んだ動き
    Walk { walk: Walk, wave: Box<Heard> },
}

/// 選んだ音の波形。つまみが動くと、今の形から新しい形へ、なめらかに移る
pub(crate) struct Heard {
    now: Wave,
    goal: Wave,
    pub due: bool, // 音の形が変わったかもしれない
    pub wait: f32, // 次に聞くまでの秒数
}

impl Heard {
    const PACE: f32 = 0.05;
    const EVERY: f32 = 1.0 / 15.0; // つまみを動かし続けている間、聞き直す間

    pub(crate) fn new(wave: Wave) -> Self {
        Heard { now: wave, goal: wave, due: false, wait: 0.0 }
    }
    pub(crate) fn hear(&mut self, wave: Wave) {
        (self.goal, self.due, self.wait) = (wave, false, Self::EVERY);
    }
    pub(crate) fn goal(&self) -> Wave {
        self.goal
    }
    pub(crate) fn is_moving(&self) -> bool {
        self.now != self.goal
    }
    /// 絵が変わるなら true
    pub(crate) fn step(&mut self, seconds: f32) -> bool {
        self.wait = (self.wait - seconds).max(0.0);
        if !self.is_moving() {
            return false;
        }
        let near = 1.0 - (-seconds / Self::PACE).exp();
        let far = self.now.iter().zip(&self.goal).map(|(now, goal)| (goal - now).abs()).fold(0.0, f32::max);
        if far < 0.004 {
            self.now = self.goal;
        } else {
            self.now.iter_mut().zip(&self.goal).for_each(|(now, goal)| *now += (goal - *now) * near);
        }
        true
    }
    fn at(&self, phase: f32) -> f32 {
        let place = phase * CYCLE as f32;
        let i = place as usize;
        let (a, b) = (self.now[i % CYCLE], self.now[(i + 1) % CYCLE]);
        a + (b - a) * place.fract()
    }
}

/// 画面 1 つの中身
pub(crate) struct Face {
    info: &'static PluginInfo,
    pub width: f32,
    pub height: f32,
    pub parts: Vec<Part>,
}

/// 段階のあるつまみの部品と、使う列の数。1 列に入らない選択肢は、2 列ぶんまで使い、それでも入らなければ開いて選ぶ形にする
pub(crate) fn stepped(steps: &[&str]) -> (Kind, usize) {
    let need = steps.iter().map(|step| font::width(step, NAME)).sum::<f32>() + 14.0 * (steps.len() as f32 - 1.0);
    match need {
        _ if *steps == ["Off", "On"] => (Kind::Switch, 1),
        need if need <= WIDE => (Kind::Pick, 1),
        need if need <= WIDE + STEP && steps.len() <= 4 => (Kind::Pick, 2),
        _ => (Kind::List, 1),
    }
}

impl Face {
    /// 標準の画面。つまみは上、選ぶものは下に並べ、Bypass は名前の行の右に置く
    pub(crate) fn standard(info: &'static PluginInfo) -> Self {
        let shown: Vec<usize> = match info.pages.first() {
            Some(page) => page.params.iter().filter_map(|&n| info.params.iter().position(|p| p.n == n)).collect(),
            None => {
                let own = (0..info.params.len()).filter(|&i| info.params[i].slot.is_some());
                own.chain((0..info.params.len()).filter(|&i| info.params[i].slot.is_none())).collect()
            }
        };
        let shown = shown.into_iter().filter(|&i| !info.params[i].is_bypass());
        let (picks, knobs): (Vec<_>, Vec<_>) = shown.partition(|&i| info.params[i].curve == Curve::Step);
        let columns = knobs.len().max(picks.len()).clamp(3, COLUMNS);
        let mut parts = Vec::new();
        let mut y = HEAD;
        for row in knobs.chunks(columns) {
            for (i, &param) in row.iter().enumerate() {
                parts.push(Part { kind: Kind::Knob, param, area: Area::of(MARGIN + STEP * i as f32, y, WIDE, KNOB - 28.0) });
            }
            y += KNOB;
        }
        let mut column = 0;
        let mut any = false;
        for param in picks {
            let (kind, span) = stepped(info.params[param].steps);
            if column + span > columns {
                (column, y) = (0, y + ROW);
            }
            parts.push(Part { kind, param, area: Area::of(MARGIN + STEP * column as f32, y, WIDE + STEP * (span - 1) as f32, ROW - 14.0) });
            column += span;
            any = true;
        }
        if any {
            y += ROW;
        }
        let width = MARGIN * 2.0 + STEP * columns as f32 - (STEP - WIDE);
        if let Some(param) = info.params.iter().position(ParamInfo::is_bypass) {
            parts.push(Part { kind: Kind::Switch, param, area: Area::of(width - MARGIN - WIDE, 14.0, WIDE, 32.0) });
        }
        Face { info, width, height: y + FOOT, parts }
    }

    pub(crate) fn place(&self, index: usize) -> Option<Place> {
        let part = self.parts.get(index)?;
        let kind = match part.kind {
            Kind::Knob => 0,
            Kind::Switch => 1,
            Kind::Pick | Kind::List => 2,
        };
        let a = part.area;
        Some(Place { kind, param: self.info.params[part.param].n, x: a.x0, y: a.y0, width: a.x1 - a.x0, height: a.y1 - a.y0 })
    }

    /// 太い線の、行き先（始まりと終わり）
    pub(crate) fn goal(&self, part: &Part, values: &[f64]) -> (f32, f32) {
        let (info, value) = (&self.info.params[part.param], values[part.param]);
        match part.kind {
            Kind::Knob => {
                // マイナスとプラスのあるものは、0 の所から伸びる
                let zero = if info.min < 0.0 && info.max > 0.0 && info.curve != Curve::Fader { info.to_host(0.0) } else { 0.0 };
                let value = value.clamp(0.0, 1.0);
                let (from, to) = (value.min(zero) as f32, value.max(zero) as f32);
                // 0 の所でも、どこにあるかが見えるように、4 度ぶんは塗る
                let least = 4.0 / 270.0;
                let middle = ((from + to) * 0.5).clamp(least * 0.5, 1.0 - least * 0.5);
                let half = ((to - from) * 0.5).max(least * 0.5);
                ((middle - half).max(0.0) * REACH, (middle + half).min(1.0) * REACH)
            }
            Kind::Switch => (0.0, if value >= 0.5 { SLOT } else { 0.0 }),
            Kind::Pick => words(info, part.area).nth(value as usize).map_or((0.0, 0.0), |(_, x, wide)| (x, x + wide)),
            Kind::List => (0.0, 0.0),
        }
    }

    /// 設定で選んだ動きをする部品なら、その線。名前が並ばず、開いて選ぶ形になったものは、標準のまま
    pub(crate) fn walk(&self, part: &Part, values: &[f64]) -> Option<Walk> {
        let info = &self.info.params[part.param];
        let gait = info.gait.filter(|_| part.kind == Kind::Pick)?;
        let places: Vec<Ends> = words(info, part.area).map(|(_, x, wide)| (x, x + wide)).collect();
        Some(Walk::new(*gait, places, part.area.x1 - part.area.x0, values[part.param] as usize))
    }

    /// 製品の名前
    pub(crate) fn title(&self, paper: &Paper) -> Vec<Mark> {
        paper.draw(|to| to.text(self.info.name.to_str().unwrap_or_default(), at(MARGIN, 36.0), TITLE, INK, Side::Left))
    }

    /// 部品 1 つの、描くものの並び。`values` はホスト値で、`params` と同じ並び
    pub(crate) fn shapes(&self, index: usize, paper: &Paper, values: &[f64], pose: &Pose, mood: Mood) -> Vec<Mark> {
        let part = &self.parts[index];
        let (info, value) = (&self.info.params[part.param], values[part.param]);
        let leap = match pose {
            Pose::Leap(leap) => leap,
            Pose::Walk { walk, wave } => {
                let line = at(part.area.x0, part.area.y0 + 32.0);
                return paper.draw(|to| {
                    to.shifted(line.x, line.y, |to| walk.draw(to, info.steps, &|phase| wave.at(phase)));
                    if mood.focus {
                        to.focus(part, info);
                    }
                });
            }
        };
        let ends = leap.ends();
        paper.draw(|to| {
            match part.kind {
                Kind::Knob => to.knob(part.area, info, value, ends, mood.typing),
                Kind::Switch if info.is_bypass() => to.bypass(part.area, info, ends),
                Kind::Switch => to.switch(part.area, info, ends),
                Kind::Pick => to.pick(part.area, info, ends, leap.thick()),
                Kind::List => to.list(part.area, info, value),
            }
            if mood.focus {
                to.focus(part, info);
            }
        })
    }

    pub(crate) fn info(&self) -> &'static PluginInfo {
        self.info
    }
    pub(crate) fn param(&self, index: usize) -> &'static ParamInfo {
        &self.info.params[self.parts[index].param]
    }

    /// その場所にある部品。少し外れていてもよい
    pub(crate) fn hit(&self, p: Point) -> Option<usize> {
        self.parts.iter().position(|part| part.area.grown(8.0).has(p))
    }
    /// つまみの、名前の行か。押すと、数を打てる
    pub(crate) fn is_label(&self, index: usize, p: Point) -> bool {
        self.parts[index].kind == Kind::Knob && p.y > self.parts[index].area.y0 + LABEL
    }
    /// 並べた名前のうち、いちばん近いもの
    pub(crate) fn word(&self, index: usize, p: Point) -> usize {
        let area = self.parts[index].area;
        let away = |(_, x, wide): (&str, f32, f32)| (p.x - area.x0 - x - wide * 0.5).abs() - wide * 0.5;
        words(self.param(index), area).map(away).enumerate().min_by(|a, b| a.1.total_cmp(&b.1)).map_or(0, |(i, _)| i)
    }
}

impl Paper {
    pub(crate) fn draw(&self, draw: impl FnOnce(&mut Sheet)) -> Vec<Mark> {
        let mut to = Sheet::new(&self.theme, self.zoom);
        to.shifted(self.shift.x, self.shift.y, draw);
        to.out
    }
}

/// 並べて見せる名前と、その左の端、幅
fn words(info: &ParamInfo, area: Area) -> impl Iterator<Item = (&'static str, f32, f32)> {
    let widths: Vec<f32> = info.steps.iter().map(|step| font::width(step, NAME)).collect();
    let room = (area.x1 - area.x0 - widths.iter().sum::<f32>()) / (widths.len() as f32 - 1.0).max(1.0);
    let mut next = 0.0;
    info.steps.iter().zip(widths).map(move |(step, wide)| {
        let x = next;
        next += wide + room.min(26.0);
        (*step, x, wide)
    })
}

/// 標準の画面だけで使う描き方
impl Sheet<'_> {
    /// キーで動かす部品の左に、短い線を立てる
    fn focus(&mut self, part: &Part, info: &ParamInfo) {
        let y = match part.kind {
            Kind::Knob => part.area.y0 + 99.0,
            _ if info.is_bypass() => part.area.y0 + 17.0,
            _ => part.area.y0 + 14.0,
        };
        let x = if info.is_bypass() { part.area.x1 + 8.0 } else { part.area.x0 - 9.0 };
        self.line(at(x, y - 7.0), at(x, y + 7.0), 3.0, INK);
    }

    fn knob(&mut self, area: Area, info: &ParamInfo, value: f64, (from, to): (f32, f32), typing: Option<&Typing>) {
        let mid = at((area.x0 + area.x1) * 0.5, area.y0 + 49.0);
        self.ring(mid, RING, 0.0, 1.0, THIN, FAINT);
        self.ring(mid, RING, from / REACH, to / REACH, BOLD, INK);
        self.fitted(info.name, at(mid.x, mid.y + RING + 9.0), NAME, INK, Side::Middle, STEP - 14.0);
        if let Some(typing) = typing {
            // 打っている間は、数の下に線を引き、終わりに縦の線を立てる。読めなければ、線を知らせの色にする
            let shade = if typing.wrong { ALARM } else { INK };
            let wide = font::width(&typing.text, VALUE).min(70.0);
            self.fitted(&typing.text, at(mid.x, mid.y + 8.0), VALUE, INK, Side::Middle, 70.0);
            self.line(at(mid.x + wide * 0.5 + 2.5, mid.y - 13.0), at(mid.x + wide * 0.5 + 2.5, mid.y + 10.0), 1.6, shade);
            self.line(at(mid.x - 24.0, mid.y + 17.0), at(mid.x + 24.0, mid.y + 17.0), 2.4, shade);
            return;
        }
        let shown = info.format(value);
        // 数と単位を分けて、単位は小さく下に置く。% は数のすぐ下
        let split = shown.find(|c: char| !(c.is_ascii_digit() || "+-.".contains(c))).filter(|&i| i > 0);
        let (number, unit) = split.map_or((shown.as_str(), ""), |i| shown.split_at(i));
        let lower = if unit.is_empty() { 9.5 } else { 8.0 };
        self.fitted(number, at(mid.x, mid.y + lower), VALUE, INK, Side::Middle, 74.0);
        if !unit.is_empty() {
            self.text(unit.trim(), at(mid.x, mid.y + 25.0), UNIT, SOFT, Side::Middle);
        }
    }

    /// 名前を並べ、選んだものの下を太くする。`thick` は、太さが何倍か
    fn pick(&mut self, area: Area, info: &ParamInfo, (from, to): (f32, f32), thick: f32) {
        let y = area.y0 + 19.0;
        self.line(at(area.x0, y + 13.0), at(area.x1, y + 13.0), THIN, FAINT);
        for (step, x, wide) in words(info, area) {
            // 線が下にある分だけ、濃く、太くなる
            let on = ((to.min(x + wide) - from.max(x)) / wide).clamp(0.0, 1.0);
            self.text(step, at(area.x0 + x, y), between(PLAIN, NAME, on), INK.times(0.6 + 0.4 * on), Side::Left);
        }
        self.line(at(area.x0 + from, y + 13.0), at(area.x0 + to, y + 13.0), UNDER * thick, INK);
    }

    fn list(&mut self, area: Area, info: &ParamInfo, value: f64) {
        let y = area.y0 + 19.0;
        self.fitted(&info.format(value), at(area.x0, y), NAME, INK, Side::Left, area.x1 - area.x0 - 18.0);
        let mid = at(area.x1 - 6.0, y - 4.0);
        self.path([at(mid.x - 4.2, mid.y - 2.0), at(mid.x, mid.y + 2.2), at(mid.x + 4.2, mid.y - 2.0)], 1.4, INK);
        self.line(at(area.x0, y + 13.0), at(area.x1, y + 13.0), THIN, FAINT);
    }

    fn switch(&mut self, area: Area, info: &ParamInfo, (_, to): (f32, f32)) {
        let (y, on) = (area.y0 + 19.0, to / SLOT);
        self.slot(at(area.x0, y - 4.5), to, INK);
        self.fitted(info.name, at(area.x0 + SLOT + 8.0, y), between(PLAIN, NAME, on), INK.times(0.6 + 0.4 * on), Side::Left, WIDE - SLOT - 8.0);
    }

    /// 切り替えの線。入れると、左から太い線が伸びる
    fn slot(&mut self, from: Point, to: f32, shade: Shade) {
        self.line(from, at(from.x + SLOT, from.y), THIN, FAINT);
        if to > 0.0 {
            self.line(from, at(from.x + to, from.y), BOLD, shade);
        }
    }

    /// 名前の行の右。入っている間は、音が素通しなので、知らせの色にする
    fn bypass(&mut self, area: Area, info: &ParamInfo, (_, to): (f32, f32)) {
        let (y, on) = (area.y0 + 22.0, to / SLOT);
        self.text(info.name, at(area.x1, y), between(PLAIN, NAME, on), INK.times(0.6 + 0.4 * on), Side::Right);
        self.slot(at(area.x1 - font::width(info.name, NAME) - 8.0 - SLOT, y - 4.5), to, ALARM);
    }
}
