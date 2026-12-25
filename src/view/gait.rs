//! How the line under the chosen name moves to the next one. Chosen with `look` in `volund.toml`. Movements that are not used do not go into the product

use crate::view::Type;
use crate::view::line::{Point, at};
use crate::view::motion::{ease, mix, span};
use crate::view::parts::{Kind, stepped};
use crate::view::sheet::{FAINT, INK, NAME, PLAIN, Sheet, Side, THIN, between};
use std::f32::consts::{PI, TAU};

const THICK: f32 = 4.0;

/// The start and end of a line
pub type Ends = (f32, f32);

/// One movement
#[derive(Clone, Copy, Debug)]
pub struct Gait {
    shape: fn(&Move) -> Shape,
    long: f32,       // seconds until the movement ends
    hears: bool,     // the line takes the shape of the waveform of the chosen sound
}

/// One moment in the middle of a movement
pub struct Move<'a> {
    from: Ends,
    to: Ends,
    time: f32,
    long: f32,
    wide: f32,                      // the length of the thin line
    wave: &'a dyn Fn(f32) -> f32,   // one cycle of the chosen sound (0 to 1 → −1 to 1)
}

/// The shape of the line at that moment
#[derive(Default)]
struct Shape {
    lines: Vec<Vec<(Point, f32)>>,
    dot: Option<(Point, f32)>,
    /// How far it has moved over to the chosen side
    on: f32,
    /// How the thin line bends
    thin: Option<Box<dyn Fn(f32) -> f32>>,
}

macro_rules! gaits {
    ($($constant:ident $name:literal $shape:ident $long:literal $hears:literal)*) => {
        $(#[allow(missing_docs)] pub const $constant: Gait = Gait { shape: $shape, long: $long, hears: $hears };)*
        /// The names that can be written in `look`, and their movements
        pub const ALL: &[(&str, Gait)] = &[$(($name, $constant)),*];
    };
}
gaits! {
    CHASE "chase" chase 0.42 false
    GATHER "gather" gather 0.5 false
    SWIM "swim" swim 0.62 false
    WAVEFORM "waveform" waveform 0.5 true
    DROP "drop" drop_through 0.56 false
    PLUCK "pluck" pluck 0.95 false
    BOUNCE "bounce" bounce 0.58 false
    ROLL "roll" roll 0.72 false
    SURGE "surge" surge 0.7 false
    INCHWORM "inchworm" inchworm 0.66 false
    GRAINS "grains" grains 0.6 false
    DENT "dent" dent 0.8 false
}

/// Do the names fit side by side in the standard window? If they do not, there is no line that moves under them
pub fn fits(steps: &[&str]) -> bool {
    stepped(steps).0 == Kind::Pick
}

fn damp(t: f32, pace: f32) -> f32 {
    if t <= 0.0 { 0.0 } else { 1.0 - (1.0 + t / pace) * (-t / pace).exp() }
}
fn bump(t: f32, a: f32, b: f32) -> f32 {
    (PI * span(t, a, b)).sin()
}
fn smooth(t: f32, a: f32, b: f32) -> f32 {
    ease(span(t, a, b))
}
fn out(x: f32) -> f32 {
    1.0 - (1.0 - x.clamp(0.0, 1.0)).powi(3)
}
fn flat(a: f32, b: f32, thick: f32) -> Vec<(Point, f32)> {
    vec![(at(a, 0.0), thick), (at(b, 0.0), thick)]
}
fn bent(a: f32, b: f32, thick: f32, y: impl Fn(f32, f32) -> f32) -> Vec<(Point, f32)> {
    (0..=48).map(|i| i as f32 / 48.0).map(|s| (at(mix(a, b, s), y(mix(a, b, s), s)), thick)).collect()
}
/// From the place `x` where it touches, `long` in length, in the direction `way`. `curl` is how far it is curled, and 1 is a ring
fn curled(x: f32, long: f32, way: f32, curl: f32, turn: f32) -> Vec<(Point, f32)> {
    let bend = TAU * curl.max(1.0e-4) / long;
    let r = 1.0 / bend;
    let (sin, cos) = turn.sin_cos();
    (0..=64)
        .map(|i| {
            let s = i as f32 / 64.0 * long * bend;
            let (px, py) = (way * s.sin() * r, -(1.0 - s.cos()) * r + r);
            let (px, py) = if turn == 0.0 { (px, py - r) } else { (px * cos - py * sin, px * sin + py * cos - r) };
            (at(x + px, -py), THICK)
        })
        .collect()
}

impl Move<'_> {
    fn ahead(&self) -> bool {
        self.to.0 > self.from.0
    }
    fn way(&self) -> f32 {
        if self.ahead() { 1.0 } else { -1.0 }
    }
    /// The lengths of the line before and after
    fn longs(&self) -> (f32, f32) {
        (self.from.1 - self.from.0, self.to.1 - self.to.0)
    }
    fn slide(&self, t: f32, lead: f32, trail: f32) -> Ends {
        let (a, b) = if self.ahead() { (trail, lead) } else { (lead, trail) };
        (mix(self.from.0, self.to.0, damp(t, a)), mix(self.from.1, self.to.1, damp(t, b)))
    }
    fn middle(&self, u: f32) -> f32 {
        mix((self.from.0 + self.from.1) * 0.5, (self.to.0 + self.to.1) * 0.5, u)
    }
    /// A wave that flows in the direction it is going
    fn ripple(&self, x: f32, s: f32) -> f32 {
        (PI * s).sin().max(0.0).powf(0.7) * (self.way() * x / 10.5 * TAU - self.time * 38.0).sin()
    }
}

