//! Water: marbling, droplets, a pool

use super::form::smooth;
use super::nature::{Cue, Dice, Life};
use crate::view::line::{Point, at};
use crate::view::motion::mix;
use crate::view::plate::Plate;
use std::f32::consts::TAU;

// ---- Marbling

/// The edge of one drop that fell
struct Ring {
    points: Vec<Point>,
    /// 1 if the inside is darker than the outside, −1 if it is lighter, 0 if they are the same
    step: f32,
}

/// One drop, still spreading
struct Source {
    at: Point,
    left: f32, // the square of the radius it will still spread by
    pace: f32,
}

/// Ink dropped on water. When one drop falls, the square of the distance from its center grows by the same amount everywhere.
/// Water does not swell, so the pattern is pushed aside without being crushed
pub struct Marble {
    size: (f32, f32),
    rings: Vec<Ring>,
    sources: Vec<Source>,
    paper: f32, // the sum of the rings that went outside, all around the window
    flow: f32,
    clock: f32,
    since: f32, // since the last drop by finger
    turn: usize,
    dice: Dice,
}

const STIR: f32 = 24.0;

impl Marble {
    pub fn new(wide: f32, high: f32) -> Self {
        let size = (wide, high);
        let mut all = Marble { size, rings: vec![], sources: vec![], paper: 0.0, flow: 0.0, clock: 0.0, since: 0.0, turn: 0, dice: Dice(7) };
        // The first pattern. Let 34 drops fall and stir twice. It is spread beyond the four corners
        let r = (wide * high * 2.0 / TAU * 2.0 / 34.0).sqrt();
        for i in 0..34 {
            let p = at(wide * (0.5 + 0.2 * (i as f32 * 0.9).sin()), high * (0.5 + 0.06 * (i as f32 * 1.7).cos()));
            all.drop(p, r, i % 2 == 0);
            while !all.sources.is_empty() {
                all.spread(0.05);
                all.tidy();
            }
        }
        for (from, way) in [(0.34, 1.0), (0.66, -1.0)] {
            for i in 0..44 {
                let y = if way > 0.0 { i as f32 / 44.0 } else { 1.0 - i as f32 / 44.0 };
                all.stir(at(wide * from, high * (0.1 + 0.8 * y)), (0.0, high * 0.8 / 44.0 * way));
                all.tidy();
            }
        }
        all
    }
    /// How dark it is at that place
    fn shade(&self, p: Point) -> f32 {
        self.paper + self.rings.iter().filter(|ring| ring.step != 0.0).map(|ring| ring.step * around(&ring.points, p)).sum::<f32>()
    }
    fn drop(&mut self, p: Point, r: f32, ink: bool) {
        let step = f32::from(ink) - self.shade(p).round();
        // The size it starts with pushes what is around it away too
        self.push(p, 1.0);
        let points = (0..16).map(|i| (i as f32 / 16.0 * TAU).sin_cos()).map(|(s, c)| at(p.x + c, p.y + s)).collect();
        self.rings.push(Ring { points, step });
        self.sources.push(Source { at: p, left: r * r - 1.0, pace: r * r / 0.22 });
    }
    /// Adds `more` to the square of the distance from the center `c`
    fn push(&mut self, c: Point, more: f32) {
        for p in self.rings.iter_mut().flat_map(|ring| &mut ring.points) {
            let (dx, dy) = (p.x - c.x, p.y - c.y);
            let far = (1.0 + more / (dx * dx + dy * dy).max(0.01)).sqrt();
            *p = at(c.x + dx * far, c.y + dy * far);
        }
    }
    fn spread(&mut self, seconds: f32) {
        for i in 0..self.sources.len() {
            let source = &mut self.sources[i];
            // Fast at first, then slower and slower
            let more = (source.left * (1.0 - (-seconds / 0.12).exp()) + source.pace * seconds * 0.1).min(source.left);
            source.left -= more;
            let c = source.at;
            self.push(c, more);
        }
        self.sources.retain(|source| source.left > 0.01);
    }
    /// As the finger at `p` moves by `way`, the water around it moves. A flow that wells up nowhere and vanishes nowhere
    fn stir(&mut self, p: Point, way: (f32, f32)) {
        let move_ = |q: &mut Point| {
            let (x, y) = (q.x - p.x, q.y - p.y);
            let near = (-(x * x + y * y) / (2.0 * STIR * STIR)).exp();
            let turn = (way.0 * y - way.1 * x) / (STIR * STIR);
            *q = at(q.x + (way.0 - turn * y) * near, q.y + (way.1 + turn * x) * near);
        };
        self.rings.iter_mut().flat_map(|ring| &mut ring.points).for_each(move_);
        self.sources.iter_mut().for_each(|source| move_(&mut source.at));
    }
    /// The slow flow while sound plays
    fn drift(&mut self, seconds: f32) {
        let (w, h) = self.size;
        let (by, t) = (self.flow * seconds, self.clock);
        let (a, b) = (TAU / w, TAU / h);
        let (p0, p1) = ((t * 0.31).sin() * 1.4, (t * 0.23).cos() * 1.4);
        for p in self.rings.iter_mut().flat_map(|ring| &mut ring.points) {
            let ((sx, cx), (sy, cy)) = ((p.x * a + p0).sin_cos(), (p.y * b * 0.5 + p1).sin_cos());
            let (s2, c2) = (p.y * b + p.x * a * 0.5 - p1).sin_cos();
            *p = at(p.x + by * (sx * cy * 0.9 + c2 * 0.5 + s2 * 0.0), p.y - by * (cx * sy * 1.8 * a / b + c2 * 0.25 * a / b));
        }
    }
    /// Adds points where it stretched, and takes them out where it shrank. Clears away what went outside
    fn tidy(&mut self) {
        let (w, h) = self.size;
        let total: usize = self.rings.iter().map(|ring| ring.points.len()).sum();
        let gap = 2.6 * (total as f32 / 14_000.0).max(1.0);
        let seen = |p: Point, more: f32| p.x > -more && p.x < w + more && p.y > -more && p.y < h + more;
        for ring in &mut self.rings {
            let old = std::mem::take(&mut ring.points);
            let Some(&last) = old.last() else { continue };
            let mut last = last;
            let mut before = old[old.len().saturating_sub(2)];
            ring.points.reserve(old.len() + 16);
            for (k, &p) in old.iter().enumerate() {
                let long = (p.x - last.x).hypot(p.y - last.y);
                let gap = if seen(p, 70.0) || seen(last, 70.0) { gap } else { 9.0 };
                if long < gap * 0.3 && old.len() > 12 {
                    continue;
                }
                let more = (long / gap).floor().min(24.0);
                if more > 0.0 {
                    // Added points go on a smooth curve that also passes through the points before and after. If a neighbour is too far away, a straight line
                    let after = old[(k + 1) % old.len()];
                    let near = |q: Point, r: Point| (q.x - r.x).hypot(q.y - r.y) < 3.0 * long;
                    let lean = |q: Point, r: Point, even: bool| if even { ((r.x - q.x) * 0.5, (r.y - q.y) * 0.5) } else { (p.x - last.x, p.y - last.y) };
                    let (a, b) = (lean(before, p, near(before, last)), lean(last, after, near(after, p)));
                    for i in 1..=more as usize {
                        let t = i as f32 / (more + 1.0);
                        let (t2, t3) = (t * t, t * t * t);
                        let (h0, h1, h2, h3) = (2.0 * t3 - 3.0 * t2 + 1.0, t3 - 2.0 * t2 + t, 3.0 * t2 - 2.0 * t3, t3 - t2);
                        ring.points.push(at(h0 * last.x + h1 * a.0 + h2 * p.x + h3 * b.0, h0 * last.y + h1 * a.1 + h2 * p.y + h3 * b.1));
                    }
                }
                ring.points.push(p);
                (before, last) = (last, p);
            }
        }
        let mut paper = self.paper;
        self.rings.retain(|ring| {
            if ring.points.iter().any(|&p| seen(p, 30.0)) {
                return ring.points.len() > 2;
            }
            paper += ring.step * around(&ring.points, at(w * 0.5, h * 0.5));
            false
        });
        self.paper = paper;
    }
}

