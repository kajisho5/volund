//! Fire, smoke, lightning, sand and grass

use super::field::Part;
use super::form::smooth;
use super::nature::{Cue, Dice, Life};
use crate::view::line::{Point, at};
use crate::view::motion::mix;
use crate::view::plate::{Knot, Plate};
use std::f32::consts::{PI, TAU};

// ---- Air

/// Air in cells. The flow is evened out every time, so that nothing wells up and nothing vanishes
pub(super) struct Air {
    pub wide: usize,
    pub high: usize,
    /// How many pixels one cell is
    pub cell: (f32, f32),
    pub flow: [Vec<f32>; 2], // cells moved in one second. Right and down
    pub heat: Vec<f32>,
    press: Vec<f32>, // the last answer. The next one starts from here
    spare: Vec<f32>,
    next: [Vec<f32>; 3], // the two flows and the heat, after they were carried
}

/// How many times the flow is evened out in one frame
const SETTLES: usize = 5;

impl Air {
    pub fn new(size: (f32, f32), wide: usize, high: usize) -> Self {
        let all = || vec![0.0; wide * high];
        Air { wide, high, cell: (size.0 / wide as f32, size.1 / high as f32), flow: [all(), all()], heat: all(), press: all(), spare: all(), next: [all(), all(), all()] }
    }
    /// Reads smoothly between the cells. The place is counted in cells
    fn read(&self, of: &[f32], x: f32, y: f32) -> f32 {
        let (x, y) = (x.clamp(0.0, (self.wide - 1) as f32 - 0.001), y.clamp(0.0, (self.high - 1) as f32 - 0.001));
        let (i, j) = (x as usize, y as usize);
        let (s, t) = (x - i as f32, y - j as f32);
        let k = j * self.wide + i;
        mix(mix(of[k], of[k + 1], s), mix(of[k + self.wide], of[k + self.wide + 1], s), t)
    }
    /// The flow at a place in pixels. Pixels moved in one second
    pub fn at(&self, p: Point) -> (f32, f32) {
        let (x, y) = (p.x / self.cell.0 - 0.5, p.y / self.cell.1 - 0.5);
        (self.read(&self.flow[0], x, y) * self.cell.0, self.read(&self.flow[1], x, y) * self.cell.1)
    }
    /// Pushed by a finger. `heat` is the heat to add
    pub fn push(&mut self, p: Point, speed: (f32, f32), r: f32, heat: f32) {
        // It reaches 2.2 times the radius. Beyond that it is weaker than 0.01
        let reach = |at: f32, cell: f32, most: usize| ((at - 2.2 * r) / cell).max(0.0) as usize..(((at + 2.2 * r) / cell).max(0.0) as usize + 1).min(most);
        for j in reach(p.y, self.cell.1, self.high) {
            for i in reach(p.x, self.cell.0, self.wide) {
                let (dx, dy) = ((i as f32 + 0.5) * self.cell.0 - p.x, (j as f32 + 0.5) * self.cell.1 - p.y);
                let near = (-(dx * dx + dy * dy) / (r * r)).exp();
                if near > 0.01 {
                    let k = j * self.wide + i;
                    self.flow[0][k] += (speed.0 / self.cell.0 - self.flow[0][k]) * near * 0.6;
                    self.flow[1][k] += (speed.1 / self.cell.1 - self.flow[1][k]) * near * 0.6;
                    self.heat[k] = (self.heat[k] + heat * near).min(1.3);
                }
            }
        }
    }
    /// The flow carries the flow and the heat
    pub fn carry(&mut self, dt: f32) {
        let ([right, down], heat) = (&self.flow, &self.heat);
        let (far, deep) = ((self.wide - 1) as f32 - 0.001, (self.high - 1) as f32 - 0.001);
        let [a, b, c] = &mut self.next;
        for j in 0..self.high {
            for i in 0..self.wide {
                let k = j * self.wide + i;
                // Where it flowed from. All three are carried from the same place
                let (x, y) = ((i as f32 - right[k] * dt).clamp(0.0, far), (j as f32 - down[k] * dt).clamp(0.0, deep));
                let (left, top) = (x as usize, y as usize);
                let (s, t) = (x - left as f32, y - top as f32);
                let from = top * self.wide + left;
                let read = |of: &[f32]| {
                    let (up, low) = (&of[from..from + 2], &of[from + self.wide..from + self.wide + 2]);
                    mix(mix(up[0], up[1], s), mix(low[0], low[1], s), t)
                };
                (a[k], b[k], c[k]) = (read(right), read(down), read(heat));
            }
        }
        std::mem::swap(&mut self.flow[0], a);
        std::mem::swap(&mut self.flow[1], b);
        std::mem::swap(&mut self.heat, c);
    }
    /// Evens out the places where it wells up or vanishes
    pub fn settle(&mut self) {
        let (w, h) = (self.wide, self.high);
        let ratio = (self.cell.0 / self.cell.1).powi(2); // for cells that are not square
        let part = 1.0 / (2.0 + 2.0 * ratio);
        let near = |i: usize, j: usize| (j * w + i.saturating_sub(1), j * w + (i + 1).min(w - 1), j.saturating_sub(1) * w + i, (j + 1).min(h - 1) * w + i);
        for j in 0..h {
            for i in 0..w {
                let (l, r, u, d) = near(i, j);
                self.spare[j * w + i] = 0.5 * (self.flow[0][r] - self.flow[0][l] + self.flow[1][d] - self.flow[1][u]);
            }
        }
        // The flow changes little in one frame, so starting from the last answer takes only a few rounds. The top is open
        let open = vec![0.0; w];
        for _ in 0..SETTLES {
            for j in 0..h {
                let (above, rest) = self.press.split_at_mut(j * w);
                let (row, below) = rest.split_at_mut(w);
                let above = if j == 0 { &open } else { &above[(j - 1) * w..] };
                let source = &self.spare[j * w..][..w];
                let mut left = row[0];
                for i in 0..w {
                    let right = if i + 1 < w { row[i + 1] } else { row[i] };
                    let under = if j + 1 < h { below[i] } else { row[i] };
                    left = (left + right + (above[i] + under) * ratio - source[i]) * part;
                    row[i] = left;
                }
            }
        }
        for j in 0..h {
            for i in 0..w {
                let (l, r, u, d) = near(i, j);
                let above = if j == 0 { 0.0 } else { self.press[u] };
                let k = j * w + i;
                self.flow[0][k] -= 0.5 * (self.press[r] - self.press[l]);
                self.flow[1][k] -= 0.5 * (self.press[d] - above) * ratio;
            }
        }
    }
    pub fn fade(&mut self, flow: f32, heat: f32, less: f32) {
        self.flow.iter_mut().flatten().for_each(|v| *v *= flow);
        self.heat.iter_mut().for_each(|t| *t = (*t * heat - less).max(0.0));
    }
    pub fn still(&self) -> bool {
        self.heat.iter().all(|&t| t < 0.004) && self.flow.iter().flatten().all(|v| v.abs() < 0.12)
    }
}

