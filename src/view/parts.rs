//! 標準の画面。つまみの一覧から、部品の並びと、その描き方を決める。寸法は等倍での画素

use crate::glue::{Curve, ParamInfo, PluginInfo};
use crate::runtime::inspect::{Look, Place};
use crate::view::canvas::{Canvas, Ink, Rgb, Shape, TILE};
use crate::view::font::{self, Type};
use crate::view::line::{Area, Line, Point, at};

/// 色。地と墨と、手を出す必要がある所だけに使う色
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Theme {
    pub ground: Rgb,
    pub ink: Rgb,
    pub alarm: Rgb,
    /// 太い線の太さに掛ける数。黒い地の白い線は、同じ太さでも太く見える
    pub thick: f32,
}

pub(crate) const LIGHT: Theme = Theme { ground: [0xff; 3], ink: [0x11, 0x13, 0x17], alarm: [0xed, 0x3b, 0x17], thick: 1.0 };
pub(crate) const DARK: Theme = Theme { ground: [0x16, 0x18, 0x1b], ink: [0xec, 0xee, 0xf1], alarm: [0xff, 0x52, 0x2e], thick: 0.95 };

const MARGIN: f32 = 28.0;
const WIDE: f32 = 98.0; // 部品 1 つの幅
const STEP: f32 = 126.0; // 次の部品までの幅
const HEAD: f32 = 58.0; // 製品の名前の行
const KNOB: f32 = 142.0; // つまみの行の高さ
const ROW: f32 = 58.0; // 選ぶものの行の高さ
const FOOT: f32 = 8.0;
const COLUMNS: usize = 6;
const RING: f32 = 46.0;
const BOLD: f32 = 6.5;
const THIN: f32 = 1.2;

const FAINT: f32 = 0.5; // 動ける範囲を表す細い線の濃さ
const SOFT: f32 = 0.6; // 単位や、選んでいないものの濃さ

const NAME: Type = Type { size: 14.0, weight: 540.0, gap: 0.0 };
const PLAIN: Type = Type { size: 14.0, weight: 500.0, gap: 0.0 };
const VALUE: Type = Type { size: 27.0, weight: 480.0, gap: -0.9 };
const UNIT: Type = Type { size: 12.0, weight: 500.0, gap: 0.0 };
const TITLE: Type = Type { size: 17.0, weight: 560.0, gap: -0.2 };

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

    /// 描くものの組の数。0 が窓の名前、1 からが `parts` の順
    pub(crate) fn groups(&self) -> usize {
        self.parts.len() + 1
    }

    /// 1 組の、描くものの並び。`values` はホスト値で、`params` と同じ並び
    pub(crate) fn shapes(&self, group: usize, theme: &Theme, zoom: f32, values: &[f64]) -> Vec<(Shape, Ink)> {
        let mut to = Sheet { out: Vec::with_capacity(8), theme, zoom };
        let Some(part) = group.checked_sub(1).map(|i| &self.parts[i]) else {
            to.text(self.info.name.to_str().unwrap_or_default(), at(MARGIN, 36.0), TITLE, 1.0, Side::Left);
            return to.out;
        };
        let (info, value) = (&self.info.params[part.param], values[part.param]);
        match part.kind {
            Kind::Knob => to.knob(part.area, info, value),
            Kind::Switch if info.is_bypass() => to.bypass(part.area, info, value),
            Kind::Switch => to.switch(part.area, info, value),
            Kind::Pick => to.pick(part.area, info, value),
            Kind::List => to.list(part.area, info, value),
        }
        to.out
    }
}

/// 窓を開かずに描く、1 枚の絵
pub(crate) struct Still {
    face: Face,
    theme: Theme,
    zoom: f32,
    width: usize,
}

impl Still {
    /// `look` に、絵の大きさを書く
    pub(crate) fn new(info: &'static PluginInfo, look: &mut Look) -> Self {
        let face = Face::standard(info);
        let zoom = if look.zoom.is_finite() { look.zoom.clamp(0.5, 4.0) } else { 1.0 };
        look.zoom = zoom;
        (look.width, look.height) = ((face.width * zoom).ceil() as i32, (face.height * zoom).ceil() as i32);
        Still { face, theme: if look.dark == 0 { LIGHT } else { DARK }, zoom, width: look.width as usize }
    }