/// How many times it goes around `p`
fn around(points: &[Point], p: Point) -> f32 {
    let Some(&last) = points.last() else { return 0.0 };
    let mut last = last;
    let mut sum = 0_i32;
    for &q in points {
        if (last.y <= p.y) != (q.y <= p.y) {
            let side = (q.x - last.x) * (p.y - last.y) - (p.x - last.x) * (q.y - last.y);
            if q.y > last.y && side > 0.0 {
                sum += 1;
            } else if q.y <= last.y && side < 0.0 {
                sum -= 1;
            }
        }
        last = q;
    }
    sum as f32
}

impl Life for Marble {
    fn step(&mut self, cue: &Cue) -> bool {
        let (w, h) = self.size;
        let finger = cue.finger;
        self.clock += cue.seconds;
        self.since += cue.seconds;
        let place = |dice: &mut Dice, t: f32, wide: f32| {
            at(w * (0.5 + wide * (t * 0.37).sin() + dice.within(-0.08, 0.08)), h * (0.5 + 0.3 * (t * 0.53).cos() + dice.within(-0.1, 0.1)))
        };
        if cue.hits[0] > 0.0 {
            let p = place(&mut self.dice, self.clock, 0.3);
            self.drop(p, 10.0 + 16.0 * cue.hits[0], true);
        }
        let light = cue.hits[1].max(cue.hits[2]);
        if light > 0.0 {
            let p = place(&mut self.dice, self.clock, 0.3);
            self.drop(p, 7.0 + 11.0 * light, false);
        }
        if finger.fresh || finger.down && finger.speed.0.hypot(finger.speed.1) < 8.0 && self.since > 0.32 {
            // While pressed, ink and water drop in turn
            self.turn += 1;
            let ink = self.shade(finger.at) < 0.5;
            self.drop(finger.at, 17.0, ink);
            self.since = 0.0;
        }
        self.spread(cue.seconds);
        if finger.down {
            let way = (finger.speed.0 * cue.seconds, finger.speed.1 * cue.seconds);
            let long = way.0.hypot(way.1);
            // One large move tears the shape, so split it into small ones
            let cuts = (long / 5.0).ceil().min(40.0);
            for i in 0..cuts as usize {
                let back = 1.0 - (i as f32 + 0.5) / cuts;
                self.stir(at(finger.at.x - way.0 * back, finger.at.y - way.1 * back), (way.0 / cuts, way.1 / cuts));
                if i % 4 == 3 {
                    self.tidy();
                }
            }
            if long > 0.0 {
                self.since = 0.0;
            }
        }
        let goal = 13.0 * cue.field.part(super::field::Part::All, 0.0);
        self.flow += (goal - self.flow) * (1.0 - (-cue.seconds / 0.5).exp());
        if self.flow > 0.05 {
            self.drift(cue.seconds);
        }
        self.tidy();
        self.flow > 0.05 || !self.sources.is_empty()
    }
    fn draw(&self, to: &mut Plate) {
        to.pour(self.paper, self.rings.iter().filter(|ring| ring.step != 0.0).map(|ring| (&ring.points[..], ring.step)));
    }
}

