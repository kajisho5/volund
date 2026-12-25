//! Light: the net of light under water, the aurora, and beams

use super::field::Part;
use super::form::smooth;
use super::nature::{Cue, Dice, Life};
use crate::view::line::{Point, at};
use crate::view::motion::mix;
use crate::view::plate::Plate;
use std::f32::consts::PI;

// ---- Light under water

/// Into how many parts the light is split, across and down
const NET: (usize, usize) = (132, 88);

/// Light at the bottom of a pool. The slope of the surface bends the light, and where it gathers there is a bright line
pub struct Caustics {
    size: (f32, f32),
    clock: f32,
    lift: f32,
    /// Rings that spread where it was touched and on low notes. Place, seconds passed, strength
    rings: Vec<(Point, f32, f32)>,
    dice: Dice,
}

impl Caustics {
    pub fn new(wide: f32, high: f32) -> Self {
        Caustics { size: (wide, high), clock: 3.0, lift: 0.0, rings: vec![], dice: Dice(3) }
    }
    /// The slope of the surface at that place
    fn slope(&self, p: Point) -> (f32, f32) {
        const WAVES: [(f32, f32, f32, f32); 9] = [(0.034, 0.3, 0.9, 1.0), (0.041, 2.2, -1.1, 0.9), (0.057, 1.1, 1.4, 0.62), (0.066, 3.6, 1.2, 0.5), (0.083, 5.1, -1.8, 0.36), (0.098, 0.8, 2.1, 0.27), (0.121, 4.3, 2.4, 0.2), (0.149, 2.8, -2.9, 0.15), (0.185, 5.8, 3.3, 0.11)];
        let mut sum = (0.0, 0.0);
        for (n, (k, way, speed, by)) in WAVES.into_iter().enumerate() {
            let (s, c) = way.sin_cos();
            // The higher the sound, the finer the waves it makes
            let by = by * (0.62 + 0.5 * self.lift * (0.5 + n as f32 * 0.16));
            let turn = (k * (c * p.x + s * p.y) + speed * self.clock).cos() * by;
            sum = (sum.0 + c * turn, sum.1 + s * turn);
        }
        for &(q, age, power) in &self.rings {
            let (dx, dy) = (p.x - q.x, p.y - q.y);
            let far = dx.hypot(dy).max(0.5);
            let off = far - 8.0 - age * 74.0;
            if off.abs() < 46.0 {
                let turn = (off * 0.21).cos() * (-(off * off) / 420.0).exp() * power * 0.75 * (-age / 1.1).exp();
                sum = (sum.0 + dx / far * turn, sum.1 + dy / far * turn);
            }
        }
        sum
    }
}

