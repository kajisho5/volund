//! Ferrofluid. Spikes rise from a black surface, only at the pitches that are strong. Past a certain strength, they jump up

use crate::view::gauge::Gauge;
use crate::view::kit::ear::{BANDS, band_hertz};
use crate::view::kit::field::Field;
use crate::view::kit::form::smooth;
use crate::view::kit::show::{HIGH, gauge, plot};
use crate::view::kit::{Entry, LARGE, hertz_text};
use crate::view::line::{Point, at};
use crate::view::motion::{Spring, mix, span};
use crate::view::piece::{Phase, Piece, Sound, Touch};
use crate::view::plate::Plate;
use crate::view::sheet::{INK, Sheet};

pub const GAUGE: Gauge = gauge("ferrofluid", |scale| Box::new(Fluid::new(scale.wide)));
pub const ENTRY: Entry = Entry {
    name: ["Ferrofluid", "磁性流体"],
    say: ["31 bands, low on the left. A spike jumps up only where a band is strong. Your finger is a magnet", "31 の高さ。左が低い音。強い所だけ、とげが急に立つ。指は磁石になる"],
    make: || Box::new(Fluid::new(LARGE)),
};

const MANY: usize = 31;
/// Past this it rises, and below `FALL` it collapses (0 to 1)
const RISE: f32 = 0.3;
const FALL: f32 = 0.22;

/// One spike
#[derive(Clone, Copy, Default)]
struct Spike {
    up: bool,
    tall: Spring,       // height. 1 is the highest
    lean: [Spring; 2], // how far the magnet has pulled it aside (right and toward you, in pixels)
}

struct Fluid {
    wide: f32,
    field: Field,
    spikes: [Spike; MANY],
    magnet: Point,
    held: bool,
    pull: Spring,   // strength of the magnet
    pool: Vec<Dip>, // the pool with nothing standing in it, pixel by pixel. The left end from front to back, then the next column to the right
}

// ---- The shape

const DEEP: f32 = 84.0; // half the depth of the pool, in the same unit as its width
const ROWS: usize = 64; // parts from front to back
const SINK: f32 = 0.42; // sin and cos of the angle it is looked down on
const STAND: f32 = 0.907;
const BASE: f32 = 184.0; // height on the paper of the middle of the pool

/// Height of the surface, and how much it rises to the right and toward you
type Dip = [f32; 3];

/// Height on the paper, and the shine
#[derive(Clone, Copy, Default)]
struct Node {
    top: f32, // height on the paper (larger is lower)
    shine: f32,
}

impl Fluid {
    fn new(wide: f32) -> Self {
        let half = wide * 0.5 - 18.0;
        let columns = (half * 2.0) as usize + 1;
        // A thin drop that falls off round at the edge
        let tall = |x: f32, z: f32| {
            let edge = 1.0 - (x / half).abs().powf(2.4) - (z / DEEP).abs().powf(2.4);
            12.0 * (1.0 - (1.0 - (edge * 2.6).clamp(0.0, 1.0)).powi(2)).sqrt()
        };
        let pool = (0..ROWS * columns).map(|n| {
            let x = (n / ROWS) as f32 - half;
            let z = row(n % ROWS) * rim(x / half);
            [tall(x, z), (tall(x + 0.5, z) - tall(x - 0.5, z)).clamp(-4.0, 4.0), (tall(x, z + 0.5) - tall(x, z - 0.5)).clamp(-4.0, 4.0)]
        }).collect();
        Fluid { pool, wide, field: Field::default(), spikes: [Spike::default(); MANY], magnet: at(0.0, 0.0), held: false, pull: Spring::new(0.0) }
    }
    /// Half the width of the pool
    fn half(&self) -> f32 {
        self.wide * 0.5 - 18.0
    }
    /// The foot of spike `i`. Pitch rises from left to right, and they stand in 3 rows. The middle is (0, 0)
    fn foot(&self, i: usize) -> (f32, f32) {
        (self.half() * 0.87 * (i as f32 / (MANY - 1) as f32 * 2.0 - 1.0), [0.0, 0.43, -0.43][i % 3] * DEEP)
    }
    /// Level of a band (0 to 1)
    fn band(&self, i: usize) -> f32 {
        let k = i * (BANDS - 1) / (MANY - 1);
        self.field.bands[k.saturating_sub(1)..(k + 2).min(BANDS)].iter().fold(0.0, |a: f32, b| a.max(*b))
    }