// ---- Fire

/// Heat and thickness of the lines of the flame
const LINES: [(f32, f32); 6] = [(0.06, 2.6), (0.125, 1.5), (0.21, 1.15), (0.32, 0.95), (0.46, 0.8), (0.63, 0.7)];

/// A flame with pitch across. Hot air rises, and goes out as it cools
pub struct Fire {
    air: Air,
    dice: Dice,
    clock: f32,
    lit: Vec<f32>, // how strong the fire at the base is
}

impl Fire {
    pub fn new(wide: f32, high: f32) -> Self {
        let across = 104;
        Fire { air: Air::new((wide, high), across, 64), dice: Dice(3), clock: 0.0, lit: vec![0.0; across] }
    }
}

impl Life for Fire {
    fn step(&mut self, cue: &Cue) -> bool {
        let dt = cue.seconds;
        self.clock += dt;
        let air = &mut self.air;
        let (w, h) = (air.wide, air.high);
        // Add heat from below, for each pitch
        for i in 0..w {
            let x = (i as f32 + 0.5) / w as f32;
            let loud = cue.field.at(1.0 + x * 22.0, 0.0);
            let edge = smooth(0.0, 0.05, x) * smooth(1.0, 0.95, x);
            let shake = 0.74 + 0.26 * (x * 46.0 + self.clock * 9.0).sin() * (x * 17.0 - self.clock * 6.1).sin();
            let goal = edge * (loud * 1.1).powf(2.2) * 1.05 * shake;
            self.lit[i] += (goal - self.lit[i]) * (1.0 - (-dt / 0.03).exp());
            for j in h - 3..h {
                let k = j * w + i;
                air.heat[k] = air.heat[k].max(self.lit[i]);
            }
        }
        if cue.finger.down {
            air.push(cue.finger.at, cue.finger.speed, 17.0, 0.16);
        }
        // The hotter, the stronger it rises, swaying in the eddies around it
        let t0 = self.clock;
        for j in 0..h {
            for i in 0..w {
                let k = j * w + i;
                let t = air.heat[k];
                if t > 0.01 {
                    air.flow[1][k] -= t * 640.0 * dt;
                    let c = curl((i as f32 + 0.5) * air.cell.0 * 1.4, ((j as f32 + 0.5) * air.cell.1 + t0 * 120.0) * 1.2, t0 * 1.6);
                    air.flow[0][k] += (c.0 * 260.0 * (1.0 - j as f32 / h as f32) + (self.dice.roll() - 0.5) * t * 500.0) * dt;
                }
            }
        }
        air.carry(dt);
        air.settle();
        // Cools unevenly. The unevenness rises with the flame, so what cools fast becomes a notch, and what cools slowly a tongue
        let (c, up) = (self.clock, self.clock * 150.0);
        for j in 0..h - 3 {
            let y = (j as f32 + 0.5) * air.cell.1 + up;
            let (sway, lean) = (9.0 * (y * 0.023 + c).sin(), 1.7 * (y * 0.021).sin());
            // Cools faster toward the top. However loud the sound, the tips of the flame stay inside the window
            let high = 1.0 - j as f32 / h as f32;
            let fast = 0.9 + 5.0 * high.powi(3) + 30.0 * (high - 0.86).max(0.0);
            // What is already cold stays as it is
            for (i, heat) in air.heat[j * w..][..w].iter_mut().enumerate().filter(|one| *one.1 > 0.0) {
                let x = (i as f32 + 0.5) * air.cell.0;
                let patch = ((x + sway) * 0.17 + lean).sin() * (y * 0.034 + 1.3 * (x * 0.045).sin()).sin() + 0.6 * ((x - sway) * 0.31).sin() * (y * 0.057 + x * 0.03).sin();
                *heat = (*heat - dt * (fast + 3.0 * patch.max(-0.25))).max(0.0);
            }
        }
        air.fade((-dt * 1.6).exp(), (-dt * 1.0).exp(), 0.0);
        !air.still()
    }
    fn draw(&self, to: &mut Plate) {
        let air = &self.air;
        let (w, h) = (air.wide, air.high);
        // Lines that join places of the same heat. Thick outside, finer in the hot middle
        let px = 1.0 / to.scale();
        shaded(to, air, &air.heat, |t, grain| {
            if t < 0.012 && grain < 0.01 {
                return 0.0; // outside the flame
            }
            LINES.iter().fold(0.0_f32, |dense, (at, thick)| dense.max(0.5 + 0.5 * thick / px - (t - at).abs() / grain))
        }, (w, h));
    }
}