fn chase(m: &Move) -> Shape {
    let (a, b) = m.slide(m.time, 0.028, 0.062);
    Shape { lines: vec![flat(a, b, THICK * (m.longs().1 / (b - a)).clamp(0.4, 1.0))], on: damp(m.time, 0.05), ..Default::default() }
}
fn gather(m: &Move) -> Shape {
    let u = m.time - 0.085;
    let (a, b) = m.slide(u, 0.024, 0.05);
    let thick = if u < 0.0 { mix(THICK, 9.5, out(m.time / 0.07)) } else { mix(9.5, THICK, damp(u, 0.05)) };
    Shape { lines: vec![flat(a, b, thick)], on: damp(u, 0.045), ..Default::default() }
}
fn swim(m: &Move) -> Shape {
    let (t, (lf, lg)) = (m.time, m.longs());
    let u = smooth(t, 0.05, 0.5);
    let half = mix(lf, lg, u) * 0.5 + 5.0 * bump(t, 0.02, 0.56);
    let high = 6.4 * smooth(t, 0.0, 0.12) * (1.0 - smooth(t, 0.36, 0.6));
    let line = bent(m.middle(u) - half, m.middle(u) + half, mix(THICK, 2.6, high / 6.4), |x, s| high * m.ripple(x, s));
    Shape { lines: vec![line], on: u, ..Default::default() }
}
fn waveform(m: &Move) -> Shape {
    let u = smooth(m.time, 0.0, 0.4);
    let high = 5.0 * (1.0 + 0.35 * bump(m.time, 0.0, 0.4));
    let line = bent(mix(m.from.0, m.to.0, u), mix(m.from.1, m.to.1, u), 2.6, |_, s| -high * (m.wave)((s * 2.0).fract()));
    Shape { lines: vec![line], on: u, ..Default::default() }
}
fn drop_through(m: &Move) -> Shape {
    let (t, f, g, ahead) = (m.time, m.from, m.to, m.ahead());
    let u = smooth(t, 0.0, 0.5);
    if u >= 1.0 {
        return Shape { lines: vec![flat(g.0, g.1, THICK)], on: 1.0, ..Default::default() };
    }
    let (gone, come) = (smooth(t, 0.0, 0.34), smooth(t, 0.16, 0.5));
    let back = if ahead { (mix(f.0, f.1, gone), f.1) } else { (f.0, mix(f.1, f.0, gone)) };
    let front = if ahead { (g.0, mix(g.0, g.1, come)) } else { (mix(g.1, g.0, come), g.1) };
    let (p, q) = if ahead { (f.1, g.0) } else { (f.0, g.1) };
    let middle = mix(p, q, smooth(t, 0.02, 0.42));
    let big = 8.5 * bump(t, 0.0, 0.46);
    let bead = (-28..=28).map(|i| i as f32 * 0.5).map(|dx| (at(middle + dx, 0.0), big * (-(dx / 6.5).powi(2)).exp()));
    let mut lines = vec![bead.filter(|(p, thick)| (0.0..=m.wide).contains(&p.x) && *thick > 0.1).collect()];
    lines.extend([back, front].into_iter().filter(|(a, b)| b - a > 0.2).map(|(a, b)| flat(a, b, THICK)));
    Shape { lines, on: u, ..Default::default() }
}
fn pluck(m: &Move) -> Shape {
    let (t, wide) = (m.time, m.wide);
    let string = move |x: f32| {
        let (first, third) = (9.0 * (PI * x / wide).sin() * (t * 44.0).cos(), 3.4 * (3.0 * PI * x / wide).sin() * (t * 112.0).cos());
        (-t / 0.2).exp() * smooth(t, 0.0, 0.03) * (first + third)
    };
    let (a, b) = m.slide(t, 0.03, 0.05);
    Shape { lines: vec![bent(a, b, THICK, |x, _| string(x))], on: damp(t, 0.045), thin: (t < m.long).then(|| Box::new(string) as _), dot: None }
}
fn bounce(m: &Move) -> Shape {
    let (t, f, g, ahead) = (m.time, m.from, m.to, m.ahead());
    let (p, q) = if ahead { (f.1 - 2.6, g.0 + 2.6) } else { (f.0 + 2.6, g.1 - 2.6) };
    if t < 0.13 {
        let u = span(t, 0.0, 0.13).powi(3);
        let (a, b) = if ahead { (mix(f.0, p - 2.6, u), f.1) } else { (f.0, mix(f.1, p + 2.6, u)) };
        Shape { lines: vec![flat(a, b, mix(THICK, 5.2, u))], ..Default::default() }
    } else if t < 0.36 {
        let u = span(t, 0.13, 0.36);
        Shape { dot: Some((at(mix(p, q, u), -60.0 * u * (1.0 - u)), 3.1)), on: u, ..Default::default() }
    } else {
        let u = damp(t - 0.36, 0.034);
        let (a, b) = if ahead { (g.0, mix(g.0 + 5.2, g.1, u)) } else { (mix(g.1 - 5.2, g.0, u), g.1) };
        Shape { lines: vec![flat(a, b, mix(5.6, THICK, u))], on: 1.0, ..Default::default() }
    }
}
fn roll(m: &Move) -> Shape {
    let (t, way, (lf, lg)) = (m.time, m.way(), m.longs());
    let (p, q) = if m.ahead() { (m.from.1, m.to.0) } else { (m.from.0, m.to.1) };
    if t < 0.2 {
        Shape { lines: vec![curled(p, lf, -way, 0.9 * smooth(t, 0.0, 0.2), 0.0)], ..Default::default() }
    } else if t < 0.46 {
        let edge = ease(0.03 / 0.32);
        let v = (smooth(t, 0.17, 0.49) - edge) / (1.0 - 2.0 * edge);
        Shape { lines: vec![curled(mix(p, q, v), mix(lf, lg, v), -way, 0.9, way * v * TAU * 1.1)], on: v, ..Default::default() }
    } else {
        Shape { lines: vec![curled(q, lg, way, 0.9 * (1.0 - smooth(t, 0.46, 0.68)), 0.0)], on: 1.0, ..Default::default() }
    }
}
fn surge(m: &Move) -> Shape {
    let (t, (lf, lg)) = (m.time, m.longs());
    let u = smooth(t, 0.09, 0.5);
    let half = mix(lf, lg, u) * 0.5 + 4.0 * bump(t, 0.1, 0.54);
    let high = smooth(t, 0.08, 0.19) * (1.0 - smooth(t, 0.4, 0.56));
    let charge = out(span(t, 0.0, 0.08)) * (1.0 - smooth(t, 0.1, 0.3));
    let thick = mix(mix(THICK, 9.5, charge), 2.8, high) + 2.6 * bump(t, 0.46, 0.68);
    let line = bent(m.middle(u) - half, m.middle(u) + half, thick, |x, s| 6.6 * high * m.ripple(x, s));
    Shape { lines: vec![line], on: u, ..Default::default() }
}
fn inchworm(m: &Move) -> Shape {
    let (t, f, g, (lf, lg)) = (m.time, m.from, m.to, m.longs());
    let (u, v) = (smooth(t, 0.0, 0.26), smooth(t, 0.24, 0.6));
    let long = mix(lf, lg, v);
    let ((b0, b1), (a0, a1)) = if m.ahead() { ((f.0, g.0), (f.1, g.1)) } else { ((f.1, g.1), (f.0, g.0)) };
    let back = mix(b0, b1, mix(0.42 * u, 1.0, v));
    let front = mix(a0, a1, smooth(t, 0.16, 0.52));
    let apart = (front - back).abs();
    let high = (long * long - apart * apart).max(0.0).sqrt() * 0.42;
    Shape { lines: vec![bent(back, front, THICK, |_, s| -high * (PI * s).sin().max(0.0).powf(1.4))], on: v, ..Default::default() }
}
fn grains(m: &Move) -> Shape {
    const COUNT: usize = 6;
    let (t, f, g) = (m.time, m.from, m.to);
    let gap = -0.15 + 1.05 * smooth(t, 0.0, 0.08) * (1.0 - smooth(t, 0.46, 0.56));
    let mut on = 0.0;
    let grain = |i: usize| {
        let j = if m.ahead() { COUNT - 1 - i } else { i } as f32 / COUNT as f32;
        let u = smooth(t, 0.02 + i as f32 * 0.034, 0.3 + i as f32 * 0.034);
        on += u / COUNT as f32;
        let place = |j: f32| mix(mix(f.0, f.1, j), mix(g.0, g.1, j), u);
        let y = -9.0 * (PI * u).sin() * if i % 2 == 1 { 0.55 } else { 1.0 };
        vec![(at(place(j) + gap, y), THICK), (at(place(j + 1.0 / COUNT as f32) - gap, y), THICK)]
    };
    let lines = (0..COUNT).map(grain).collect();
    Shape { lines, on, ..Default::default() }
}
fn dent(m: &Move) -> Shape {
    let (t, f, g, wide) = (m.time, m.from, m.to, m.wide);
    let middle = (g.0 + g.1) * 0.5;
    let deep = 9.0 * if t < 0.1 { out(t / 0.1) } else if t < 0.34 { 1.0 } else { (-(t - 0.34) / 0.085).exp() * ((t - 0.34) * 32.0).cos() };
    let sag = move |x: f32| {
        let near = if x < middle { x / middle } else { (wide - x) / (wide - middle) };
        deep * (PI * 0.5 * near.clamp(0.0, 1.0)).sin().powf(1.6)
    };
    let u = if t < 0.05 { 0.0 } else if t < 0.33 { span(t, 0.05, 0.33).powi(3) * 0.35 + 0.65 * smooth(t, 0.05, 0.33) } else { 1.0 };
    let line = bent(mix(f.0, g.0, u), mix(f.1, g.1, u), THICK, |x, _| sag(x));
    Shape { lines: vec![line], on: u, thin: (t < m.long).then(|| Box::new(sag) as _), dot: None }
}

