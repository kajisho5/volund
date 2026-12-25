//! Glowbugs. 60 lights that blink each on their own begin to blink in step with the hits. Where they lit up, a bead of light stays behind them as they fly

use crate::view::gauge::Gauge;
use crate::view::kit::nature::Dice;
use crate::view::kit::show::{HIGH, gauge, plot};
use crate::view::kit::{Entry, LARGE};
use crate::view::line::{Point, at};
use crate::view::piece::{Phase, Piece, Sound, Touch};
use crate::view::plate::{Knot, Plate};
use crate::view::sheet::{INK, Sheet};
use std::f32::consts::TAU;

pub const GAUGE: Gauge = gauge("glowbugs", |scale| Box::new(Bugs::new(scale.wide)));
pub const ENTRY: Entry = Entry {
    name: ["Glowbugs", "ホタル"],
    say: ["Sixty lights, each on its own time, that fall in step with the hits. The steadier the beat, the sooner. Tap to light the ones nearby", "60 の光が、打点にそろっていく。規則正しい音ほど早い。押すと、近くがいっせいに光る"],
    make: || Box::new(Bugs::new(LARGE)),
};

const MANY: usize = 60;
const TICK: f32 = 1.0 / 60.0;
const PAST: usize = 200; // how much of the trail of light to keep. 3.3 seconds
const LANES: usize = 15;
const SPEED: f32 = 38.0; // pixels flown in one second
const TAIL: f32 = SPEED * PAST as f32 * TICK; // length of the trail

struct Bug {
    pace: f32,                   // how fast it blinks at its own pace (times per second)
    turn: f32,                   // where in its cycle it is (0 to 1). It lights up at 0
}

struct Bugs {
    wide: f32,
    bugs: Vec<Bug>,
    past: Vec<[u8; MANY]>, // recent brightness
    place: usize,
    rest: f32,
    clock: f32,
    // The hits
    rate: f32,
    sum: (f32, usize),
    level: [f32; 2], // the level now, and the level until a moment ago (dB)
    wait: f32,       // seconds since the last hit
    hits: usize,
    gaps: [f32; 6], // time between hits. The newest comes first
    beat: (f32, f32), // what they all fall in step with: where in the cycle, and how many times per second
    steady: f32,      // how regular the hits are (0 to 1)
    lit: f32,         // 1 while there is sound
    loud: f32,        // level (0 to 1). Moves slowly
}

/// Brightness at `turn` in one cycle. Lights up at once, and fades slowly
fn glow(turn: f32, pace: f32) -> f32 {
    let t = turn / pace.max(0.1);
    (t / 0.045).min(1.0) * (-(t - 0.045).max(0.0) / 0.11).exp()
}

