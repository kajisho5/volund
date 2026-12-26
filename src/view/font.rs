//! Text. Holds the curves of the outlines and computes directly the area they cover in each pixel. All sizes and weights are drawn from one set of data.
//! The typeface is a part of Geist (SIL Open Font License 1.1, third_party/geist/): the letters of the languages of Europe. The rest comes from the computer (`outside`)

use crate::view::line::{Area, Point, at};
use crate::view::outside;
use std::sync::{LazyLock, OnceLock};

pub(crate) struct Glyph {
    pub code: u16,
    pub advance: f32,
    pub heavier: f32,    // the difference to the width of the heavy one
    pub like: Option<u8>, // the one that the spacing is taken from: e for é
    made: Option<(u16, u8)>, // the letter and the mark it is made of, if there is a mark
    parts: &'static [u8], // where the shapes are. Only the letters that are used are unpacked
    contours: OnceLock<Vec<Contour>>,
}

impl Glyph {
    /// One that comes from outside
    pub(crate) fn new(advance: f32, contours: Vec<Contour>) -> Self {
        Glyph { code: 0, advance, heavier: 0.0, like: None, made: None, parts: &[], contours: contours.into() }
    }
    pub(crate) fn contours(&self) -> &[Contour] {
        self.contours.get_or_init(|| FONT.unpack(self.parts))
    }
}

/// Each letter is there once, so the same place is the same letter
impl PartialEq for &'static Glyph {
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(*self, *other)
    }
}

pub(crate) struct Contour {
    pub start: Knot,
    pub segments: Vec<Segment>,
}

/// The place in the light one, and the difference to the heavy one
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Knot {
    pub x: f32,
    pub y: f32,
    pub dx: f32,
    pub dy: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Segment {
    Straight(Knot),
    Curve(Knot, Knot),
}

struct Font {
    glyphs: Vec<Glyph>,
    order: Vec<u16>, // the numbers of the glyphs, sorted by their codes
    kerns: Vec<(u8, u8, i8)>, // sorted
    shapes: Vec<&'static [u8]>, // é and e share one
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
    let [glyphs, kerns, shapes] = [data.short(), data.short(), data.short()];
    const PART: usize = 8;
    let glyphs: Vec<_> = (0..glyphs)
        .map(|_| {
            let (code, advance) = (data.short(), f32::from(data.short() as i16));
            let [heavier, like] = data.take();
            let (letter, [mark, count]) = (data.short(), data.take());
            let (parts, rest) = data.0.split_at(usize::from(count) * PART);
            data.0 = rest;
            let made = (letter != u16::MAX).then_some((letter, mark));
            Glyph { code, advance, heavier: f32::from(heavier as i8), like: (like != u8::MAX).then_some(like), made, parts, contours: OnceLock::new() }
        })
        .collect();
    let order = glyphs.iter().map(|_| data.short()).collect();
    let kerns = (0..kerns).map(|_| data.take().map(|x: u8| x)).map(|[l, r, k]| (l, r, k as i8)).collect();
    let shapes = (0..shapes)
        .map(|_| {
            let count = usize::from(data.0[0]);
            let kinds = &data.0[1..][..count.div_ceil(8)];
            let points = count + kinds.iter().map(|x| x.count_ones() as usize).sum::<usize>();
            let (shape, rest) = data.0.split_at(1 + kinds.len() + points * 6);
            data.0 = rest;
            shape
        })
        .collect();
    Font { glyphs, order, kerns, shapes }
});

impl Font {
    fn number(&self, c: char) -> Option<u16> {
        let code = u16::try_from(c as u32).ok()?;
        self.order.binary_search_by_key(&code, |&i| self.glyphs[usize::from(i)].code).ok().map(|at| self.order[at])
    }
    fn find(&self, c: char) -> Option<&Glyph> {
        let i = self.number(c)?;
        Some(&self.glyphs[usize::from(i)])
    }
    fn kern(&self, l: &Glyph, r: &Glyph) -> f32 {
        let (Some(l), Some(r)) = (l.like, r.like) else { return 0.0 };
        self.kerns.binary_search_by_key(&(l, r), |&(l, r, _)| (l, r)).map_or(0.0, |i| f32::from(self.kerns[i].2))
    }
    fn unpack(&self, parts: &'static [u8]) -> Vec<Contour> {
        let mut parts = Reader(parts);
        let mut contours = Vec::new();
        while !parts.0.is_empty() {
            let (shape, start) = (parts.short(), parts.knot());
            let mut data = Reader(self.shapes[usize::from(shape)]);
            let count = usize::from(data.byte());
            let (kinds, rest) = data.0.split_at(count.div_ceil(8));
            data.0 = rest;
            let mut knot = || {
                let Knot { x, y, dx, dy } = data.knot();
                Knot { x: start.x + x, y: start.y + y, dx: start.dx + dx, dy: start.dy + dy }
            };
            let segment = |i: usize| if kinds[i / 8] >> (i % 8) & 1 == 0 { Segment::Straight(knot()) } else { Segment::Curve(knot(), knot()) };
            contours.push(Contour { start, segments: (0..count).map(segment).collect() });
        }
        contours
    }
    /// é from e and ´
    fn join(&self, letter: char, mark: char) -> Option<char> {
        let mark = u8::try_from((mark as u32).checked_sub(0x300)?).ok()?;
        let made = Some((self.number(letter)?, mark));
        let whole = self.glyphs.iter().find(|glyph| glyph.made == made)?;
        char::from_u32(whole.code.into())
    }
}

