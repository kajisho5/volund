//! Pictures made for one synth: glass, an anvil, breath, the tide, a string and embers. They move with the sound, and with the finger too

use super::field::Part;
use super::fire::curl;
use super::form::smooth;
use super::nature::{Cue, Dice, Life};
use crate::view::line::{Point, at};
use crate::view::plate::Plate;
use std::array::from_fn;
use std::f32::consts::{PI, TAU};

/// Covers about 63 % of the way in `pace` seconds
fn follow(now: &mut f32, goal: f32, pace: f32, seconds: f32) {
    *now += (goal - *now) * (1.0 - (-seconds / pace).exp());
}
fn far(a: Point, b: Point) -> f32 {
    (a.x - b.x).hypot(a.y - b.y)
}
fn round(mid: Point, r: f32, turn: f32) -> Point {
    let (s, c) = turn.sin_cos();
    at(mid.x + c * r, mid.y + s * r)
}
fn loudest(hits: [f32; 3]) -> f32 {
    hits.into_iter().fold(0.0, f32::max)
}

// ---- Glass

const EVERY: f32 = 9.0; // between the lines behind
const STEP: f32 = 9.0; // between the points of a line

/// One cut facet. The lines behind it are seen in another direction and another place
struct Facet {
    corners: Vec<(f32, f32)>, // distance and direction, with the radius as 1
    toward: f32,
    /// How far what is seen is shifted (outward, sideways), and how much it shrinks
    shift: (f32, f32),
    small: f32,
    mirror: bool,
    lean: f32, // the slant. Used for brightness
}

/// A crack. It runs from where it was pressed, and closes from the tip
struct Crack {
    lines: Vec<Vec<(f32, f32)>>, // distance and direction from the middle of the glass
    age: f32,
    force: f32,
}

/// The wave of the sound, seen through cut glass. A loud sound cracks it, and it heals by itself
pub struct Glass {
    size: (f32, f32),
    facets: Vec<Facet>,
    cracks: Vec<Crack>,
    dice: Dice,
    mid: Point,
    held: Option<Point>,
    turn: f32,
    clock: f32,
    loud: f32,
    waves: [f32; 5],
}

impl Glass {
    pub fn new(wide: f32, high: f32) -> Self {
        const TABLE: f32 = 0.52;
        const STAR: f32 = 0.75;
        let (one, half) = (TAU / 8.0, TAU / 16.0);
        let mut facets = vec![Facet { corners: (0..8).map(|i| (TABLE, i as f32 * one)).collect(), toward: 0.0, shift: (0.0, 0.0), small: 0.62, mirror: false, lean: 0.0 }];
        for i in 0..8 {
            let a = i as f32 * one;
            let cut = |corners: Vec<(f32, f32)>, toward: f32, shift: (f32, f32), small: f32, mirror: bool, lean: f32| Facet { corners, toward, shift, small, mirror, lean };
            facets.push(cut(vec![(TABLE, a), (STAR, a + half), (TABLE, a + one)], a + half, (0.36, 0.0), 1.25, false, 0.35));
            facets.push(cut(vec![(TABLE, a), (STAR, a - half), (1.0, a), (STAR, a + half)], a, (-0.55, 0.1), 1.5, true, 0.7));
            facets.push(cut(vec![(STAR, a + half), (1.0, a), (1.0, a + half)], a + half * 0.6, (-0.3, 0.5), 1.9, true, 1.0));
            facets.push(cut(vec![(STAR, a + half), (1.0, a + half), (1.0, a + one)], a + half * 1.4, (-0.3, -0.5), 1.9, true, 1.0));
        }
        let mid = at(wide * 0.5, high * 0.5);
        Glass { size: (wide, high), facets, cracks: Vec::new(), dice: Dice(41), mid, held: None, turn: 0.2, clock: 0.0, loud: 0.0, waves: [0.0; 5] }
    }
    fn r(&self) -> f32 {
        self.size.1 * 0.44
    }
    /// Puts in a crack. `p` is a place in the window
    fn strike(&mut self, p: Point, force: f32) {
        if self.cracks.len() >= 3 {
            self.cracks.remove(0);
        }
        let r = self.r();
        let start = at((p.x - self.mid.x) / r, (p.y - self.mid.y) / r);
        let count = 7 + (force * 5.0) as usize;
        let spokes: Vec<Vec<Point>> = (0..count).map(|i| {
            let mut toward = (i as f32 + self.dice.within(-0.3, 0.3)) / count as f32 * TAU;
            let mut line = vec![start];
            let mut p = start;
            for _ in 0..(6.0 + 14.0 * force * self.dice.within(0.5, 1.0)) as usize {
                toward += self.dice.within(-0.32, 0.32);
                p = round(p, self.dice.within(0.05, 0.11), toward);
                line.push(p);
                if p.x.hypot(p.y) > 1.0 {
                    break;
                }
            }
            line
        }).collect();
        let mut lines = spokes.clone();
        // Join each spoke to the next. The shape of a spider's web
        for ring in [2, 4, 7] {
            for i in 0..count {
                let next = &spokes[(i + 1) % count];
                if let (Some(&a), Some(&b)) = (spokes[i].get(ring), next.get(ring + usize::from(i.is_multiple_of(2))))
                    && self.dice.roll() < 0.72
                {
                    lines.push(vec![a, b]);
                }
            }
        }
        let polar = |line: Vec<Point>| line.into_iter().take_while(|p| p.x.hypot(p.y) <= 1.0).map(|p| (p.x.hypot(p.y), p.y.atan2(p.x) - self.turn)).collect();
        self.cracks.push(Crack { lines: lines.into_iter().map(polar).collect(), age: 0.0, force });
    }
    /// The shape now of one line behind
    fn thread(&self, x: f32) -> Vec<Point> {
        (0..=(self.size.1 / STEP) as usize + 1).map(|j| {
            let y = j as f32 * STEP;
            let sway: f32 = (0..5).map(|m| {
                let m1 = m as f32 + 1.0;
                self.waves[m] * (y * 0.021 * m1 + x * 0.017 * (3.0 - m1) - self.clock * (1.9 + m1 * 1.3)).sin()
            }).sum();
            at(x + sway, y)
        }).collect()
    }
}