/// Names side by side, and the line that moves under them
pub struct Walk {
    gait: Gait,
    places: Vec<Ends>,
    wide: f32,
    from: usize,
    to: usize,
    next: Option<usize>, // what was chosen in the middle of a movement
    time: f32,
}

impl Walk {
    /// `places` are the left and right ends of each name, `wide` is the length of the thin line, `now` is what is chosen at first
    pub fn new(gait: Gait, places: Vec<Ends>, wide: f32, now: usize) -> Self {
        let now = now.min(places.len().saturating_sub(1));
        Walk { gait, places, wide, from: now, to: now, next: None, time: gait.long }
    }
    /// Is it a movement where the line takes the shape of the waveform of the chosen sound?
    pub fn hears(&self) -> bool {
        self.gait.hears
    }
    pub fn places(&self) -> &[Ends] {
        &self.places
    }
    /// What is chosen. Even in the middle of a movement, the answer is where it is going
    pub fn aim(&self) -> usize {
        self.next.unwrap_or(self.to)
    }
    /// What was chosen before, what is chosen now, and how far it has moved over
    pub fn turned(&self) -> (usize, usize, f32) {
        (self.from, self.to, smooth(self.time, 0.0, 0.4))
    }
    fn is_still(&self) -> bool {
        self.time >= self.gait.long
    }

