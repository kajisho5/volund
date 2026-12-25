//! The formula of a line. Straight lines and knob rings are the same line; only the bend differs. Lengths are in pixels

use std::f32::consts::PI;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Point {
    pub x: f32,
    pub y: f32,
}

pub const fn at(x: f32, y: f32) -> Point {
    Point { x, y }
}

/// A rectangular area. `x1` and `y1` are not included
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Area {
    pub x0: f32,
    pub y0: f32,
    pub x1: f32,
    pub y1: f32,
}

impl Area {
    pub const EMPTY: Area = Area { x0: f32::INFINITY, y0: f32::INFINITY, x1: f32::NEG_INFINITY, y1: f32::NEG_INFINITY };

    pub fn of(x: f32, y: f32, w: f32, h: f32) -> Self {
        Area { x0: x, y0: y, x1: x + w, y1: y + h }
    }
    pub fn add(&mut self, p: Point) {
        *self = Area { x0: self.x0.min(p.x), y0: self.y0.min(p.y), x1: self.x1.max(p.x), y1: self.y1.max(p.y) };
    }
    pub fn join(&mut self, other: Area) {
        self.add(at(other.x0, other.y0));
        self.add(at(other.x1, other.y1));
    }
    pub fn cut(self, other: &Area) -> Self {
        Area { x0: self.x0.max(other.x0), y0: self.y0.max(other.y0), x1: self.x1.min(other.x1), y1: self.y1.min(other.y1) }
    }
    pub fn grown(self, by: f32) -> Self {
        Area { x0: self.x0 - by, y0: self.y0 - by, x1: self.x1 + by, y1: self.y1 + by }
    }
    /// Is the point inside?
    pub fn has(&self, p: Point) -> bool {
        p.x >= self.x0 && p.x < self.x1 && p.y >= self.y0 && p.y < self.y1
    }
    pub fn touches(&self, other: &Area) -> bool {
        self.x0 < other.x1 && other.x0 < self.x1 && self.y0 < other.y1 && other.y0 < self.y1
    }
}

/// One line. Passes through `mid` towards `way` (right is 0, down is 90 degrees). Places on it are lengths measured from the middle of the line as 0
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Line {
    pub mid: Point,
    pub way: f32,
    /// How much it bends (one over the radius). 0 is straight, positive bends to the right
    pub bend: f32,
    pub from: f32,
    pub to: f32,
    pub half: f32,
}

impl Line {
    pub(crate) fn straight(a: Point, b: Point, thick: f32) -> Self {
        let (dx, dy) = (b.x - a.x, b.y - a.y);
        let half = 0.5 * dx.hypot(dy);
        Line { mid: at((a.x + b.x) * 0.5, (a.y + b.y) * 0.5), way: dy.atan2(dx), bend: 0.0, from: -half, to: half, half: thick * 0.5 }
    }

    /// Part of a ring. Around `center`, 270 degrees clockwise from the bottom left (135 degrees). `from` and `to` are 0 to 1
    pub(crate) fn ring(center: Point, r: f32, from: f32, to: f32, thick: f32) -> Self {
        let reach = 1.5 * PI * r;
        Line {
            mid: at(center.x, center.y - r), way: 0.0, bend: 1.0 / r, from: (from - 0.5) * reach, to: (to - 0.5) * reach,
            half: thick * 0.5,
        }
    }

    /// Turns a place on the line into a place on the screen
    pub(crate) fn place(&self, s: f32) -> Point {
        let turn = self.bend * s;
        // When the bend is small, the division loses digits, so an approximation is used
        let (along, side) = if turn.abs() < 1.0e-3 {
            (s, 0.5 * turn * s)
        } else {
            (turn.sin() / self.bend, (1.0 - turn.cos()) / self.bend)
        };
        let (sin, cos) = self.way.sin_cos();
        at(self.mid.x + along * cos - side * sin, self.mid.y + along * sin + side * cos)
    }

    /// The area that contains everything to paint
    pub(crate) fn area(&self) -> Area {
        self.area_of(self.from, self.to)
    }

    /// The area of only the part of the line from `from` to `to`
    pub(crate) fn area_of(&self, from: f32, to: f32) -> Area {
        let pieces = ((self.bend * (to - from)).abs() / 0.25).ceil().clamp(1.0, 64.0);
        let mut area = Area::EMPTY;
        for i in 0..=pieces as u32 {
            area.add(self.place(from + (to - from) * i as f32 / pieces));
        }
        // The bulge between two points is radius × (1 − cos(0.125))
        let swell = if self.bend == 0.0 { 0.0 } else { 0.008 / self.bend.abs() };
        area.grown(self.half + 1.0 + swell)
    }

