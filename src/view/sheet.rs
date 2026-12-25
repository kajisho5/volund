//! 描くものを並べる紙。長さは等倍での画素で書き、拡大・置き場所・切り抜きは、ここでまとめてかける

use crate::view::canvas::{Ink, Mark, Outline, Rgb, Shape};
use crate::view::font::{self, Type};
use crate::view::line::{Area, Line, Point, at};
use crate::view::plate::Plate;
use std::f32::consts::TAU;

/// 色。地と墨と、手を出す必要がある所だけに使う色
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Theme {
    pub ground: Rgb,
    pub ink: Rgb,
    pub alarm: Rgb,
    /// 太い線の太さに掛ける数。黒い地の白い線は、同じ太さでも太く見える
    pub thick: f32,
}

pub const LIGHT: Theme = Theme { ground: [0xff; 3], ink: [0x11, 0x13, 0x17], alarm: [0xed, 0x3b, 0x17], thick: 1.0 };
pub const DARK: Theme = Theme { ground: [0x16, 0x18, 0x1b], ink: [0xec, 0xee, 0xf1], alarm: [0xff, 0x52, 0x2e], thick: 0.95 };

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Ink,
    Ground,
    Alarm,
}

/// 色と濃さ（0〜1）
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shade(pub Tone, pub f32);

/// 主役。太い線と、読ませる文字
pub const INK: Shade = Shade(Tone::Ink, 1.0);
/// 単位や、選んでいないもの
pub const SOFT: Shade = Shade(Tone::Ink, 0.6);
/// 動ける範囲を表す細い線
pub const FAINT: Shade = Shade(Tone::Ink, 0.5);
/// 目盛り
pub const HINT: Shade = Shade(Tone::Ink, 0.16);
/// 地の色。墨で塗った所の上に置く
pub const GROUND: Shade = Shade(Tone::Ground, 1.0);
/// 手を出す必要がある所
pub const ALARM: Shade = Shade(Tone::Alarm, 1.0);

impl Shade {
    pub fn times(self, by: f32) -> Self {
        Shade(self.0, self.1 * by)
    }
}

pub(crate) const BOLD: f32 = 6.5;
pub(crate) const THIN: f32 = 1.2;

pub const NAME: Type = Type { size: 14.0, weight: 540.0, gap: 0.0 };
pub const PLAIN: Type = Type { size: 14.0, weight: 500.0, gap: 0.0 };
pub const VALUE: Type = Type { size: 27.0, weight: 480.0, gap: -0.9 };
pub const UNIT: Type = Type { size: 12.0, weight: 500.0, gap: 0.0 };
pub const MARKS: Type = Type { size: 11.0, weight: 500.0, gap: 0.0 };
pub const TITLE: Type = Type { size: 17.0, weight: 560.0, gap: -0.2 };

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Left,
    Middle,
    Right,
}

const EVERYWHERE: Area = Area { x0: -1.0e9, y0: -1.0e9, x1: 1.0e9, y1: 1.0e9 };

pub struct Sheet<'a> {
    pub(crate) out: Vec<Mark>,
    theme: &'a Theme,
    zoom: f32,
    origin: Point,
    clip: Area,
    fade: f32,
}

impl<'a> Sheet<'a> {
    pub(crate) fn new(theme: &'a Theme, zoom: f32) -> Self {
        Sheet { out: Vec::with_capacity(16), theme, zoom, origin: at(0.0, 0.0), clip: EVERYWHERE, fade: 1.0 }
    }

    fn ink(&self, Shade(tone, dense): Shade) -> Ink {
        let rgb = match tone {
            Tone::Ink => self.theme.ink,
            Tone::Ground => self.theme.ground,
            Tone::Alarm => self.theme.alarm,
        };
        Ink { rgb, dense: ((dense * self.fade).clamp(0.0, 1.0) * 256.0 + 0.5) as u16 }
    }
    fn put(&self, p: Point) -> Point {
        at((p.x + self.origin.x) * self.zoom, (p.y + self.origin.y) * self.zoom)
    }
    fn push(&mut self, shape: Shape, shade: Shade) {
        let ink = self.ink(shade);
        if ink.dense > 0 {
            self.out.push(Mark { shape, ink, clip: self.clip });
        }
    }
    /// 太い線は、黒い地では少し細くする。どんなに縮めても、1 画素より細くしない
    fn thick(&self, thick: f32) -> f32 {
        (if thick > 2.0 { thick * self.theme.thick } else { thick } * self.zoom).max(1.0)
    }

    /// ずらして描く
    pub fn shifted(&mut self, x: f32, y: f32, draw: impl FnOnce(&mut Self)) {
        let before = self.origin;
        self.origin = at(before.x + x, before.y + y);
        draw(self);
        self.origin = before;
    }
    /// `area` の外に出る分を切って描く
    pub fn within(&mut self, area: Area, draw: impl FnOnce(&mut Self)) {
        let before = self.clip;
        let (a, b) = (self.put(at(area.x0, area.y0)), self.put(at(area.x1, area.y1)));
        self.clip = Area { x0: a.x.round(), y0: a.y.round(), x1: b.x.round(), y1: b.y.round() }.cut(&before);
        if self.clip.x0 < self.clip.x1 && self.clip.y0 < self.clip.y1 {
            draw(self);
        }
        self.clip = before;
    }
    /// 全体を薄くして描く
    pub fn faded(&mut self, by: f32, draw: impl FnOnce(&mut Self)) {
        let before = self.fade;
        self.fade *= by.clamp(0.0, 1.0);
        if self.fade > 0.002 {
            draw(self);
        }
        self.fade = before;
    }

