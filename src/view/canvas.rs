//! 描いたものの並びから、変わった所だけを塗る。絵は持たず、16×16 画素ごとに、そのつど式から計算する

use crate::view::font::{self, Mask, Type};
use crate::view::line::{Area, Line, Pen, Point, at};

/// 1 枚の幅と高さ（画素）
pub(crate) const TILE: usize = 16;
const SIDE: f32 = TILE as f32;

pub type Rgb = [u8; 3];

/// 色と、濃さ（0〜256）
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Ink {
    pub rgb: Rgb,
    pub dense: u16,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Shape {
    Line(Line),
    Text { text: String, from: Point, how: Type },
    /// 点で囲んだ形
    Fill(Outline),
    /// 同じ大きさの升目。`dense` は左上から 1 行ずつ、升ごとの濃さ
    Cells { area: Area, columns: usize, dense: Vec<u8> },
}

/// 点で囲んだ形の集まり。右回りの形は塗り、左回りの形はその分をくり抜く。塗る形どうしは、重なっていてよい
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Outline {
    pub points: Vec<Point>,
    /// 形ごとの、`points` の終わりの場所
    pub ends: Vec<usize>,
}

impl Outline {
    pub(crate) fn add(&mut self, points: impl IntoIterator<Item = Point>) {
        self.points.extend(points);
        self.ends.push(self.points.len());
    }

    /// 場所ごとに太さが違う線。点は、線の真ん中と太さの半分
    pub(crate) fn stroke(points: &[(Point, f32)]) -> Self {
        let mut all = Outline::default();
        let mut last: Option<[Point; 2]> = None;
        for pair in points.windows(2) {
            let [(a, wa), (b, wb)] = [pair[0], pair[1]];
            let (dx, dy) = (b.x - a.x, b.y - a.y);
            let long = dx.hypot(dy);
            if long < 1.0e-4 {
                continue;
            }
            let (nx, ny) = (dy / long, -dx / long);
            let side = |p: Point, w: f32| at(p.x + nx * w, p.y + ny * w);
            let start = [side(a, wa), side(a, -wa)];
            // 折れ目の外側にできるすき間を、三角で埋める
            if let Some([l, r]) = last {
                let turn = |p: Point, q: Point| (p.x - a.x) * (q.y - a.y) - (p.y - a.y) * (q.x - a.x);
                if turn(l, start[0]) > 0.0 {
                    all.add([a, l, start[0]]);
                } else {
                    all.add([a, start[1], r]);
                }
            }
            let end = [side(b, wb), side(b, -wb)];
            all.add([start[0], end[0], end[1], start[1]]);
            last = Some(end);
        }
        all
    }

    fn area(&self) -> Area {
        let mut area = Area::EMPTY;
        self.points.iter().for_each(|&p| area.add(p));
        area.grown(1.0)
    }

    /// 形ごとの、点の並び
    pub(crate) fn rings(&self) -> impl Iterator<Item = &[Point]> {
        let mut from = 0;
        self.ends.iter().map(move |&to| &self.points[std::mem::replace(&mut from, to)..to])
    }
}

impl Shape {
    fn area(&self) -> Area {
        match self {
            Shape::Line(line) => line.area(),
            Shape::Text { text, from, how } => font::area(text, *from, *how),
            Shape::Fill(outline) => outline.area(),
            Shape::Cells { area, .. } => *area,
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
enum Brush<'a> {
    Line(Pen),
    Mask(Mask),
    Cells { area: &'a Area, columns: usize, dense: &'a [u8] },
}

impl<'a> Brush<'a> {
    fn new(shape: &'a Shape, within: &Area) -> Self {
        match shape {
            Shape::Line(line) => Brush::Line(line.pen()),
            Shape::Text { text, from, how } => {
                let mut mask = Mask::default();
                mask.draw(text, *from, *how, within);
                Brush::Mask(mask)
            }
            Shape::Fill(outline) => {
                let mut mask = Mask::default();
                mask.shape(outline.rings(), &outline.area(), within);
                Brush::Mask(mask)
            }
            Shape::Cells { area, columns, dense } => Brush::Cells { area, columns: *columns, dense },
        }
    }

    /// 1 行の、続いた画素を覆う割合。`x`・`y` は、最初の画素の左上
    fn row(&self, x: usize, y: usize, out: &mut [f32]) {
        match self {
            Brush::Line(pen) => pen.row(x as f32 + 0.5, y as f32 + 0.5, out),
            Brush::Mask(mask) => {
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
            Brush::Cells { area, columns, dense } => {
                let rows = dense.len() / columns;
                let place = |v: f32, from: f32, to: f32, count: usize| (((v - from) / (to - from) * count as f32).max(0.0) as usize).min(count - 1);
                let row = place(y as f32 + 0.5, area.y0, area.y1, rows) * columns;
                for (i, to) in out.iter_mut().enumerate() {
                    *to = f32::from(dense[row + place((x + i) as f32 + 0.5, area.x0, area.x1, *columns)]) / 255.0;
                }
            }
        }
    }
}

/// 描くもの 1 つ
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Mark {
    pub shape: Shape,
    pub ink: Ink,
    /// この範囲の外には描かない。画素の境目にそろえてある
    pub clip: Area,
}

struct Item {
    mark: Mark,
    area: Area,
}

impl Item {
    fn new(mark: Mark) -> Self {
        let area = mark.shape.area().cut(&mark.clip);
        Item { mark, area }
    }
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
    pub(crate) fn show(&mut self, group: usize, marks: Vec<Mark>) {
        if self.groups.len() <= group {
            self.groups.resize_with(group + 1, Vec::new);
        }
        let mut old = std::mem::take(&mut self.groups[group]).into_iter();
        let mut items = Vec::with_capacity(marks.len());
        for mark in marks {
            let Some(item) = old.next() else {
                let item = Item::new(mark);
                self.spoil(item.area);
                items.push(item);
                continue;
            };
            if item.mark == mark {
                items.push(item);
                continue;
            }
            let new = Item::new(mark);
            let same = (item.mark.ink, item.mark.clip) == (new.mark.ink, new.mark.clip);
            match new.mark.shape.change(&item.mark.shape).filter(|_| same) {
                Some(change) => self.spoil(change.cut(&new.mark.clip)),
                None => {
                    self.spoil(item.area);
                    self.spoil(new.area);
                }
            }
            items.push(new);
        }
        old.for_each(|item| self.spoil(item.area));
        self.groups[group] = items;
    }

    /// 全部を塗り直す
    #[cfg(test)]
    pub(crate) fn spoil_all(&mut self) {
        self.stale.fill(true);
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
        let brushes: Vec<(&Item, Brush)> = self.groups.iter().flatten().filter(touched).map(|item| (item, Brush::new(&item.mark.shape, &all))).collect();
        for &(x, y) in &stale {
            let pixels = self.tile(x, y, &brushes);
            give(&Tile { x, y, width: TILE.min(self.width - x), height: TILE.min(self.height - y), pixels: &pixels });
        }
        stale.len()
    }

    fn tile(&self, x: usize, y: usize, brushes: &[(&Item, Brush<'_>)]) -> [u32; TILE * TILE] {
        let mut colors = [[u32::from(self.ground[0]); TILE * TILE], [u32::from(self.ground[1]); TILE * TILE], [u32::from(self.ground[2]); TILE * TILE]];
        let here = Area::of(x as f32, y as f32, SIDE, SIDE);
        let middle = at(here.x0 + SIDE * 0.5, here.y0 + SIDE * 0.5);
        for (item, brush) in brushes {
            if !item.area.touches(&here) {
                continue;
            }
            if let Brush::Line(pen) = brush
                && pen.misses(middle, SIDE * 0.708)
            {
                continue;
            }
            // 1 枚の中でも、かかっている所だけ
            let part = item.area.cut(&here);
            let (left, right) = (part.x0.floor() as usize - x, part.x1.ceil() as usize - x);
            for row in part.y0.floor() as usize - y..part.y1.ceil() as usize - y {
                let (left, right) = match brush {
                    Brush::Line(pen) => {
                        let span = pen.span(x + left, x + right, (y + row) as f32 + 0.5);
                        (span.start - x, span.end - x)
                    }
                    _ => (left, right),
                };
                if left >= right {
                    continue;
                }
                let mut cover = [0.0; TILE];
                let cover = &mut cover[left..right];
                brush.row(x + left, y + row, cover);
                let mut dense = [0_u32; TILE];
                let dense = &mut dense[left..right];
                dense.iter_mut().zip(&*cover).for_each(|(to, cover)| *to = (cover * f32::from(item.mark.ink.dense) + 0.5) as i32 as u32);
                for (color, new) in colors.iter_mut().zip(item.mark.ink.rgb) {
                    let color = &mut color[row * TILE + left..row * TILE + right];
                    color.iter_mut().zip(&*dense).for_each(|(old, &a)| *old = (*old * (256 - a) + u32::from(new) * a + 128) >> 8);
                }
            }
        }
        let [r, g, b] = colors;
        std::array::from_fn(|i| r[i] << 16 | g[i] << 8 | b[i])
    }
}