    /// The area that changes from the line drawn before. If only the places of the ends differ, only what lies between
    pub(crate) fn change(&self, old: &Line) -> Area {
        let same = |a: &Line| Line { from: 0.0, to: 0.0, ..*a };
        if same(self) != same(old) {
            let (mut a, b) = (self.area(), old.area());
            a.join(b);
            return a;
        }
        let mut all = Area::EMPTY;
        for (a, b) in [(self.from, old.from), (self.to, old.to)] {
            if a != b {
                all.join(self.area_of(a.min(b) - 1.0, a.max(b) + 1.0));
            }
        }
        all
    }

    /// Prepares for painting
    pub(crate) fn pen(&self) -> Pen {
        let (sin, cos) = self.way.sin_cos();
        // The line that cuts an end is a linear expression of the place, for rings and straight lines alike. Positive means inside of the end
        let cut = |s: f32, sign: f32| {
            let p = self.place(s);
            let turn = self.way + self.bend * s;
            let (x, y) = (turn.cos() * sign, turn.sin() * sign);
            [x, y, -(x * p.x + y * p.y)]
        };
        let long = self.to - self.from;
        Pen {
            line: *self,
            sin,
            cos,
            cuts: [cut(self.from, 1.0), cut(self.to, -1.0)],
            // On a ring, the expression is positive on the opposite side too. Before the middle only the start is looked at, and beyond it only the end
            middle: (self.bend != 0.0 && long > 4.0).then(|| cut(0.5 * (self.from + self.to), 1.0)),
        }
    }
}

pub(crate) struct Pen {
    line: Line,
    sin: f32,
    cos: f32,
    cuts: [[f32; 3]; 2],
    middle: Option<[f32; 3]>,
}

/// How much of a pixel at distance `d` from the middle is covered by a band `2 × half` thick
#[inline]
pub(crate) fn strip(d: f32, half: f32) -> f32 {
    ((d + 0.5).min(half) - (d - 0.5).max(-half)).clamp(0.0, 1.0)
}

impl Pen {
    /// Does the line miss every pixel inside the circle of radius `r`?
    pub(crate) fn misses(&self, p: Point, r: f32) -> bool {
        self.distance(p.x, p.y).abs() > self.line.half + 0.5 + r
    }

    /// Of the pixels `from..to` in a row, those the line may touch. Outside of them it is always 0
    pub(crate) fn span(&self, from: usize, to: usize, y: f32) -> std::ops::Range<usize> {
        let line = &self.line;
        if line.bend == 0.0 {
            return from..to;
        }
        // Inside the outer circle of the ring and outside the inner one. Taken one pixel wider on each side
        let r = 1.0 / line.bend.abs();
        let (cx, cy) = (line.mid.x - self.sin / line.bend, line.mid.y + self.cos / line.bend);
        let half = |r: f32| (r * r - (y - cy) * (y - cy)).max(0.0).sqrt();
        let outer = half(r + line.half + 1.5);
        let inner = half((r - line.half - 1.5).max(0.0)) - 1.0;
        let (mut first, mut last) = (from.max((cx - outer - 1.0).max(0.0) as usize), to.min((cx + outer + 1.0).max(0.0) as usize));
        if inner > 0.0 {
            if first as f32 >= cx - inner {
                first = first.max((cx + inner).max(0.0) as usize);
            }
            if last as f32 <= cx + inner {
                last = last.min((cx - inner).max(0.0).ceil() as usize);
            }
        }
        if first < last { first..last } else { from..from }
    }

    /// The distance from the middle of the line
    #[inline(always)]
    fn distance(&self, x: f32, y: f32) -> f32 {
        let k = self.line.bend;
        let (dx, dy) = (x - self.line.mid.x, y - self.line.mid.y);
        let (along, side) = (dx * self.cos + dy * self.sin, dy * self.cos - dx * self.sin);
        // For a ring, it follows from the distance to the center of the circle
        let square = along * along + side * side;
        let round = (1.0 - 2.0 * k * side + k * k * square).max(0.0).sqrt();
        (2.0 * side - k * square) / (round + 1.0)
    }

    /// How much the line covers the pixels in a row. `x` and `y` are the middle of the first pixel
    #[inline]
    pub(crate) fn row(&self, x: f32, y: f32, out: &mut [f32]) {
        let line = &self.line;
        let [a, b] = self.cuts.map(|cut| (cut[0], cut[1] * y + cut[2] + 0.5));
        let ends = |x: f32| ((a.0 * x + a.1).clamp(0.0, 1.0), (b.0 * x + b.1).clamp(0.0, 1.0));
        if let Some(cut) = self.middle {
            let m = (cut[0], cut[1] * y + cut[2]);
            for (i, to) in out.iter_mut().enumerate() {
                let x = x + i as f32;
                let (first, last) = ends(x);
                let end = if m.0 * x + m.1 < 0.0 { first } else { last };
                *to = end * strip(self.distance(x, y), line.half);
            }
        } else {
            for (i, to) in out.iter_mut().enumerate() {
                let x = x + i as f32;
                let (first, last) = ends(x);
                *to = first * last * strip(self.distance(x, y), line.half);
            }
        }
    }
}