impl Life for Caustics {
    fn step(&mut self, cue: &Cue) -> bool {
        let (w, h) = self.size;
        let dt = cue.seconds;
        let loud = cue.field.part(Part::All, 0.0);
        let heard = loud > 0.02;
        self.lift += (cue.field.part(Part::High, 0.0) + 0.6 * loud - self.lift) * (1.0 - (-dt / 0.12).exp());
        if self.lift < 0.003 {
            self.lift = 0.0;
        }
        for ring in &mut self.rings {
            ring.1 += dt;
        }
        self.rings.retain(|ring| ring.1 < 5.0);
        if cue.hits[0] > 0.0 {
            let p = at(self.dice.within(0.15, 0.85) * w, self.dice.within(0.15, 0.85) * h);
            self.rings.push((p, 0.0, cue.hits[0]));
        }
        let finger = cue.finger;
        if finger.fresh || finger.down && self.rings.last().is_none_or(|ring| ring.1 > 0.16) {
            self.rings.push((finger.at, 0.0, 1.1));
        }
        if self.rings.len() > 9 {
            self.rings.remove(0);
        }
        let moving = heard || self.lift > 0.0 || !self.rings.is_empty();
        if moving {
            self.clock += dt * (0.55 + 0.9 * self.lift);
        }
        moving
    }
    fn draw(&self, to: &mut Plate) {
        let (w, h) = self.size;
        let (nx, ny) = NET;
        // Light comes in from outside the window too
        let edge = 26.0;
        let place = |i: usize, j: usize| at(mix(-edge, w + edge, i as f32 / nx as f32), mix(-edge, h + edge, j as f32 / ny as f32));
        let whole = (w + 2.0 * edge) / nx as f32 * (h + 2.0 * edge) / ny as f32;
        let bend = |p: Point| {
            let s = self.slope(p);
            at(p.x - 11.5 * s.0, p.y - 11.5 * s.1)
        };
        let mut above: Vec<Point> = (0..=nx).map(|i| bend(place(i, 0))).collect();
        for j in 1..=ny {
            let below: Vec<Point> = (0..=nx).map(|i| bend(place(i, j))).collect();
            for i in 0..nx {
                let q = [above[i], above[i + 1], below[i + 1], below[i]];
                // The same amount of light is brighter the smaller the place it gathers in
                let area = 0.5 * ((q[2].x - q[0].x) * (q[3].y - q[1].y) - (q[3].x - q[1].x) * (q[2].y - q[0].y)).abs();
                to.light(&q, 0.13 * whole / area.max(whole * 0.075));
            }
            above = below;
        }
        // The brightness where nothing bends is the ground color
        to.lower(0.17, 1.5);
    }
}

// ---- Aurora

/// A curtain in the sky. Bright where the folds overlap. Its height is the level at that pitch
pub struct Aurora {
    size: (f32, f32),
    clock: f32,
    sway: f32,
    pull: f32,
    high: [f32; 48],
}

impl Aurora {
    pub fn new(wide: f32, high: f32) -> Self {
        Aurora { size: (wide, high), clock: 0.0, sway: 0.0, pull: 0.0, high: [0.0; 48] }
    }
}

impl Life for Aurora {
    fn step(&mut self, cue: &Cue) -> bool {
        let dt = cue.seconds;
        let heard = cue.field.part(Part::All, 0.0) > 0.02;
        let mut moving = heard;
        for (i, high) in self.high.iter_mut().enumerate() {
            let goal = cue.field.at(i as f32 / 47.0 * 24.0, 0.0);
            *high += (goal - *high) * (1.0 - (-dt / if goal > *high { 0.05 } else { 0.32 }).exp());
            if *high < 0.002 {
                *high = 0.0;
            }
            moving |= *high > 0.0;
        }
        // Pulled by a finger, the curtain comes along. Let go, and it sways back
        let goal = if cue.finger.down { ((cue.finger.at.x / self.size.0) - 0.5) * 2.6 } else { 0.0 };
        self.pull += ((goal - self.sway) * 34.0 - self.pull * 3.4) * dt;
        self.sway += self.pull * dt;
        if !cue.finger.down && self.sway.abs() < 0.002 && self.pull.abs() < 0.01 {
            (self.sway, self.pull) = (0.0, 0.0);
        }
        moving |= cue.finger.down || self.sway != 0.0;
        if moving {
            self.clock += dt;
        }
        moving
    }
    fn draw(&self, to: &mut Plate) {
        let (w, h) = self.size;
        let t = self.clock;
        let n = 1500;
        for (k, deep) in [(0.0_f32, 0.62), (1.0, 0.8), (2.0, 1.0)] {
            // The curtain seen from above. The hem goes up and down with the depth. Where it turns back, the streaks overlap and are bright
            let fold = |u: f32| {
                let (a, b, c) = (u * 11.0 + t * 0.27 + k * 2.1, u * 23.0 - t * 0.41 + k * 1.3, u * 47.0 + t * 0.66 + k * 4.0);
                let (x, y) = (0.072 * a.sin() + 0.022 * b.sin() + 0.006 * c.sin(), 0.075 * a.cos() + 0.03 * b.cos() + 0.008 * c.cos());
                (x, y)
            };
            for i in 0..n {
                let u = (i as f32 + 0.5) / n as f32;
                let (side, down) = fold(u);
                let x = -0.12 + 1.24 * u + side + self.sway * 0.16 * (PI * u).sin() * deep;
                let row = u * 46.0;
                let (j, s) = (row as usize, row.fract());
                let loud = mix(self.high[j], self.high[j + 1], s);
                // Unevenness of the streaks. It runs sideways, slowly
                let grain = 0.7 + 0.3 * (u * 121.0 + 2.0 * (u * 31.0 + t * 0.9).sin() + k * 5.0).sin();
                let foot = h * (0.6 + 0.13 * k + down);
                let long = h * (0.12 + 0.72 * loud.powf(1.2)) * (0.75 + 0.25 * grain) * deep;
                to.streak(at(x * w, foot), long, (0.02 + 0.2 * loud) * grain * deep);
            }
        }
    }
}

