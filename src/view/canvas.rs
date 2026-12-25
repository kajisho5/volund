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

    /// `i` 番目の形の、点の並び
    fn ring(&self, i: usize) -> &[Point] {
        &self.points[if i == 0 { 0 } else { self.ends[i - 1] }..self.ends[i]]
    }

    /// どの 1 枚に、どの形がかかるか。細い線は窓を広く通っても、かかる所はわずかなので、塗るのもここだけにする
    fn spots(&self, within: &Area) -> Vec<Spot> {
        let mut all = Vec::new();
        for ring in 0..self.ends.len() {
            let mut area = Area::EMPTY;
            self.ring(ring).iter().for_each(|&p| area.add(p));
            let area = area.cut(within);
            for y in tiles(area.y0, area.y1) {
                all.extend(tiles(area.x0, area.x1).map(|x| Spot { tile: (y, x), ring }));
            }
        }
        all.sort_unstable();
        all
    }

    /// 1 枚の、画素ごとの覆う割合。`x`・`y` は左上。何もかからなければ `None`
    fn cover(&self, spots: &[Spot], x: usize, y: usize) -> Option<Cover> {
        let tile = (y / TILE, x / TILE);
        let here = &spots[spots.partition_point(|spot| spot.tile < tile)..];
        let here = &here[..here.partition_point(|spot| spot.tile == tile)];
        if here.is_empty() {
            return None;
        }
        let mut edges = [0.0; (TILE + 1) * TILE];
        let mut columns = font::NOTHING;
        let near = |p: Point| at(p.x - x as f32, p.y - y as f32);
        for spot in here {
            let ring = self.ring(spot.ring);
            let mut last = near(ring[ring.len() - 1]);
            for &p in ring {
                let next = near(p);
                font::edge(&mut edges, TILE, &(0..TILE), &mut columns, last, next);
                last = next;
            }
        }
        let mut cover = [[0.0; TILE]; TILE];
        for (row, edges) in cover.iter_mut().zip(edges.as_chunks::<{ TILE + 1 }>().0) {
            let mut sum = 0.0_f32;
            for (to, step) in row.iter_mut().zip(edges) {
                sum += step;
                *to = sum.abs().min(1.0);
            }
        }
        Some(cover)
    }
}

/// 1 枚の、画素ごとの覆う割合
type Cover = [[f32; TILE]; TILE];

/// `ring` 番目の形が、上から何枚目・左から何枚目にかかるか
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Spot {
    tile: (usize, usize),
    ring: usize,
}

/// 画素の範囲にかかる、`TILE` ごとの番号。空の範囲（∞）は、始まりのほうが大きくなって、何も選ばれない
fn tiles(from: f32, to: f32) -> std::ops::Range<usize> {
    (from / SIDE).max(0.0) as usize..(to / SIDE).ceil().max(0.0) as usize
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
    Fill(&'a Outline, &'a [Spot]),
    Cells(Box<Cells<'a>>),
}

/// 塗るための準備をした升目
struct Cells<'a> {
    area: &'a Area,
    across: Vec<usize>, // 左の端から 1 画素ごとの、升の列
    columns: usize,
    dense: &'a [u8],
    /// 升の濃さごとの、塗る濃さ（0〜256）
    inks: [u16; 256],
    /// 升の濃さごとの、地に塗ったあとの色
    colors: [u32; 256],
}

impl Cells<'_> {
    /// 窓の上から `y` 番目の画素は、上から何行目の升か
    fn row(&self, y: usize) -> usize {
        let rows = self.dense.len() / self.columns;
        (((y as f32 + 0.5 - self.area.y0) / (self.area.y1 - self.area.y0) * rows as f32).max(0.0) as usize).min(rows - 1)
    }

    /// ほかに何もかからない 1 枚。色は濃さだけで決まるので、表を引くだけで済む
    fn tile(&self, part: &Area, x: usize, y: usize) -> [u32; TILE * TILE] {
        let mut pixels = [self.colors[0]; TILE * TILE];
        let (left, right) = (part.x0.floor() as usize - x, part.x1.ceil() as usize - x);
        let across = &self.across[((x + left) as f32 - self.area.x0) as usize..][..right - left];
        for row in part.y0.floor() as usize - y..part.y1.ceil() as usize - y {
            let (out, line) = (&mut pixels[row * TILE + left..][..right - left], &self.dense[self.row(y + row) * self.columns..][..self.columns]);
            if self.across.len() == self.columns {
                out.iter_mut().zip(&line[across[0]..]).for_each(|(to, &dense)| *to = self.colors[usize::from(dense)]);
            } else {
                out.iter_mut().zip(across).for_each(|(to, &column)| *to = self.colors[usize::from(line[column])]);
            }
        }
        pixels
    }

    /// 窓の左から `x` 番目より右の、`row` 行目の濃さ。塗るのは `area` の中だけなので、`x` は必ず `area` の中にある
    fn inks(&self, x: usize, row: usize, out: &mut [u16]) {
        let row = &self.dense[row * self.columns..][..self.columns];
        out.iter_mut().zip(&self.across[(x as f32 - self.area.x0) as usize..]).for_each(|(to, &column)| *to = self.inks[usize::from(row[column])]);
    }
}