/// The shape of a letter: from the own typeface, or else from those of the computer
fn find(c: char) -> Option<&'static Glyph> {
    FONT.find(c).or_else(|| outside::find(c))
}

/// The first letter that not everyone can be expected to see in the window. Of the others, either VOLUND has the shape, or the usual OS comes with it
pub fn unexpected(text: &str) -> Option<char> {
    joined(text).find(|&c| FONT.find(c).is_none() && !outside::is_expected(c))
}

/// How many letters are inside
#[cfg(test)]
pub(crate) fn count() -> usize {
    FONT.glyphs.len()
}

/// Letters and marks that are written one after the other become one, as é. The Finder of macOS writes the names of files that way.
/// The line in “Built-in” and “3-band” is short. Everywhere else it is a minus sign, as wide as a digit
fn joined(text: &str) -> impl Iterator<Item = char> {
    let mut rest = text.chars().peekable();
    let mut last = ' ';
    std::iter::from_fn(move || {
        let mut c = rest.next()?;
        let before = std::mem::replace(&mut last, c);
        if c == '-' {
            let next = rest.peek().copied().unwrap_or(' ');
            let is_letter = |c: char| c.is_ascii_alphabetic() || c >= 'À'; // as good as the tables of Unicode here, and those are 2.6 KB
            let is_inside = is_letter(before) && (is_letter(next) || next.is_ascii_digit()) || before.is_ascii_digit() && is_letter(next);
            return Some(if is_inside { c } else { '\u{2212}' });
        }
        while let Some(whole) = rest.peek().filter(|&&mark| mark >= '\u{300}').and_then(|&mark| FONT.join(c, mark).or_else(|| outside::join(c, mark))) {
            c = whole;
            rest.next();
        }
        Some(c)
    })
}

/// How to write. Lengths are in pixels
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Type {
    pub size: f32,
    pub weight: f32,
    /// The length added between characters
    pub gap: f32,
}

/// Where each character starts. Characters that no typeface has become □
fn placed(text: &str, how: Type) -> impl Iterator<Item = (Option<&'static Glyph>, f32, f32)> {
    let (unit, heavy) = (how.size / 1000.0, (how.weight - LIGHT) / (HEAVY - LIGHT));
    let (mut x, mut last) = (0.0, None);
    joined(text).map(move |c| {
        let glyph = find(c);
        if let (Some(l), Some(r)) = (last, glyph) {
            x += FONT.kern(l, r) * unit;
        }
        last = glyph;
        let wide = glyph.map_or(1000.0, |glyph| glyph.advance + glyph.heavier * heavy) * unit;
        let start = x;
        x += wide + how.gap;
        (glyph, start, wide)
    })
}

/// The height of the capitals (with the size of the text as 1)
pub(crate) const TALL: f32 = 0.71;

/// How many characters no typeface has, so that they become □
pub(crate) fn lost(text: &str) -> usize {
    joined(text).filter(|&c| find(c).is_none()).count()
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

/// For each character, the number of its shape and its left end (1 is a thousandth of the text size). None if there is a character the own typeface lacks
#[cfg(test)]
pub(crate) fn letters(text: &str, how: Type) -> Option<Vec<(usize, i32)>> {
    let number = |glyph: Option<&'static Glyph>| FONT.glyphs.iter().position(|one| Some(one) == glyph);
    placed(text, how).map(|(glyph, x, _)| Some((number(glyph)?, (x * 1000.0 / how.size).round() as i32))).collect()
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
    for contour in FONT.glyphs[glyph].contours() {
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
            for contour in glyph.contours() {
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
