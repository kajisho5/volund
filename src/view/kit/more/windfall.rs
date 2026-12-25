//! A falling apple. The floor is the threshold. It jumps by as much as the compressor turned down, falls, bounces and stops. The trail stays like a strobe photograph

use crate::view::gauge::{Gauge, Reads};
use crate::view::kit::show::{HIGH, plot};
use crate::view::kit::{Entry, LARGE, digits};
use crate::view::line::{Point, at};
use crate::view::motion::Spring;
use crate::view::piece::{Phase, Piece, Sound, Touch};
use crate::view::plate::Plate;
use crate::view::sheet::{HINT, INK, MARKS, SOFT, Sheet, Side};

pub const GAUGE: Gauge = Gauge {
    name: "windfall", reads: Reads::Drop, area: (16.0, 366.0), make: |scale| Box::new(Apple::new(scale.wide, scale.max, false)),
};
pub const ENTRY: Entry = Entry {
    name: ["Windfall", "落ちるリンゴ"],
    say: ["The floor is the threshold. Each time the level is turned down, the apple is thrown that high, then falls and bounces. Hold to freeze", "床がしきい値。音を下げた分だけ跳ね上がり、落ちて弾む。押している間は止まる"],
    make: || Box::new(Apple::new(LARGE, 18.0, true)),
};

const TICK: f32 = 1.0 / 120.0;
const PAST: usize = 420; // how much of the trail to keep. 3.5 seconds
const STROBE: usize = 12; // time between the shots of the strobe photograph. A tenth of a second
const BOUNCE: f32 = 0.5; // share of the speed that is left after bouncing off the floor
const FLOOR: f32 = HIGH - 30.0;
const ROOF: f32 = 26.0;

struct Apple {
    wide: f32,
    max: f32,
    /// On the list, made from the sound that arrives: threshold −20 dB, 4:1. In a product, the amount turned down arrives as it is
    sample: bool,
    cut: f32, // by how much it is turned down now (dB)
    tall: f32, // height above the floor (dB)
    speed: f32,
    aim: f32, // how high it gets with the speed it has now
    past: Vec<f32>, // the trail of heights
    place: usize,
    rest: f32,
    most: f32, // the most it was turned down
    mark: Spring,
    since: f32,
    held: bool,
}

impl Apple {
    fn new(wide: f32, max: f32, sample: bool) -> Self {
        Apple {
            wide, max: max.max(1.0), sample, cut: 0.0, tall: 0.0, speed: 0.0, aim: 0.0, past: vec![0.0; PAST], place: 0, rest: 0.0, most: 0.0, mark: Spring::new(0.0),
            since: 9.0, held: false,
        }
    }
    /// Gravity (dB/second²). Going up to half the scale and falling again takes 1.1 seconds
    fn pull(&self) -> f32 {
        self.max * 0.5 * 8.0 / (1.1 * 1.1)
    }
    fn tick(&mut self) {
        let pull = self.pull();
        // If it is turned down by more than the height it gets to with the speed it has, throw it again so that it gets there
        if self.cut > self.aim + 0.02 {
            self.speed = (2.0 * pull * (self.cut - self.tall)).sqrt();
            self.aim = self.cut;
        }
        if self.tall > 0.0 || self.speed > 0.0 {
            self.tall += self.speed * TICK - 0.5 * pull * TICK * TICK;
            self.speed -= pull * TICK;
            if self.tall <= 0.0 {
                // It reached the floor. If the level is still turned down, it goes up to that height again. Once it only hops a little, it stops
                self.aim = self.cut.max(self.aim * BOUNCE * BOUNCE);
                if self.aim < self.max * 0.004 {
                    self.aim = 0.0;
                }
                (self.tall, self.speed) = (0.0, (2.0 * pull * self.aim).sqrt());
            }
        }
        self.place = (self.place + 1) % PAST;
        self.past[self.place] = self.tall;
        self.most = self.most.max(self.cut);
    }
    fn y(&self, tall: f32) -> f32 {
        FLOOR - (FLOOR - ROOF) * (tall / self.max).min(1.0)
    }
    /// Where the apple is now, across. It moves from left to right, and the trail flows to the left
    fn right(&self) -> f32 {
        self.wide - 74.0
    }
    fn paint(&self, to: &mut Plate) {
        let r = 7.5;
        let step = (self.right() - 16.0) / PAST as f32;
        let place = |ago: usize| at(self.right() - step * (ago as f32 + self.rest / TICK), self.y(self.past[(self.place + PAST - ago) % PAST]) - r);
        to.line(at(16.0, FLOOR + 0.6), at(self.right() + 22.0, FLOOR + 0.6), 1.2, 1.0);
        let flies = |ago: usize| self.past[(self.place + PAST - ago) % PAST] > 0.0;
        to.run((0..PAST).step_by(3).map(|ago| {
            let left = 1.0 - ago as f32 / PAST as f32;
            (place(ago), 1.2, if flies(ago) { 0.5 * left } else { 0.0 })
        }));
        // The strobe photograph. The times of the shots do not move, so the balls flow along with the trail
        for ago in (self.place % STROBE..PAST).step_by(STROBE) {
            let left = 1.0 - ago as f32 / PAST as f32;
            if flies(ago) {
                to.dot(place(ago), (r - 2.0) * left.powf(0.7), 1.0);
            }
        }
        let now = at(self.right(), self.y(self.tall) - r);
        // The fruit, and the stalk
        to.dot(at(now.x - 2.3, now.y), r, 1.0);
        to.dot(at(now.x + 2.3, now.y), r, 1.0);
        to.run([(at(now.x, now.y - r + 1.0), 1.8, 1.0), (at(now.x + 1.0, now.y - r - 3.5), 1.8, 1.0), (at(now.x + 3.5, now.y - r - 6.5), 1.8, 1.0)]);
    }
}

