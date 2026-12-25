//! A plate that holds how dense each pixel is. Lays thousands of thin lines into one picture. Overlaps do not get denser: the densest one stays

use crate::view::line::{Area, Point, at};

/// One point along a line: place, thickness, density (0 to 1)
pub type Knot = (Point, f32, f32);

pub struct Plate {
    pub(crate) wide: usize,
    pub(crate) high: usize,
    pub(crate) dense: Vec<u8>,
    zoom: f32,
    shift: Point, // which pixel of the plate (0, 0) at 100 % lands on
    /// Nothing has been drawn yet
    blank: bool,
    /// For each column, down to which row from the top something is drawn. Empty until `hide_below` is used
    depth: Vec<usize>,
    /// Is the ground black? Used to turn the shading the other way round
    pub dark: bool,
}

impl Plate {
    /// `area` is the place in window pixels. Must be whole numbers
    pub(crate) fn new(area: Area, origin: Point, zoom: f32, dark: bool) -> Self {
        let (wide, high) = ((area.x1 - area.x0) as usize, (area.y1 - area.y0) as usize);
        Plate { wide, high, dense: vec![0; wide * high], zoom, shift: at(origin.x - area.x0, origin.y - area.y0), blank: true, depth: Vec::new(), dark }
    }
    /// Draws with `mid` placed on `p`, scaled by `scale`
    pub fn placed(&mut self, p: Point, scale: f32, mid: Point, draw: impl FnOnce(&mut Self)) {
        let before = (self.zoom, self.shift);
        let p = self.put(p);
        self.zoom *= scale;
        self.shift = at(p.x - mid.x * self.zoom, p.y - mid.y * self.zoom);
        draw(self);
        (self.zoom, self.shift) = before;
    }
    fn put(&self, p: Point) -> Point {
        at(p.x * self.zoom + self.shift.x, p.y * self.zoom + self.shift.y)
    }
    /// The range of the numbers of the pixels that touch the plate
    fn span(from: f32, to: f32, most: usize) -> std::ops::Range<usize> {
        // Broken numbers become 0. Ranges that are too wide are cut at the ends of the plate
        // From 0 up, just converting to an integer rounds down
        let (from, to) = (from.clamp(0.0, most as f32) as usize, to.clamp(0.0, most as f32));
        let end = to as usize;
        from..(end + usize::from((end as f32) < to)).max(from)
    }

    /// A line through the points
    pub fn run(&mut self, knots: impl IntoIterator<Item = Knot>) {
        let mut last: Option<Knot> = None;
        for (p, thick, shade) in knots {
            let now = (self.put(p), thick * self.zoom * 0.5, shade);
            if let Some(last) = last.replace(now) {
                self.stroke(last, now);
            }
        }
    }
    pub fn line(&mut self, a: Point, b: Point, thick: f32, shade: f32) {
        self.run([(a, thick, shade), (b, thick, shade)]);
    }
    /// A filled circle
    pub fn dot(&mut self, p: Point, r: f32, shade: f32) {
        let one = (self.put(p), r * self.zoom, shade);
        self.stroke(one, one);
    }

    /// One line with round ends. The thickness and density change evenly from end to end
    fn stroke(&mut self, (a, ra, da): Knot, (b, rb, db): Knot) {
        let (dx, dy) = (b.x - a.x, b.y - a.y);
        let long = (dx * dx + dy * dy).sqrt();
        let reach = ra.max(rb) + 0.5;
        if da.max(db) <= 0.0 || ra.max(rb) <= 0.0 || !(long + reach).is_finite() {
            return;
        }
        let per = 1.0 / (long * long).max(1.0e-9);
        let (left, right) = (a.x.min(b.x) - reach, a.x.max(b.x) + reach);
        let rows = Self::span(a.y.min(b.y) - reach, a.y.max(b.y) + reach, self.high);
        self.drew(Self::span(left, right, self.wide), rows.end);
        for y in rows {
            let down = y as f32 + 0.5 - a.y;
            // For a slanted line, only what the line reaches in this row is painted
            let (mut from, mut to) = (left, right);
            if dy.abs() > long * 0.05 {
                let (mid, half) = (a.x + down * dx / dy, reach * long / dy.abs());
                (from, to) = (from.max(mid - half), to.min(mid + half));
            }
            let span = Self::span(from, to, self.wide);
            let first = span.start;
            for (i, dense) in self.dense[y * self.wide..][span].iter_mut().enumerate() {
                let along = (first + i) as f32 + 0.5 - a.x;
                let t = ((along * dx + down * dy) * per).clamp(0.0, 1.0);
                let (off, low) = (along - t * dx, down - t * dy);
                let (d, half) = ((off * off + low * low).sqrt(), ra + (rb - ra) * t);
                let cover = ((d + 0.5).min(half) - (d - 0.5).max(-half)).clamp(0.0, 1.0);
                *dense = (*dense).max((cover * (da + (db - da) * t) * 255.0) as u8);
            }
        }
    }