/// The part that is inside a shape without dents (start and end, 0 to 1)
fn clipped(corners: &[Point], a: Point, b: Point) -> Option<(f32, f32)> {
    let (mut from, mut to) = (0.0_f32, 1.0_f32);
    for (i, p) in corners.iter().enumerate() {
        let q = corners[(i + 1) % corners.len()];
        let side = |s: Point| (q.x - p.x) * (s.y - p.y) - (q.y - p.y) * (s.x - p.x);
        let (u, v) = (side(a), side(b));
        if u < 0.0 && v < 0.0 {
            return None;
        }
        if u < 0.0 {
            from = from.max(u / (u - v));
        } else if v < 0.0 {
            to = to.min(u / (u - v));
        }
    }
    (from < to).then_some((from, to))
}

impl Life for Glass {
    fn step(&mut self, cue: &Cue) -> bool {
        let dt = cue.seconds;
        follow(&mut self.loud, cue.field.part(Part::All, 0.0), 0.12, dt);
        for (m, wave) in self.waves.iter_mut().enumerate() {
            let m = m as f32;
            follow(wave, cue.field.at(1.5 + m * 4.4, 0.0).powf(1.5) * 11.0 / (1.0 + m * 0.75), 0.07, dt);
        }
        self.clock += dt * self.loud.min(0.6) * 2.2;
        self.turn += dt * self.loud * 0.34;
        let finger = cue.finger;
        if finger.fresh {
            let on = far(finger.at, self.mid) < self.r();
            self.held = on.then(|| at(finger.at.x - self.mid.x, finger.at.y - self.mid.y));
            if on {
                self.strike(finger.at, 0.8);
            }
        }
        if !finger.down {
            self.held = None;
        }
        if let Some(from) = self.held {
            // Only as far as it does not spill out of the window
            let (w, h, r) = (self.size.0, self.size.1, self.r() + 2.0);
            self.mid = at((finger.at.x - from.x).clamp(r, w - r), (finger.at.y - from.y).clamp(r, h - r));
        }
        let hit = loudest(cue.hits);
        if hit > 0.5 {
            let (r, toward) = (self.r() * self.dice.roll().sqrt() * 0.75, self.dice.within(0.0, TAU));
            self.strike(round(self.mid, r, toward), (hit - 0.3) * 1.2);
        }
        self.cracks.iter_mut().for_each(|crack| crack.age += dt);
        self.cracks.retain(|crack| crack.age < 2.6);
        self.loud > 0.004 || !self.cracks.is_empty() || self.waves.iter().any(|wave| *wave > 0.02)
    }
    fn draw(&self, to: &mut Plate) {
        let (r, mid) = (self.r(), self.mid);
        let threads: Vec<Vec<Point>> = (0..(self.size.0 / EVERY) as usize + 13).map(|i| self.thread((i as f32 - 6.0 + 0.5) * EVERY)).collect();
        for thread in &threads {
            to.run(thread.iter().map(|&p| (p, 1.0, 0.42)));
        }
        for facet in &self.facets {
            let corners: Vec<Point> = facet.corners.iter().map(|&(far, toward)| round(mid, far * r, toward + self.turn)).collect();
            let toward = facet.toward + self.turn;
            // Light from the upper left
            let lit = facet.lean * (toward - (-2.36)).cos();
            to.face(&corners, (0.045 - 0.075 * lit).max(0.0));
            let (n, count) = (corners.iter().fold((0.0, 0.0), |sum, p| (sum.0 + p.x, sum.1 + p.y)), corners.len() as f32);
            let heart = at(n.0 / count, n.1 / count);
            let reach = corners.iter().map(|&p| far(p, heart)).fold(0.0, f32::max);
            let (s, c) = toward.sin_cos();
            let from = at(heart.x + (c * facet.shift.0 - s * facet.shift.1) * r, heart.y + (s * facet.shift.0 + c * facet.shift.1) * r);
            // Where on the facet a point behind it is seen. A mirror facet flips it around the direction of the facet
            let (s2, c2) = (2.0 * toward).sin_cos();
            let seen = |p: Point| {
                let (x, y) = ((p.x - from.x) / facet.small, (p.y - from.y) / facet.small);
                if facet.mirror { at(heart.x + c2 * x + s2 * y, heart.y + s2 * x - c2 * y) } else { at(heart.x + x, heart.y + y) }
            };
            let shade = (0.62 - 0.4 * lit).clamp(0.3, 1.0);
            let near = reach * facet.small + STEP + 24.0;
            for thread in threads.iter().filter(|thread| (thread[0].x - from.x).abs() < near + 20.0) {
                for pair in thread.windows(2) {
                    if (pair[0].y - from.y).abs() > near {
                        continue;
                    }
                    let (a, b) = (seen(pair[0]), seen(pair[1]));
                    if let Some((p, q)) = clipped(&corners, a, b) {
                        let on = |t: f32| at(a.x + (b.x - a.x) * t, a.y + (b.y - a.y) * t);
                        to.line(on(p), on(q), 1.25 / facet.small.sqrt(), shade);
                    }
                }
            }
            for (i, &p) in corners.iter().enumerate() {
                to.line(p, corners[(i + 1) % corners.len()], 0.8, 0.7);
            }
        }
        to.run((0..=16).map(|i| (round(mid, r, i as f32 * TAU / 16.0 + self.turn), 2.2, 1.0)));
        for crack in &self.cracks {
            let shown = smooth(0.0, 0.07, crack.age) * (1.0 - smooth(0.4, 2.5, crack.age));
            for line in &crack.lines {
                let count = line.len() as f32 * shown;
                let thick = (0.7 + 1.1 * crack.force) * (0.35 + 0.65 * shown);
                to.run(line.iter().take(count.ceil() as usize).enumerate().map(|(i, &(far, toward))| {
                    (round(mid, far * r, toward + self.turn), thick * (1.0 - 0.7 * i as f32 / line.len() as f32), 1.0)
                }));
            }
        }
    }
}