/// Reads the cells smoothly for each pixel and turns that into a shade. `tone` is given the value, and how much it changes over one pixel
fn shaded(to: &mut Plate, air: &Air, of: &[f32], tone: impl Fn(f32, f32) -> f32, (w, h): (usize, usize)) {
    // Smooth weights over 3 points each way. The contours come out without corners
    let weights = |x: f32, most: usize| {
        let i = x.round().clamp(0.0, (most - 1) as f32);
        let t = (x - i).clamp(-0.5, 0.5);
        let i = i as usize;
        ([i.saturating_sub(1), i, (i + 1).min(most - 1)], [0.5 * (0.5 - t).powi(2), 0.75 - t * t, 0.5 * (0.5 + t).powi(2)])
    };
    let cell = air.cell;
    let columns: Vec<([usize; 3], [f32; 3])> = (0..to.wide).map(|i| weights(to.x(i) / cell.0 - 0.5, w)).collect();
    // One line of values, pixel by pixel. What was read for the line below is used again on the next one. false if everything is close to 0
    let (wide, mut line) = (to.wide, vec![0.0; w]);
    let mut read = move |y: f32, out: &mut [f32]| {
        let ([a, b, c], [p, q, r]) = weights(y / cell.1 - 0.5, h);
        let rows = of[a * w..][..w].iter().zip(&of[b * w..][..w]).zip(&of[c * w..][..w]);
        line.iter_mut().zip(rows).for_each(|(to, ((a, b), c))| *to = a * p + b * q + c * r);
        let warm = line.iter().any(|&t| t >= 0.02);
        if warm {
            out.iter_mut().zip(&columns).for_each(|(to, ([a, b, c], [p, q, r]))| *to = line[*a] * p + line[*b] * q + line[*c] * r);
        } else {
            out.fill(0.0);
        }
        warm
    };
    let empty = (tone(0.0, 1.0e-3).clamp(0.0, 1.0) * 255.0) as u8;
    let (mut here, mut below) = (vec![0.0; wide], vec![0.0; wide]);
    let mut warm = None;
    to.wash(|_, row, y, px| {
        let now = warm.unwrap_or_else(|| read(y, &mut here));
        warm = Some(read(y + px, &mut below));
        if now {
            let mut last = here.first().copied().unwrap_or_default();
            for ((out, &t), &under) in row.iter_mut().zip(&here).zip(&below) {
                let grain = ((t - last) * (t - last) + (under - t) * (under - t)).sqrt().max(1.0e-4);
                last = t;
                *out = (tone(t, grain).clamp(0.0, 1.0) * 255.0) as u8;
            }
        } else {
            row.fill(empty);
        }
        std::mem::swap(&mut here, &mut below);
    });
}