// ---- Droplets

#[derive(Clone, Copy)]
struct Bead {
    at: Point,
    speed: (f32, f32),
    r: f32,
    grown: f32, // the radius that is seen now
    /// How it is bent into an ellipse. Size and direction are kept as two values, for cos 2θ and sin 2θ
    bend: (f32, f32),
    rush: (f32, f32),
}

/// Droplets on ruled paper. The lines below look bent through the lens of water
pub struct Beads {
    size: (f32, f32),
    all: Vec<Bead>,
    held: Option<usize>,
    trail: f32, // how far it has moved since it last left a small bead
    dice: Dice,
}

/// Between the lines
const RULE: f32 = 4.4;

impl Beads {
    pub fn new(wide: f32, high: f32) -> Self {
        let mut dice = Dice(41);
        let mut all: Vec<Bead> = vec![];
        for r in [44.0, 31.0, 24.0, 18.0, 14.0, 11.0, 9.0, 7.0, 6.0, 5.0, 4.0, 4.0] {
            // Look for a place where they do not overlap
            for _ in 0..200 {
                let p = at(dice.within(r + 8.0, wide - r - 8.0), dice.within((r + 8.0).min(high * 0.5), (high - r - 8.0).max(high * 0.5)));
                if all.iter().all(|b| (b.at.x - p.x).hypot(b.at.y - p.y) > b.r + r + 14.0) {
                    all.push(Bead { at: p, speed: (0.0, 0.0), r, grown: r, bend: (0.0, 0.0), rush: (0.0, 0.0) });
                    break;
                }
            }
        }
        Beads { size: (wide, high), all, held: None, trail: 0.0, dice }
    }
    fn add(&mut self, p: Point, r: f32) {
        self.all.push(Bead { at: p, speed: (0.0, 0.0), r, grown: r * 0.3, bend: (0.0, 0.0), rush: (0.0, 0.0) });
    }
}

