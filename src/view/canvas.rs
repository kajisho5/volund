//! 描いたものの並びから、変わった所だけを塗る。絵は持たず、16×16 画素ごとに、そのつど式から計算する

use crate::view::font::{self, Mask, Type};
use crate::view::line::{Area, Line, Pen, Point, at, strip};

/// 1 枚の幅と高さ（画素）
pub(crate) const TILE: usize = 16;
const SIDE: f32 = TILE as f32;

pub(crate) type Rgb = [u8; 3];

/// 色と、濃さ（0〜256）
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Ink {
    pub rgb: Rgb,
    pub dense: u16,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Shape {
    Line(Line),
    Dot { mid: Point, r: f32 },
    /// 四角い枠。線は内側へ `thick` だけ
    Frame { area: Area, thick: f32 },
    /// 点をつないだ線
    Chain { points: Vec<Point>, thick: f32 },
    Text { text: String, from: Point, how: Type },
}

impl Shape {
    fn area(&self) -> Area {
        match self {
            Shape::Line(line) => line.area(),
            Shape::Dot { mid, r } => Area { x0: mid.x - r, y0: mid.y - r, x1: mid.x + r, y1: mid.y + r }.grown(1.0),
            Shape::Frame { area, .. } => area.grown(1.0),
            Shape::Chain { points, thick } => {
                let mut area = Area::EMPTY;
                points.iter().for_each(|&p| area.add(p));
                area.grown(thick * 0.5 + 1.0)
            }
            Shape::Text { text, from, how } => font::area(text, *from, *how),
        }
    }

    /// 前と同じ種類で、一部だけが変わったときの、変わる所の範囲
    fn change(&self, old: &Shape) -> Option<Area> {
        match (self, old) {
            (Shape::Line(new), Shape::Line(old)) => Some(new.change(old)),
            (Shape::Text { text, from, how }, Shape::Text { text: old, from: a, how: b }) if (from, how) == (a, b) => {
                Some(font::change(old, text, *from, *how))
            }
            _ => None,
        }
    }
}

/// 塗るための準備をした形
enum Brush {
    Lines(Vec<Pen>),
    Dot { mid: Point, r: f32 },
    Frame { mid: Point, w: f32, h: f32, thick: f32 },
    Text(Mask),
}

impl Brush {
    fn new(shape: &Shape, within: &Area) -> Self {
        match shape {
            Shape::Line(line) => Brush::Lines(vec![line.pen()]),
            Shape::Dot { mid, r } => Brush::Dot { mid: *mid, r: *r },
            Shape::Frame { area, thick } => Brush::Frame {
                mid: at((area.x0 + area.x1) * 0.5, (area.y0 + area.y1) * 0.5), w: (area.x1 - area.x0) * 0.5, h: (area.y1 - area.y0) * 0.5, thick: *thick,
            },
            Shape::Chain { points, thick } => {
                // つなぎ目が欠けないように、少し伸ばす
                let long = |line: Line| Line { from: line.from - thick * 0.25, to: line.to + thick * 0.25, ..line };
                let lines = points.windows(2).map(|ends| long(Line::straight(ends[0], ends[1], *thick)));
                Brush::Lines(lines.filter(|line| line.area().touches(within)).map(|line| line.pen()).collect())
            }
            Shape::Text { text, from, how } => {
                let mut mask = Mask::default();
                mask.draw(text, *from, *how, within);
                Brush::Text(mask)
            }
        }
    }

    /// 1 行の、続いた画素を覆う割合。`x`・`y` は、最初の画素の左上
    fn row(&self, x: usize, y: usize, near: &[bool], out: &mut [f32]) {
        let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
        match self {
            Brush::Lines(pens) => {
                let mut pens = pens.iter().zip(near).filter(|(_, near)| **near).map(|(pen, _)| pen);
                match pens.next() {
                    Some(pen) => pen.row(px, py, out),
                    None => out.fill(0.0),
                }
                for pen in pens {
                    let mut more = [0.0; TILE];
                    let more = &mut more[..out.len()];
                    pen.row(px, py, more);
                    out.iter_mut().zip(more).for_each(|(a, b)| *a = a.max(*b));
                }
            }
            Brush::Dot { mid, r } => {
                for (i, to) in out.iter_mut().enumerate() {
                    let (dx, dy) = (px + i as f32 - mid.x, py - mid.y);
                    *to = (r + 0.5 - (dx * dx + dy * dy).sqrt()).clamp(0.0, 1.0);
                }
            }
            Brush::Frame { mid, w, h, thick } => {
                let (outer, inner) = (strip(py - mid.y, *h), strip(py - mid.y, h - thick));
                for (i, to) in out.iter_mut().enumerate() {
                    let dx = px + i as f32 - mid.x;
                    *to = strip(dx, *w) * outer - strip(dx, w - thick) * inner;
                }
            }
            Brush::Text(mask) => {
                out.fill(0.0);
                let (down, right) = (y as i32 - mask.y, x as i32 - mask.x);
                if (0..mask.height as i32).contains(&down) {
                    let row = &mask.cover[down as usize * (mask.width + 1)..][..mask.width];
                    let (skip, from) = ((-right).max(0) as usize, right.max(0) as usize);
                    if let (Some(to), Some(row)) = (out.get_mut(skip..), row.get(from..)) {
                        to.iter_mut().zip(row).for_each(|(to, cover)| *to = *cover);
                    }
                }
            }
        }
    }
}

struct Item {
    shape: Shape,
    ink: Ink,
    area: Area,
}

/// 窓 1 枚。描くものは、部品ごとの組に分けて持つ
pub(crate) struct Canvas {
    ground: Rgb,
    width: usize,
    height: usize,
    groups: Vec<Vec<Item>>,
    stale: Vec<bool>, // 塗り直す所
}

/// 塗り終わった 1 枚。`pixels` は 1 行 `TILE` 個で、使うのは `width`×`height` 個。1 個は 0x00RRGGBB
pub(crate) struct Tile<'a> {
    pub x: usize,
    pub y: usize,
    pub width: usize,
    pub height: usize,
    pub pixels: &'a [u32; TILE * TILE],
}