// ---- Anvil

const FACE: f32 = 88.0; // height of the anvil
const LEFT: [(f32, f32); 7] = [(0.0, -60.0), (0.075, -112.0), (0.3, -50.0), (0.5, -27.0), (0.66, -25.0), (0.84, -56.0), (1.0, -60.0)];
const RIGHT: [(f32, f32); 6] = [(0.0, 68.0), (0.17, 68.0), (0.3, 42.0), (0.5, 27.0), (0.66, 26.0), (0.84, 58.0)];
const IRON: usize = 44;
const HOVER: f32 = 58.0;

struct Spark {
    p: Point,
    v: (f32, f32),
    life: f32,
    whole: f32,
    /// Bursts into pieces when it goes out
    bursts: bool,
}

/// An anvil. The hammer strikes each time a sound starts, and sparks fly
pub struct Anvil {
    size: (f32, f32),
    sparks: Vec<Spark>,
    dice: Dice,
    iron: [f32; IRON], // thickness of the iron (1 is the original thickness)
    hammer: f32,       // where it is across, from the middle of the anvil
    goal: f32,
    since: f32, // seconds since it struck
    force: f32,
}

impl Anvil {
    pub fn new(wide: f32, high: f32) -> Self {
        Anvil { size: (wide, high), sparks: Vec::with_capacity(400), dice: Dice(77), iron: [1.0; IRON], hammer: 4.0, goal: 4.0, since: 9.0, force: 0.0 }
    }
    fn top(&self) -> Point {
        at(self.size.0 * 0.5 - 6.0, self.size.1 - 10.0 - FACE)
    }
    /// Where point `i` of the iron is, across
    fn iron_x(&self, i: usize) -> f32 {
        -46.0 + (self.size.0 * 0.5 + 60.0) * i as f32 / (IRON - 1) as f32
    }
    fn strike(&mut self, x: f32, force: f32) {
        (self.hammer, self.goal, self.since, self.force) = (x, x, 0.0, force);
        for i in 0..IRON {
            let off = (self.iron_x(i) - x) / 17.0;
            let dent = (-off * off).exp();
            self.iron[i] = (self.iron[i] * (1.0 - 0.3 * force * dent)).max(0.35);
        }
        let top = self.top();
        for _ in 0..(16.0 + 74.0 * force) as usize {
            // Most of them fly low, to the side
            let side = if self.dice.roll() < 0.5 { -1.0 } else { 1.0 };
            let up = self.dice.roll().powi(2) * 1.35 + 0.04;
            let speed = self.dice.within(130.0, 560.0) * (0.55 + 0.45 * force);
            let life = self.dice.within(0.35, 1.15);
            let p = at(top.x + x + side * self.dice.within(4.0, 17.0), top.y - 4.0);
            let bursts = self.dice.roll() < 0.3;
            self.spark(Spark { p, v: (side * up.cos() * speed, -up.sin() * speed), life, whole: life, bursts });
        }
    }
    fn spark(&mut self, spark: Spark) {
        if self.sparks.len() < 400 {
            self.sparks.push(spark);
        }
    }
}

/// Reads a table of points joined by straight lines
fn read(table: &[(f32, f32)], x: f32) -> f32 {
    let after = table.iter().position(|p| p.0 >= x).unwrap_or(table.len() - 1).max(1);
    let (a, b) = (table[after - 1], table[after]);
    let t = ((x - a.0) / (b.0 - a.0)).clamp(0.0, 1.0);
    a.1 + (b.1 - a.1) * t
}

