//! Layers of sound. What played piles up on top, and older layers shrink thinner. How thick the black is shows the share of low notes

use crate::dsp::{Filter, Loudness, Part};
use crate::effect::Setup;
use crate::view::gauge::Gauge;
use crate::view::kit::show::{HIGH, gauge, plot};
use crate::view::kit::{Entry, LARGE};
use crate::view::line::{Point, at};
use crate::view::motion::{mix, span};
use crate::view::piece::{Phase, Piece, Sound, Touch};
use crate::view::plate::Plate;
use crate::view::sheet::{INK, NAME, Sheet, Side};

pub const GAUGE: Gauge = gauge("sediment", |scale| Box::new(Ground::new(scale.wide)));
pub const ENTRY: Entry = Entry {
    name: ["Sediment", "音の地層"],
    say: ["The whole song so far, laid down a second at a time. Thick is loud, black is bass, and the past is pressed thin. Hold a layer to read it", "曲の初めからの大きさが、1 秒ずつ積もる。厚いほど大きく、黒いほど低い音。押すと、その層の時刻と大きさ"],
    make: || Box::new(Ground::new(LARGE)),
};

const QUIET: f32 = -50.0; // sound quieter than this does not pile up
const HALF: f32 = 12.0; // how it shrinks. After this many seconds, what piled up is 0.35 times as thick
const KEEP: usize = 12; // how many layers of the same length to keep. Past that, the 2 oldest are merged into one
const CUTS: usize = 64; // parts across

/// One layer
#[derive(Clone, Copy, Debug)]
struct Layer {
    from: f32, // seconds from the beginning
    long: f32, // how many seconds it covers
    power: f32, // mean power after K-weighting
    low: f32,  // share of low notes
    /// The white gap between two that were just merged. The share of black below it, and the share of white. It soon closes
    seam: (f32, f32),
}

impl Layer {
    fn lufs(&self) -> f32 {
        10.0 * self.power.max(1.0e-12).log10() - 0.691
    }
    /// The share of black. Even with high notes alone, a line stays to show that it is a layer
    fn black(&self) -> f32 {
        mix(0.14, 0.86, self.low)
    }
    fn and(&self, next: &Layer) -> Layer {
        let long = self.long + next.long;
        let (a, b) = (self.long / long, next.long / long);
        let low = (self.low * self.power * a + next.low * next.power * b) / (self.power * a + next.power * b).max(1.0e-12);
        Layer { from: self.from, long, power: self.power * a + next.power * b, low, seam: (self.black() * a, (1.0 - self.black()) * a) }
    }
}

struct Ground {
    wide: f32,
    rate: f32,
    measure: Loudness,
    bass: Filter,
    power: [f32; 2], // below 250 Hz, and everything
    layers: Vec<Layer>, // oldest first. The last one is still piling up
    time: f32,          // seconds in which sound played
    since: f32,
    finger: Option<Point>,
}

/// How thick all that piled up since `age` seconds ago is after shrinking (one second is 1 thick)
fn deep(age: f32) -> f32 {
    2.0 * HALF * (1.0 - (1.0 + age / HALF).powf(-0.5))
}

