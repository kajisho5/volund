//! 標準の画面。つまみの一覧から、部品の並びと、その描き方を決める。寸法は等倍での画素

use crate::glue::{Curve, ParamInfo, PluginInfo};
use crate::runtime::inspect::{Look, Place};
use crate::view::canvas::{Canvas, Mark, TILE};
use crate::view::font;
use crate::view::line::{Area, Point, at};
use crate::view::motion::Pose;
use crate::view::sheet::{ALARM, BOLD, DARK, FAINT, INK, LIGHT, NAME, PLAIN, SOFT, Shade, Sheet, Side, THIN, TITLE, Theme, UNIT, VALUE, between};

const MARGIN: f32 = 28.0;
const WIDE: f32 = 98.0; // 部品 1 つの幅
const STEP: f32 = 126.0; // 次の部品までの幅
const HEAD: f32 = 58.0; // 製品の名前の行
const KNOB: f32 = 142.0; // つまみの行の高さ
const ROW: f32 = 58.0; // 選ぶものの行の高さ
const FOOT: f32 = 8.0;
const COLUMNS: usize = 6;
const RING: f32 = 46.0;

const REACH: f32 = 1.5 * std::f32::consts::PI * RING; // つまみの輪の長さ
const SLOT: f32 = 26.0; // 切り替えの線の長さ
const UNDER: f32 = 4.0; // 選んだものの下の線の太さ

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

/// 画面 1 つの中身
pub(crate) struct Face {
    info: &'static PluginInfo,
    pub width: f32,
    pub height: f32,
    pub parts: Vec<Part>,
}