impl Bugs {
    fn new(wide: f32) -> Self {
        let mut dice = Dice(0x51f1_5e5d);
        let bugs = (0..MANY).map(|_| Bug { pace: dice.within(0.6, 1.1), turn: dice.roll() }).collect();
        Bugs {
            wide, bugs, past: vec![[0; MANY]; PAST], place: 0, rest: 0.0, clock: 0.0, rate: 0.0, sum: (0.0, 0), level: [-90.0; 2], wait: 9.0, hits: 0,
            gaps: [0.0; 6], beat: (0.0, 1.0), steady: 0.0, lit: 0.0, loud: 0.0,
        }
    }
    /// Where the front of it is, across. 4 on each of 15 lanes, all flying right at the same speed. Each lane starts a little later than the last,
    /// so when they light up together, the lights form one connected wave
    fn head(&self, i: usize) -> f32 {
        let lane = (i % LANES) as f32;
        let whole = self.wide + TAIL + 24.0; // goes back to the left only after it has left on the right and its whole trail is hidden
        let start = (i / LANES) as f32 / (MANY / LANES) as f32 * whole + 24.0 * (lane * 0.62).sin() + 60.0;
        (start + self.clock * SPEED).rem_euclid(whole)
    }
    /// A lane. It never crosses the next one
    fn lane(&self, i: usize, x: f32) -> Point {
        let y = 15.0 + (HIGH - 30.0) * ((i % LANES) as f32 + 0.5) / LANES as f32;
        let edge = ((y - 18.0) * (HIGH - 18.0 - y) / 5600.0).clamp(0.0, 1.0); // straight at the top and bottom edges
        at(x, y + edge * (13.0 * (x / 78.0 + y / 70.0).sin() + 6.0 * (x / 37.0 - y / 52.0).sin()))
    }
    /// A hit has come
    fn hit(&mut self) {
        self.hits += 1;
        self.gaps.rotate_right(1);
        self.gaps[0] = std::mem::replace(&mut self.wait, 0.0);
        // How much the 4 newest gaps are alike. A missed hit, or an extra one on the offbeat, counts as double or half
        let gap = self.gaps[0];
        let off = self.gaps[1..5].iter().map(|&g| {
            let times = (g.max(gap) / g.min(gap).max(0.01)).round();
            (g.max(gap) / (times * g.min(gap).max(0.01)) - 1.0).abs()
        }).sum::<f32>() / 4.0;
        let good = if gap < 2.0 && self.gaps[4] > 0.0 { (1.0 - off * 6.0).clamp(0.0, 1.0) } else { 0.0 };
        self.steady += (good - self.steady) * 0.4;
        if good > 0.3 {
            // The time between blinks is a multiple of the time between hits: the shortest one above 0.45 seconds
            let times = (0.45 / gap).ceil().max(1.0);
            let pace = 1.0 / (gap * times);
            self.beat.1 += (pace - self.beat.1) * if (pace / self.beat.1 - 1.0).abs() > 0.08 { 1.0 } else { 0.3 };
            // Pull it toward the nearest hit
            let near = (self.beat.0 * times).round() / times;
            self.beat.0 += (near - self.beat.0) * 0.5;
        }
    }
    fn tick(&mut self) {
        self.wait += TICK;
        if self.wait > 2.0 {
            self.steady *= 0.97;
        }
        let sounds = self.level[0] > -60.0;
        self.lit += (f32::from(sounds) - self.lit) * if sounds { 0.12 } else { 0.03 };
        if self.lit < 0.004 {
            self.lit = 0.0;
        }
        self.loud += (((self.level[0] + 60.0) / 48.0).clamp(0.0, 1.0) - self.loud) * 0.02;
        self.clock = (self.clock + TICK * self.lit).rem_euclid((self.wide + TAIL + 24.0) / SPEED);
        self.beat.0 = (self.beat.0 + self.beat.1 * TICK).fract();
        let (beat, steady) = (self.beat, self.steady);
        self.place = (self.place + 1) % PAST;
        for (i, bug) in self.bugs.iter_mut().enumerate() {
            // The formula for falling in step: each turns at its own speed, and is pulled by the sin of its distance to the hit
            let off = (beat.0 - bug.turn) * TAU;
            let pace = bug.pace + (beat.1 - bug.pace) * steady;
            bug.turn = (bug.turn + (pace + 0.28 * steady * off.sin()) * TICK).rem_euclid(1.0);
            self.past[self.place][i] = (glow(bug.turn, pace) * self.lit * 255.0) as u8;
        }
    }
    fn paint(&self, to: &mut Plate) {
        let most = 3.0 + 2.8 * self.loud;
        for i in 0..MANY {
            let head = self.head(i);
            to.dot(self.lane(i, head), 1.3, 0.6);
            if self.lit == 0.0 {
                continue;
            }
            let light = |k: usize| f32::from(self.past[(self.place + PAST - 3 * k) % PAST][i]) / 255.0;
            let knot = |k: usize| -> Knot {
                let left = 1.0 - k as f32 / (PAST / 3) as f32;
                let p = self.lane(i, head - 3.0 * k as f32 * TICK * SPEED * self.lit);
                (p, 0.7 + 2.0 * most * light(k) * left.sqrt(), ((0.34 * left + 3.0 * light(k)) * self.lit).min(1.0))
            };
            to.run((0..PAST / 3).map(knot));
            // They light up so fast that a line alone would be cut off on one side. Lay a disc over the brightest place
            for k in (0..PAST / 3 - 1).filter(|&k| light(k) > 0.05 && light(k) > light(k + 1) && (k == 0 || light(k) >= light(k - 1))) {
                let (p, thick, shade) = knot(k);
                to.dot(p, thick * 0.5, shade);
            }
        }
    }
}