// ---- Smoke

const THREADS: usize = 26;

/// Smoke from incense. A bundle of threads comes apart in the eddies of the air
pub struct Smoke {
    size: (f32, f32),
    air: Air,
    /// For each thread, the points in the order they came out, and how dark they are
    threads: Vec<Vec<(Point, f32)>>,
    rest: f32,
    clock: f32,
    dice: Dice,
}

impl Smoke {
    pub fn new(wide: f32, high: f32) -> Self {
        Smoke { size: (wide, high), air: Air::new((wide, high), 88, 56), threads: vec![vec![]; THREADS], rest: 0.0, clock: 0.0, dice: Dice(11) }
    }
}

impl Life for Smoke {
    fn step(&mut self, cue: &Cue) -> bool {
        let (w, h) = self.size;
        let dt = cue.seconds;
        self.clock += dt;
        let loud = cue.field.part(Part::All, 0.0);
        let (low, high) = (cue.field.part(Part::Low, 0.0), cue.field.part(Part::High, 0.0));
        let foot = at(w * 0.5, h - 5.0);
        if loud > 0.02 {
            let sway = (self.clock * 1.3).sin() * 26.0 + (self.clock * 3.1).sin() * 34.0 * high;
            self.air.push(foot, (sway, -52.0 - 96.0 * low), 15.0 + 11.0 * low, 0.2 + 0.4 * low);
        }
        if cue.finger.down {
            self.air.push(cue.finger.at, cue.finger.speed, 24.0, 0.0);
        }
        let air = &mut self.air;
        for (k, t) in air.heat.iter().enumerate().filter(|one| *one.1 > 0.01) {
            air.flow[1][k] -= t * 74.0 * dt;
            air.flow[0][k] += (self.dice.roll() - 0.5) * t * 150.0 * dt;
        }
        air.carry(dt);
        air.settle();
        air.fade((-dt * 0.35).exp(), (-dt * 0.5).exp(), dt * 0.02);
        self.rest += dt;
        let fresh = self.rest >= 1.0 / 60.0 - 1.0e-4;
        if fresh {
            self.rest = 0.0;
        }
        let mut moving = loud > 0.02;
        let t = self.clock;
        for (n, thread) in self.threads.iter_mut().enumerate() {
            let side = n as f32 / (THREADS - 1) as f32 - 0.5;
            if fresh && (loud > 0.02 || !thread.is_empty()) {
                thread.push((at(foot.x + side * (30.0 + 26.0 * low), foot.y), if loud > 0.02 { 0.35 + 0.65 * loud } else { 0.0 }));
            }
            for (p, shade) in thread.iter_mut() {
                let a = self.air.at(*p);
                let b = self.air.at(at(p.x + a.0 * dt * 0.5, p.y + a.1 * dt * 0.5));
                // Eddies finer than the cells. They grow stronger on the way up, and the bundle of threads comes apart
                let up = ((foot.y - p.y) / h).clamp(0.0, 1.0);
                let c = curl(p.x, p.y + t * 34.0, t);
                let by = 150.0 * up.powf(1.4) * (0.6 + 0.6 * high);
                *p = at(p.x + (b.0 + c.0 * by) * dt, p.y + (b.1 * (1.0 - 0.5 * up) + c.1 * by) * dt);
                *shade *= (-dt / 2.6).exp();
            }
            // It ends when it has left at the top or has grown thin
            let gone = thread.iter().take_while(|(p, shade)| p.y < -20.0 || *shade < 0.03).count();
            thread.drain(..gone);
            moving |= !thread.is_empty();
        }
        moving || !self.air.still()
    }
    fn draw(&self, to: &mut Plate) {
        for thread in &self.threads {
            // Where it is stretched, it grows lighter
            let mut last = thread.first().map_or(at(0.0, 0.0), |one| one.0);
            to.run(thread.iter().map(|&(p, shade)| {
                let long = (p.x - last.x).hypot(p.y - last.y);
                last = p;
                (p, 0.8, shade * smooth(26.0, 3.0, long))
            }));
        }
    }
}