impl<'a> Brush<'a> {
    fn new(item: &'a Item, within: &Area, ground: Rgb) -> Self {
        match &item.mark.shape {
            Shape::Line(line) => Brush::Line(line.pen()),
            Shape::Text { text, from, how } => {
                let mut mask = Mask::default();
                mask.draw(text, *from, *how, within);
                Brush::Mask(mask)
            }
            Shape::Fill(outline) => Brush::Fill(outline, &item.spots),
            Shape::Cells { area, columns, dense } => {
                let wide = area.x1 - area.x0;
                let across = (0..wide as usize).map(|x| (((x as f32 + 0.5) / wide * *columns as f32) as usize).min(columns - 1)).collect();
                let inks: [u16; 256] = std::array::from_fn(|i| ((i * usize::from(item.mark.ink.dense) + 127) / 255) as u16);
                let blend = |a: u16, c: usize| u32::from((u16::from(ground[c]) * (256 - a) + u16::from(item.mark.ink.rgb[c]) * a + 128) >> 8);
                let colors = inks.map(|a| blend(a, 0) << 16 | blend(a, 1) << 8 | blend(a, 2));
                Brush::Cells(Box::new(Cells { area, across, columns: *columns, dense, inks, colors }))
            }
        }
    }

    /// 1 行の、続いた画素を覆う割合。`x`・`y` は、最初の画素の左上。`cover` は、点で囲んだ形の、この 1 枚ぶん
    fn row(&self, x: usize, y: usize, cover: Option<&Cover>, out: &mut [f32]) {
        match self {
            Brush::Line(pen) => pen.row(x as f32 + 0.5, y as f32 + 0.5, out),
            Brush::Fill(..) => {
                if let Some(cover) = cover {
                    out.copy_from_slice(&cover[y % TILE][x % TILE..][..out.len()]);
                }
            }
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
            Brush::Cells(_) => {} // 割合ではなく濃さを持っているので、tile() がじかに使う
        }
    }
}

/// 描いた文字 1 つを読み戻したもの。場所は、大文字の上から、文字の下の線まで
#[derive(Clone, Debug)]
pub(crate) struct Said {
    pub text: String,
    pub area: Area,
    /// 入りきらずに、途中で切れているか
    pub cut: bool,
    /// 書体になく、□ になった文字の数
    pub lost: usize,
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
    spots: Vec<Spot>, // 点で囲んだ形だけ。ほかは空
}

impl Item {
    /// `window` は窓の全体
    fn new(mark: Mark, window: &Area) -> Self {
        let area = mark.shape.area().cut(&mark.clip).cut(window);
        let spots = if let Shape::Fill(outline) = &mark.shape { outline.spots(&area) } else { Vec::new() };
        Item { mark, area, spots }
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
        let window = Area::of(0.0, 0.0, self.width as f32, self.height as f32);
        for mark in marks {
            let Some(item) = old.next() else {
                let item = Item::new(mark, &window);
                self.spoil_item(&item);
                items.push(item);
                continue;
            };
            if item.mark == mark {
                items.push(item);
                continue;
            }
            let new = Item::new(mark, &window);
            let same = (item.mark.ink, item.mark.clip) == (new.mark.ink, new.mark.clip);
            if same && self.spoil_cells(&new, &item) {
                items.push(new);
                continue;
            }
            match new.mark.shape.change(&item.mark.shape).filter(|_| same) {
                Some(change) => self.spoil(change.cut(&new.mark.clip)),
                None => {
                    self.spoil_item(&item);
                    self.spoil_item(&new);
                }
            }
            items.push(new);
        }
        old.for_each(|item| self.spoil_item(&item));
        self.groups[group] = items;
    }

    /// 描いてある文字と、その組。見えないものは除く
    pub(crate) fn words(&self) -> impl Iterator<Item = (usize, Said)> {
        let marks = self.groups.iter().enumerate().flat_map(|(group, items)| items.iter().map(move |item| (group, &item.mark)));
        marks.filter_map(|(group, mark)| {
            let Shape::Text { text, from, how } = &mark.shape else { return None };
            let wide = font::width(text, *how) - how.gap;
            let area = Area { x0: from.x, y0: from.y - how.size * font::TALL, x1: from.x + wide, y1: from.y };
            let seen = area.cut(&mark.clip);
            let is_seen = mark.ink.dense > 0 && seen.x0 < seen.x1 && seen.y0 < seen.y1;
            let cut = text.ends_with('…') || seen.x0 > area.x0 + 1.0 || seen.x1 < area.x1 - 1.0;
            is_seen.then(|| (group, Said { text: text.clone(), area, cut, lost: font::lost(text) }))
        })
    }

    /// 全部を塗り直す
    pub(crate) fn spoil_all(&mut self) {
        self.stale.fill(true);
    }

    fn spoil_item(&mut self, item: &Item) {
        if !matches!(item.mark.shape, Shape::Fill(_)) {
            return self.spoil(item.area);
        }
        let columns = self.width.div_ceil(TILE);
        item.spots.iter().for_each(|spot| self.stale[spot.tile.0 * columns + spot.tile.1] = true);
    }