impl Life for Beads {
    fn step(&mut self, cue: &Cue) -> bool {
        let (w, h) = self.size;
        let (dt, finger) = (cue.seconds, cue.finger);
        if finger.fresh {
            let near = |b: &Bead| (b.at.x - finger.at.x).hypot(b.at.y - finger.at.y) - b.r;
            self.held = (0..self.all.len()).min_by(|&a, &b| near(&self.all[a]).total_cmp(&near(&self.all[b]))).filter(|&i| near(&self.all[i]) < 12.0);
            if self.held.is_none() && self.all.len() < 26 {
                let r = self.dice.within(9.0, 17.0);
                self.add(finger.at, r);
                self.held = Some(self.all.len() - 1);
            }
        }
        if !finger.down {
            self.held = None;
        }
        // On low notes they all shiver, and on high notes a small bead falls
        if cue.hits[0] > 0.0 {
            for b in &mut self.all {
                let (s, c) = (self.dice.roll() * TAU).sin_cos();
                let by = 5.5 * cue.hits[0] * (b.r / 18.0).min(1.0); // small beads are stiffer, and do not shake
                b.rush = (b.rush.0 + by * c, b.rush.1 + by * s);
            }
        }
        if cue.hits[2] > 0.0 && self.all.len() < 22 {
            let (p, r) = (at(self.dice.within(8.0, w - 8.0), self.dice.within(8.0, h - 8.0)), self.dice.within(3.0, 5.0 + 5.0 * cue.hits[2]));
            self.add(p, r);
        }
        if let Some(i) = self.held {
            let b = &mut self.all[i];
            let pull = 1.0 - (-dt / 0.045).exp();
            let way = ((finger.at.x - b.at.x) * pull, (finger.at.y - b.at.y) * pull);
            b.speed = (way.0 / dt.max(1.0e-4), way.1 / dt.max(1.0e-4));
            self.trail += way.0.hypot(way.1);
            // Dragged fast, it leaves beads on its path and gets a little smaller
            if self.trail > 30.0 && b.r > 9.0 && self.all.len() < 26 {
                self.trail = 0.0;
                let b = &mut self.all[i];
                let left = b.r * 0.2;
                b.r = (b.r * b.r - left * left).sqrt();
                let long = b.speed.0.hypot(b.speed.1).max(1.0);
                let p = at(b.at.x - b.speed.0 / long * (b.r + left + 3.0), b.at.y - b.speed.1 / long * (b.r + left + 3.0));
                self.add(p, left);
            }
        }
        // Those close to each other attract, and once they overlap enough they become one
        let mut gone = None;
        for i in 0..self.all.len() {
            for j in i + 1..self.all.len() {
                let (a, b) = (self.all[i], self.all[j]);
                let (dx, dy) = (b.at.x - a.at.x, b.at.y - a.at.y);
                let far = dx.hypot(dy).max(0.01);
                let gap = far - a.grown - b.grown;
                if gap < 5.0 {
                    let (ma, mb) = (a.r * a.r, b.r * b.r);
                    let pull = 900.0 * (1.0 - gap / 5.0).min(2.0) * dt / (ma + mb);
                    let (x, y) = (dx / far * pull, dy / far * pull);
                    self.all[i].speed = (a.speed.0 + x * mb, a.speed.1 + y * mb);
                    self.all[j].speed = (b.speed.0 - x * ma, b.speed.1 - y * ma);
                    if far < a.r.max(b.r) * 0.72 {
                        gone = Some((i, j));
                    }
                }
            }
        }
        if let Some((i, j)) = gone {
            let (a, b) = (self.all[i], self.all[j]);
            let (ma, mb) = (a.r * a.r, b.r * b.r);
            let part = mb / (ma + mb);
            let (dx, dy) = (b.at.x - a.at.x, b.at.y - a.at.y);
            let far = dx.hypot(dy).max(0.01);
            // It is stretched in the direction in which they joined, and shakes as it tries to become round again
            let long = 0.55 * (part * (1.0 - part) * 4.0).sqrt();
            let (c, s) = (dx / far, dy / far);
            self.all[i] = Bead {
                at: at(mix(a.at.x, b.at.x, part), mix(a.at.y, b.at.y, part)),
                speed: (mix(a.speed.0, b.speed.0, part), mix(a.speed.1, b.speed.1, part)),
                r: (ma + mb).sqrt(), grown: (a.grown * a.grown + b.grown * b.grown).sqrt(),
                bend: (mix(a.bend.0, b.bend.0, part) + long * (c * c - s * s), mix(a.bend.1, b.bend.1, part) + long * 2.0 * c * s),
                rush: a.rush,
            };
            self.all.swap_remove(j);
            let end = self.all.len();
            self.held = self.held.map(|h| if h == j { i } else if h == end { j } else { h });
        }
        // Those that get too large dry little by little. Small beads dry up and are gone too
        let most = (w.min(h) * 0.27).max(20.0);
        let mut moving = finger.down;
        let crowd = self.all.len();
        for (i, b) in self.all.iter_mut().enumerate() {
            if self.held != Some(i) {
                let slow = (-dt / 0.13).exp();
                b.speed = (b.speed.0 * slow, b.speed.1 * slow);
            }
            b.at = at((b.at.x + b.speed.0 * dt).clamp(b.r.min(w * 0.5), (w - b.r).max(w * 0.5)), (b.at.y + b.speed.1 * dt).clamp(b.r.min(h * 0.5), (h - b.r).max(h * 0.5)));
            if b.r > most {
                b.r -= (b.r - most) * dt * 0.6;
            }
            if crowd > 16 && b.r < 9.0 {
                b.r -= dt * 1.2;
            }
            b.grown += (b.r - b.grown) * (1.0 - (-dt / 0.05).exp());
            // Shaking from surface tension. The smaller, the faster it trembles (the speed is inversely proportional to the radius to the power of 1.5),
            // up to a speed that can be followed in one frame (1/60 of a second)
            let speed = (TAU * 5.2 * (24.0 / b.r.max(6.0)).powf(1.5)).min(TAU * 10.0);
            // While it moves, it stretches in the direction it is going
            let run = (b.speed.0 * b.speed.0 + b.speed.1 * b.speed.1).sqrt();
            let long = (run / 900.0).min(0.42);
            let goal = if run > 1.0 { (long * (b.speed.0 * b.speed.0 - b.speed.1 * b.speed.1) / (run * run), long * 2.0 * b.speed.0 * b.speed.1 / (run * run)) } else { (0.0, 0.0) };
            for (bend, rush, goal) in [(&mut b.bend.0, &mut b.rush.0, goal.0), (&mut b.bend.1, &mut b.rush.1, goal.1)] {
                *rush += ((goal - *bend) * speed * speed - *rush * 6.5) * dt;
                *bend = (*bend + *rush * dt).clamp(-0.6, 0.6);
            }
            let still = b.bend.0.abs() + b.bend.1.abs() < 0.002 && b.rush.0.abs() + b.rush.1.abs() < 0.05 && run < 0.3 && (b.r - b.grown).abs() < 0.02;
            if still {
                (b.bend, b.rush, b.speed, b.grown) = ((0.0, 0.0), (0.0, 0.0), (0.0, 0.0), b.r);
            }
            moving |= !still || b.r > most + 0.1 || crowd > 16 && b.r < 9.0;
        }
        if let Some(i) = self.all.iter().position(|b| b.r < 1.2) {
            self.all.swap_remove(i);
            self.held = None;
        }
        moving
    }
    fn draw(&self, to: &mut Plate) {
        // How much ink the lines of the paper have from 0 to y. By taking the difference, lines do not flicker however dense they are
        let inked = |y: f32| {
            let t = y / RULE;
            (t.floor() + (t.fract() / 0.2).min(1.0)) * 0.2 * RULE
        };
        let dark = to.dark;
        let shade = |p: Point, near: &[&Bead]| -> (f32, f32, f32, f32) {
            // Distance to the nearest edge (negative inside), and its direction. Those close to each other are joined smoothly
            let (mut d, mut nx, mut ny, mut deep) = (1.0e3_f32, 0.0, 0.0, 1.0);
            for b in near {
                let (x, y) = (p.x - b.at.x, p.y - b.at.y);
                let far = x.hypot(y).max(1.0e-3);
                let (c, s) = (x / far, y / far);
                let r = b.grown * (1.0 + b.bend.0 * (c * c - s * s) + b.bend.1 * 2.0 * c * s);
                let one = far - r;
                let blend = (0.5 + 0.5 * (d - one) / 9.0).clamp(0.0, 1.0);
                d = mix(d, one, blend) - 9.0 * blend * (1.0 - blend);
                (nx, ny, deep) = (mix(nx, c, blend), mix(ny, s, blend), mix(deep, r, blend));
            }
            (d, nx, ny, deep)
        };
        to.wash(|to, row, y, px| {
            let plain = (inked(y + px * 0.5) - inked(y - px * 0.5)) / px * 0.62;
            row.fill((plain.clamp(0.0, 1.0) * 255.0) as u8);
            // The ranges on this row that droplets may cover. Those that overlap sideways are put together into one range
            let mut spans: Vec<(f32, f32, &Bead)> = self.all.iter().filter_map(|b| {
                let reach = b.grown * (1.02 + b.bend.0.hypot(b.bend.1)) + 5.0;
                let wide = reach * reach - (b.at.y - y) * (b.at.y - y);
                (wide > 0.0).then(|| (b.at.x - wide.sqrt(), b.at.x + wide.sqrt(), b))
            }).collect();
            spans.sort_by(|a, b| a.0.total_cmp(&b.0));
            let half = px * 0.5;
            let mut spans = spans.into_iter().peekable();
            while let Some((from, mut end, bead)) = spans.next() {
                let mut near = vec![bead];
                while let Some((_, more, bead)) = spans.next_if(|next| next.0 < end) {
                    (end, near) = (end.max(more), { near.push(bead); near });
                }
                let (first, last) = (((from - to.x(0)) / px).max(0.0) as usize, ((end - to.x(0)) / px).ceil().max(0.0) as usize);
                let last = last.min(row.len());
                for (i, out) in row[first.min(last)..last].iter_mut().enumerate() {
                    let x = to.x(first + i);
                    let mut dense = plain;
                    let (d, nx, ny, deep) = shade(at(x, y), &near);
                    if d < px {
                        // Where the lines below are seen. In the middle about twice as large, and closer together toward the edge
                        let look = |d: f32, ny: f32, y: f32| {
                            let u = 1.0 - (-d / deep.max(1.0)).clamp(0.0, 1.0);
                            y - ny * deep * (0.56 * u - 0.36 * u * u * u)
                        };
                        let (a, b) = (look(d - ny * half, ny, y - half), look(d + ny * half, ny, y + half));
                        let (a, b) = if a < b { (a, b) } else { (b, a) };
                        let lined = if b - a > 1.0e-4 { (inked(b) - inked(a)) / (b - a) } else { plain };
                        // The light comes from the upper left. The edge at the lower right is dark, and there is a bright spot at the upper left
                        let t = (-d / deep.max(1.0)).clamp(0.0, 1.0);
                        let side = nx * 0.6 + ny * 0.8;
                        let rim = smooth(0.34, 0.0, t) * smooth(-0.35, 1.0, if dark { -side } else { side });
                        let shine = {
                            let far = ((nx + 0.6) * (nx + 0.6) + (ny + 0.8) * (ny + 0.8)).sqrt();
                            smooth(0.42, 0.3, far) * smooth(0.12, 0.17, t) * smooth(0.36, 0.3, t) * smooth(4.0, 9.0, deep)
                        };
                        let line = (0.5 + (0.55 - (d + 0.55).abs()) / px).clamp(0.0, 1.0) * 0.85;
                        let body = (lined * 1.15).max(rim * 0.92).max(line);
                        let body = if dark { body.max(shine) } else { body * (1.0 - shine) };
                        dense = mix(plain, body, (0.5 - d / px).clamp(0.0, 1.0));
                    }
                    *out = (dense.clamp(0.0, 1.0) * 255.0) as u8;
                }
            }
        });
    }
}