impl Piece for Apple {
    fn size(&self) -> (f32, f32) {
        (self.wide, HIGH)
    }
    fn hear(&mut self, sound: &Sound) {
        let most = |of: &[f32]| of.iter().copied().filter(|v| v.is_finite()).reduce(|a, b| if b.abs() > a.abs() { b } else { a });
        let Some(now) = most(sound.left) else {
            return;
        };
        self.since = 0.0;
        self.cut = if self.sample {
            let peak = now.abs().max(most(sound.right).unwrap_or(0.0).abs());
            (20.0 * peak.max(1.0e-6).log10() + 20.0).max(0.0) * 0.75
        } else {
            now.max(0.0)
        };
    }
    fn step(&mut self, seconds: f32) -> bool {
        self.since += seconds;
        if self.since > 0.25 {
            self.cut = 0.0;
        }
        if self.held {
            return false;
        }
        self.rest = (self.rest + seconds).min(4.0);
        while self.rest >= TICK {
            self.rest -= TICK;
            self.tick();
        }
        let moving = self.mark.go(self.most, 0.03, 0.01, seconds);
        moving || self.cut > 0.0 || self.past.iter().any(|&tall| tall > 0.0)
    }
    fn draw(&self, to: &mut Sheet) {
        let x = self.wide - 16.0;
        for part in [0.25, 0.5, 0.75, 1.0] {
            let y = self.y(self.max * part);
            to.line(at(16.0, y), at(self.right() + 22.0, y), 1.2, HINT);
            if (self.max * part - self.mark.at).abs() > self.max * 0.07 {
                to.text(&format!("−{}", digits(self.max * part).trim_end_matches('0').trim_end_matches('.')), at(x, y + 4.0), MARKS, SOFT, Side::Right);
            }
        }
        if self.mark.at > 0.05 {
            let y = self.y(self.mark.at);
            to.line(at(self.right() + 12.0, y), at(self.right() + 26.0, y), 3.0, INK);
            to.text(&format!("−{:.1}", self.mark.at), at(x, y + 4.0), MARKS, INK, Side::Right);
        }
        if self.mark.at < 0.05 || self.mark.at > self.max * 0.08 {
            to.text("dB", at(x, FLOOR + 5.0), MARKS, SOFT, Side::Right);
        }
        to.plate(plot(self.wide, HIGH), INK, |to| to.placed(at(0.0, 0.0), 1.0, at(0.0, 0.0), |to| self.paint(to)));
    }
    fn grabs(&self, _: Point) -> bool {
        true
    }
    fn touch(&mut self, touch: &Touch) {
        match touch.phase {
            Phase::Down if touch.taps == 2 => self.reset(),
            Phase::Down => self.held = true,
            Phase::Up | Phase::Leave => self.held = false,
            _ => {}
        }
    }
    fn reset(&mut self) {
        (self.most, self.held, self.cut) = (0.0, false, 0.0);
    }
    fn says(&self) -> String {
        format!("Most reduction {:.1} dB", self.most)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::play;
    use std::f32::consts::TAU;

    /// With −8 dBFS into a threshold of −20 dB and 4:1, it jumps 9.0 dB high
    #[test]
    fn it_is_thrown_as_high_as_the_cut() {
        let mut apple = Apple::new(LARGE, 18.0, true);
        play(&mut apple, 2.0, |time| [(TAU * (500.0 * time).fract()).sin() * 10.0_f32.powf(-8.0 / 20.0); 2]);
        let most = apple.past.iter().fold(0.0, |a: f32, &b| a.max(b));
        assert!((most - 9.0).abs() < 0.1, "{most}");
        assert_eq!(apple.says(), "Most reduction 9.0 dB");
    }

    /// A value that comes from a product is used as it is. It bounces on the floor, dropping to half the speed
    #[test]
    fn it_falls_and_bounces_to_rest() {
        let mut apple = Apple::new(LARGE, 24.0, false);
        let give = |apple: &mut Apple, cut: f32, seconds: f32| {
            for _ in 0..(seconds * 60.0) as usize {
                apple.hear(&Sound { left: &[cut; 25], right: &[cut; 25], rate: 1500.0 });
                apple.step(1.0 / 60.0);
            }
        };
        give(&mut apple, 12.0, 0.05);
        give(&mut apple, 0.0, 2.5);
        let mut peaks = Vec::new();
        for i in 1..PAST - 1 {
            let read = |k: usize| apple.past[(apple.place + 1 + k) % PAST];
            if read(i) > read(i - 1) && read(i) >= read(i + 1) {
                peaks.push(read(i));
            }
        }
        assert!((peaks[0] - 12.0).abs() < 0.1, "{peaks:?}");
        assert!((peaks[1] - 3.0).abs() < 0.3, "{peaks:?}"); // at half the speed, a quarter of the height
        give(&mut apple, 0.0, 6.0);
        assert_eq!((apple.tall, apple.speed), (0.0, 0.0));
        assert!(!apple.step(0.02));
    }

    /// A sound below the threshold does not move it
    #[test]
    fn quiet_sound_leaves_it_on_the_floor() {
        let mut apple = Apple::new(LARGE, 18.0, true);
        play(&mut apple, 1.0, |time| [(TAU * 500.0 * time).sin() * 0.05; 2]);
        assert!(apple.past.iter().all(|&tall| tall == 0.0));
    }
}