    /// まっすぐな線。端は平らに切る
    pub fn line(&mut self, a: Point, b: Point, thick: f32, shade: Shade) {
        // 横と縦の線は、細くてもぼけないように、画素の境目にそろえる
        let (mut a, mut b, thick) = (self.put(a), self.put(b), self.thick(thick));
        let snap = |v: f32| (v - thick * 0.5).round() + thick * 0.5;
        if a.y == b.y {
            (a.y, b.y) = (snap(a.y), snap(a.y));
        } else if a.x == b.x {
            (a.x, b.x) = (snap(a.x), snap(a.x));
        }
        if a != b {
            self.push(Shape::Line(Line::straight(a, b, thick)), shade);
        }
    }

    /// つまみの輪。左下から時計回りに 270 度のうち、`from`〜`to`（0〜1）
    pub fn ring(&mut self, mid: Point, r: f32, from: f32, to: f32, thick: f32, shade: Shade) {
        let line = Line::ring(self.put(mid), r * self.zoom, from, to, self.thick(thick));
        self.push(Shape::Line(line), shade);
    }

    /// 円の一部。真上を 0 として、時計回りに何周か
    pub fn arc(&mut self, mid: Point, r: f32, from: f32, to: f32, thick: f32, shade: Shade) {
        if to - from >= 1.0 {
            // 1 周するときは、つなぎ目が出ないように 2 つに分ける
            self.arc(mid, r, from, from + 0.5, thick, shade);
            return self.arc(mid, r, from + 0.5, from + 1.0, thick, shade);
        }
        let (r, way) = (r * self.zoom, (from + to) * 0.5);
        let (sin, cos) = (way * TAU).sin_cos();
        let mid = self.put(mid);
        let half = (to - from) * 0.5 * TAU * r;
        let line = Line { mid: at(mid.x + sin * r, mid.y - cos * r), way: way * TAU, bend: 1.0 / r, from: -half, to: half, half: self.thick(thick) * 0.5 };
        self.push(Shape::Line(line), shade);
    }

    /// 点をつないだ、同じ太さの線
    pub fn path(&mut self, points: impl IntoIterator<Item = Point>, thick: f32, shade: Shade) {
        let thick = if thick > 2.0 { thick * self.theme.thick } else { thick };
        self.taper(points.into_iter().map(|p| (p, thick)), shade);
    }

    /// 点をつないだ、場所ごとに太さが違う線
    pub fn taper(&mut self, points: impl IntoIterator<Item = (Point, f32)>, shade: Shade) {
        let points: Vec<_> = points.into_iter().map(|(p, thick)| (self.put(p), thick * self.zoom * 0.5)).collect();
        self.outline(Outline::stroke(&points), shade);
    }

    /// 点で囲んだ形を塗る
    pub fn fill(&mut self, points: impl IntoIterator<Item = Point>, shade: Shade) {
        let mut outline = Outline::default();
        outline.add(points.into_iter().map(|p| self.put(p)));
        self.outline(outline, shade);
    }

    /// 横へ続く帯を塗る。場所ごとの、上の端と下の端
    pub fn band(&mut self, ends: impl IntoIterator<Item = [Point; 2]>, shade: Shade) {
        let mut outline = Outline::default();
        let mut last: Option<[Point; 2]> = None;
        for ends in ends {
            let [top, bottom] = ends.map(|p| self.put(p));
            if let Some([l, m]) = last.replace([top, bottom]) {
                outline.add([l, top, bottom, m]);
            }
        }
        self.outline(outline, shade);
    }

    fn outline(&mut self, outline: Outline, shade: Shade) {
        if !outline.points.is_empty() && outline.points.iter().all(|p| p.x.abs() < 1.0e6 && p.y.abs() < 1.0e6) {
            self.push(Shape::Fill(outline), shade);
        }
    }

    /// 四角を塗る。画素の境目にそろえる
    pub fn block(&mut self, area: Area, shade: Shade) {
        let (a, b) = (self.put(at(area.x0, area.y0)), self.put(at(area.x1, area.y1)));
        let (y0, y1) = (a.y.round(), b.y.round());
        if y1 > y0 && b.x > a.x {
            let y = (y0 + y1) * 0.5;
            self.push(Shape::Line(Line::straight(at(a.x.round(), y), at(b.x.round().max(a.x.round() + 1.0), y), y1 - y0)), shade);
        }
    }