impl Canvas {
    pub(crate) fn new(width: usize, height: usize, ground: Rgb) -> Self {
        let stale = vec![true; width.div_ceil(TILE) * height.div_ceil(TILE)];
        Canvas { ground, width, height, groups: Vec::new(), stale }
    }

    /// `group` 番目の組を入れ替える。前と違う所だけを、塗り直す所にする
    pub(crate) fn show(&mut self, group: usize, shapes: Vec<(Shape, Ink)>) {
        if self.groups.len() <= group {
            self.groups.resize_with(group + 1, Vec::new);
        }
        let mut old = std::mem::take(&mut self.groups[group]).into_iter();
        let mut items = Vec::with_capacity(shapes.len());
        for (shape, ink) in shapes {
            let before = old.next();
            if let Some(item) = before {
                if item.shape == shape && item.ink == ink {
                    items.push(item);
                    continue;
                }
                let area = shape.area();
                match shape.change(&item.shape).filter(|_| item.ink == ink) {
                    Some(change) => self.spoil(change),
                    None => {
                        self.spoil(item.area);
                        self.spoil(area);
                    }
                }
                items.push(Item { shape, ink, area });
            } else {
                let area = shape.area();
                self.spoil(area);
                items.push(Item { shape, ink, area });
            }
        }
        old.for_each(|item| self.spoil(item.area));
        self.groups[group] = items;
    }

    fn spoil(&mut self, area: Area) {
        let columns = self.width.div_ceil(TILE);
        // 空の範囲（∞）は、始まりのほうが大きくなって、何も選ばれない
        let range = |from: f32, to: f32, size: usize| (from / SIDE).max(0.0) as usize..((to / SIDE).ceil().max(0.0) as usize).min(size.div_ceil(TILE));
        for y in range(area.y0, area.y1, self.height) {
            for x in range(area.x0, area.x1, self.width) {
                self.stale[y * columns + x] = true;
            }
        }
    }

    /// 塗り直す所だけを塗って、1 枚ずつ渡す。戻り値は、塗った枚数
    pub(crate) fn paint(&mut self, mut give: impl FnMut(&Tile)) -> usize {
        let columns = self.width.div_ceil(TILE);
        let mut stale = Vec::new();
        let mut all = Area::EMPTY;
        for (i, _) in self.stale.iter().enumerate().filter(|(_, stale)| **stale) {
            let (x, y) = (i % columns * TILE, i / columns * TILE);
            all.join(Area::of(x as f32, y as f32, SIDE, SIDE));
            stale.push((x, y));
        }
        self.stale.fill(false);
        // 塗る所にかかるものだけを準備する
        let touched = |item: &&Item| item.area.touches(&all) && stale.iter().any(|&(x, y)| item.area.touches(&Area::of(x as f32, y as f32, SIDE, SIDE)));
        let brushes: Vec<(&Item, Brush)> = self.groups.iter().flatten().filter(touched).map(|item| (item, Brush::new(&item.shape, &all))).collect();
        for &(x, y) in &stale {
            let pixels = self.tile(x, y, &brushes);
            give(&Tile { x, y, width: TILE.min(self.width - x), height: TILE.min(self.height - y), pixels: &pixels });
        }
        stale.len()
    }

    fn tile(&self, x: usize, y: usize, brushes: &[(&Item, Brush)]) -> [u32; TILE * TILE] {
        let mut colors = [[u32::from(self.ground[0]); TILE * TILE], [u32::from(self.ground[1]); TILE * TILE], [u32::from(self.ground[2]); TILE * TILE]];
        let here = Area::of(x as f32, y as f32, SIDE, SIDE);
        let middle = at(here.x0 + SIDE * 0.5, here.y0 + SIDE * 0.5);
        let mut near = Vec::new();
        for (item, brush) in brushes {
            if !item.area.touches(&here) {
                continue;
            }
            near.clear();
            if let Brush::Lines(pens) = brush {
                near.extend(pens.iter().map(|pen| !pen.misses(middle, SIDE * 0.708)));
                if !near.contains(&true) {
                    continue;
                }
            }
            // 1 枚の中でも、かかっている所だけ
            let part = item.area.cut(&here);
            let (left, right) = (part.x0.floor() as usize - x, part.x1.ceil() as usize - x);
            for row in part.y0.floor() as usize - y..part.y1.ceil() as usize - y {
                let mut cover = [0.0; TILE];
                let cover = &mut cover[left..right];
                brush.row(x + left, y + row, &near, cover);
                let mut dense = [0_u32; TILE];
                let dense = &mut dense[left..right];
                dense.iter_mut().zip(&*cover).for_each(|(to, cover)| *to = (cover * f32::from(item.ink.dense) + 0.5) as i32 as u32);
                for (color, new) in colors.iter_mut().zip(item.ink.rgb) {
                    let color = &mut color[row * TILE + left..row * TILE + right];
                    color.iter_mut().zip(&*dense).for_each(|(old, &a)| *old = (*old * (256 - a) + u32::from(new) * a + 128) >> 8);
                }
            }
        }
        let [r, g, b] = colors;
        std::array::from_fn(|i| r[i] << 16 | g[i] << 8 | b[i])
    }
}