    pub fn pick(&mut self, i: usize) {
        if i >= self.places.len() {
            return;
        }
        if !self.is_still() {
            self.next = (i != self.to).then_some(i);
        } else if i != self.to {
            (self.from, self.to, self.time) = (self.to, i, 0.0);
        }
    }
    /// true if the picture changes
    pub fn step(&mut self, seconds: f32) -> bool {
        if self.is_still() {
            let Some(next) = self.next.take() else { return false };
            self.pick(next);
            return true;
        }
        // If the next one is already decided, the rest is finished in a hurry
        self.time += seconds * if self.next.is_some() { 4.0 } else { 1.0 };
        true
    }

    /// Draws with the left end of the thin line at (0, 0). `wave` is one cycle of the chosen sound
    pub fn draw(&self, to: &mut Sheet, words: &[&str], wave: &dyn Fn(f32) -> f32) {
        let still = self.is_still();
        let (Some(&a), Some(&b)) = (self.places.get(self.from), self.places.get(self.to)) else { return };
        let shape = match still {
            true if !self.gait.hears => Shape { lines: vec![flat(b.0, b.1, THICK)], ..Default::default() },
            _ => (self.gait.shape)(&Move { from: if still { b } else { a }, to: b, time: self.time, long: self.gait.long, wide: self.wide, wave }),
        };
        for (i, (word, place)) in words.iter().zip(&self.places).enumerate() {
            let on = match i {
                _ if still => f32::from(i == self.to),
                _ if i == self.to => shape.on,
                _ if i == self.from => 1.0 - shape.on,
                _ => 0.0,
            };
            let on = on.clamp(0.0, 1.0);
            let how = Type { weight: between(PLAIN, NAME, on).weight, ..NAME };
            to.text(word, at(place.0, -13.0), how, INK.times(0.6 + 0.4 * on), Side::Left);
        }
        match &shape.thin {
            Some(bend) => to.path((0..=64).map(|i| i as f32 / 64.0 * self.wide).map(|x| at(x, bend(x))), THIN, FAINT),
            None => to.line(at(0.0, 0.0), at(self.wide, 0.0), THIN, FAINT),
        }
        for line in shape.lines {
            match line[..] {
                [(a, thick), (b, _)] if a.y == b.y => to.line(a, b, thick, INK),
                _ => to.taper(line, INK),
            }
        }
        if let Some((p, r)) = shape.dot {
            to.dot(p, r, INK);
        }
    }
}