/// A flow of fine eddies that wells up nowhere and vanishes nowhere. Its size is about 1
pub(super) fn curl(x: f32, y: f32, t: f32) -> (f32, f32) {
    let mut sum = (0.0, 0.0);
    for (k, a, b, speed, by) in [(0.031, 0.8, 0.6, 0.9, 0.62), (0.052, -0.6, 0.8, -1.3, 0.5), (0.094, 0.3, -0.95, 1.9, 0.32), (0.023, -0.95, 0.31, 0.5, 0.5), (0.17, 0.7, 0.71, 2.3, 0.4), (0.23, -0.5, 0.86, -2.9, 0.34)] {
        let turn = (k * (a * x + b * y) + speed * t).cos() * by;
        sum = (sum.0 + b * turn, sum.1 - a * turn);
    }
    sum
}

// ---- Lightning

/// One branch. `from` is where it splits off, measured from the start of the trunk (0 to 1)
struct Branch {
    points: Vec<Point>,
    thick: f32,
    from: f32,
    to: f32,
}

struct Strike {
    branches: Vec<Branch>,
    age: f32,
    power: f32,
}

/// Lightning. A thin leader comes down, branching as it goes, and the moment it reaches the ground the whole path lights up
pub struct Bolt {
    size: (f32, f32),
    all: Vec<Strike>,
    dice: Dice,
    since: f32,
}

/// Seconds until one bolt is gone
const LINGER: f32 = 1.7;
/// Seconds until the leader reaches the ground
const FALL: f32 = 0.055;