impl Life for Anvil {
    fn step(&mut self, cue: &Cue) -> bool {
        let dt = cue.seconds;
        self.since += dt;
        let top = self.top();
        let reach = |x: f32| x.clamp(-40.0, 58.0);
        if cue.finger.down {
            self.goal = reach(cue.finger.at.x - top.x);
        }
        let hit = loudest(cue.hits);
        if cue.finger.fresh {
            self.strike(self.goal, 0.85);
        } else if hit > 0.0 {
            // Low notes strike on the left, high notes on the right
            let [low, middle, high] = cue.hits;
            let x = if cue.finger.down { self.goal } else { (-30.0 * low + 6.0 * middle + 44.0 * high) / (low + middle + high) + self.dice.within(-5.0, 5.0) };
            self.strike(reach(x), hit);
        }
        follow(&mut self.hammer, self.goal, 0.06, dt);
        let floor = self.size.1 - 9.0;
        let mut more = Vec::new();
        for spark in &mut self.sparks {
            spark.life -= dt;
            spark.v.1 += 640.0 * dt;
            let slow = (-0.9 * dt).exp();
            spark.v = (spark.v.0 * slow, spark.v.1 * slow);
            let before = spark.p;
            spark.p = at(before.x + spark.v.0 * dt, before.y + spark.v.1 * dt);
            let on = (-60.0..68.0).contains(&(spark.p.x - top.x));
            if spark.v.1 > 0.0 && ((on && before.y <= top.y && spark.p.y > top.y) || spark.p.y > floor) {
                spark.p.y = if spark.p.y > floor { floor } else { top.y };
                spark.v = (spark.v.0 * 0.7, -spark.v.1 * 0.42);
            }
            if spark.life <= 0.0 && spark.bursts {
                let start = self.dice.within(0.0, TAU);
                more.extend((0..4).map(|k| {
                    let (s, c) = (start + k as f32 * TAU / 4.0).sin_cos();
                    Spark { p: spark.p, v: (spark.v.0 * 0.4 + c * 92.0, spark.v.1 * 0.4 + s * 92.0), life: 0.16, whole: 0.16, bursts: false }
                }));
            }
        }
        self.sparks.retain(|spark| spark.life > 0.0);
        more.into_iter().for_each(|spark| self.spark(spark));
        // The iron slowly goes back to its original thickness
        self.iron.iter_mut().for_each(|thick| follow(thick, 1.0, 1.6, dt));
        let thin = self.iron.iter().any(|thick| *thick < 0.998);
        if !thin {
            self.iron = [1.0; IRON];
        }
        thin || !self.sparks.is_empty() || self.since < 0.6 || (self.hammer - self.goal).abs() > 0.05
    }
    fn draw(&self, to: &mut Plate) {
        let top = self.top();
        // Like an engraving, the thickness of the horizontal lines shows how round it is
        let rows = 26;
        for j in 1..=rows {
            let t = j as f32 / rows as f32;
            let (l, r) = (read(&LEFT, t), read(&RIGHT, t));
            let y = top.y + t * FACE;
            to.run((0..=12).map(|i| {
                let s = i as f32 / 12.0;
                let dark = 0.16 + 0.84 * smooth(0.28, 0.98, s);
                (at(top.x + l + (r - l) * s, y), 0.5 + 2.0 * dark, 1.0)
            }));
        }
        to.line(at(top.x - 62.0, top.y), at(top.x + 68.0, top.y), 3.0, 1.0);
        to.line(at(4.0, self.size.1 - 8.5), at(self.size.0 - 4.0, self.size.1 - 8.5), 1.0, 0.45);
        // The hot iron
        to.run(self.iron.iter().enumerate().map(|(i, thick)| {
            let thick = 11.0 * thick;
            (at(top.x + self.iron_x(i), top.y - 4.0 - thick * 0.5), thick, 1.0)
        }));
        let i = ((self.hammer + 46.0) / (self.size.0 * 0.5 + 60.0) * (IRON - 1) as f32).clamp(0.0, (IRON - 1) as f32) as usize;
        // At the moment of the strike it is down, then it bounces back and waits above
        let lift = HOVER * smooth(0.045, 0.42, self.since);
        let foot = at(top.x + self.hammer, top.y - 5.0 - 11.0 * self.iron[i] - lift);
        let tilt = -0.2 * smooth(0.045, 0.42, self.since);
        let (s, c) = tilt.sin_cos();
        let place = |x: f32, y: f32| at(foot.x + x * c - y * s, foot.y + x * s + y * c);
        // The handle reaches to the upper right, and is held outside the window
        to.line(place(8.0, -20.0), place(self.size.0, -20.0), 5.4, 1.0);
        let head = [place(-15.0, 0.0), place(-15.0, -34.0), place(-9.0, -40.0), place(9.0, -40.0), place(15.0, -34.0), place(15.0, 0.0)];
        to.face(&head, 0.0);
        for k in 1..10 {
            let y = -40.0 * k as f32 / 10.0;
            to.run((0..=6).map(|i| {
                let s = i as f32 / 6.0;
                (place(-15.0 + 30.0 * s, y), 0.5 + 2.4 * smooth(0.25, 1.0, s), 1.0)
            }));
        }
        to.run(head.iter().chain([&head[0]]).map(|&p| (p, 1.8, 1.0)));
        // A ring that spreads from where it struck
        if self.since < 0.3 {
            let t = self.since / 0.3;
            let mid = at(top.x + self.hammer, top.y - 5.0);
            for k in 0..14 {
                let toward = PI + (k as f32 + 0.5) * PI / 14.0;
                let from = 26.0 + 60.0 * t * self.force;
                to.line(round(mid, from, toward), round(mid, from + 17.0 * (1.0 - t), toward), 1.3 * (1.0 - t), 1.0);
            }
        }
        for spark in &self.sparks {
            let left = spark.life / spark.whole;
            // The faster, the longer the streak
            let back = at(spark.p.x - spark.v.0 * 0.055, spark.p.y - spark.v.1 * 0.055);
            to.run([(back, 0.3, 0.2), (spark.p, 0.9 + 1.7 * left, 1.0)]);
        }
    }
}