// ---- Pool

/// Water seen at an angle from above. Waves travel by the difference in height to the neighbours
pub struct Pool {
    size: (f32, f32),
    high: Vec<f32>,
    speed: Vec<f32>,
    dice: Dice,
}

const ACROSS: usize = 116;
const DEEP: usize = 62;

impl Pool {
    pub fn new(wide: f32, high: f32) -> Self {
        Pool { size: (wide, high), high: vec![0.0; ACROSS * DEEP], speed: vec![0.0; ACROSS * DEEP], dice: Dice(5) }
    }
    /// The back is 0, the front is 1
    fn place(&self, x: f32, z: f32) -> (Point, f32) {
        let (w, h) = self.size;
        let near = 0.56 + 0.44 * z.max(0.0).powf(1.3);
        (at(w * (0.5 + (x - 0.5) * near), h * (0.12 + 0.82 * z.max(0.0).powf(1.3))), near)
    }
    fn found(&self, p: Point) -> (f32, f32) {
        let (w, h) = self.size;
        let far = ((p.y / h - 0.12) / 0.82).clamp(0.0, 1.0);
        ((p.x / w - 0.5) / (0.56 + 0.44 * far) + 0.5, far.powf(1.0 / 1.3))
    }
    /// Presses it down in a circle
    fn press(&mut self, x: f32, z: f32, r: f32, by: f32) {
        for j in 0..DEEP {
            for i in 0..ACROSS {
                let (dx, dz) = (i as f32 - x * (ACROSS - 1) as f32, (j as f32 - z * (DEEP - 1) as f32) * 1.25);
                let far = (dx * dx + dz * dz) / (r * r);
                if far < 9.0 {
                    self.speed[j * ACROSS + i] -= by * (1.0 - far) * (-far).exp();
                }
            }
        }
    }
}