impl Ground {
    fn new(wide: f32) -> Self {
        Ground {
            wide, rate: 0.0, measure: Loudness::default(), bass: Filter::default(), power: [0.0; 2], layers: Vec::new(), time: 0.0, since: 9.0, finger: None,
        }
    }
    /// Thickness of a layer (pixels)
    fn thick(&self, layer: &Layer) -> f32 {
        let whole = deep(self.time - layer.from) - deep((self.time - layer.from - layer.long).max(0.0));
        // The height of the pile is the average of the level so far (the more recent, the more it counts). In the first second or two, it rises from the floor
        whole * span(layer.lufs(), QUIET, -6.0) * (HIGH - 40.0) / (deep(self.time) + 1.2)
    }
    /// How the thickness differs from place to place, across. Layers from about the same time wave in the same way
    fn swell(layer: &Layer, x: f32) -> f32 {
        let t = layer.from + layer.long * 0.5;
        1.0 + 0.2 * (x / 71.0 + t * 0.31).sin() + 0.13 * (x / 33.0 - t * 0.47).sin()
    }
    fn x(&self, j: usize) -> f32 {
        16.0 + (self.wide - 32.0) * j as f32 / CUTS as f32
    }
    fn paint(&self, to: &mut Plate) {
        let floor = HIGH - 12.0;
        let mut foot = [floor; CUTS + 1];
        let mut rings: Vec<Vec<Point>> = Vec::with_capacity(self.layers.len() + 1);
        let mut band = |under: &[f32; CUTS + 1], over: &[f32; CUTS + 1]| {
            rings.push((0..=CUTS).map(|j| at(self.x(j), over[j])).chain((0..=CUTS).rev().map(|j| at(self.x(j), under[j]))).collect());
        };
        for layer in &self.layers {
            let thick = self.thick(layer);
            if thick <= 0.0 {
                continue;
            }
            let tall: [f32; CUTS + 1] = std::array::from_fn(|j| thick * Self::swell(layer, self.x(j)));
            let up = |part: f32| -> [f32; CUTS + 1] { std::array::from_fn(|j| foot[j] - tall[j] * part) };
            let (first, gap) = layer.seam;
            if gap > 0.0 {
                band(&foot, &up(first));
                band(&up(first + gap), &up(gap + layer.black()));
            } else {
                band(&foot, &up(layer.black()));
            }
            foot = up(1.0);
        }
        to.pour(0.0, rings.iter().map(|ring| (&ring[..], 1.0)));
        to.line(at(16.0, floor + 0.6), at(self.wide - 16.0, floor + 0.6), 1.2, 0.5);
        to.run((0..=CUTS).map(|j| (at(self.x(j), foot[j]), 1.2, if foot[j] < floor - 0.5 { 1.0 } else { 0.0 })));
        if let Some((_, p)) = self.pointed() {
            // To be seen on black and on white alike, cut out a disc first, then put the dot
            to.face(&(0..32).map(|i| {
                let (s, c) = (i as f32 / 32.0 * std::f32::consts::TAU).sin_cos();
                at(p.x + 10.0 * c, p.y + 10.0 * s)
            }).collect::<Vec<_>>(), 0.0);
            to.dot(p, 6.5, 1.0);
        }
    }
    /// The layer under the finger, and where it is
    fn pointed(&self) -> Option<(&Layer, Point)> {
        let finger = self.finger?;
        let x = finger.x.clamp(20.0, self.wide - 20.0);
        let mut y = HIGH - 12.0;
        let mut found = None;
        for layer in &self.layers {
            let tall = self.thick(layer) * Self::swell(layer, x);
            if tall > 0.0 {
                found = Some((layer, at(x, y - tall * 0.5)));
                if y - tall <= finger.y {
                    break;
                }
            }
            y -= tall;
        }
        found
    }
    /// After a new layer has started, merges the ones that are too many
    fn press(&mut self) {
        let mut end = self.layers.len() - 1; // the layer still in progress is not merged yet
        while end > 0 {
            let long = self.layers[end - 1].long;
            let start = self.layers[..end].partition_point(|layer| layer.long > long * 1.5);
            if end - start > KEEP {
                let pair = self.layers[start].and(&self.layers[start + 1]);
                self.layers.splice(start..start + 2, [pair]);
            }
            end = start;
        }
    }
}