    /// Height and shine of every pixel, from the row in front to the row at the back
    fn surface(&self) -> (usize, Vec<Node>) {
        let half = self.half();
        let columns = self.pool.len() / ROWS;
        let rims: Vec<f32> = (0..columns).map(|i| rim(i as f32 / half - 1.0)).collect();
        let lines: [f32; ROWS] = std::array::from_fn(row);
        let mut dips = self.pool.clone();
        let reach = half * 0.87 * 2.0 / (MANY - 1) as f32 * 3.0 * 0.6;
        // The profile of a spike, and its slope. Wide at the foot, thin at the tip
        let side: [[f32; 2]; 66] = std::array::from_fn(|n| {
            let left = (1.0 - n as f32 / 64.0).max(0.0);
            [left.powf(2.7), 2.7 * left.powf(1.7) / reach]
        });
        for (i, spike) in self.spikes.iter().enumerate() {
            if spike.tall.at.abs() < 0.002 {
                continue;
            }
            let (x, z) = self.foot(i);
            let (x, z) = (x + spike.lean[0].at, z + spike.lean[1].at);
            let high = 178.0 * spike.tall.at;
            let from = ((x - reach + half).max(0.0) as usize).min(columns);
            let to = ((x + reach + half).max(0.0) as usize + 1).min(columns);
            for (i, (dips, rim)) in dips.as_chunks_mut::<ROWS>().0[from..to].iter_mut().zip(&rims[from..to]).enumerate() {
                let dx = (from + i) as f32 - half - x;
                let wide = (reach * reach - dx * dx).max(0.0).sqrt();
                // The places of the rows get smaller from front to back. Go only through those that the spike reaches
                let first = lines.partition_point(|line| line * rim >= z + wide);
                let last = lines.partition_point(|line| line * rim > z - wide);
                for (dip, line) in dips[first..last].iter_mut().zip(&lines[first..last]) {
                    let dz = line * rim - z;
                    let long = (dx * dx + dz * dz).sqrt();
                    let at = (long / reach * 64.0).min(63.99);
                    let (k, t) = (at as usize, at.fract());
                    let fall = high * mix(side[k][1], side[k + 1][1], t) / long.max(0.01);
                    dip[0] += high * mix(side[k][0], side[k + 1][0], t);
                    dip[1] -= fall * dx;
                    dip[2] -= fall * dz;
                }
            }
        }
        let mut nodes = vec![Node::default(); dips.len()];
        for ((nodes, dips), rim) in nodes.as_chunks_mut::<ROWS>().0.iter_mut().zip(dips.as_chunks::<ROWS>().0).zip(&rims) {
            let mut roof = f32::MAX;
            for ((node, &[tall, right, near]), line) in nodes.iter_mut().zip(dips).zip(&lines) {
                node.top = BASE + line * rim * SINK - tall * STAND;
                // Where something in front hides it, the shine is not computed. Look a little wider, for what reaches into the next column
                if node.top < roof + 14.0 {
                    node.shine = shine(right, near) * smooth(2.0, 7.0, tall);
                }
                roof = roof.min(node.top);
            }
        }
        (columns, nodes)
    }

