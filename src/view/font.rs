//! 文字。輪郭の曲線を持ち、画素を覆う面積を直接計算する。どの大きさ・太さでも、同じ 1 組のデータから描く。
//! 書体は Geist（SIL Open Font License 1.1、third_party/geist/）の一部

use crate::view::line::{Area, Point, at};
use std::sync::LazyLock;

struct Glyph {
    code: u16,
    advance: f32,
    heavier: f32, // 太いほうの幅との差
    contours: Vec<Contour>,
}

struct Contour {
    start: Knot,
    segments: Vec<Segment>,
}

/// 細いほうの場所と、太いほうとの差
#[derive(Clone, Copy)]
struct Knot {
    x: f32,
    y: f32,
    dx: f32,
    dy: f32,
}

#[derive(Clone, Copy)]
enum Segment {
    Straight(Knot),
    Curve(Knot, Knot),
}

struct Font {
    glyphs: Vec<Glyph>,
    kerns: Vec<(u8, u8, i8)>, // 並べ替えてある
}

/// 太さの範囲。データは両端の 2 つで、間はまっすぐつなぐ
const LIGHT: f32 = 450.0;
const HEAVY: f32 = 650.0;

struct Reader(&'static [u8]);

impl Reader {
    fn take<const N: usize>(&mut self) -> [u8; N] {
        let (head, rest) = self.0.split_first_chunk().expect("geist.bin が途中で切れている");
        self.0 = rest;
        *head
    }
    fn byte(&mut self) -> u8 {
        let [x] = self.take();
        x
    }
    fn short(&mut self) -> u16 {
        u16::from_le_bytes(self.take())
    }
    fn knot(&mut self) -> Knot {
        let [x, y] = [self.short(), self.short()].map(|v| f32::from(v as i16));
        let [dx, dy] = self.take::<2>().map(|v| f32::from(v as i8));
        Knot { x, y, dx, dy }
    }
}

static FONT: LazyLock<Font> = LazyLock::new(|| {
    let mut data = Reader(include_bytes!("geist.bin"));
    let (glyphs, kerns) = (data.short(), data.short());
    let heads: Vec<_> = (0..glyphs)
        .map(|_| {
            let (code, advance) = (data.short(), f32::from(data.short() as i16));
            let [heavier, contours] = data.take();
            (code, advance, f32::from(heavier as i8), contours, data.short())
        })
        .collect();
    let kerns = (0..kerns).map(|_| data.take().map(|x: u8| x)).map(|[l, r, k]| (l, r, k as i8)).collect();
    let shapes = data.0;
    let glyph = |(code, advance, heavier, contours, start): (u16, f32, f32, u8, u16)| {
        let mut data = Reader(&shapes[usize::from(start)..]);
        let contours = (0..contours)
            .map(|_| {
                let count = data.byte();
                let start = data.knot();
                let segment = |_| if data.byte() == 0 { Segment::Straight(data.knot()) } else { Segment::Curve(data.knot(), data.knot()) };
                Contour { start, segments: (0..count).map(segment).collect() }
            })
            .collect();
        Glyph { code, advance, heavier, contours }
    };
    Font { glyphs: heads.into_iter().map(glyph).collect(), kerns }
});

impl Font {
    fn find(&self, c: char) -> Option<usize> {
        // 引き算の記号は、数字と同じ幅の線にする
        let code = if c == '-' { 0x2212 } else { u16::try_from(c as u32).ok()? };
        self.glyphs.iter().position(|glyph| glyph.code == code)
    }
    fn kern(&self, l: usize, r: usize) -> f32 {
        let wanted = (l as u8, r as u8);
        self.kerns.binary_search_by_key(&wanted, |&(l, r, _)| (l, r)).map_or(0.0, |i| f32::from(self.kerns[i].2))
    }
}

/// 書き方。長さの単位は画素
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Type {
    pub size: f32,
    pub weight: f32,
    /// 文字の間に足す長さ
    pub gap: f32,
}

/// 1 文字ずつの、始まりの場所。書体にない文字は □ にする
fn placed(text: &str, how: Type) -> impl Iterator<Item = (Option<usize>, f32, f32)> {
    let (unit, heavy) = (how.size / 1000.0, (how.weight - LIGHT) / (HEAVY - LIGHT));
    let (mut x, mut last) = (0.0, None);
    text.chars().map(move |c| {
        let glyph = FONT.find(c);
        if let (Some(l), Some(r)) = (last, glyph) {
            x += FONT.kern(l, r) * unit;
        }
        last = glyph;
        let wide = glyph.map_or(1000.0, |i| FONT.glyphs[i].advance + FONT.glyphs[i].heavier * heavy) * unit;
        let start = x;
        x += wide + how.gap;
        (glyph, start, wide)
    })
}

/// 大文字の高さ（文字の大きさを 1 として）
pub(crate) const TALL: f32 = 0.71;

/// 書体になく、□ になる文字の数
pub(crate) fn lost(text: &str) -> usize {
    text.chars().filter(|&c| FONT.find(c).is_none()).count()
}

/// 文字の並びの幅
pub(crate) fn width(text: &str, how: Type) -> f32 {
    placed(text, how).last().map_or(0.0, |(_, x, wide)| x + wide)
}

/// 左の端と、文字の下の線の場所が `from` のときの、塗る所をすべて含む範囲
pub(crate) fn area(text: &str, from: Point, how: Type) -> Area {
    tall(from, how, 0.0, width(text, how))
}

fn tall(from: Point, how: Type, x0: f32, x1: f32) -> Area {
    Area { x0: from.x + x0, y0: from.y - how.size, x1: from.x + x1, y1: from.y + how.size * 0.3 }.grown(1.0 + how.size * 0.08)
}

/// 同じ場所・同じ書き方で、文字だけが変わったときに、変わる所の範囲
pub(crate) fn change(old: &str, new: &str, from: Point, how: Type) -> Area {
    let mut area = Area::EMPTY;
    let (mut a, mut b) = (placed(old, how), placed(new, how));
    loop {
        let pair = [a.next(), b.next()];
        if pair == [None, None] {
            return area;
        }
        if pair[0] != pair[1] {
            for (_, x, wide) in pair.into_iter().flatten() {
                area.join(tall(from, how, x, x + wide));
            }
        }
    }
}

/// 文字ごとの、形の番号と左の端（1 が文字の大きさの 1000 分の 1）。書体にない文字があれば None
#[cfg(test)]
pub(crate) fn letters(text: &str, how: Type) -> Option<Vec<(usize, i32)>> {
    placed(text, how).map(|(glyph, x, _)| Some((glyph?, (x * 1000.0 / how.size).round() as i32))).collect()
}

/// 1 文字の輪郭を、SVG の道の書き方で。1 が文字の大きさの 1000 分の 1、縦は下向き
#[cfg(test)]
pub(crate) fn outline(glyph: usize, weight: f32) -> String {
    use std::fmt::Write;
    let heavy = (weight - LIGHT) / (HEAVY - LIGHT);
    let put = |k: Knot| ((k.x + k.dx * heavy).round() as i32, -(k.y + k.dy * heavy).round() as i32);
    let mut out = String::new();
    let mut last = (0, 0);
    let mut go = |sign: char, knots: &[Knot]| {
        out.push(sign);
        for (i, &knot) in knots.iter().enumerate() {
            let to = put(knot);
            let (x, y) = (to.0 - last.0, to.1 - last.1);
            // 負の数の前には、間がいらない
            write!(out, "{}{x}{}{y}", if i > 0 && x >= 0 { " " } else { "" }, if y >= 0 { " " } else { "" }).unwrap();
            if i + 1 == knots.len() {
                last = to;
            }
        }
    };
    for contour in &FONT.glyphs[glyph].contours {
        go('m', &[contour.start]);
        for segment in &contour.segments {
            match *segment {
                Segment::Straight(end) => go('l', &[end]),
                Segment::Curve(control, end) => go('q', &[control, end]),
            }
        }
    }
    out
}

pub(crate) const NOTHING: (usize, usize) = (usize::MAX, 0);

/// 文字の並びが覆う割合。`x`・`y` から `width`×`height` 画素
#[derive(Default)]
pub(crate) struct Mask {
    pub x: i32,
    pub y: i32,
    pub width: usize,
    pub height: usize,
    /// 1 行に `width + 1` 個
    pub cover: Vec<f32>,
    /// 今の 1 文字の、辺ごとの面積の増え方。`cover` と同じ並び
    edges: Vec<f32>,
    /// `edges` に書いた列の、始まりと終わり
    columns: (usize, usize),
    /// 計算する行
    rows: std::ops::Range<usize>,
}

impl Mask {
    /// `within` にかかる行だけを計算するように、場所を用意する。場所の数え方は `within` によらない
    /// （端数の丸めが変わると、同じ絵にならない）
    fn open(&mut self, area: &Area, within: &Area) {
        (self.x, self.y) = (area.x0.floor() as i32, area.y0.floor() as i32);
        (self.width, self.height) = ((area.x1.ceil() as i32 - self.x) as usize, (area.y1.ceil() as i32 - self.y) as usize);
        let row = |y: f32| (y - self.y as f32).clamp(0.0, self.height as f32) as usize;
        self.rows = row(within.y0)..row(within.y1.ceil());
        self.cover.clear();
        self.cover.resize((self.width + 1) * self.height, 0.0);
        self.edges.clear();
        self.edges.resize(self.cover.len(), 0.0);
        self.columns = NOTHING;
    }

    pub(crate) fn draw(&mut self, text: &str, from: Point, how: Type, within: &Area) {
        self.open(&area(text, from, how), within);
        let (unit, heavy) = (how.size / 1000.0, (how.weight - LIGHT) / (HEAVY - LIGHT));
        let (left, base) = (from.x - self.x as f32, from.y - self.y as f32);
        for (glyph, x, wide) in placed(text, how) {
            if !tall(from, how, x, x + wide).touches(within) {
                continue;
            }
            let x = left + x;
            let Some(glyph) = glyph else {
                let (a, b, top) = (x + wide * 0.1, x + wide * 0.9, base - how.size * 0.72);
                let t = how.size * 0.07;
                for (l, r, u, d) in [(a, b, top, base), (b - t, a + t, top + t, base - t)] {
                    self.edge(at(l, u), at(l, d));
                    self.edge(at(r, d), at(r, u));
                }
                self.fill();
                continue;
            };
            let put = |k: Knot| at(x + (k.x + k.dx * heavy) * unit, base - (k.y + k.dy * heavy) * unit);
            for contour in &FONT.glyphs[glyph].contours {
                let mut pen = put(contour.start);
                for segment in &contour.segments {
                    match *segment {
                        Segment::Straight(end) => {
                            let end = put(end);
                            self.edge(pen, end);
                            pen = end;
                        }
                        Segment::Curve(control, end) => {
                            let (c, end) = (put(control), put(end));
                            self.curve(pen, c, end);
                            pen = end;
                        }
                    }
                }
            }
            self.fill();
        }
    }

    /// 1 文字ぶんの面積を足して、`edges` を空に戻す。文字ごとに分けるので、ほかの文字が変わっても、丸めまで同じになる
    fn fill(&mut self) {
        let (first, last) = std::mem::replace(&mut self.columns, NOTHING);
        if first >= last {
            return;
        }
        let rows = self.rows.start * (self.width + 1)..self.rows.end * (self.width + 1);
        let pairs = self.edges[rows.clone()].chunks_exact_mut(self.width + 1).zip(self.cover[rows].chunks_exact_mut(self.width + 1));
        for (edges, cover) in pairs {
            let mut sum = 0.0;
            for (step, to) in edges[first..last].iter_mut().zip(&mut cover[first..last]) {
                sum += std::mem::take(step);
                *to = (*to + sum.abs()).min(1.0);
            }
        }
    }

    fn curve(&mut self, a: Point, c: Point, b: Point) {
        // まっすぐな線とのずれが 1/20 画素より小さくなる数に分ける
        let bulge = (a.x - 2.0 * c.x + b.x).hypot(a.y - 2.0 * c.y + b.y);
        let pieces = (bulge * 5.0).sqrt().ceil().clamp(1.0, 24.0);
        let mut old = a;
        for i in 1..=pieces as u32 {
            let t = i as f32 / pieces;
            let mix = |a: f32, c: f32, b: f32| (1.0 - t) * (1.0 - t) * a + 2.0 * t * (1.0 - t) * c + t * t * b;
            let next = at(mix(a.x, c.x, b.x), mix(a.y, c.y, b.y));
            self.edge(old, next);
            old = next;
        }
    }

    fn edge(&mut self, a: Point, b: Point) {
        edge(&mut self.edges, self.width, &self.rows, &mut self.columns, a, b);
    }
}

/// 辺 1 本の、画素ごとの面積の増え方を足す。`edges` は 1 行に `width + 1` 個で、足すのは `rows` の行だけ。`columns` は、足した列の範囲
pub(crate) fn edge(edges: &mut [f32], width: usize, rows: &std::ops::Range<usize>, columns: &mut (usize, usize), a: Point, b: Point) {
    if a.y == b.y {
        return;
    }
    let (sign, a, b) = if a.y < b.y { (1.0, a, b) } else { (-1.0, b, a) };
    let slope = (b.x - a.x) / (b.y - a.y);
    let (first, last) = (a.y.max(rows.start as f32), b.y.min(rows.end as f32));
    if first >= last {
        return;
    }
    let limit = width as f32;
    for y in first as usize..(last.ceil() as usize).min(rows.end) {
        let (top, bottom) = (first.max(y as f32), last.min(y as f32 + 1.0));
        let high = bottom - top;
        if high <= 0.0 {
            continue;
        }
        let row = &mut edges[y * (width + 1)..][..=width];
        let ends = [a.x + (top - a.y) * slope, a.x + (bottom - a.y) * slope];
        let (l, r) = (ends[0].min(ends[1]), ends[0].max(ends[1]));
        columns.0 = columns.0.min(l.max(0.0) as usize);
        columns.1 = columns.1.max((r.max(0.0) as usize + 2).min(width + 1));
        // 左にはみ出した分は、左の端に寄せる。右にはみ出した分は、ここには関係ない
        if r <= 0.0 {
            row[0] += sign * high;
            continue;
        }
        if l >= limit {
            continue;
        }
        let per = if r > l { high / (r - l) } else { 0.0 };
        if per == 0.0 {
            put(row, l as usize, l, l, sign * high);
            continue;
        }
        let mut at = l;
        if l < 0.0 {
            row[0] += sign * per * -l;
            at = 0.0;
        }
        while at < r.min(limit) {
            let cell = at as usize;
            let next = r.min(cell as f32 + 1.0).min(limit);
            put(row, cell, at, next, sign * per * (next - at));
            if next <= at {
                break;
            }
            at = next;
        }
    }
}

/// 1 画素の中を通る、縦の長さ `high` の線。右側の面積だけ、その画素が覆われる
fn put(row: &mut [f32], cell: usize, from: f32, to: f32, high: f32) {
    let right = 1.0 - ((from + to) * 0.5 - cell as f32);
    row[cell] += high * right;
    row[cell + 1] += high * (1.0 - right);
}