    /// 升目を塗る。`dense` は左上から 1 行ずつ、升ごとの濃さ（0〜255）
    pub fn cells(&mut self, area: Area, columns: usize, dense: Vec<u8>, shade: Shade) {
        let (a, b) = (self.put(at(area.x0, area.y0)), self.put(at(area.x1, area.y1)));
        let area = Area { x0: a.x.round(), y0: a.y.round(), x1: b.x.round(), y1: b.y.round() };
        if columns > 0 && dense.len() >= columns && dense.len().is_multiple_of(columns) && area.x1 > area.x0 && area.y1 > area.y0 {
            self.push(Shape::Cells { area, columns, dense }, shade);
        }
    }

    /// 何千本もの細い線でできた絵を、1 枚の板に描いてから置く。`area` の外は切れる
    pub fn plate(&mut self, area: Area, shade: Shade, draw: impl FnOnce(&mut Plate)) {
        let (a, b) = (self.put(at(area.x0, area.y0)), self.put(at(area.x1, area.y1)));
        let area = Area { x0: a.x.round(), y0: a.y.round(), x1: b.x.round(), y1: b.y.round() };
        if area.x1 > area.x0 && area.y1 > area.y0 {
            let origin = at(self.origin.x * self.zoom, self.origin.y * self.zoom);
            let mut plate = Plate::new(area, origin, self.zoom, self.theme.ground[1] < 128);
            draw(&mut plate);
            self.push(Shape::Cells { area, columns: plate.wide, dense: plate.dense }, shade);
        }
    }

    /// 細い枠。`thick` は内側へ伸びる
    pub fn frame(&mut self, area: Area, thick: f32, shade: Shade) {
        let (a, b) = (self.put(at(area.x0, area.y0)), self.put(at(area.x1, area.y1)));
        let (x0, y0, x1, y1) = (a.x.round(), a.y.round(), b.x.round(), b.y.round());
        let t = self.thick(thick).min((x1 - x0) * 0.5).min((y1 - y0) * 0.5);
        if t <= 0.0 {
            return;
        }
        let mut outline = Outline::default();
        outline.add([at(x0, y0), at(x1, y0), at(x1, y1), at(x0, y1)]);
        outline.add([at(x0 + t, y0 + t), at(x0 + t, y1 - t), at(x1 - t, y1 - t), at(x1 - t, y0 + t)]);
        self.outline(outline, shade);
    }

    /// 塗った丸
    pub fn dot(&mut self, mid: Point, r: f32, shade: Shade) {
        if r > 0.05 {
            let n = ((r * self.zoom).sqrt() * 7.0).ceil().clamp(10.0, 64.0);
            self.fill((0..n as u32).map(|i| (i as f32 / n * TAU).sin_cos()).map(|(sin, cos)| at(mid.x + sin * r, mid.y - cos * r)), shade);
        }
    }

    pub fn text(&mut self, text: &str, p: Point, how: Type, shade: Shade, side: Side) {
        if text.is_empty() {
            return;
        }
        let how = Type { size: how.size * self.zoom, gap: how.gap * self.zoom, ..how };
        let p = self.put(p);
        // 文字の間に足す長さは、最後の文字のあとにも付いているので、その分を戻す
        let wide = font::width(text, how) - how.gap;
        let x = match side {
            Side::Left => p.x,
            Side::Middle => p.x - wide * 0.5,
            Side::Right => p.x - wide,
        };
        self.push(Shape::Text { text: text.into(), from: at(x, p.y.round()), how }, shade);
    }

    /// `wide` に収まるまで小さくし、それでも入らなければ、終わりを … にする
    pub fn fitted(&mut self, text: &str, p: Point, how: Type, shade: Shade, side: Side, wide: f32) {
        let (text, how) = fit(text, how, wide);
        self.text(&text, p, how, shade, side);
    }

    /// 塗った丸をたくさん。中心と半径
    pub fn dots(&mut self, dots: impl IntoIterator<Item = (Point, f32)>, shade: Shade) {
        let mut outline = Outline::default();
        for (mid, r) in dots {
            if r > 0.05 {
                let n = ((r * self.zoom).sqrt() * 6.0).ceil().clamp(8.0, 40.0);
                outline.add((0..n as u32).map(|i| (i as f32 / n * TAU).sin_cos()).map(|(sin, cos)| self.put(at(mid.x + sin * r, mid.y - cos * r))));
            }
        }
        self.outline(outline, shade);
    }
}

/// `wide` に収まるまで小さくし、それでも入らなければ、終わりを … にした文字と書き方
pub fn fit(text: &str, how: Type, wide: f32) -> (String, Type) {
    let full = font::width(text, how);
    if full <= wide {
        return (text.into(), how);
    }
    let how = Type { size: (how.size * wide / full).max(how.size * 0.78), ..how };
    let mut short = text.to_string();
    while font::width(&short, how) > wide && short.chars().count() > 2 {
        short.pop();
        short.pop();
        short.truncate(short.trim_end().len());
        short.push('…');
    }
    (short, how)
}

/// 文字の並びの幅（等倍）
pub fn wide(text: &str, how: Type) -> f32 {
    font::width(text, how) - how.gap
}

/// 2 つの書き方の間
pub fn between(a: Type, b: Type, t: f32) -> Type {
    Type { weight: a.weight + (b.weight - a.weight) * t, ..a }
}