// ---- Breath

/// A flow of breath. An unseen ball swells as much as the sound is loud, and the lines part and flow around it
pub struct Breath {
    size: (f32, f32),
    mid: Point,
    goal: Point,
    r: f32,
    rush: f32,
    clock: f32,
    loud: f32,
    rough: f32, // how strong the noise of the breath is
}

const CALM: f32 = 15.0;

impl Breath {
    pub fn new(wide: f32, high: f32) -> Self {
        let mid = at(wide * 0.38, high * 0.5);
        Breath { size: (wide, high), mid, goal: mid, r: CALM, rush: 0.0, clock: 0.0, loud: 0.0, rough: 0.0 }
    }
}

impl Life for Breath {
    fn step(&mut self, cue: &Cue) -> bool {
        let dt = cue.seconds;
        follow(&mut self.loud, cue.field.part(Part::All, 0.0), 0.1, dt);
        follow(&mut self.rough, cue.field.part(Part::High, 0.0), 0.08, dt);
        self.clock += dt * (self.loud * 1.7).min(1.0);
        let (w, h) = self.size;
        if cue.finger.down {
            self.goal = at(cue.finger.at.x.clamp(20.0, w - 20.0), cue.finger.at.y.clamp(20.0, h - 20.0));
        }
        follow(&mut self.mid.x, self.goal.x, 0.07, dt);
        follow(&mut self.mid.y, self.goal.y, 0.07, dt);
        // Like a lung, it goes a little too far, then settles
        let goal = CALM + h * 0.36 * smooth(0.02, 0.95, self.loud);
        self.rush += ((goal - self.r) * 120.0 - self.rush * 15.0) * dt;
        self.r += self.rush * dt;
        let still = (goal - self.r).abs() < 0.03 && self.rush.abs() < 0.05 && far(self.mid, self.goal) < 0.05;
        if still && self.loud < 0.004 {
            (self.r, self.rush, self.mid) = (CALM, 0.0, self.goal);
            return false;
        }
        true
    }
    fn draw(&self, to: &mut Plate) {
        let (w, h) = self.size;
        let (r2, count) = (self.r * self.r, 37);
        for i in 0..count {
            // No line is made to pass through the middle of the ball
            let height = (i as f32 + 0.5) / count as f32 * h * 1.12 - h * 0.06 - self.mid.y;
            let height = if height.abs() < 0.8 { 0.8_f32.copysign(height) } else { height };
            let wake = (-(height / (18.0 + self.r * 0.8)).powi(2)).exp();
            let points = 92;
            to.run((0..=points).map(|k| {
                let x = w * k as f32 / points as f32 - self.mid.x;
                // The line of flow around the ball. The outermost answer of y³ − h y² + (x² − r²) y − h x² = 0
                let far = height.abs();
                let mut y = far + self.r;
                for _ in 0..6 {
                    let f = ((y - far) * y + x * x - r2) * y - far * x * x;
                    let slope = (3.0 * y - 2.0 * far) * y + x * x - r2;
                    y -= f / slope.max(1.0e-3);
                }
                let round = x * x + y * y;
                let (q, two) = (r2 / round, (x * x - y * y) / round);
                let speed = (1.0 - 2.0 * q * two + q * q).max(0.0).sqrt();
                // Behind the ball, it sways in eddies
                let behind = smooth(self.r * 0.6, self.r * 0.6 + 120.0, x);
                let swirl = behind * wake * self.loud * ((x * 0.052 - self.clock * 9.0).sin() * 15.0 + (x * 0.13 - self.clock * 17.0 + height * 0.08).sin() * 9.0 * self.rough);
                let gust = 0.5 + 0.5 * (x * 0.031 - self.clock * 11.0 + (height * 0.21).sin() * 2.4).sin();
                let shade = 0.55 + self.loud * (gust * 0.9 - 0.42);
                let thick = 0.55 + 1.5 * (speed - 0.75).clamp(0.0, 1.3) + self.loud * gust;
                (at(self.mid.x + x, self.mid.y + y.copysign(height) + swirl), thick, shade.clamp(0.12, 1.0))
            }));
        }
    }
}

// ---- Tide