    fn paint(&self, to: &mut Plate) {
        let (columns, nodes) = self.surface();
        let half = self.half();
        let peak = nodes.iter().fold(HIGH, |a, node| a.min(node.top));
        let (wide, mut high) = (to.wide, usize::MAX);
        let mut dense: Vec<f32> = Vec::new();
        let (dark, mut line) = (to.dark, 0);
        to.wash(|to, row, y, px| {
            if y + px < peak || line >= high {
                return;
            }
            if dense.is_empty() {
                // Once the tip of the highest spike is reached, decide all that is left. Column by column, from front to back, adding only what is not hidden
                let first = y - 0.5 * px;
                high = ((BASE + DEEP * SINK + 2.0 - first) / px) as usize;
                dense = vec![0.0; wide * high];
                for i in 0..wide {
                    let x = to.x(i) - self.wide * 0.5 + half;
                    if x < 0.0 || x >= (columns - 1) as f32 {
                        continue;
                    }
                    let (k, s) = (x as usize, x.fract());
                    let (left, right) = (&nodes[k * ROWS..][..ROWS], &nodes[(k + 1) * ROWS..][..ROWS]);
                    let read = |j: usize| {
                        let (a, b) = (left[j], right[j]);
                        (mix(a.top, b.top, s), mix(a.shine, b.shine, s))
                    };
                    let mut fill = |from: f32, to: f32, (a, b): (f32, f32), rim: bool| {
                        let (from, to) = ((from - first) / px, (to - first) / px);
                        let per = if a == b { 0.0 } else { (b - a) / (to - from).max(1.0e-3) };
                        for y in from.max(0.0) as usize..(to.max(0.0).ceil() as usize).min(high) {
                            let part = (to.min(y as f32 + 1.0) - from.max(y as f32)).max(0.0);
                            let shine = a + per * (y as f32 + 0.5 - from).clamp(0.0, to - from);
                            let cell = &mut dense[y * wide + i];
                            *cell = match (rim, dark) {
                                (false, true) => *cell + part * shine,
                                (false, false) => *cell + part * (1.0 - shine),
                                (true, true) => cell.max(part * shine),
                                (true, false) => cell.min(1.0 - part * shine),
                            };
                        }
                    };
                    // The thin light on the edge of the shape. Stretched upward by the slope, so that it looks equally thick on steep places
                    let rim = |j: usize| {
                        let lean = right[j].top - left[j].top;
                        0.9 * (1.0 + lean * lean).sqrt().min(14.0)
                    };
                    let (mut roof, mut last) = (read(0).0, read(0));
                    let mut hidden = None; // the row just in front of where a nearer spike starts to hide things
                    let mut ridge = 0;
                    let mut plain = roof; // places without shine are saved up while they go on, and painted in one go
                    for j in 1..ROWS {
                        let now = read(j);
                        if now.0 < roof {
                            if now.1 + last.1 == 0.0 && hidden.is_none() {
                                (roof, ridge, last) = (now.0, j, now);
                                continue;
                            }
                            if plain > roof {
                                fill(roof, plain, (0.0, 0.0), false);
                            }
                            plain = now.0;
                            let low = last.0.max(roof);
                            fill(now.0, roof, (now.1, mix(now.1, last.1, (roof - now.0) / (low - now.0).max(1.0e-3))), false);
                            if let Some(j) = hidden.take() {
                                fill(roof, roof + rim(j), (0.6, 0.6), true);
                            }
                            (roof, ridge) = (now.0, j);
                        } else if hidden.is_none() {
                            hidden = Some(j - 1);
                        }
                        last = now;
                    }
                    if plain > roof {
                        fill(roof, plain, (0.0, 0.0), false);
                    }
                    if dark {
                        fill(roof, roof + rim(ridge), (0.6, 0.6), true);
                    }
                }
            }
            for (cell, ink) in row.iter_mut().zip(&dense[line * wide..]) {
                *cell = (ink.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
            }
            line += 1;
        });
    }
}

/// The edge of the pool at `x` across (−1 to 1). The length from the middle to the front
fn rim(x: f32) -> f32 {
    DEEP * (1.0 - (x * x).powf(1.2)).max(0.0).powf(1.0 / 2.4)
}
/// The place of row `j`. The front edge is 1, the back edge −1. Finer close to the edges
fn row(j: usize) -> f32 {
    let t = j as f32 / (ROWS - 1) as f32;
    0.5 * (1.0 - 2.0 * t + (std::f32::consts::PI * t).cos())
}

/// The shine of a black, glossy surface. `right` and `near` are how much it rises to the right and toward you. Two tall lights, one on each side, are reflected in it
fn shine(right: f32, near: f32) -> f32 {
    if right.abs() + near.abs() < 0.03 {
        return 0.0; // a flat place reflects only the dark at the back
    }
    let long = 1.0 / (right * right + near * near + 1.0).sqrt();
    let n = (-right * long, long, -near * long); // right, up, toward you
    let face = n.1 * SINK + n.2 * STAND; // how much it faces the viewer
    let back = (2.0 * face * n.0, 2.0 * face * n.1 - SINK, 2.0 * face * n.2 - STAND);
    let across = (back.0 * back.0 + back.2 * back.2).sqrt();
    let side = back.0 / across.max(1.0e-4);
    let lamp = |from: f32, to: f32, x: f32| smooth(from - 0.05, from, x) * smooth(to + 0.03, to, x);
    let left = lamp(0.72, 0.93, -side) * smooth(-0.35, 0.0, back.2) * smooth(-0.6, -0.3, back.1);
    let right = lamp(0.90, 0.965, side) * smooth(-0.35, 0.0, back.2) * smooth(-0.6, -0.3, back.1);
    (left + 0.8 * right).min(1.0) * smooth(0.1, 0.3, across)
}

// ---- The part

impl Piece for Fluid {
    fn size(&self) -> (f32, f32) {
        (self.wide, HIGH)
    }
    fn hear(&mut self, sound: &Sound) {
        self.field.hear(sound);
    }
    fn step(&mut self, seconds: f32) -> bool {
        self.field.step(seconds);
        let mut moving = self.pull.go(f32::from(self.held), 0.05, 0.002, seconds);
        let bands: [f32; MANY] = std::array::from_fn(|i| self.band(i));
        let magnet = (self.magnet.x - self.wide * 0.5, (self.magnet.y - BASE) / SINK);
        for i in 0..MANY {
            let (x, z) = self.foot(i);
            let (dx, dz) = (magnet.0 - x, magnet.1.clamp(-DEEP, DEEP) - z);
            let near = self.pull.at * (-(dx * dx + dz * dz) / (56.0 * 56.0)).exp();
            let spike = &mut self.spikes[i];
            let loud = (bands[i] + 0.55 * near).min(1.0);
            spike.up = loud > if spike.up { FALL } else { RISE };
            // Until it goes past, the surface only swells a little
            let goal = if spike.up { 0.16 + 0.84 * span(loud, FALL, 0.92) } else { 0.05 * loud / RISE };
            moving |= if goal > spike.tall.at { spike.tall.swing(goal, 5.0, 0.07, 0.001, seconds) } else { spike.tall.go(goal, 0.07, 0.001, seconds) };
            for (lean, by) in spike.lean.iter_mut().zip([dx, dz]) {
                moving |= lean.go(by * 0.42 * near, 0.06, 0.01, seconds);
            }
        }
        moving
    }
    fn draw(&self, to: &mut Sheet) {
        let area = plot(self.wide, HIGH);
        to.plate(area, INK, |to| to.placed(at(0.0, 0.0), 1.0, at(0.0, 0.0), |to| self.paint(to)));
    }
    fn grabs(&self, _: Point) -> bool {
        true
    }
    fn touch(&mut self, touch: &Touch) {
        match touch.phase {
            Phase::Down if touch.taps == 2 => self.reset(),
            Phase::Down => (self.held, self.magnet) = (true, touch.at),
            Phase::Move => self.magnet = touch.at,
            Phase::Up | Phase::Leave => self.held = false,
            Phase::Wheel | Phase::Over => {}
        }
    }
    fn reset(&mut self) {
        self.field = Field::default();
        self.held = false;
    }
    fn says(&self) -> String {
        let most = (0..MANY).filter(|&i| self.spikes[i].up).max_by(|&a, &b| self.band(a).total_cmp(&self.band(b)));
        most.map_or(String::new(), |i| {
            let (number, unit) = hertz_text(band_hertz((i * (BANDS - 1)) as f32 / (MANY - 1) as f32));
            format!("Strongest at {number} {unit}")
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::play;
    use std::f32::consts::TAU;

    fn tone(hertz: f32, time: f32) -> f32 {
        (TAU * (hertz * time).fract()).sin()
    }

    /// With 1 kHz alone, only the spike at 1 kHz rises. The bands next to it are more than 20 dB below
    #[test]
    fn one_tone_raises_one_spike() {
        let mut fluid = Fluid::new(LARGE);
        play(&mut fluid, 1.0, |time| [tone(1000.0, time) * 0.5; 2]);
        let up: Vec<usize> = (0..MANY).filter(|&i| fluid.spikes[i].up).collect();
        assert_eq!(up, [17]); // 1 kHz is 17/30 of the way up from 20 Hz
        assert!(fluid.spikes[17].tall.at > 0.6);
        let loud = |i: usize| fluid.field.ear.bands[i * 95 / 30 - 1..i * 95 / 30 + 2].iter().fold(-120.0, |a: f32, b| a.max(*b));
        assert!(loud(17) - loud(16).max(loud(18)) > 20.0);
        assert_eq!(fluid.says(), "Strongest at 1.00 kHz");
    }

    /// A weak sound does not make a spike. In silence, it goes back to a flat surface and stops
    #[test]
    fn a_weak_tone_only_swells() {
        let mut fluid = Fluid::new(LARGE);
        play(&mut fluid, 1.0, |time| [tone(1000.0, time) * 0.002; 2]);
        assert!(fluid.spikes.iter().all(|spike| !spike.up));
        play(&mut fluid, 1.0, |time| [tone(1000.0, time) * 0.5; 2]);
        play(&mut fluid, 8.0, |_| [0.0; 2]);
        assert!(fluid.spikes.iter().all(|spike| spike.tall.at == 0.0));
        assert!(!fluid.step(0.02));
    }

    /// With a finger on it, only the spikes nearby lean over
    #[test]
    fn a_finger_pulls_the_spikes_near_it() {
        let mut fluid = Fluid::new(LARGE);
        let finger = at(LARGE * 0.5 + 20.0, BASE);
        fluid.touch(&Touch { phase: Phase::Down, at: finger, from: finger, turn: at(0.0, 0.0), taps: 1, fine: false });
        (0..60).for_each(|_| {
            fluid.step(0.02);
        });
        assert!(fluid.spikes[15].lean[0].at > 3.0, "{:?}", fluid.spikes[15].lean);
        assert!(fluid.spikes[0].lean[0].at.abs() < 0.1, "{:?}", fluid.spikes[0].lean);
    }
}