impl Bolt {
    pub fn new(wide: f32, high: f32) -> Self {
        Bolt { size: (wide, high), all: vec![], dice: Dice(23), since: 1.0 }
    }
    /// Splits the stretch between two points in half and shifts the middle sideways, again and again. The finer it gets, the smaller the shift, by half each time
    fn crack(&mut self, a: Point, b: Point, rough: f32) -> Vec<Point> {
        let mut points = vec![a, b];
        let mut off = (b.x - a.x).hypot(b.y - a.y) * rough;
        while off > 0.55 && points.len() < 600 {
            let mut next = Vec::with_capacity(points.len() * 2);
            for pair in points.windows(2) {
                let (p, q) = (pair[0], pair[1]);
                let long = (q.x - p.x).hypot(q.y - p.y).max(0.01);
                let by = self.dice.within(-1.0, 1.0) * off;
                let t = self.dice.within(0.38, 0.62);
                next.push(p);
                next.push(at(mix(p.x, q.x, t) - (q.y - p.y) / long * by, mix(p.y, q.y, t) + (q.x - p.x) / long * by));
            }
            next.push(b);
            points = next;
            off *= 0.52;
        }
        points
    }
    fn strike(&mut self, from: Point, to: Point, power: f32) {
        let trunk = self.crack(from, to, 0.13);
        let mut branches = vec![];
        let long = (to.x - from.x).hypot(to.y - from.y);
        let (dx, dy) = ((to.x - from.x) / long.max(1.0), (to.y - from.y) / long.max(1.0));
        // Branches. They leave at an angle, on the way down. Branches grow from branches too
        let mut wait: Vec<(Vec<Point>, f32, f32, f32, u8)> = vec![(trunk, 1.0, 0.0, 1.0, 0)];
        while let Some((points, thick, start, end, level)) = wait.pop() {
            if level < 3 && branches.len() + wait.len() < 26 {
                let count = [7.0, 2.6, 1.2][usize::from(level)] * (0.5 + 0.5 * power) + self.dice.roll();
                for _ in 0..count as usize {
                    let t = self.dice.within(0.06, 0.86);
                    let foot = points[(t * (points.len() - 1) as f32) as usize];
                    let lean = self.dice.within(0.35, 1.05) * if self.dice.roll() < 0.5 { 1.0 } else { -1.0 };
                    let (s, c) = lean.sin_cos();
                    let reach = long * self.dice.within(0.1, 0.34) * 0.62_f32.powi(i32::from(level)) * (1.1 - 0.5 * t);
                    let tip = at(foot.x + (dx * c - dy * s) * reach, foot.y + (dy * c + dx * s) * reach);
                    let begin = mix(start, end, t);
                    let twig = self.crack(foot, tip, 0.15);
                    wait.push((twig, thick * self.dice.within(0.3, 0.52), begin, begin + reach / long, level + 1));
                }
            }
            branches.push(Branch { points, thick, from: start, to: end });
        }
        self.all.push(Strike { branches, age: 0.0, power });
        if self.all.len() > 5 {
            self.all.remove(0);
        }
    }
    /// Strength of the light. Brightest the moment it lands, then it runs down the same path twice more and goes out
    fn glow(age: f32) -> f32 {
        let after = age - FALL;
        [(0.0, 1.0, 0.075), (0.11, 0.72, 0.06), (0.2, 0.5, 0.17)].iter().map(|(at, power, fade)| if after < *at { 0.0 } else { power * (-(after - at) / fade).exp() }).fold(0.0, f32::max)
    }
}

impl Life for Bolt {
    fn step(&mut self, cue: &Cue) -> bool {
        let (w, h) = self.size;
        self.since += cue.seconds;
        for strike in &mut self.all {
            strike.age += cue.seconds;
        }
        self.all.retain(|strike| strike.age < LINGER);
        if cue.hits[0] > 0.0 && self.since > 0.12 {
            let x = self.dice.within(0.16, 0.84) * w;
            let to = at((x + self.dice.within(-0.16, 0.16) * w).clamp(6.0, w - 6.0), h);
            self.strike(at(x, 0.0), to, cue.hits[0]);
            self.since = 0.0;
        } else if cue.hits[2] > 0.0 && self.since > 0.12 {
            // High notes are small bolts between the clouds
            let (x, y) = (self.dice.within(0.1, 0.7) * w, self.dice.within(0.08, 0.3) * h);
            let to = at(x + self.dice.within(0.16, 0.34) * w, y + self.dice.within(-0.08, 0.14) * h);
            self.strike(at(x, y), to, 0.35 * cue.hits[2]);
            self.since = 0.0;
        }
        // It strikes where you touch. It keeps striking while you press
        if cue.finger.fresh || cue.finger.down && self.since > 0.13 {
            let x = (cue.finger.at.x + self.dice.within(-0.14, 0.14) * w).clamp(4.0, w - 4.0);
            self.strike(at(x, 0.0), cue.finger.at, 0.85);
            self.since = 0.0;
        }
        !self.all.is_empty()
    }
    fn draw(&self, to: &mut Plate) {
        for strike in &self.all {
            let reach = strike.age / FALL;
            let glow = Self::glow(strike.age);
            // The thin line that stays in the eye after the flash
            let after = 0.7 * (1.0 - strike.age / LINGER);
            for (n, branch) in strike.branches.iter().enumerate() {
                let most = (branch.points.len() - 1) as f32;
                // Until it lands, a thin line that grows at the tip. Once it lands, the trunk glows thick and the branches fade from the tips
                let part = ((reach - branch.from) / (branch.to - branch.from).max(0.01)).clamp(0.0, 1.0);
                let shown = (part * most) as usize + 1;
                let (thick, shade) = if reach < 1.0 {
                    (0.9 * branch.thick.max(0.6), 0.75)
                } else {
                    let fade = if n + 1 == strike.branches.len() || branch.thick == 1.0 { glow } else { glow * glow };
                    (branch.thick * (0.7 + 6.4 * strike.power * fade), (fade * 2.6).clamp(after, 1.0))
                };
                let line = |more: f32, shade: f32| -> Vec<Knot> {
                    branch.points[..shown].iter().enumerate().map(|(i, &p)| (p, thick * mix(1.0, if branch.thick == 1.0 { 0.8 } else { 0.18 }, i as f32 / most) + more, shade)).collect()
                };
                if reach >= 1.0 && branch.thick > 0.4 && glow > 0.12 {
                    to.run(line(15.0 * glow, 0.08 * glow));
                    to.run(line(7.0 * glow, 0.17 * glow));
                }
                to.run(line(0.0, shade));
            }
        }
    }
}