    /// Erases what is below the line. The mountain in front hides the ones behind it. No column is looked at beyond where something is drawn
    pub fn hide_below(&mut self, points: &[Point], deep: f32) {
        let deep = deep * self.zoom;
        if self.depth.is_empty() {
            self.depth = vec![if self.blank { 0 } else { self.high }; self.wide];
        }
        for pair in points.windows(2) {
            let (mut a, mut b) = (self.put(pair[0]), self.put(pair[1]));
            if a.x > b.x {
                (a, b) = (b, a);
            }
            for x in Self::span(a.x - 0.5, b.x - 0.5, self.wide) {
                let t = ((x as f32 + 0.5 - a.x) / (b.x - a.x).max(1.0e-6)).clamp(0.0, 1.0);
                let y = a.y + (b.y - a.y) * t;
                let gap = Self::span(y, y + deep, self.high);
                let depth = &mut self.depth[x];
                if gap.start < *depth {
                    let count = gap.end.min(*depth) - gap.start;
                    self.dense[gap.start * self.wide + x..].iter_mut().step_by(self.wide).take(count).for_each(|dense| *dense = 0);
                    if *depth <= gap.end {
                        *depth = gap.start;
                    }
                }
            }
        }
    }
    /// Something was drawn in the columns `across` from the left, down to row `down` from the top
    fn drew(&mut self, across: std::ops::Range<usize>, down: usize) {
        self.blank = false;
        if !self.depth.is_empty() {
            self.depth[across].iter_mut().for_each(|depth| *depth = (*depth).max(down));
        }
    }

    /// How many pixels a length of 1 is now
    pub fn scale(&self) -> f32 {
        self.zoom
    }
    /// The middle of the `i`-th pixel from the left of the plate
    pub fn x(&self, i: usize) -> f32 {
        (i as f32 + 0.5 - self.shift.x) / self.zoom
    }
    /// Decides how dense each pixel is, row by row. `draw` is given the row, its height, and the size of one pixel
    pub fn wash(&mut self, mut draw: impl FnMut(&Self, &mut [u8], f32, f32)) {
        self.drew(0..self.wide, self.high);
        let mut dense = std::mem::take(&mut self.dense);
        let px = 1.0 / self.zoom;
        for (j, row) in dense.chunks_exact_mut(self.wide.max(1)).enumerate() {
            draw(self, row, (j as f32 + 0.5 - self.shift.y) / self.zoom, px);
        }
        self.dense = dense;
    }