impl Piece for Ground {
    fn size(&self) -> (f32, f32) {
        (self.wide, HIGH)
    }
    fn hear(&mut self, sound: &Sound) {
        if self.rate != sound.rate {
            self.rate = sound.rate;
            let setup = Setup::new(f64::from(sound.rate), 2, false);
            self.measure.prepare(&setup);
            self.bass.prepare(&setup);
            self.bass.low_pass(250.0, std::f32::consts::FRAC_1_SQRT_2);
        }
        for (&l, &r) in sound.left.iter().zip(sound.right) {
            self.measure.next([l, r]);
            for (c, x) in [l, r].into_iter().enumerate() {
                let low = self.bass.next(c, x);
                self.power[0] += low * low;
                self.power[1] += x * x;
            }
        }
        if !sound.left.is_empty() {
            self.since = 0.0;
        }
    }
    fn step(&mut self, seconds: f32) -> bool {
        self.since += seconds;
        self.power = self.power.map(|power| power * (-seconds / 0.2).exp());
        let now = self.measure.momentary();
        let mut moving = false;
        for layer in &mut self.layers {
            if layer.seam.1 > 0.0 {
                layer.seam.1 *= (-seconds / 0.35).exp();
                if layer.seam.1 < 0.004 {
                    layer.seam.1 = 0.0;
                }
                moving = true;
            }
        }
        if self.since > 0.25 || now < QUIET || seconds <= 0.0 {
            return moving;
        }
        let seconds = seconds.min(0.25);
        if self.layers.last().is_none_or(|layer| layer.long >= 1.0) {
            self.layers.push(Layer { from: self.time, long: 0.0, power: 0.0, low: 0.0, seam: (0.0, 0.0) });
            self.press();
        }
        let share = if self.power[1] > 0.0 { (self.power[0] / self.power[1]).min(1.0) } else { 0.0 };
        self.time += seconds;
        if let Some(layer) = self.layers.last_mut() {
            let power = 10.0_f32.powf((now + 0.691) / 10.0);
            layer.long += seconds;
            let part = seconds / layer.long;
            layer.power += (power - layer.power) * part;
            layer.low += (share - layer.low) * part;
        }
        true
    }
    fn draw(&self, to: &mut Sheet) {
        to.plate(plot(self.wide, HIGH), INK, |to| to.placed(at(0.0, 0.0), 1.0, at(0.0, 0.0), |to| self.paint(to)));
        if let Some((layer, _)) = self.pointed() {
            let when = layer.from as u32;
            to.text(&format!("{}:{:02}", when / 60, when % 60), at(16.0, 24.0), NAME, INK, Side::Left);
            to.text(&format!("{:.1} LUFS", layer.lufs()).replace('-', "−"), at(self.wide - 16.0, 24.0), NAME, INK, Side::Right);
        }
    }
    fn grabs(&self, _: Point) -> bool {
        true
    }
    fn touch(&mut self, touch: &Touch) {
        match touch.phase {
            Phase::Down if touch.taps == 2 => self.reset(),
            Phase::Down => self.finger = Some(touch.at),
            Phase::Move => self.finger = self.finger.map(|_| touch.at),
            Phase::Up | Phase::Leave => self.finger = None,
            Phase::Wheel | Phase::Over => {}
        }
    }
    fn reset(&mut self) {
        (self.layers, self.time, self.power, self.finger) = (Vec::new(), 0.0, [0.0; 2], None);
        self.measure.reset();
    }
    fn says(&self) -> String {
        if self.layers.is_empty() { String::new() } else { format!("{}:{:02} so far", self.time as u32 / 60, self.time as u32 % 60) }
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

    /// A song of 5 minutes, loud only in the first minute. The number remembered does not grow too large, and only the bottom layer is thick
    #[test]
    fn the_first_minute_stays_at_the_bottom() {
        let mut ground = Ground::new(LARGE);
        play(&mut ground, 300.0, |time| [tone(400.0, time) * if time < 60.0 { 0.5 } else { 0.02 }; 2]);
        assert!(ground.layers.len() < 100, "{}", ground.layers.len());
        let whole: f32 = ground.layers.iter().map(|layer| layer.long).sum();
        assert!((whole - ground.time).abs() < 0.1 && (whole - 299.6).abs() < 0.5, "{whole}");
        for layer in &ground.layers {
            let want = if layer.from + layer.long < 59.0 { -7.0 } else { -35.0 };
            assert!((layer.lufs() - want).abs() < 1.0 || (40.0..80.0).contains(&layer.from), "{layer:?}");
        }
        // Thickness per second: even after shrinking for so long, the bottom is thicker than what is above it
        let per = |i: usize| ground.thick(&ground.layers[i]) / ground.layers[i].long;
        assert!(per(0) > 1.5 * per(4), "{} {}", per(0), per(4));
    }

    /// How thick the black is shows the share of low notes
    #[test]
    fn bass_is_black() {
        let mut ground = Ground::new(LARGE);
        play(&mut ground, 2.5, |time| [tone(60.0, time) * 0.5; 2]);
        play(&mut ground, 2.5, |time| [tone(3000.0, time) * 0.5; 2]);
        assert!(ground.layers[1].low > 0.9, "{:?}", ground.layers);
        assert!(ground.layers[3].low < 0.1, "{:?}", ground.layers);
    }

    /// While there is no sound, nothing piles up and it stops
    #[test]
    fn nothing_falls_in_silence() {
        let mut ground = Ground::new(LARGE);
        play(&mut ground, 2.0, |time| [tone(400.0, time) * 0.5; 2]);
        let time = ground.time;
        play(&mut ground, 5.0, |_| [0.0; 2]);
        assert!(ground.time < time + 0.6);
        assert!(!ground.step(0.02));
    }
}