// ---- Sand

/// Sand on a plate. When the plate rings, the sand gathers where nothing moves, and makes a pattern
pub struct Sand {
    size: (f32, f32),
    grains: Vec<Point>,
    mode: (f32, f32),
    shake: f32,
    dice: Dice,
}

impl Sand {
    pub fn new(wide: f32, high: f32) -> Self {
        let mut all = Sand { size: (wide, high), grains: vec![], mode: (3.0, 5.0), shake: 0.0, dice: Dice(77) };
        all.grains = (0..5200).map(|_| at(all.dice.roll() * wide, all.dice.roll() * high)).collect();
        // Gathered into one pattern from the beginning
        (0..90).for_each(|_| all.dance(1.0));
        all
    }
    /// How the plate swings at that place. Sand stays on the lines of 0
    fn swing(&self, p: Point) -> f32 {
        let ((w, h), (n, m)) = (self.size, self.mode);
        let long = w / h;
        let (x, y) = (p.x / h * PI, p.y / h * PI);
        let (nx, mx) = ((n * long).round() / long, (m * long).round() / long);
        (nx * x).cos() * (m * y).cos() - (mx * x).cos() * (n * y).cos()
    }
    fn dance(&mut self, by: f32) {
        let (w, h) = self.size;
        for i in 0..self.grains.len() {
            let p = self.grains[i];
            let jump = self.swing(p).abs().min(1.0) * 15.0 * by + 0.12 * by;
            let (s, c) = (self.dice.roll() * TAU).sin_cos();
            let mut q = at(p.x + c * jump * self.dice.roll(), p.y + s * jump * self.dice.roll());
            // Bounces back at the edges
            q.x = if q.x < 0.0 { -q.x } else if q.x > w { 2.0 * w - q.x } else { q.x };
            q.y = if q.y < 0.0 { -q.y } else if q.y > h { 2.0 * h - q.y } else { q.y };
            self.grains[i] = q;
        }
    }
}

impl Life for Sand {
    fn step(&mut self, cue: &Cue) -> bool {
        // When a strong sound starts, the loudest pitch decides the pattern. The higher, the finer
        if cue.hits[0] > 0.0 || cue.hits[1] > 0.0 {
            let best = (2..24).max_by(|&a, &b| cue.field.at(a as f32, 0.0).total_cmp(&cue.field.at(b as f32, 0.0))).unwrap_or(6);
            let n = 1.0 + (best / 4) as f32;
            self.mode = (n, n + 1.0 + (best % 4) as f32);
        }
        let loud = cue.field.part(Part::All, 0.0);
        self.shake += (loud - self.shake) * (1.0 - (-cue.seconds / 0.06).exp());
        if self.shake > 0.02 {
            self.dance(self.shake * cue.seconds * 60.0);
        }
        if cue.finger.down {
            let (f, r) = (cue.finger.at, 26.0);
            for p in &mut self.grains {
                let (dx, dy) = (p.x - f.x, p.y - f.y);
                let far = dx.hypot(dy).max(0.1);
                if far < r {
                    // A raised rim forms around the finger
                    let to = r + (far / r) * 5.0;
                    *p = at((f.x + dx / far * to).clamp(0.0, self.size.0), (f.y + dy / far * to).clamp(0.0, self.size.1));
                }
            }
        }
        self.shake > 0.02
    }
    fn draw(&self, to: &mut Plate) {
        self.grains.iter().for_each(|&p| to.dot(p, 0.68, 1.0));
    }
}

