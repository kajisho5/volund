//! A snow crystal. It grows one step on every hit. How strong low, middle and high are in the hit decides how the arms grow, so every song gives a different shape

use crate::view::gauge::Gauge;
use crate::view::kit::field::{Field, Part};
use crate::view::kit::show::{HIGH, gauge, plot};
use crate::view::kit::{Entry, LARGE};
use crate::view::line::{Point, at};
use crate::view::motion::{Spring, mix};
use crate::view::piece::{Phase, Piece, Sound, Touch};
use crate::view::plate::Plate;
use crate::view::sheet::{INK, Sheet};

pub const GAUGE: Gauge = gauge("snow-crystal", |scale| Box::new(Snow::new(scale.wide)));
pub const ENTRY: Entry = Entry {
    name: ["Snow crystal", "雪の結晶"],
    say: ["It grows one step on every hit, and no two songs grow the same one. Press to melt it and start again", "打点ごとに 1 段育つ。同じ曲なら同じ形、違う曲なら違う形。押すと溶けて、初めから育つ"],
    make: || Box::new(Snow::new(LARGE)),
};

const SIDE: usize = 64; // cells from the middle to the tip
const STEP: usize = 4; // cells it grows on one hit
const TURNS: f32 = 200.0; // the most rounds to compute for one step
const NEVER: f32 = 1.0e6;
const REACH: f32 = 104.0; // radius of the picture (pixels)
const GROW: f32 = 0.22; // seconds until one step has fully grown

/// Hexagonal cells. Only `a`, the distance from the middle, and `m`, how far it is off the 6 arms (0 to a/2), are computed.
/// The other 11 directions use the same values, so the shape always repeats 6 times
struct Crystal {
    near: Vec<[usize; 6]>, // the neighbouring cells
    ice: Vec<f32>,  // water in the cell. At 1 or more, it is frozen
    born: Vec<f32>, // when it froze. In which step, and how far into it
    steps: usize,
    reach: usize,
}

const LARGEST: f32 = 4.4;
const WIDE: usize = SIDE / 2 + 2;

/// The number of a cell, from its values on 3 axes (their sum is 0)
fn cell(x: i32, y: i32) -> usize {
    let (x, y, z) = (x.unsigned_abs() as usize, y.unsigned_abs() as usize, (x + y).unsigned_abs() as usize);
    let most = x.max(y).max(z);
    let least = x.min(y).min(z);
    if most > SIDE { (SIDE + 1) * WIDE } else { most * WIDE + least }
}

impl Crystal {
    fn new() -> Self {
        let mut ice = vec![VAPOUR; (SIDE + 1) * WIDE + 1];
        let mut born = vec![NEVER; ice.len()];
        (ice[0], born[0]) = (1.0, 0.0);
        let near = (0..SIDE * WIDE).map(|k| {
            let (x, y) = ((k / WIDE) as i32, -((k % WIDE) as i32));
            [(1, 0), (-1, 0), (0, 1), (0, -1), (1, -1), (-1, 1)].map(|(i, j)| cell(x + i, y + j))
        }).collect();
        Crystal { near, ice, born, steps: 0, reach: 0 }
    }
    /// Grows one step, until the tip is `STEP` cells further out. `low` widens the plate, `high` splits the arms finer
    fn grow(&mut self, low: f32, middle: f32, high: f32) {
        self.steps += 1;
        let goal = (self.reach + STEP).min(SIDE - 2);
        let add = mix(0.0003, 0.018, low * low * low) + 0.002 * middle; // what it gets directly from the vapour around it
        let flow = mix(0.9, 1.7, high); // how easily the vapour flows
        let mut turn = 0.0;
        while self.reach < goal && turn < TURNS {
            turn += 1.0;
            // Frozen cells and their neighbours do not let go of water. Only the water of the other cells flows
            let holds: Vec<bool> = self.near.iter().enumerate().map(|(k, near)| self.ice[k] >= 1.0 || near.iter().any(|&n| self.ice[n] >= 1.0)).collect();
            let free: Vec<f32> = self.ice.iter().enumerate().map(|(k, ice)| if holds.get(k) == Some(&true) { 0.0 } else { *ice }).collect();
            for a in 0..SIDE {
                for k in a * WIDE..=a * WIDE + a / 2 {
                    let mean = self.near[k].iter().map(|&n| free[n]).sum::<f32>() / 6.0;
                    let kept = if holds[k] { self.ice[k] + add } else { 0.0 };
                    self.ice[k] = kept + free[k] + flow * 0.5 * (mean - free[k]);
                    if self.ice[k] >= 1.0 && self.born[k] == NEVER {
                        self.born[k] = self.steps as f32 - 1.0 + turn / TURNS;
                        self.reach = self.reach.max(a);
                    }
                }
            }
        }
        // Stretch the times within one step to 0 to 1
        let first = self.steps as f32 - 1.0;
        for born in self.born.iter_mut().filter(|born| **born > first && **born < NEVER) {
            *born = first + ((*born - first) * TURNS / turn.max(1.0)).min(1.0);
        }
    }
    fn full(&self) -> bool {
        self.reach >= SIDE - 3
    }
}