// ---- Beams

const BEAMS: usize = 25;

/// Beams from a lamp on the ceiling. Low notes on the left, high notes on the right. The more they overlap, the brighter
pub struct Beams {
    size: (f32, f32),
    clock: f32,
    lamp: Point,
    lit: [f32; BEAMS],
}

impl Beams {
    pub fn new(wide: f32, high: f32) -> Self {
        Beams { size: (wide, high), clock: 0.0, lamp: at(wide * 0.5, -high * 0.1), lit: [0.0; BEAMS] }
    }
}

impl Life for Beams {
    fn step(&mut self, cue: &Cue) -> bool {
        let (w, h) = self.size;
        let dt = cue.seconds;
        let mut moving = cue.field.part(Part::All, 0.0) > 0.02;
        for (i, lit) in self.lit.iter_mut().enumerate() {
            let goal = cue.field.at(i as f32, 0.0).powf(1.8);
            *lit += (goal - *lit) * (1.0 - (-dt / if goal > *lit { 0.02 } else { 0.2 }).exp());
            if *lit < 0.002 {
                *lit = 0.0;
            }
            moving |= *lit > 0.0;
        }
        let goal = if cue.finger.down { cue.finger.at } else { at(w * 0.5, -h * 0.1) };
        let part = 1.0 - (-dt / 0.09).exp();
        self.lamp = at(mix(self.lamp.x, goal.x, part), mix(self.lamp.y, goal.y, part));
        if (self.lamp.x - goal.x).hypot(self.lamp.y - goal.y) < 0.05 {
            self.lamp = goal;
        } else {
            moving = true;
        }
        if moving {
            self.clock += dt;
        }
        moving || cue.finger.down
    }
    fn draw(&self, to: &mut Plate) {
        let (w, h) = self.size;
        let long = 1.35 * w.hypot(h);
        for (i, &lit) in self.lit.iter().enumerate() {
            if lit <= 0.0 {
                continue;
            }
            let u = (i as f32 + 0.5) / BEAMS as f32 - 0.5;
            let turn = u * 2.35 + 0.13 * (self.clock * (0.5 + (i % 5) as f32 * 0.13) + i as f32 * 1.9).sin();
            // To blur the edges of a beam, lay several on top of each other, the thin ones first
            for soft in 0..5 {
                let half = (0.011 + 0.03 * lit) * (0.28 + 0.18 * soft as f32);
                let edge = |by: f32, far: f32| {
                    let (s, c) = (turn + by).sin_cos();
                    at(self.lamp.x + s * far, self.lamp.y + c * far)
                };
                let mut last = 0.0;
                for part in 1..=30 {
                    let next = (part as f32 / 30.0).powf(1.5);
                    let shade = 0.15 * lit * smooth(1.05, 0.0, (last + next) * 0.5).powf(1.4);
                    to.light(&[edge(-half, last * long), edge(half, last * long), edge(half, next * long), edge(-half, next * long)], shade);
                    last = next;
                }
            }
        }
    }
}
