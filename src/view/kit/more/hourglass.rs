//! An hourglass. The sand starts to fall when the sound stops, and the last of it falls when the tail is 60 dB down. The time that takes is the length of the reverb

use crate::view::gauge::Gauge;
use crate::view::kit::nature::Dice;
use crate::view::kit::show::{HIGH, gauge, plot};
use crate::view::kit::{Entry, LARGE, digits};
use crate::view::line::{Point, at};
use crate::view::motion::{Spring, mix};
use crate::view::piece::{Phase, Piece, Sound, Touch};
use crate::view::plate::Plate;
use crate::view::sheet::{INK, SOFT, Sheet, Side, UNIT, VALUE, wide};
use std::f32::consts::PI;

pub const GAUGE: Gauge = gauge("hourglass", |scale| Box::new(Glass::new(scale.wide)));
pub const ENTRY: Entry = Entry {
    name: ["Hourglass", "砂時計"],
    say: ["The sand runs while a sound dies away, and the last grain falls when it is 60 dB down. That is the length of the reverb. Press to turn it over", "音の余韻が消えていく間、砂が落ちる。60 dB 下がると落ち切る。それが残響の長さ。押すとひっくり返る"],
    make: || Box::new(Glass::new(LARGE)),
};

const TALL: f32 = 104.0; // from the neck to the top and the bottom
const BULGE: f32 = 66.0; // half of the widest place
const NECK: f32 = 3.2;
const GRAIN: f32 = 2.9; // space between the grains of sand
const SLOPE: f32 = 0.65; // slope of the pile of sand. 33 degrees
const HOP: f32 = 0.005; // how often the level is measured (seconds)

struct Glass {
    wide: f32,
    /// The grains of sand. Above, in the opposite order of falling to the neck (the last to fall comes first). Below, in the order they pile up
    above: Vec<Point>,
    below: Vec<Point>,
    left: Spring, // share that is still above
    turn: Spring, // on the way to being turned over. 1 is upside down
    clock: f32,
    // The tail
    sum: (f32, usize),
    now: f32,          // power. The average of about 10 milliseconds
    top: f32,          // the peak (dB)
    low: f32,          // the lowest place since the peak
    time: f32,         // seconds since the peak
    five: Option<f32>, // when it was 5 dB down
    long: Option<f32>, // length of the reverb. While it is still going down, worked out from the speed so far
    done: bool,
    since: f32,
}

/// Half the width inside the glass, `up` pixels away from the neck
fn inside(up: f32) -> f32 {
    let t = (up / TALL).clamp(0.0, 1.0);
    let round = (1.0 - (1.0 - (t * 1.28).min(1.0)).powf(2.0)).powf(1.25);
    NECK + (BULGE - NECK) * round
}