impl Piece for Bugs {
    fn size(&self) -> (f32, f32) {
        (self.wide, HIGH)
    }
    fn hear(&mut self, sound: &Sound) {
        self.rate = sound.rate;
        let part = (sound.rate * 0.005).max(1.0) as usize;
        for (l, r) in sound.left.iter().zip(sound.right) {
            self.sum = (self.sum.0 + l * l + r * r, self.sum.1 + 1);
            if self.sum.1 >= part {
                // A hit is where the level, taken every 5 milliseconds, rises 7 dB above what it was until a moment ago
                let now = 10.0 * (self.sum.0 * 0.5 / self.sum.1 as f32).max(1.0e-9).log10();
                self.sum = (0.0, 0);
                self.level[1] += (self.level[0] - self.level[1]) * if self.level[0] > self.level[1] { 0.25 } else { 0.06 };
                self.level[0] = now.max(self.level[0] - 1.2);
                if now > self.level[1] + 7.0 && now > -50.0 && self.wait > 0.09 {
                    self.level[1] = now;
                    self.hit();
                }
            }
        }
        if sound.left.is_empty() {
            self.level[0] -= 1.0;
        }
    }
    fn step(&mut self, seconds: f32) -> bool {
        if self.wait > 4.0 && self.rate == 0.0 {
            return false;
        }
        self.rest = (self.rest + seconds).min(0.5);
        while self.rest >= TICK {
            self.rest -= TICK;
            self.level[0] = (self.level[0] - 0.4).max(-90.0); // goes darker even if no more sound arrives
            self.tick();
        }
        self.lit > 0.0 || self.level[0] > -60.0
    }
    fn draw(&self, to: &mut Sheet) {
        to.plate(plot(self.wide, HIGH), INK, |to| to.placed(at(0.0, 0.0), 1.0, at(0.0, 0.0), |to| self.paint(to)));
    }
    fn grabs(&self, _: Point) -> bool {
        true
    }
    fn touch(&mut self, touch: &Touch) {
        match touch.phase {
            Phase::Down if touch.taps == 2 => self.reset(),
            Phase::Down => {
                for i in 0..MANY {
                    let p = self.lane(i, self.head(i));
                    if (p.x - touch.at.x).hypot(p.y - touch.at.y) < 80.0 {
                        self.bugs[i].turn = 0.0;
                    }
                }
            }
            _ => {}
        }
    }
    fn reset(&mut self) {
        *self = Bugs::new(self.wide);
    }
    fn says(&self) -> String {
        if self.lit > 0.0 && self.steady > 0.5 { format!("{:.1} hits a second", 1.0 / self.gaps[0].max(0.05)) } else { String::new() }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::play;

    /// Short clicks, 4 in a second
    fn clicks(time: f32) -> [f32; 2] {
        let t = time % 0.25;
        [(TAU * 800.0 * t).sin() * (-t * 60.0).exp() * 0.5; 2]
    }

    /// It counts as many hits as came
    #[test]
    fn it_counts_every_hit_once() {
        let mut bugs = Bugs::new(LARGE);
        play(&mut bugs, 1.0, clicks);
        assert_eq!(bugs.hits, 4);
        play(&mut bugs, 5.0, clicks);
        assert_eq!(bugs.hits, 24);
        assert_eq!(bugs.says(), "4.0 hits a second");
    }

    /// Scattered at first. Within 20 seconds, nine in ten light up at the same time
    #[test]
    fn they_fall_in_step() {
        let mut bugs = Bugs::new(LARGE);
        let together = |bugs: &Bugs| {
            bugs.bugs.iter().filter(|bug| {
                let off = (bug.turn - bugs.beat.0).rem_euclid(1.0);
                off.min(1.0 - off) < 0.05
            }).count()
        };
        assert!(together(&bugs) < 15);
        play(&mut bugs, 20.0, clicks);
        assert!(together(&bugs) >= 54, "{}", together(&bugs));
        // They blink once for every 2 hits, right on the hit
        let near = (bugs.beat.0 * 2.0 - ((bugs.wait / 0.25).fract())).rem_euclid(1.0);
        assert!(near.min(1.0 - near) < 0.15, "{near}");
    }

    /// When the sound stops, they go dark and stop
    #[test]
    fn they_go_dark_without_sound() {
        let mut bugs = Bugs::new(LARGE);
        play(&mut bugs, 3.0, clicks);
        assert!(bugs.lit > 0.5);
        play(&mut bugs, 9.0, |_| [0.0; 2]);
        assert_eq!(bugs.lit, 0.0);
        assert!(!bugs.step(0.02));
    }
}