/// The moon and the tide. The louder the sound, the higher the tide, and it is highest below the moon
pub struct Tide {
    size: (f32, f32),
    moon: Point,
    goal: Point,
    level: f32,
    clock: f32,
    swell: [f32; SEAS],
}

const SEAS: usize = 19;

impl Tide {
    pub fn new(wide: f32, high: f32) -> Self {
        let moon = at(wide * 0.64, high * 0.22);
        Tide { size: (wide, high), moon, goal: moon, level: 0.0, clock: 0.0, swell: [0.0; SEAS] }
    }
}

impl Life for Tide {
    fn step(&mut self, cue: &Cue) -> bool {
        let dt = cue.seconds;
        let loud = cue.field.part(Part::All, 0.0);
        follow(&mut self.level, loud, 0.45, dt);
        self.clock += dt * (loud * 3.0).min(1.0);
        for (i, swell) in self.swell.iter_mut().enumerate() {
            // The nearer, the lower the note
            let row = 21.0 * (1.0 - i as f32 / (SEAS - 1) as f32) + 1.0;
            follow(swell, cue.field.at(row, 0.0), 0.13, dt);
        }
        let (w, h) = self.size;
        if cue.finger.down {
            self.goal = at(cue.finger.at.x.clamp(24.0, w - 24.0), cue.finger.at.y.clamp(h * 0.11, h * 0.36));
        }
        follow(&mut self.moon.x, self.goal.x, 0.16, dt);
        follow(&mut self.moon.y, self.goal.y, 0.16, dt);
        if far(self.moon, self.goal) < 0.05 {
            self.moon = self.goal;
        }
        self.moon != self.goal || self.level > 0.003 || self.swell.iter().any(|swell| *swell > 0.003)
    }
    fn draw(&self, to: &mut Plate) {
        let (w, h) = self.size;
        to.dot(self.moon, 19.0 + 3.0 * self.level, 1.0);
        let points = (w / 2.6) as usize;
        for (i, swell) in self.swell.iter().enumerate() {
            let near = i as f32 / (SEAS - 1) as f32;
            let base = h * (0.56 + 0.66 * near.powf(1.45)) - h * 0.15 * self.level * (0.5 + 0.5 * near);
            let tall = (1.2 + 8.0 * near) * (0.35 + 2.0 * swell);
            let (long, seed) = (0.105 - 0.062 * near, i as f32 * 2.4);
            let line: Vec<(Point, f32)> = (0..=points).map(|k| {
                let x = w * k as f32 / points as f32;
                let off = (x - self.moon.x) / (46.0 + 34.0 * near);
                let pull = (-off * off).exp() * h * (0.035 + 0.1 * self.level);
                let c = self.clock * (1.5 - 0.5 * near);
                // The shape of a wave of water, with pointed crests and round troughs
                let a = (x * long + seed - c * 2.6).sin();
                let b = (x * long * 0.43 - seed * 1.7 + c * 1.5).sin();
                let wave = 1.0 - ((0.5 * (a + b)).powi(2) + 0.02).sqrt() * 1.7;
                // The path of the moonlight
                let path = (x - self.moon.x) / (13.0 + 34.0 * near);
                let glitter = (-path * path).exp() * smooth(-0.35, 0.75, (x * long * 2.6 + seed * 3.1 + c * 3.0).sin());
                (at(x, base - pull - wave * tall), 0.75 + 0.55 * near + (2.2 + 2.6 * near) * glitter)
            }).collect();
            to.hide_below(&line.iter().map(|k| k.0).collect::<Vec<_>>(), h);
            to.run(line.into_iter().map(|(p, thick)| (p, thick, 1.0)));
        }
    }
}

// ---- String

const MODES: usize = 20;
const GHOSTS: usize = 18;
const CUTS: usize = 110;

/// One string. It shakes in the shape of the harmonics that sound, and afterimages overlap. Pinch it and let go, and it is plucked
pub struct Wire {
    size: (f32, f32),
    /// For each harmonic, how far it bulges and how fast it moves
    bend: [f32; MODES],
    rush: [f32; MODES],
    drive: [f32; MODES],
    clock: f32,
    dice: Dice,
    past: [[f32; MODES]; GHOSTS],
    held: Option<Point>,
    table: Vec<[f32; MODES]>, // for each place, the shape of the harmonics
}

impl Wire {
    pub fn new(wide: f32, high: f32) -> Self {
        let table = (0..=CUTS).map(|i| from_fn(|k| ((k + 1) as f32 * PI * i as f32 / CUTS as f32).sin())).collect();
        let none = [0.0; MODES];
        Wire { size: (wide, high), bend: none, rush: none, drive: none, clock: 0.0, dice: Dice(5), past: [none; GHOSTS], held: None, table }
    }
    /// The size of each harmonic for a string pulled by `high` at the place `p` (0 to 1)
    fn pulled(p: f32, high: f32) -> [f32; MODES] {
        from_fn(|k| {
            let n = (k + 1) as f32;
            2.0 * high * (n * PI * p).sin() / (n * n * PI * PI * p * (1.0 - p))
        })
    }
    fn ends(&self) -> (f32, f32) {
        (12.0, self.size.0 - 12.0)
    }
}