    /// Fills rings all at once. The density of any point is `base` plus the sum of the `step` of the rings around that point.
    /// However many rings are nested, it only takes following the edges once and adding up sideways once
    pub fn pour<'a>(&mut self, base: f32, rings: impl IntoIterator<Item = (&'a [Point], f32)>) {
        self.drew(0..self.wide, self.high);
        let across = self.wide + 2;
        let mut sums = vec![0.0_f32; across * self.high];
        for (points, step) in rings {
            for (a, b) in edges(points) {
                self.edge(&mut sums, self.put(a), self.put(b), step);
            }
        }
        for (row, sums) in self.dense.chunks_exact_mut(self.wide.max(1)).zip(sums.chunks_exact(across)) {
            let mut dense = base;
            for (out, more) in row.iter_mut().zip(sums) {
                dense += more;
                *out = (dense.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
            }
        }
    }
    /// One edge. Puts down, row by row, how much the pixels to the right of it gain
    fn edge(&self, sums: &mut [f32], a: Point, b: Point, step: f32) {
        if a.y == b.y || !(a.x + a.y + b.x + b.y).is_finite() {
            return;
        }
        let (step, a, b) = if a.y < b.y { (-step, a, b) } else { (step, b, a) };
        let lean = (b.x - a.x) / (b.y - a.y);
        let most = self.wide as f32;
        for y in Self::span(a.y, b.y, self.high) {
            let (top, foot) = ((y as f32).max(a.y), (y as f32 + 1.0).min(b.y));
            if foot <= top {
                continue;
            }
            let more = (foot - top) * step;
            let (p, q) = (a.x + (top - a.y) * lean, a.x + (foot - a.y) * lean);
            let (p, q) = (p.min(q).clamp(0.0, most), p.max(q).clamp(0.0, most));
            let row = &mut sums[y * (self.wide + 2)..][..self.wide + 2];
            let (first, last) = (p as usize, q as usize);
            if first == last {
                let right = (p + q) * 0.5 - first as f32;
                row[first] += more * (1.0 - right);
                row[first + 1] += more * right;
                continue;
            }
            // An edge that runs far sideways is split by how much of it passes through each pixel
            let per = more / (q - p);
            let mut before = 0.0; // the total added so far to the pixels on the left
            for x in first..=last {
                let (l, r) = ((x as f32).max(p), (x as f32 + 1.0).min(q));
                // All of what passed by on the left; of what passes through this pixel, only what is to the right of it
                let here = per * ((l - p) + (r - l) * (x as f32 + 1.0 - (l + r) * 0.5));
                row[x] += here - before;
                before = here;
                if x == last {
                    row[x + 1] += more - before;
                }
            }
        }
    }

    /// Lays one grain on top and makes it denser. `r` is the radius; however fine, it is never smaller than one pixel
    pub fn add(&mut self, p: Point, r: f32, shade: f32) {
        self.drew(0..self.wide, self.high);
        let p = self.put(p);
        let real = r * self.zoom;
        let r = real.max(1.0);
        // What was widened to one pixel is made fainter, so that the density of the whole does not change
        let shade = shade * 255.0 * (real / r).powi(2);
        for y in Self::span(p.y - r + 0.5, p.y + r - 0.5, self.high) {
            let down = 1.0 - (y as f32 + 0.5 - p.y).abs() / r;
            let row = y * self.wide;
            for x in Self::span(p.x - r + 0.5, p.x + r - 0.5, self.wide) {
                let part = down * (1.0 - (x as f32 + 0.5 - p.x).abs() / r);
                if part > 0.0 {
                    let cell = &mut self.dense[row + x];
                    *cell = cell.saturating_add((shade * part + 0.5) as u8);
                }
            }
        }
    }
    /// Lights the inside of four corners on top of what is there. Even when neighbors share a side, there is neither gap nor overlap
    pub fn light(&mut self, corners: &[Point; 4], shade: f32) {
        self.drew(0..self.wide, self.high);
        let q = corners.map(|p| self.put(p));
        let more = (shade * 255.0 + 0.5).min(255.0) as u8;
        let (top, foot) = q.iter().fold((f32::MAX, f32::MIN), |a, p| (a.0.min(p.y), a.1.max(p.y)));
        if more == 0 || !(top < self.high as f32 && foot > 0.0) {
            return;
        }
        // Is the middle of the pixel inside?
        for y in (top - 0.5).ceil().max(0.0) as usize..((foot - 0.5).ceil().max(0.0) as usize).min(self.high) {
            let level = y as f32 + 0.5;
            let mut cuts = [f32::MAX; 4];
            let mut n = 0;
            for i in 0..4 {
                let (a, b) = (q[i], q[(i + 1) % 4]);
                if (a.y <= level) != (b.y <= level) {
                    // Always counted from the upper end, so that the answer is the same as for the neighboring shape
                    let (a, b) = if a.y < b.y { (a, b) } else { (b, a) };
                    cuts[n] = a.x + (b.x - a.x) * (level - a.y) / (b.y - a.y);
                    n += 1;
                }
            }
            cuts[..n].sort_unstable_by(f32::total_cmp);
            for pair in cuts[..n].as_chunks::<2>().0 {
                let (from, to) = ((pair[0] - 0.5).ceil().max(0.0) as usize, ((pair[1] - 0.5).ceil().max(0.0) as usize).min(self.wide));
                if from < to {
                    self.dense[y * self.wide + from..y * self.wide + to].iter_mut().for_each(|cell| *cell = cell.saturating_add(more));
                }
            }
        }
    }
    /// A thin light that rises `long` from `foot`. The higher up, the fainter
    pub fn streak(&mut self, foot: Point, long: f32, shade: f32) {
        self.drew(0..self.wide, self.high);
        let (p, top) = (self.put(foot), self.put(at(foot.x, foot.y - long)));
        let x = p.x - 0.5;
        if x < 0.0 || x >= self.wide as f32 - 1.0 || p.y - top.y < 1.0 {
            return;
        }
        let (i, s, per) = (x as usize, x.fract(), 1.0 / (p.y - top.y));
        let span = Self::span(top.y, p.y + (p.y - top.y) * 0.2, self.high);
        let (first, count) = (span.start, span.len());
        let (left, right) = (shade * 255.0 * (1.0 - s), shade * 255.0 * s);
        for (j, row) in self.dense[first * self.wide..].chunks_exact_mut(self.wide).take(count).enumerate() {
            let up = (p.y - (first + j) as f32 - 0.5) * per;
            // At the foot it fades at once, above it fades slowly
            let part = (if up < 0.0 { 1.0 + up * 5.0 } else { 1.0 - up }).max(0.0);
            let part = part * part;
            let pair = &mut row[i..i + 2];
            pair[0] = pair[0].saturating_add((left * part + 0.5) as u8);
            pair[1] = pair[1].saturating_add((right * part + 0.5) as u8);
        }
    }
    /// Subtracts `base` from everything and multiplies the rest by `by`
    pub fn lower(&mut self, base: f32, by: f32) {
        let table: [u8; 256] = std::array::from_fn(|v| ((v as f32 - base * 255.0) * by).clamp(0.0, 255.0) as u8);
        self.dense.iter_mut().for_each(|cell| *cell = table[*cell as usize]);
    }
    /// Fills a shape without dents. What was below is hidden
    pub fn face(&mut self, corners: &[Point], shade: f32) {
        self.drew(0..self.wide, self.high);
        let points: Vec<Point> = corners.iter().map(|&p| self.put(p)).collect();
        let mut area = Area::EMPTY;
        points.iter().for_each(|&p| area.add(p));
        let turn: f32 = edges(&points).map(|(a, b)| a.x * b.y - b.x * a.y).sum();
        // For each side, the direction inwards and how far it is
        let sides: Vec<[f32; 3]> = edges(&points).filter_map(|(a, b)| {
            let (dx, dy) = (b.x - a.x, b.y - a.y);
            let long = (dx * dx + dy * dy).sqrt().copysign(turn);
            (long.abs() > 1.0e-4).then(|| [-dy / long, dx / long, (a.x * dy - a.y * dx) / long + 0.5])
        }).collect();
        if sides.len() < 3 || !turn.is_finite() {
            return;
        }
        let new = shade.clamp(0.0, 1.0) * 255.0;
        for y in Self::span(area.y0 - 0.5, area.y1 + 0.5, self.high) {
            // The range in this row that touches the shape, and the part of it that does not touch the edge
            let down = y as f32 + 0.5;
            let (mut left, mut right) = (area.x0 - 0.5, area.x1 + 0.5);
            let (mut from, mut to) = (left, right);
            for [nx, ny, d] in &sides {
                let rest = down * ny + d;
                if nx.abs() < 1.0e-3 {
                    if rest + nx.abs() * (self.wide as f32) <= 0.0 {
                        right = left;
                    }
                    if rest - nx.abs() * (self.wide as f32) < 1.0 {
                        to = from;
                    }
                } else if *nx > 0.0 {
                    (left, from) = (left.max(-rest / nx), from.max((1.0 - rest) / nx));
                } else {
                    (right, to) = (right.min(-rest / nx), to.min((1.0 - rest) / nx));
                }
            }
            if left >= right {
                continue;
            }
            let span = Self::span(left - 1.0, right + 1.0, self.wide);
            let inner = if to - from > 4.0 { Self::span(from + 1.0, to - 2.0, self.wide) } else { span.end..span.end };
            let row = &mut self.dense[y * self.wide..][..self.wide];
            row[inner.clone()].fill((new + 0.5) as u8);
            for x in (span.start..inner.start.min(span.end)).chain(inner.end.max(span.start)..span.end) {
                let across = x as f32 + 0.5;
                let cover = sides.iter().fold(1.0_f32, |cover, [nx, ny, d]| cover.min(across * nx + down * ny + d));
                if cover > 0.0 {
                    let old = f32::from(row[x]);
                    row[x] = (old + (new - old) * cover + 0.5) as u8;
                }
            }
        }
    }
}

fn edges(points: &[Point]) -> impl Iterator<Item = (Point, Point)> + '_ {
    points.iter().copied().zip(points.iter().copied().cycle().skip(1))
}