    /// 同じ場所にある 2 枚の板を比べて、違う所だけを塗り直す。1 升が 1 画素でなければ false
    fn spoil_cells(&mut self, new: &Item, old: &Item) -> bool {
        let (Shape::Cells { area, columns, dense }, Shape::Cells { area: place, columns: count, dense: before }) = (&new.mark.shape, &old.mark.shape) else { return false };
        let (wide, high) = ((area.x1 - area.x0) as usize, (area.y1 - area.y0) as usize);
        if (area, columns, dense.len()) != (place, count, before.len()) || *columns != wide || dense.len() != wide * high {
            return false;
        }
        let across = self.width.div_ceil(TILE);
        let (left, top) = (new.area.x0 as usize, new.area.y0 as usize); // 窓に見えている所
        let (right, foot) = (new.area.x1.ceil() as usize, new.area.y1.ceil() as usize);
        for y in top..foot {
            let from = (y as f32 - area.y0) as usize * wide;
            let line = from + (left as f32 - area.x0) as usize..from + (right as f32 - area.x0) as usize;
            let (line, before) = (&dense[line.clone()], &before[line]);
            if line == before {
                continue;
            }
            let mut x = left;
            while x < right {
                let next = ((x / TILE + 1) * TILE).min(right);
                let stale = &mut self.stale[y / TILE * across + x / TILE];
                *stale = *stale || line[x - left..next - left] != before[x - left..next - left];
                x = next;
            }
        }
        true
    }

    fn spoil(&mut self, area: Area) {
        let columns = self.width.div_ceil(TILE);
        let area = area.cut(&Area::of(0.0, 0.0, self.width as f32, self.height as f32));
        for y in tiles(area.y0, area.y1) {
            for x in tiles(area.x0, area.x1) {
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
        let brushes: Vec<(&Item, Brush)> = self.groups.iter().flatten().filter(touched).map(|item| (item, Brush::new(item, &all, self.ground))).collect();
        for &(x, y) in &stale {
            let pixels = self.tile(x, y, &brushes);
            give(&Tile { x, y, width: TILE.min(self.width - x), height: TILE.min(self.height - y), pixels: &pixels });
        }
        stale.len()
    }

    fn tile(&self, x: usize, y: usize, brushes: &[(&Item, Brush<'_>)]) -> [u32; TILE * TILE] {
        let here = Area::of(x as f32, y as f32, SIDE, SIDE);
        let mut touching = brushes.iter().filter(|(item, _)| item.area.touches(&here));
        if let (Some((item, Brush::Cells(cells))), None) = (touching.next(), touching.next()) {
            return cells.tile(&item.area.cut(&here), x, y);
        }
        // 赤・緑・青ごと、1 行ごと。1 行を 16 個の 16 ビットの数で持つと、どの CPU でも 8 個ずつまとめて計算できる
        let mut colors = self.ground.map(|color| [[u16::from(color); TILE]; TILE]);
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
            let cover = if let Brush::Fill(outline, spots) = brush { outline.cover(spots, x, y) } else { None };
            if cover.is_none() && matches!(brush, Brush::Fill(..)) {
                continue;
            }
            // 1 枚の中でも、かかっている所だけ
            let part = item.area.cut(&here);
            let (left, right) = (part.x0.floor() as usize - x, part.x1.ceil() as usize - x);
            let mut dense = [0_u16; TILE]; // 0〜256
            let mut last = None; // 今 dense に入っている、升の行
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
                if let Brush::Cells(cells) = brush {
                    let now = cells.row(y + row);
                    if last.replace(now) != Some(now) {
                        cells.inks(x + left, now, &mut dense[left..right]);
                    }
                } else {
                    let mut part = [0.0_f32; TILE];
                    brush.row(x + left, y + row, cover.as_ref(), &mut part[left..right]);
                    let full = f32::from(item.mark.ink.dense);
                    for (to, cover) in dense.iter_mut().zip(&part) {
                        // 2 の 23 乗を足すと、いちばん近い整数が、数の下のほうの桁にそのまま入る。整数への変換より速い
                        *to = (cover * full + 8_388_608.0).to_bits() as u16;
                    }
                }
                for (color, new) in colors.iter_mut().zip(item.mark.ink.rgb) {
                    let new = u16::from(new);
                    // 255 × 256 ＋ 128 は、16 ビットに収まる
                    color[row].iter_mut().zip(&dense).for_each(|(old, a)| *old = (*old * (256 - a) + new * a + 128) >> 8);
                }
            }
        }
        let mut pixels = [0; TILE * TILE];
        let [r, g, b] = &colors;
        for ((to, r), (g, b)) in pixels.as_chunks_mut::<TILE>().0.iter_mut().zip(r).zip(g.iter().zip(b)) {
            for i in 0..TILE {
                to[i] = u32::from(r[i]) << 16 | u32::from(g[i]) << 8 | u32::from(b[i]);
            }
        }
        pixels
    }
}