impl Life for Wire {
    fn step(&mut self, cue: &Cue) -> bool {
        let dt = cue.seconds;
        self.clock += dt;
        let (left, right) = self.ends();
        let half = self.size.1 * 0.5;
        if cue.finger.down {
            let p = at(((cue.finger.at.x - left) / (right - left)).clamp(0.06, 0.94), (cue.finger.at.y - half).clamp(-half + 6.0, half - 6.0));
            self.held = Some(p);
            (self.bend, self.rush) = (Self::pulled(p.x, p.y), [0.0; MODES]);
        } else {
            self.held = None;
            let hit = loudest(cue.hits);
            if hit > 0.0 {
                let side = if self.dice.roll() < 0.5 { -1.0 } else { 1.0 };
                let pull = Self::pulled(self.dice.within(0.12, 0.5), side * hit * half * 1.15);
                self.bend.iter_mut().zip(pull).for_each(|(bend, pull)| *bend = (*bend + pull).clamp(-half, half));
            }
            for k in 0..MODES {
                let n = (k + 1) as f32;
                // The vibration, slowed down to a speed the eye can follow. The higher the harmonic, the sooner it goes out
                let turn = TAU * 1.85 * n;
                let (s, c) = (turn * dt).sin_cos();
                let (x, v) = (self.bend[k], self.rush[k] / turn);
                let fade = (-(1.0 + 0.32 * n) * dt).exp();
                (self.bend[k], self.rush[k]) = ((x * c + v * s) * fade, (v * c - x * s) * turn * fade);
            }
        }
        for (k, drive) in self.drive.iter_mut().enumerate() {
            let n = (k + 1) as f32;
            follow(drive, cue.field.at(0.6 + n * 1.12, 0.0).powi(2) * half * 0.42 / n.powf(0.75), 0.09, dt);
        }
        self.past.rotate_right(1);
        let now: [f32; MODES] = from_fn(|k| self.bend[k] + self.drive[k] * (TAU * 1.85 * (k + 1) as f32 * self.clock + k as f32).sin());
        self.past[0] = now;
        let moving = self.held.is_some() || self.past.iter().flatten().any(|bend| bend.abs() > 0.04);
        if !moving {
            (self.bend, self.rush, self.past, self.clock) = ([0.0; MODES], [0.0; MODES], [[0.0; MODES]; GHOSTS], 0.0);
        }
        moving
    }
    fn draw(&self, to: &mut Plate) {
        let ((left, right), mid) = (self.ends(), self.size.1 * 0.5);
        let place = |i: usize, bends: &[f32; MODES]| {
            let off: f32 = self.table[i].iter().zip(bends).map(|(shape, bend)| shape * bend).sum();
            at(left + (right - left) * i as f32 / CUTS as f32, mid + off.clamp(-mid + 3.0, mid - 3.0))
        };
        to.line(at(left, mid), at(right, mid), 0.6, 0.25);
        for (age, bends) in self.past.iter().enumerate().skip(1).rev() {
            let shade = 0.62 * (1.0 - age as f32 / GHOSTS as f32).powf(1.4) + 0.05;
            to.run((0..=CUTS).map(|i| (place(i, bends), 0.8, shade)));
        }
        if let Some(p) = self.held {
            let p = at(left + (right - left) * p.x, mid + p.y);
            to.run([(at(left, mid), 2.8, 1.0), (p, 2.8, 1.0), (at(right, mid), 2.8, 1.0)]);
            to.dot(p, 5.0, 1.0);
        } else {
            to.run((0..=CUTS).map(|i| (place(i, &self.past[0]), 2.8, 1.0)));
        }
        // The bridges at both ends
        for x in [left, right] {
            to.line(at(x, mid - 26.0), at(x, mid + 26.0), 2.8, 1.0);
            to.dot(at(x, mid), 5.0, 1.0);
        }
    }
}

// ---- Embers

struct Coal {
    mid: Point,
    r: f32,
    shape: [f32; 10],
    /// How hot it is without sound
    base: f32,
    heat: f32,
    row: f32, // the pitch it answers to
    seed: f32,
}

struct Cinder {
    p: Point,
    life: f32,
    whole: f32,
    rise: f32,
    size: f32,
    last: Point,
}

/// Embers. Sound heats the coals from the core, and sparks rise. Stroke them, and they burn as if blown on
pub struct Ember {
    size: (f32, f32),
    coals: Vec<Coal>,
    cinders: Vec<Cinder>,
    dice: Dice,
    clock: f32,
    loud: f32,
}