impl Life for Pool {
    fn step(&mut self, cue: &Cue) -> bool {
        let finger = cue.finger;
        if finger.down {
            let (x, z) = self.found(finger.at);
            let run = finger.speed.0.hypot(finger.speed.1);
            self.press(x, z, 3.4, if finger.fresh { 11.0 } else { (run * 0.006).min(3.4) });
        }
        for (hit, r, by) in [(cue.hits[0], 5.6, 11.0), (cue.hits[1], 3.6, 9.0), (cue.hits[2], 2.4, 7.0)] {
            if hit > 0.0 {
                let (x, z) = (self.dice.within(0.1, 0.9), self.dice.within(0.1, 0.92));
                self.press(x, z, r, by * hit);
            }
        }
        // Unless time moves on in small steps, fast waves run wild
        let (steps, dt) = (3, cue.seconds.min(1.0 / 60.0) / 3.0);
        let mut loud = 0.0_f32;
        for _ in 0..steps {
            for j in 0..DEEP {
                let (up, down) = (j.saturating_sub(1) * ACROSS, (j + 1).min(DEEP - 1) * ACROSS);
                for i in 0..ACROSS {
                    let h = &self.high;
                    let k = j * ACROSS + i;
                    let around = h[k - usize::from(i > 0)] + h[k + usize::from(i < ACROSS - 1)] + (h[up + i] + h[down + i]) * 0.64;
                    self.speed[k] += ((around - 3.28 * h[k]) * 2500.0 - self.speed[k] * 0.7) * dt;
                }
            }
            for (h, v) in self.high.iter_mut().zip(&self.speed) {
                *h += v * dt;
            }
        }
        for (h, v) in self.high.iter_mut().zip(&self.speed) {
            *h *= 0.9992;
            loud = loud.max(h.abs() * 20.0).max(v.abs() * 0.25);
        }
        if loud < 0.02 && !finger.down {
            self.high.fill(0.0);
            self.speed.fill(0.0);
            return false;
        }
        true
    }
    fn draw(&self, to: &mut Plate) {
        let rows = 50;
        for row in 0..rows {
            let z = row as f32 / (rows - 1) as f32;
            let y = z * (DEEP - 1) as f32;
            let (j, t) = ((y as usize).min(DEEP - 2), y - (y as usize).min(DEEP - 2) as f32);
            let read = |i: usize| mix(self.high[j * ACROSS + i], self.high[(j + 1) * ACROSS + i], t);
            let slope = |i: usize| self.high[(j + 1) * ACROSS + i] - self.high[j * ACROSS + i];
            let line: Vec<_> = (0..ACROSS).map(|i| {
                let (p, near) = self.place(i as f32 / (ACROSS - 1) as f32, z);
                let side = read((i + 1).min(ACROSS - 1)) - read(i.saturating_sub(1));
                // A slope that faces the light is thin on white ground, and thick on black ground
                let light = (side * 5.0 - slope(i) * 8.0).clamp(-1.0, 1.0) * if to.dark { -1.0 } else { 1.0 };
                (at(p.x, p.y - read(i) * 150.0 * near), (1.0 + 2.0 * light.max(-0.42)) * near, 1.0)
            }).collect();
            to.hide_below(&line.iter().map(|k| k.0).collect::<Vec<_>>(), 34.0);
            to.run(line);
        }
    }
}