impl Glass {
    fn new(wide: f32) -> Self {
        let mut dice = Dice(0x5a4d);
        let mut spots = Vec::new();
        let rows = (TALL / GRAIN) as i32;
        for j in 0..rows {
            for i in -26..=26 {
                let shift = if j % 2 == 0 { 0.0 } else { 0.5 };
                let p = at((i as f32 + shift + dice.within(-0.24, 0.24)) * GRAIN, (j as f32 + 0.7 + dice.within(-0.24, 0.24)) * GRAIN);
                if p.x.abs() < inside(p.y) - 2.2 && p.y < TALL - 2.5 {
                    spots.push(p);
                }
            }
        }
        // Above, it sinks with a hollow in the middle. Below, it piles up into a hill
        let order = |mut of: Vec<Point>, key: &dyn Fn(&Point) -> f32| {
            of.sort_by(|a, b| key(a).total_cmp(&key(b)));
            of.truncate(of.len() * 62 / 100);
            of
        };
        let above = order(spots.clone(), &|p| p.y - 0.42 * p.x.abs());
        let below = order(spots.iter().map(|p| at(p.x, TALL - p.y)).filter(|p| p.x.abs() < inside(TALL - p.y) - 2.2).collect(), &|p| p.y + SLOPE * p.x.abs());
        let many = above.len().min(below.len());
        Glass {
            wide, above: above[..many].to_vec(), below: below[..many].to_vec(), left: Spring::new(1.0), turn: Spring::new(0.0), clock: 0.0, sum: (0.0, 0), now: 0.0,
            top: -120.0, low: -120.0, time: 0.0, five: None, long: None, done: true, since: 9.0,
        }
    }
    /// Follows the peak, and how it goes down from there, from the level every 5 milliseconds
    fn hop(&mut self, power: f32) {
        self.now += (power - self.now) * (1.0 - (-HOP / 0.008_f32).exp());
        let db = 10.0 * self.now.max(1.0e-12).log10();
        if db > -55.0 && (db >= self.top || db > self.low + 7.0) {
            // A new sound. Back up, and measure again
            (self.top, self.low, self.time, self.five, self.done) = (db, db, 0.0, None, false);
            return;
        }
        if self.done {
            return;
        }
        let before = self.low;
        self.time += HOP;
        self.low = self.low.min(db);
        let cross = |drop: f32| {
            let level = self.top - drop;
            (before > level && self.low <= level).then(|| self.time - HOP * (level - self.low) / (before - self.low))
        };
        if let Some(time) = cross(5.0) {
            self.five = Some(time);
        }
        let end = cross(60.0);
        if let Some(five) = self.five {
            // It wavers around the peak, so measure from 5 dB down and stretch that to 60 dB
            let drop = self.top - self.low;
            if let Some(end) = end {
                (self.long, self.done) = (Some((end - five) * 60.0 / 55.0), true);
            } else if drop > 20.0 && self.low < before {
                self.long = Some((self.time - five) * 60.0 / (drop - 5.0));
            }
        }
    }
    fn rest(&self) -> f32 {
        if self.top < -100.0 { 1.0 } else { (1.0 - (self.top - self.low) / 60.0).clamp(0.0, 1.0) }
    }
    fn paint(&self, to: &mut Plate) {
        let mid = at(self.wide * 0.5, HIGH * 0.5);
        let (sin, cos) = (PI * self.turn.at).sin_cos();
        // Above is positive height. While it is being turned over, all of it is rotated
        let put = |x: f32, up: f32| at(mid.x + x * cos + up * sin, mid.y + x * sin - up * cos);
        for side in [-1.0, 1.0] {
            to.run((-44..=44).map(|k| {
                let up = TALL * k as f32 / 44.0;
                (put(side * inside(up.abs()), up), 1.2, 1.0)
            }));
        }
        for end in [-1.0, 1.0] {
            to.line(put(-BULGE - 8.0, end * (TALL + 3.0)), put(BULGE + 8.0, end * (TALL + 3.0)), 6.5, 1.0);
        }
        let many = self.above.len() as f32;
        let left = self.left.at.clamp(0.0, 1.0);
        let grain = |p: Point, much: f32| (p, 1.18 * much.clamp(0.0, 1.0));
        let above = self.above.iter().enumerate().map(|(i, p)| grain(put(p.x, p.y), (left * many - i as f32) / 6.0));
        let below = self.below.iter().enumerate().map(|(i, p)| grain(put(p.x, p.y - TALL), ((1.0 - left) * many - i as f32) / 6.0));
        for (p, r) in above.chain(below).filter(|(_, r)| *r > 0.0) {
            to.dot(p, r, 1.0);
        }
        // Sand on its way down. From the neck to the top of the hill
        if left > 0.0 && left < 1.0 {
            let peak = self.below.get(((1.0 - left) * many) as usize).map_or(TALL, |p| p.y + SLOPE * p.x.abs());
            let far = TALL - peak;
            for k in 0..22 {
                let t = (k as f32 / 22.0 + self.clock * 2.6).fract();
                let fall = far * mix(t, t * t, 0.7);
                to.dot(put(((k * 7) % 5) as f32 * 0.55 - 1.1, -fall), 1.18, 1.0);
            }
        }
    }
}