fn is_switch(info: &ParamInfo) -> bool {
    matches!(info.steps, ["Off", "On"])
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
        // 1 列に入らない選択肢は、2 列ぶんまで使い、それでも入らなければ開いて選ぶ形にする
        let mut column = 0;
        let mut any = false;
        for param in picks {
            let p = &info.params[param];
            let need: f32 = p.steps.iter().map(|step| font::width(step, NAME)).sum::<f32>() + 14.0 * (p.steps.len() as f32 - 1.0);
            let (kind, span) = match need {
                _ if is_switch(p) => (Kind::Switch, 1),
                need if need <= WIDE => (Kind::Pick, 1),
                need if need <= WIDE + STEP && p.steps.len() <= 4 => (Kind::Pick, 2),
                _ => (Kind::List, 1),
            };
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
    fn goal(&self, part: &Part, values: &[f64]) -> (f32, f32) {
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

    /// 1 組の、描くものの並び。`values` はホスト値で、`params` と同じ並び
    fn shapes(&self, group: usize, theme: &Theme, zoom: f32, values: &[f64], poses: &[Pose]) -> Vec<Mark> {
        let mut to = Sheet::new(theme, zoom);
        let Some(part) = group.checked_sub(1).map(|i| &self.parts[i]) else {
            to.text(self.info.name.to_str().unwrap_or_default(), at(MARGIN, 36.0), TITLE, INK, Side::Left);
            return to.out;
        };
        let (info, value, ends) = (&self.info.params[part.param], values[part.param], poses[group - 1].ends());
        match part.kind {
            Kind::Knob => to.knob(part.area, info, value, ends),
            Kind::Switch if info.is_bypass() => to.bypass(part.area, info, ends),
            Kind::Switch => to.switch(part.area, info, ends),
            Kind::Pick => to.pick(part.area, info, ends, self.goal(part, values)),
            Kind::List => to.list(part.area, info, value),
        }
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

/// 窓 1 枚の中身。OS の窓とは関係なく、値と時間だけで決まる
#[cfg_attr(not(test), expect(dead_code, reason = "動かすのは窓を開く所（docs/design.md 11 章）。それまでは試験だけが使う"))]
pub(crate) struct Screen {
    pub face: Face,
    pub width: usize,
    pub height: usize,
    theme: Theme,
    zoom: f32,
    poses: Vec<Pose>,
    shown: Vec<f64>, // 今描いてある値
    pub canvas: Canvas,
}

impl Screen {
    /// 初めの絵は、もう動き終わった形
    pub(crate) fn new(info: &'static PluginInfo, theme: Theme, zoom: f32, values: &[f64]) -> Self {
        let face = Face::standard(info);
        let (width, height) = ((face.width * zoom).ceil() as usize, (face.height * zoom).ceil() as usize);
        let poses: Vec<Pose> = face.parts.iter().map(|part| Pose::at(face.goal(part, values))).collect();
        let mut canvas = Canvas::new(width, height, theme.ground);
        for group in 0..=face.parts.len() {
            canvas.show(group, face.shapes(group, &theme, zoom, values, &poses));
        }
        Screen { face, width, height, theme, zoom, poses, shown: values.into(), canvas }
    }

    #[cfg_attr(not(test), expect(dead_code, reason = "窓を開く所で使う"))]
    /// 値を届けて、`seconds` だけ時間を進める。まだ動いている部品があれば true
    pub(crate) fn step(&mut self, values: &[f64], seconds: f32) -> bool {
        let mut moving = false;
        for (i, part) in self.face.parts.iter().enumerate() {
            let moved = self.poses[i].step(self.face.goal(part, values), seconds);
            if moved || values[part.param] != self.shown[part.param] {
                self.canvas.show(i + 1, self.face.shapes(i + 1, &self.theme, self.zoom, values, &self.poses));
            }
            moving |= moved;
        }
        self.shown.copy_from_slice(values);
        moving
    }

    /// 塗り直す所を塗って、窓 1 枚ぶんの場所に置く。戻り値は、塗った枚数
    pub(crate) fn paint_into(&mut self, to: &mut [u32]) -> usize {
        let width = self.width;
        self.canvas.paint(|tile| {
            for y in 0..tile.height {
                let from = (tile.y + y) * width + tile.x;
                to[from..from + tile.width].copy_from_slice(&tile.pixels[y * TILE..][..tile.width]);
            }
        })
    }
}

/// 窓を開かずに、1 枚の絵を描く。`to` が None なら、大きさだけを `look` に書く
pub(crate) fn still(info: &'static PluginInfo, look: &mut Look, values: &[f64], to: Option<&mut [u32]>) {
    let zoom = if look.zoom.is_finite() { look.zoom.clamp(0.5, 4.0) } else { 1.0 };
    let mut screen = Screen::new(info, if look.dark == 0 { LIGHT } else { DARK }, zoom, values);
    (look.width, look.height) = (screen.width as i32, screen.height as i32);
    if let Some(to) = to {
        screen.paint_into(to);
    }
}

/// 標準の画面だけで使う描き方
impl Sheet<'_> {
    fn knob(&mut self, area: Area, info: &ParamInfo, value: f64, (from, to): (f32, f32)) {
        let mid = at((area.x0 + area.x1) * 0.5, area.y0 + 49.0);
        self.ring(mid, RING, 0.0, 1.0, THIN, FAINT);
        self.ring(mid, RING, from / REACH, to / REACH, BOLD, INK);
        let shown = info.format(value);
        // 数と単位を分けて、単位は小さく下に置く。% は数のすぐ下
        let split = shown.find(|c: char| !(c.is_ascii_digit() || "+-.".contains(c))).filter(|&i| i > 0);
        let (number, unit) = split.map_or((shown.as_str(), ""), |i| shown.split_at(i));
        let lower = if unit.is_empty() { 9.5 } else { 8.0 };
        self.fitted(number, at(mid.x, mid.y + lower), VALUE, INK, Side::Middle, 74.0);
        if !unit.is_empty() {
            self.text(unit.trim(), at(mid.x, mid.y + 25.0), UNIT, SOFT, Side::Middle);
        }
        self.fitted(info.name, at(mid.x, mid.y + RING + 9.0), NAME, INK, Side::Middle, STEP - 14.0);
    }

    /// 名前を並べ、選んだものの下を太くする。線は、伸びている間は細くなる（広さが変わらないように）
    fn pick(&mut self, area: Area, info: &ParamInfo, (from, to): (f32, f32), goal: (f32, f32)) {
        let y = area.y0 + 19.0;
        self.line(at(area.x0, y + 13.0), at(area.x1, y + 13.0), THIN, FAINT);
        for (step, x, wide) in words(info, area) {
            // 線が下にある分だけ、濃く、太くなる
            let on = ((to.min(x + wide) - from.max(x)) / wide).clamp(0.0, 1.0);
            self.text(step, at(area.x0 + x, y), between(PLAIN, NAME, on), INK.times(0.6 + 0.4 * on), Side::Left);
        }
        let thick = UNDER * ((goal.1 - goal.0) / (to - from).max(1.0)).clamp(0.4, 1.0);
        self.line(at(area.x0 + from, y + 13.0), at(area.x0 + to, y + 13.0), thick, INK);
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