    pub(crate) fn draw(&self, values: &[f64], to: &mut [u32]) {
        let mut canvas = Canvas::new(self.width, to.len() / self.width, self.theme.ground);
        for group in 0..self.face.groups() {
            canvas.show(group, self.face.shapes(group, &self.theme, self.zoom, values));
        }
        canvas.paint(|tile| {
            for y in 0..tile.height {
                let from = (tile.y + y) * self.width + tile.x;
                to[from..from + tile.width].copy_from_slice(&tile.pixels[y * TILE..][..tile.width]);
            }
        });
    }
}

#[derive(Clone, Copy)]
enum Side {
    Left,
    Middle,
    Right,
}

struct Sheet<'a> {
    out: Vec<(Shape, Ink)>,
    theme: &'a Theme,
    zoom: f32,
}

impl Sheet<'_> {
    fn ink(&self, dense: f32) -> Ink {
        Ink { rgb: self.theme.ink, dense: (dense * 256.0 + 0.5) as u16 }
    }
    fn at(&self, p: Point) -> Point {
        at(p.x * self.zoom, p.y * self.zoom)
    }

    fn line(&mut self, a: Point, b: Point, thick: f32, dense: f32) {
        let thick = if thick > 2.0 { thick * self.theme.thick } else { thick };
        // 横と縦の線は、細くてもぼけないように、画素の境目にそろえる
        let (mut a, mut b, thick) = (self.at(a), self.at(b), (thick * self.zoom).max(1.0));
        let snap = |v: f32| (v - thick * 0.5).round() + thick * 0.5;
        if a.y == b.y {
            (a.y, b.y) = (snap(a.y), snap(a.y));
        } else if a.x == b.x {
            (a.x, b.x) = (snap(a.x), snap(a.x));
        }
        self.out.push((Shape::Line(Line::straight(a, b, thick)), self.ink(dense)));
    }

    fn ring(&mut self, mid: Point, from: f32, to: f32, thick: f32, dense: f32) {
        let thick = if thick > 2.0 { thick * self.theme.thick } else { thick };
        let line = Line::ring(self.at(mid), RING * self.zoom, from, to, (thick * self.zoom).max(1.0));
        self.out.push((Shape::Line(line), self.ink(dense)));
    }

    fn text(&mut self, text: &str, p: Point, how: Type, dense: f32, side: Side) {
        let how = Type { size: how.size * self.zoom, gap: how.gap * self.zoom, ..how };
        let p = self.at(p);
        // 文字の間に足す長さは、最後の文字のあとにも付いているので、その分を戻す
        let wide = font::width(text, how) - how.gap;
        let x = match side {
            Side::Left => p.x,
            Side::Middle => p.x - wide * 0.5,
            Side::Right => p.x - wide,
        };
        self.out.push((Shape::Text { text: text.into(), from: at(x, p.y.round()), how }, self.ink(dense)));
    }

    /// `wide` に収まるまで小さくし、それでも入らなければ、終わりを … にする
    fn fitted(&mut self, text: &str, p: Point, how: Type, dense: f32, side: Side, wide: f32) {
        let full = font::width(text, how);
        if full <= wide {
            return self.text(text, p, how, dense, side);
        }
        let how = Type { size: (how.size * wide / full).max(how.size * 0.78), gap: how.gap, ..how };
        let mut short = text.to_string();
        while font::width(&short, how) > wide && short.chars().count() > 2 {
            short.pop();
            short.pop();
            short.truncate(short.trim_end().len());
            short.push('…');
        }
        self.text(&short, p, how, dense, side);
    }

    fn knob(&mut self, area: Area, info: &ParamInfo, value: f64) {
        let mid = at((area.x0 + area.x1) * 0.5, area.y0 + 49.0);
        let value = value.clamp(0.0, 1.0);
        // マイナスとプラスのあるものは、0 の所から伸びる
        let zero = if info.min < 0.0 && info.max > 0.0 && info.curve != Curve::Fader { info.to_host(0.0) } else { 0.0 };
        let (mut from, mut to) = (value.min(zero) as f32, value.max(zero) as f32);
        // 0 の所でも、どこにあるかが見えるように、4 度ぶんは塗る
        let least = 4.0 / 270.0;
        if to - from < least {
            let middle = ((from + to) * 0.5).clamp(least * 0.5, 1.0 - least * 0.5);
            (from, to) = (middle - least * 0.5, middle + least * 0.5);
        }
        self.ring(mid, 0.0, 1.0, THIN, FAINT);
        self.ring(mid, from, to, BOLD, 1.0);
        let shown = info.format(value);
        // 数と単位を分けて、単位は小さく下に置く。% は数のすぐ下
        let split = shown.find(|c: char| !(c.is_ascii_digit() || "+-.".contains(c))).filter(|&i| i > 0);
        let (number, unit) = split.map_or((shown.as_str(), ""), |i| shown.split_at(i));
        let lower = if unit.is_empty() { 9.5 } else { 8.0 };
        self.fitted(number, at(mid.x, mid.y + lower), VALUE, 1.0, Side::Middle, 74.0);
        if !unit.is_empty() {
            self.text(unit.trim(), at(mid.x, mid.y + 25.0), UNIT, SOFT, Side::Middle);
        }
        self.fitted(info.name, at(mid.x, mid.y + RING + 9.0), NAME, 1.0, Side::Middle, STEP - 14.0);
    }

    /// 名前を並べ、選んだものの下を太くする
    fn pick(&mut self, area: Area, info: &ParamInfo, value: f64) {
        let y = area.y0 + 19.0;
        let widths: Vec<f32> = info.steps.iter().map(|step| font::width(step, NAME)).collect();
        let room = (area.x1 - area.x0 - widths.iter().sum::<f32>()) / (widths.len() as f32 - 1.0).max(1.0);
        self.line(at(area.x0, y + 13.0), at(area.x1, y + 13.0), THIN, FAINT);
        let mut x = area.x0;
        for (i, (step, wide)) in info.steps.iter().zip(widths).enumerate() {
            let chosen = value as usize == i;
            self.text(step, at(x, y), if chosen { NAME } else { PLAIN }, if chosen { 1.0 } else { SOFT }, Side::Left);
            if chosen {
                self.line(at(x, y + 13.0), at(x + wide, y + 13.0), 4.0, 1.0);
            }
            x += wide + room.min(26.0);
        }
    }

    fn list(&mut self, area: Area, info: &ParamInfo, value: f64) {
        let y = area.y0 + 19.0;
        self.fitted(&info.format(value), at(area.x0, y), NAME, 1.0, Side::Left, area.x1 - area.x0 - 18.0);
        let mid = at(area.x1 - 6.0, y - 4.0);
        let points = [at(mid.x - 4.2, mid.y - 2.0), at(mid.x, mid.y + 2.2), at(mid.x + 4.2, mid.y - 2.0)].map(|p| self.at(p));
        self.out.push((Shape::Chain { points: points.into(), thick: 1.4 * self.zoom }, self.ink(1.0)));
        self.line(at(area.x0, y + 13.0), at(area.x1, y + 13.0), THIN, FAINT);
    }

    fn switch(&mut self, area: Area, info: &ParamInfo, value: f64) {
        let y = area.y0 + 19.0;
        let on = value >= 0.5;
        let (thick, dense) = if on { (BOLD, 1.0) } else { (THIN, FAINT) };
        self.line(at(area.x0, y - 4.5), at(area.x0 + 26.0, y - 4.5), thick, dense);
        self.fitted(info.name, at(area.x0 + 34.0, y), if on { NAME } else { PLAIN }, if on { 1.0 } else { SOFT }, Side::Left, WIDE - 34.0);
    }

    /// 名前の行の右。入っている間は、音が素通しなので、知らせの色にする
    fn bypass(&mut self, area: Area, info: &ParamInfo, value: f64) {
        let (y, on) = (area.y0 + 22.0, value >= 0.5);
        let wide = font::width(info.name, NAME);
        self.text(info.name, at(area.x1, y), if on { NAME } else { PLAIN }, if on { 1.0 } else { SOFT }, Side::Right);
        let x = area.x1 - wide - 8.0;
        let first = self.out.len();
        self.line(at(x - 26.0, y - 4.5), at(x, y - 4.5), if on { BOLD } else { THIN }, if on { 1.0 } else { FAINT });
        if on {
            self.out[first].1.rgb = self.theme.alarm;
        }
    }
}