const VAPOUR: f32 = 0.55; // vapour at the beginning

struct Snow {
    wide: f32,
    field: Field,
    crystal: Crystal,
    shown: f32, // up to which step it is visible
    cell: Spring, // size of one cell (pixels). Zooms out as it grows, so that all of it always fits
    melt: bool, // while it melts
    due: Vec<[f32; 3]>, // hits that came while it was melting
    sum: (f32, usize),
    level: [f32; 2],
    wait: f32,
    hits: usize,
}

impl Snow {
    fn new(wide: f32) -> Self {
        Snow { wide, field: Field::default(), crystal: Crystal::new(), shown: 0.0, cell: Spring::new(LARGEST), melt: false, due: Vec::new(), sum: (0.0, 0), level: [-90.0; 2], wait: 1.0, hits: 0 }
    }
    fn hit(&mut self) {
        self.hits += 1;
        let parts = [Part::Low, Part::Middle, Part::High].map(|part| self.field.part(part, 0.0));
        let most = parts.iter().fold(0.1, |a: f32, b| a.max(*b));
        let parts = parts.map(|part| part / most);
        if self.crystal.full() {
            self.melt = true; // Fully grown. From the next hit on, a new crystal
        }
        if self.melt {
            self.due.truncate(3);
            self.due.push(parts);
        } else {
            self.crystal.grow(parts[0], parts[1], parts[2]);
        }
    }
    fn paint(&self, to: &mut Plate) {
        // Left and right, and top and bottom, have the same shape, so compute a quarter and copy it
        let zoom = to.scale();
        let (wide, high) = (to.wide, to.high);
        let half = ((REACH + 4.0) * zoom) as usize;
        let (mid, middle) = (wide / 2, high / 2);
        let (across, down) = (half.min(mid), half.min(middle));
        let edge = self.cell.at * zoom; // how many pixels one cell is
        let mut part = vec![0_u8; across * down];
        for j in 0..down {
            let y = (j as f32 + 0.5) / edge;
            for i in 0..across {
                let x = (i as f32 + 0.5) / edge;
                // The 6 arms point up and down, and 60 degrees apart from there. Turn the place into values on two slanted axes
                let r = x * 2.0 / 3.0_f32.sqrt();
                let q = y - 0.5 * r;
                if (q + r).max(r - q) > self.crystal.reach as f32 + 1.0 || q.max(r) > self.crystal.reach as f32 + 1.0 {
                    continue;
                }
                let (a, b) = (q.floor(), r.floor());
                let (s, t) = (q - a, r - b);
                let (a, b) = (a as i32, b as i32);
                // Joins smoothly between 3 cells
                let (corners, parts) = if s + t < 1.0 { ([(0, 0), (1, 0), (0, 1)], [1.0 - s - t, s, t]) } else { ([(1, 1), (0, 1), (1, 0)], [s + t - 1.0, 1.0 - s, 1.0 - t]) };
                let born = corners.map(|(i, j)| self.crystal.born[cell(a + i, b + j)]);
                let solid: f32 = born.iter().zip(parts).map(|(born, part)| ((self.shown - born) * 3.0).clamp(0.0, 1.0) * part).sum();
                let ink = ((solid - 0.5) * edge * 0.9 + 0.5).clamp(0.0, 1.0);
                part[j * across + i] = (ink * 255.0 + 0.5) as u8;
            }
        }
        let mut line = 0;
        to.wash(|_, row, _, _| {
            let j = if line < middle { middle - 1 - line } else { line - middle };
            line += 1;
            if j < down {
                let from = &part[j * across..(j + 1) * across];
                row[mid..mid + across].copy_from_slice(from);
                row[mid - across..mid].iter_mut().rev().zip(from).for_each(|(cell, from)| *cell = *from);
            }
        });
        // The directions it grows in. 6 thin lines
        let spot = |turn: f32, far: f32| at(self.wide * 0.5 + far * (turn * std::f32::consts::TAU / 6.0).sin(), HIGH * 0.5 - far * (turn * std::f32::consts::TAU / 6.0).cos());
        to.placed(at(0.0, 0.0), 1.0, at(0.0, 0.0), |to| (0..3).for_each(|i| to.line(spot(i as f32, REACH), spot(i as f32, -REACH), 1.2, 0.3)));
    }
}