// ---- Grass

struct Blade {
    foot: Point,
    long: f32,
    thick: f32,
    lean: f32, // how it leans on its own
    bend: f32,
    rush: f32,
}

/// Grass in the wind. Blades on the left sway to low notes, blades on the right to high ones
pub struct Grass {
    size: (f32, f32),
    blades: Vec<Blade>,
    clock: f32,
    wind: f32,
}

impl Grass {
    pub fn new(wide: f32, high: f32) -> Self {
        let mut dice = Dice(19);
        let count = (wide * 0.95) as usize;
        let mut blades: Vec<Blade> = (0..count).map(|i| {
            let x = (i as f32 + dice.roll()) / count as f32 * wide;
            let near = dice.roll();
            // The height follows the gentle rise and fall of the field
            let hill = 0.5 + 0.22 * (x / wide * 7.0 + 0.6).sin() + 0.14 * (x / wide * 17.0).sin();
            let long = high * (0.24 + 0.52 * hill * dice.within(0.62, 1.1));
            Blade { foot: at(x, high + 2.0), long, thick: 1.0 + 1.9 * near, lean: dice.within(-0.42, 0.42), bend: 0.0, rush: 0.0 }
        }).collect();
        blades.sort_by(|a, b| b.long.total_cmp(&a.long));
        Grass { size: (wide, high), blades, clock: 0.0, wind: 0.0 }
    }
}

impl Life for Grass {
    fn step(&mut self, cue: &Cue) -> bool {
        let dt = cue.seconds;
        let loud = cue.field.part(Part::All, 0.0);
        self.wind += (loud - self.wind) * (1.0 - (-dt / 0.3).exp());
        self.clock += dt * (0.3 + 1.4 * self.wind);
        let (w, finger) = (self.size.0, cue.finger);
        let mut moving = self.wind > 0.01;
        for blade in &mut self.blades {
            let x = blade.foot.x / w;
            // Waves of wind cross from left to right, stronger with louder sound
            let gust = (x * 9.0 - self.clock * 4.2).sin() * 0.5 + (x * 4.0 - self.clock * 2.3 + 1.0).sin() * 0.5;
            let mut push = self.wind * (0.32 + 0.42 * gust) + 0.75 * cue.field.at(1.0 + 23.0 * x, 0.0).powi(2);
            if finger.down {
                let far = blade.foot.x + blade.lean * blade.long * 0.4 - finger.at.x;
                let tall = finger.at.y > blade.foot.y - blade.long * 1.05;
                if tall {
                    push += 1.5 * (-(far / 34.0).powi(2)).exp() * if far < 0.0 { -1.0 } else { 1.0 } + (finger.speed.0 * 0.0012).clamp(-0.8, 0.8) * (-(far / 60.0).powi(2)).exp();
                }
            }
            // The longer the blade, the slower and wider it sways
            let stiff = 150.0 * (90.0 / blade.long.max(20.0));
            blade.rush += ((push - blade.bend) * stiff - blade.rush * 7.5) * dt;
            blade.bend += blade.rush * dt;
            if blade.rush.abs() < 0.002 && (push - blade.bend).abs() < 0.001 {
                (blade.bend, blade.rush) = (push, 0.0);
            } else {
                moving = true;
            }
        }
        moving
    }
    fn draw(&self, to: &mut Plate) {
        for blade in &self.blades {
            // Straight at the root, and more bent toward the tip. The length does not change
            let mut p = blade.foot;
            let step = blade.long / 9.0;
            let mut line = Vec::with_capacity(10);
            for i in 0..=9 {
                let t = i as f32 / 9.0;
                line.push((p, blade.thick * (1.0 - t).powf(0.7) + 0.25, 1.0));
                let turn = blade.lean * (0.35 + 0.65 * t) + blade.bend * 1.25 * t;
                let (s, c) = turn.clamp(-2.4, 2.4).sin_cos();
                p = at(p.x + s * step, p.y - c * step);
            }
            to.run(line);
        }
    }
}