impl Piece for Glass {
    fn size(&self) -> (f32, f32) {
        (self.wide, HIGH)
    }
    fn hear(&mut self, sound: &Sound) {
        let part = (sound.rate * HOP).max(1.0) as usize;
        for (l, r) in sound.left.iter().zip(sound.right) {
            self.sum = (self.sum.0 + (l * l + r * r) * 0.5, self.sum.1 + 1);
            if self.sum.1 >= part {
                let power = self.sum.0 / self.sum.1 as f32;
                self.sum = (0.0, 0);
                self.hop(power);
            }
        }
        if !sound.left.is_empty() {
            self.since = 0.0;
        }
    }
    fn step(&mut self, seconds: f32) -> bool {
        self.since += seconds;
        let goal = self.rest();
        // Falls just as the sound does, and goes back as if sucked up
        let mut moving = self.left.go(goal, if goal < self.left.at { 0.012 } else { 0.07 }, 0.0005, seconds);
        moving |= self.turn.go(0.0, 0.09, 0.001, seconds);
        let runs = self.left.at > 0.0 && self.left.at < 1.0 && self.since < 0.25 && !self.done;
        if runs {
            self.clock = (self.clock + seconds).rem_euclid(50.0);
        }
        moving || runs
    }
    fn draw(&self, to: &mut Sheet) {
        to.plate(plot(self.wide, HIGH), INK, |to| to.placed(at(0.0, 0.0), 1.0, at(0.0, 0.0), |to| self.paint(to)));
        if let Some(long) = self.long.map(digits) {
            let (x, y) = (self.wide * 0.5 + BULGE + 24.0, HIGH * 0.5 + 9.0);
            to.text(&long, at(x, y), VALUE, INK, Side::Left);
            to.text("s", at(x + 4.0 + wide(&long, VALUE), y), UNIT, SOFT, Side::Left);
        }
    }
    fn grabs(&self, _: Point) -> bool {
        true
    }
    fn touch(&mut self, touch: &Touch) {
        if touch.phase == Phase::Down {
            self.reset();
            self.turn = Spring::new(1.0);
        }
    }
    fn reset(&mut self) {
        (self.top, self.low, self.time, self.five, self.long, self.done) = (-120.0, -120.0, 0.0, None, None, true);
        self.now = 0.0;
    }
    fn says(&self) -> String {
        self.long.map_or(String::new(), |long| format!("Reverb {} s", digits(long)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::play;
    use std::f32::consts::TAU;

    /// A sound that plays for 0.5 seconds, then goes down 60 dB in `long` seconds
    fn dying(long: f32) -> impl Fn(f32) -> [f32; 2] {
        move |time| [(TAU * (1000.0 * time).fract()).sin() * 0.5 * 10.0_f32.powf(-3.0 * (time - 0.5).max(0.0) / long); 2]
    }

    /// Tells how long it takes to go down 60 dB
    #[test]
    fn it_measures_the_length_of_the_reverb() {
        for long in [0.4, 1.0, 2.0] {
            let mut glass = Glass::new(LARGE);
            play(&mut glass, 0.5 + 0.5 * long, dying(long));
            assert!((glass.left.at - 0.5).abs() < 0.08, "{long}: {}", glass.left.at);
            let guess = glass.long.unwrap();
            assert!((guess - long).abs() < 0.05, "partway, {long}: {guess}");
            let mut glass = Glass::new(LARGE);
            play(&mut glass, 0.7 + 1.2 * long, dying(long));
            assert!((glass.long.unwrap() - long).abs() < 0.05, "{long}: {:?}", glass.long);
            assert_eq!(glass.left.at, 0.0);
            assert!(!glass.step(0.02));
        }
    }

    /// If the next sound comes partway, the sand goes back up
    #[test]
    fn a_new_sound_fills_it_again() {
        let mut glass = Glass::new(LARGE);
        play(&mut glass, 1.0, dying(1.0));
        assert!(glass.left.at < 0.6);
        play(&mut glass, 0.5, |time| [(TAU * 1000.0 * time).sin() * 0.4; 2]);
        assert!(glass.left.at > 0.97, "{}", glass.left.at);
    }

    /// The number of grains does not change. There are as many above as below
    #[test]
    fn no_grain_is_lost() {
        let glass = Glass::new(LARGE);
        assert_eq!(glass.above.len(), glass.below.len());
        assert!(glass.above.len() > 500, "{}", glass.above.len());
        assert!(glass.above.iter().all(|p| p.x.abs() < inside(p.y)));
        assert!(glass.below.iter().all(|p| p.x.abs() < inside(TALL - p.y)));
    }
}