impl Piece for Snow {
    fn size(&self) -> (f32, f32) {
        (self.wide, HIGH)
    }
    fn hear(&mut self, sound: &Sound) {
        self.field.hear(sound);
        let part = (sound.rate * 0.005).max(1.0) as usize;
        let mut hit = false;
        for (l, r) in sound.left.iter().zip(sound.right) {
            self.sum = (self.sum.0 + l * l + r * r, self.sum.1 + 1);
            if self.sum.1 >= part {
                // A hit is where the level, taken every 5 milliseconds, rises 7 dB above what it was until a moment ago
                let now = 10.0 * (self.sum.0 * 0.5 / self.sum.1 as f32).max(1.0e-9).log10();
                (self.sum, self.wait) = ((0.0, 0), self.wait + 0.005);
                self.level[1] += (self.level[0] - self.level[1]) * if self.level[0] > self.level[1] { 0.25 } else { 0.06 };
                self.level[0] = now.max(self.level[0] - 1.2);
                if now > self.level[1] + 7.0 && now > -50.0 && self.wait > 0.09 {
                    (self.level[1], self.wait, hit) = (now, 0.0, true);
                }
            }
        }
        if hit {
            // Measure how strong each pitch is at the moment of the hit, then grow
            self.field.step(1.0 / 60.0);
            self.hit();
        }
    }
    fn step(&mut self, seconds: f32) -> bool {
        self.field.step(seconds);
        let goal = (REACH / (self.crystal.reach as f32 + 1.5)).min(LARGEST);
        let moving = self.cell.go(goal, 0.09, 0.002, seconds);
        if self.melt {
            // Melts from the outside, gets smaller and is gone
            self.shown -= seconds * (self.crystal.steps as f32 + 2.0) / 0.45;
            if self.shown <= 0.0 {
                (self.crystal, self.shown, self.melt) = (Crystal::new(), 0.0, false);
                for parts in std::mem::take(&mut self.due) {
                    self.crystal.grow(parts[0], parts[1], parts[2]);
                }
            }
            return true;
        }
        let goal = self.crystal.steps as f32 + if self.crystal.steps > 0 { 0.34 } else { 0.0 };
        if self.shown >= goal {
            return moving;
        }
        self.shown = (self.shown + seconds * (goal - self.shown).max(1.0) / GROW).min(goal);
        true
    }
    fn draw(&self, to: &mut Sheet) {
        to.plate(plot(self.wide, HIGH), INK, |to| self.paint(to));
    }
    fn grabs(&self, _: Point) -> bool {
        true
    }
    fn touch(&mut self, touch: &Touch) {
        if touch.phase == Phase::Down {
            self.reset();
        }
    }
    fn reset(&mut self) {
        (self.melt, self.hits) = (self.crystal.steps > 0, 0);
        self.due.clear();
    }
    fn says(&self) -> String {
        if self.hits > 0 { format!("{} steps", self.crystal.steps) } else { String::new() }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::play;
    use crate::view::piece::Stage;
    use crate::view::sheet::LIGHT;
    use std::f32::consts::TAU;

    fn knocks(hertz: f32) -> impl Fn(f32) -> [f32; 2] {
        move |time| {
            let t = time % 0.25;
            [(TAU * hertz * t).sin() * (-t * 40.0).exp() * 0.5; 2]
        }
    }

    /// 10 clicks, 10 steps
    #[test]
    fn ten_hits_grow_ten_steps() {
        let mut snow = Snow::new(LARGE);
        play(&mut snow, 2.5, knocks(300.0));
        assert_eq!((snow.hits, snow.crystal.steps), (10, 10));
        assert!(snow.crystal.reach >= 10 * STEP - 2, "{}", snow.crystal.reach);
    }

    /// The same sound gives the same picture, to the pixel. Another sound gives another shape
    #[test]
    fn the_same_song_grows_the_same_crystal() {
        let grow = |hertz: f32| {
            let mut snow = Snow::new(LARGE);
            play(&mut snow, 3.2, knocks(hertz));
            let mut stage = Stage::new(Box::new(snow), LIGHT, 1.0);
            let mut picture = vec![0; stage.width * stage.height];
            stage.paint(&mut picture);
            picture
        };
        assert!(grow(200.0) == grow(200.0));
        assert!(grow(200.0) != grow(6000.0));
    }

    /// Turned by 60 degrees at a time, it is still the same shape
    #[test]
    fn it_has_six_equal_arms() {
        for (x, y) in [(30, -7), (12, 5), (44, -20)] {
            let turned = [(x, y), (-y, x + y), (-x - y, x), (-x, -y), (y, -x - y), (x + y, -x)];
            assert!(turned.iter().all(|&(a, b)| cell(a, b) == cell(x, y)));
        }
    }

    /// Once fully grown, it melts on the next hit, and a new one grows. A press melts it too
    #[test]
    fn a_full_crystal_gives_way() {
        let mut snow = Snow::new(LARGE);
        play(&mut snow, 9.0, knocks(300.0));
        assert_eq!(snow.hits, 36);
        assert!(snow.crystal.steps < 30);
        snow.reset();
        play(&mut snow, 2.0, |_| [0.0; 2]);
        assert_eq!((snow.crystal.steps, snow.shown), (0, 0.0));
        assert!(!snow.step(0.02));
    }
}