impl Ember {
    pub fn new(wide: f32, high: f32) -> Self {
        let mut dice = Dice(29);
        let mut coals = Vec::new();
        for (row, share) in [0.4, 0.62, 0.8, 0.93].into_iter().enumerate() {
            let count = (wide * share / 31.0).round() as usize;
            for i in 0..count {
                let x = wide * 0.5 + (i as f32 - (count as f32 - 1.0) * 0.5) * 31.0 + dice.within(-4.0, 4.0);
                let y = high - 84.0 + row as f32 * 21.0 + dice.within(-4.0, 4.0);
                let base = if dice.roll() < 0.4 { dice.within(0.1, 0.42) } else { 0.0 };
                let shape = from_fn(|_| dice.within(0.8, 1.14));
                coals.push(Coal { mid: at(x, y), r: dice.within(16.5, 21.5), shape, base, heat: base, row: 1.0 + 21.0 * x / wide, seed: dice.within(0.0, TAU) });
            }
        }
        Ember { size: (wide, high), coals, cinders: Vec::with_capacity(260), dice, clock: 0.0, loud: 0.0 }
    }
    fn throw(&mut self, p: Point, count: usize, spread: f32) {
        for _ in 0..count.min(260 - self.cinders.len().min(260)) {
            let life = self.dice.within(0.8, 2.3);
            let p = at(p.x + self.dice.within(-spread, spread), p.y + self.dice.within(-10.0, 6.0));
            self.cinders.push(Cinder { p, life, whole: life, rise: self.dice.within(48.0, 150.0), size: self.dice.within(1.0, 2.3), last: p });
        }
    }
    fn corners(coal: &Coal, scale: f32) -> [Point; 10] {
        from_fn(|i| {
            let (s, c) = (i as f32 * TAU / 10.0 + coal.seed).sin_cos();
            let r = coal.r * coal.shape[i] * scale;
            at(coal.mid.x + c * r, coal.mid.y + s * r * 0.76)
        })
    }
}

impl Life for Ember {
    fn step(&mut self, cue: &Cue) -> bool {
        let dt = cue.seconds;
        follow(&mut self.loud, cue.field.part(Part::All, 0.0), 0.15, dt);
        self.clock += dt;
        let finger = cue.finger;
        let mut warm = false;
        for coal in &mut self.coals {
            let mut goal = coal.base + (cue.field.at(coal.row, 0.0) * 0.8 + self.loud * 0.25).powf(1.5);
            if finger.down {
                goal += 1.1 * (-(far(coal.mid, finger.at) / 44.0).powi(2)).exp();
            }
            // Each coal flickers on its own
            goal *= 1.0 + 0.22 * self.loud * (self.clock * (5.0 + coal.seed) + coal.seed * 9.0).sin();
            let goal = goal.min(1.0);
            let pace = if goal > coal.heat { 0.05 } else { 0.5 };
            follow(&mut coal.heat, goal, pace, dt);
            if (coal.heat - goal).abs() < 0.002 {
                coal.heat = goal;
            }
            warm |= coal.heat != coal.base;
        }
        let hit = loudest(cue.hits);
        if hit > 0.0 {
            // They rise from around the hottest coal
            let from = self.coals.iter().max_by(|a, b| (a.heat + (a.seed * 7.0).sin() * 0.3).total_cmp(&(b.heat + (b.seed * 7.0).sin() * 0.3))).map(|coal| coal.mid);
            if let Some(from) = from {
                self.throw(from, (5.0 + 26.0 * hit) as usize, 62.0);
            }
        }
        if finger.fresh {
            self.throw(finger.at, 26, 12.0);
        } else if finger.down && self.dice.roll() < dt * 30.0 {
            self.throw(finger.at, 1, 12.0);
        }
        for cinder in &mut self.cinders {
            cinder.life -= dt;
            cinder.last = cinder.p;
            let (x, y) = curl(cinder.p.x * 1.6, cinder.p.y * 1.6 + self.clock * 60.0, self.clock * 0.8);
            let slow = 0.4 + 0.6 * cinder.life / cinder.whole;
            let mut push = (x * 62.0, y * 34.0 - cinder.rise * slow);
            if finger.down {
                let near = (-(far(cinder.p, finger.at) / 40.0).powi(2)).exp();
                push = (push.0 + finger.speed.0 * near * 0.7, push.1 + finger.speed.1 * near * 0.7);
            }
            cinder.p = at(cinder.p.x + push.0 * dt, cinder.p.y + push.1 * dt);
        }
        let high = self.size.1;
        self.cinders.retain(|cinder| cinder.life > 0.0 && cinder.p.y > -8.0 && cinder.p.y < high + 20.0);
        warm || self.loud > 0.004 || !self.cinders.is_empty()
    }
    fn draw(&self, to: &mut Plate) {
        for coal in &self.coals {
            let edge = Self::corners(coal, 1.0);
            to.face(&edge, 0.0);
            // A coal that has cooled shows thin lines, like the rings of a tree
            for k in 1..4 {
                let ring = Self::corners(coal, 1.0 - 0.24 * k as f32);
                to.run(ring.iter().chain([&ring[0]]).map(|&p| (p, 0.7, 0.4)));
            }
            // The heat spreads outward from the core
            if coal.heat > 0.03 {
                let heat = coal.heat;
                to.face(&Self::corners(coal, 0.2 + 0.72 * heat), 0.3 + 0.7 * smooth(0.0, 0.7, heat));
            }
            to.run(edge.iter().chain([&edge[0]]).map(|&p| (p, 1.5, 1.0)));
        }
        for cinder in &self.cinders {
            let left = cinder.life / cinder.whole;
            let back = at(cinder.p.x + (cinder.last.x - cinder.p.x) * 6.5, cinder.p.y + (cinder.last.y - cinder.p.y) * 6.5);
            let thick = cinder.size * smooth(0.0, 0.5, left);
            to.run([(back, 0.3, 0.2), (cinder.p, thick, 1.0)]);
        }
    }
}
