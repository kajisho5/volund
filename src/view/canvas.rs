//! From the list of what to draw, paints only what changed. Holds no pictures: every 16×16 pixels are computed from the formulas each time

use crate::view::font::{self, Mask, Type};
use crate::view::line::{Area, Line, Pen, Point, at};

/// The width and height of one tile (pixels)
pub(crate) const TILE: usize = 16;
const SIDE: f32 = TILE as f32;

pub type Rgb = [u8; 3];

/// A color and how dense it is (0 to 256)
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Ink {
    pub rgb: Rgb,
    pub dense: u16,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Shape {
    Line(Line),
    Text { text: String, from: Point, how: Type },
    /// A shape enclosed by points
    Fill(Outline),
    /// A grid of squares of the same size. `dense` holds how dense each square is, row by row from the top left
    Cells { area: Area, columns: usize, dense: Vec<u8> },
}

/// A set of shapes enclosed by points. Clockwise ones are filled, counterclockwise ones cut out their part. The filled ones may overlap
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Outline {
    pub points: Vec<Point>,
    /// Where each shape ends in `points`
    pub ends: Vec<usize>,
}

impl Outline {
    pub(crate) fn add(&mut self, points: impl IntoIterator<Item = Point>) {
        self.points.extend(points);
        self.ends.push(self.points.len());
    }

    /// A line whose thickness differs from place to place. The points are the middle of the line and half the thickness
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
            // The gap that opens on the outside of a fold is filled with a triangle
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

    /// The points of the `i`-th shape
    fn ring(&self, i: usize) -> &[Point] {
        &self.points[if i == 0 { 0 } else { self.ends[i - 1] }..self.ends[i]]
    }

    /// Which shape touches which tile. Even when a thin line runs far across the window it touches only a little, so only that is painted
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

    /// How much each pixel of a tile is covered. `x` and `y` are the top left. `None` if nothing touches it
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

/// How much each pixel of a tile is covered
type Cover = [[f32; TILE]; TILE];

/// Which tile, counted from the top and from the left, the `ring`-th shape touches
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Spot {
    tile: (usize, usize),
    ring: usize,
}

/// The numbers, counted in `TILE`, that a range of pixels touches. In an empty range (∞) the start is the larger one, and nothing is chosen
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

    /// If it is the same kind as before and only part of it changed, the area that changes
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

/// A shape prepared for painting
enum Brush<'a> {
    Line(Pen),
    Mask(Mask),
    Fill(&'a Outline, &'a [Spot]),
    Cells(Box<Cells<'a>>),
}

/// A grid of squares prepared for painting
struct Cells<'a> {
    area: &'a Area,
    across: Vec<usize>, // the column of the square for each pixel from the left end
    columns: usize,
    dense: &'a [u8],
    /// How densely to paint (0 to 256), for each density of a square
    inks: [u16; 256],
    /// The color after painting on the ground, for each density of a square
    colors: [u32; 256],
}

impl Cells<'_> {
    /// Which row of squares, from the top, the `y`-th pixel from the top of the window is in
    fn row(&self, y: usize) -> usize {
        let rows = self.dense.len() / self.columns;
        (((y as f32 + 0.5 - self.area.y0) / (self.area.y1 - self.area.y0) * rows as f32).max(0.0) as usize).min(rows - 1)
    }

    /// A tile that nothing else touches. The color follows from the density alone, so a table lookup is enough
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

    /// The densities of row `row` from the `x`-th pixel of the window to the right. Only the inside of `area` is painted, so `x` is always within `area`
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

    /// How much each pixel of a run in one row is covered. `x` and `y` are the top left of the first pixel. `cover` is this tile's part of a shape enclosed by points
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
            Brush::Cells(_) => {} // it holds densities, not how much is covered, so tile() uses it directly
        }
    }
}

/// One text that was drawn, read back. The place runs from the top of the capitals to the baseline
#[derive(Clone, Debug)]
pub(crate) struct Said {
    pub text: String,
    pub area: Area,
    /// Is it cut off because it did not fit?
    pub cut: bool,
    /// How many characters the typeface lacks and that became □
    pub lost: usize,
}

/// One thing to draw
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Mark {
    pub shape: Shape,
    pub ink: Ink,
    /// Nothing is drawn outside this area. Aligned to the pixel edges
    pub clip: Area,
}

struct Item {
    mark: Mark,
    area: Area,
    spots: Vec<Spot>, // only for shapes enclosed by points. Empty for the others
}

impl Item {
    /// `window` is the whole window
    fn new(mark: Mark, window: &Area) -> Self {
        let area = mark.shape.area().cut(&mark.clip).cut(window);
        let spots = if let Shape::Fill(outline) = &mark.shape { outline.spots(&area) } else { Vec::new() };
        Item { mark, area, spots }
    }
}

/// One window. What to draw is held in groups, one for each part
pub(crate) struct Canvas {
    ground: Rgb,
    width: usize,
    height: usize,
    groups: Vec<Vec<Item>>,
    stale: Vec<bool>, // what to paint again
}

/// One painted tile. `pixels` has `TILE` per row, of which `width`×`height` are used. Each is 0x00RRGGBB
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

    /// Replaces the `group`-th group. Only what differs from before is marked to be painted again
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

    /// The texts that are drawn, and their groups. Those that cannot be seen are left out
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

    /// Paints everything again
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

    /// Compares two plates in the same place and paints again only what differs. false unless one square is one pixel
    fn spoil_cells(&mut self, new: &Item, old: &Item) -> bool {
        let (Shape::Cells { area, columns, dense }, Shape::Cells { area: place, columns: count, dense: before }) = (&new.mark.shape, &old.mark.shape) else { return false };
        let (wide, high) = ((area.x1 - area.x0) as usize, (area.y1 - area.y0) as usize);
        if (area, columns, dense.len()) != (place, count, before.len()) || *columns != wide || dense.len() != wide * high {
            return false;
        }
        let across = self.width.div_ceil(TILE);
        let (left, top) = (new.area.x0 as usize, new.area.y0 as usize); // what can be seen in the window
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

    /// Paints only what has to be painted again and hands over the tiles one by one. Returns how many were painted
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
        // Prepares only what touches the places to paint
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
        // One row each of red, green and blue. With a row held as 16 numbers of 16 bits, every CPU can compute 8 of them at a time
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
            // Within the tile too, only where it touches
            let part = item.area.cut(&here);
            let (left, right) = (part.x0.floor() as usize - x, part.x1.ceil() as usize - x);
            let mut dense = [0_u16; TILE]; // 0 to 256
            let mut last = None; // the row of squares that is in dense now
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
                        // Adding 2 to the 23rd puts the nearest integer straight into the low digits of the number. Faster than converting to an integer
                        *to = (cover * full + 8_388_608.0).to_bits() as u16;
                    }
                }
                for (color, new) in colors.iter_mut().zip(item.mark.ink.rgb) {
                    let new = u16::from(new);
                    // 255 × 256 + 128 fits in 16 bits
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
