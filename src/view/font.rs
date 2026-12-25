//! Text. Holds the curves of the outlines and computes directly the area they cover in each pixel. All sizes and weights are drawn from one set of data.
//! The typeface is a part of Geist (SIL Open Font License 1.1, third_party/geist/)

use crate::view::line::{Area, Point, at};
use std::sync::LazyLock;

struct Glyph {
    code: u16,
    advance: f32,
    heavier: f32, // the difference to the width of the heavy one
    contours: Vec<Contour>,
}

struct Contour {
    start: Knot,
    segments: Vec<Segment>,
}

/// The place in the light one, and the difference to the heavy one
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
    kerns: Vec<(u8, u8, i8)>, // sorted
}

/// The range of weights. The data has the two ends, and what lies between is joined in a straight line
const LIGHT: f32 = 450.0;
const HEAVY: f32 = 650.0;

struct Reader(&'static [u8]);

impl Reader {
    fn take<const N: usize>(&mut self) -> [u8; N] {
        let (head, rest) = self.0.split_first_chunk().expect("geist.bin is cut short");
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
        // The minus sign is made a line as wide as a digit
        let code = if c == '-' { 0x2212 } else { u16::try_from(c as u32).ok()? };
        self.glyphs.iter().position(|glyph| glyph.code == code)
    }
    fn kern(&self, l: usize, r: usize) -> f32 {
        let wanted = (l as u8, r as u8);
        self.kerns.binary_search_by_key(&wanted, |&(l, r, _)| (l, r)).map_or(0.0, |i| f32::from(self.kerns[i].2))
    }
}

/// How to write. Lengths are in pixels
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Type {
    pub size: f32,
    pub weight: f32,
    /// The length added between characters
    pub gap: f32,
}

/// Where each character starts. Characters the typeface lacks become □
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

/// The height of the capitals (with the size of the text as 1)
pub(crate) const TALL: f32 = 0.71;

/// How many characters the typeface lacks and become □
pub(crate) fn lost(text: &str) -> usize {
    text.chars().filter(|&c| FONT.find(c).is_none()).count()
}

/// The width of a run of characters
pub(crate) fn width(text: &str, how: Type) -> f32 {
    placed(text, how).last().map_or(0.0, |(_, x, wide)| x + wide)
}

/// The area that contains everything to paint when the left end and the baseline are at `from`
pub(crate) fn area(text: &str, from: Point, how: Type) -> Area {
    tall(from, how, 0.0, width(text, how))
}

fn tall(from: Point, how: Type, x0: f32, x1: f32) -> Area {
    Area { x0: from.x + x0, y0: from.y - how.size, x1: from.x + x1, y1: from.y + how.size * 0.3 }.grown(1.0 + how.size * 0.08)
}

/// The area that changes when only the characters change, at the same place and in the same type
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

/// For each character, the number of its shape and its left end (1 is a thousandth of the text size). None if there is a character the typeface lacks
#[cfg(test)]
pub(crate) fn letters(text: &str, how: Type) -> Option<Vec<(usize, i32)>> {
    placed(text, how).map(|(glyph, x, _)| Some((glyph?, (x * 1000.0 / how.size).round() as i32))).collect()
}

/// The outline of one character, written as an SVG path. 1 is a thousandth of the text size, and down is positive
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
            // No space is needed before a negative number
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

/// How much a run of characters covers. `width`×`height` pixels from `x` and `y`
#[derive(Default)]
pub(crate) struct Mask {
    pub x: i32,
    pub y: i32,
    pub width: usize,
    pub height: usize,
    /// `width + 1` per row
    pub cover: Vec<f32>,
    /// How the area grows at each edge of the current character. In the same order as `cover`
    edges: Vec<f32>,
    /// The first and last of the columns written to in `edges`
    columns: (usize, usize),
    /// The rows to compute
    rows: std::ops::Range<usize>,
}

impl Mask {
    /// Makes room so that only the rows that touch `within` are computed. How places are counted does not depend on `within`
    /// (if the rounding of fractions changed, the picture would not be the same)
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

    /// Adds the area of one character and empties `edges`. Done per character, so it is the same down to the rounding even if other characters change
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
        // Split into as many as it takes for the difference to a straight line to be less than 1/20 of a pixel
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

/// Adds, for one edge, how the area grows from pixel to pixel. `edges` has `width + 1` per row; only `rows` are touched, and `columns` is what was touched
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
        // What sticks out on the left is moved to the left end. What sticks out on the right does not matter here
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

/// A line of height `high` that passes through one pixel. The pixel is covered by the area to the right of it
fn put(row: &mut [f32], cell: usize, from: f32, to: f32, high: f32) {
    let right = 1.0 - ((from + to) * 0.5 - cell as f32);
    row[cell] += high * right;
    row[cell + 1] += high * (1.0 - right);
}
