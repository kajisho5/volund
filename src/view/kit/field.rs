//! A memory of sound for solids and graphs. Pitch (low to high) and time together give a level

use super::ear::{BANDS, Ear, band_hertz};
use crate::view::motion::{mix, span};
use crate::view::piece::Sound;

/// The scale for pitch. 0 (20 Hz) to 25 (20 kHz)
pub const TOP: f32 = 25.0;
const ROWS: usize = 26;
/// How many to remember. 60 a second, so about 5 seconds
const PAST: usize = 300;
const TICK: f32 = 1.0 / 60.0;
/// How many notes have their level remembered. 4 octaves up from C3 (131 Hz)
pub const NOTES: usize = 48;
/// Points in the waveform that is playing now
pub const WAVE: usize = 256;

/// The level at each pitch at one moment, and the levels of low, middle, high and everything (0 to 1)
#[derive(Clone, Copy)]
struct Slice {
    rows: [f32; ROWS],
    parts: [f32; 4],
    wave: (f32, f32), // the lowest and the highest of the waveform
    notes: [u8; NOTES],
}
const QUIET: Slice = Slice { rows: [0.0; ROWS], parts: [0.0; 4], wave: (0.0, 0.0), notes: [0; NOTES] };

/// Which part of the sound
#[derive(Clone, Copy)]
pub enum Part {
    Low,
    Middle,
    High,
    All,
}

pub struct Field {
    pub ear: Ear,
    /// Level of each band (0 to 1). Rises fast, falls slowly
    pub bands: [f32; BANDS],
    /// How alike left and right are, for each band (−1 to 1). Moves slowly
    pub alike: [f32; BANDS],
    past: Vec<Slice>,
    place: usize,
    rest: f32,
    time: f64,
    since: f32, // seconds since sound last arrived
    wave: (f32, f32),
    /// How many slices still hold sound. At 0, the whole memory is empty
    alive: usize,
}

impl Default for Field {
    fn default() -> Self {
        Field { ear: Ear::default(), bands: [0.0; BANDS], alike: [0.0; BANDS], past: vec![QUIET; PAST], place: 0, rest: 0.0, time: 0.0, since: 9.0, wave: (0.0, 0.0), alive: 0 }
    }
}

impl Field {
    pub fn hear(&mut self, sound: &Sound) {
        self.ear.hear(sound);
        if !sound.left.is_empty() {
            self.since = 0.0;
        }
        for (l, r) in sound.left.iter().zip(sound.right) {
            let v = (l + r) * 0.5;
            self.wave = (self.wave.0.min(v), self.wave.1.max(v));
        }
    }
    /// Moves time on. true if sound remains anywhere in the memory
    pub fn step(&mut self, seconds: f32) -> bool {
        self.ear.listen();
        self.since += seconds;
        // When the host stops, no sound arrives. Treat that as silence, so that it does not freeze on the last sound
        let heard = self.since < 0.25;
        for (i, band) in self.bands.iter_mut().enumerate() {
            // Lifts higher bands more, so that ordinary music looks flat (3 dB per octave)
            let now = if heard { span(self.ear.bands[i] + 3.0 * (band_hertz(i as f32) / 1000.0).log2(), -62.0, -12.0) } else { 0.0 };
            let pace = if now > *band { 0.012 } else { 0.11 };
            *band += (now - *band) * (1.0 - (-seconds / pace).exp());
            if *band < 0.002 {
                *band = 0.0;
            }
            self.alike[i] += (if heard { self.ear.alike[i] } else { 0.0 } - self.alike[i]) * (1.0 - (-seconds / 0.09).exp());
        }
        self.time += f64::from(seconds);
        self.rest = (self.rest + seconds).min(PAST as f32 * TICK);
        while self.rest >= TICK {
            self.rest -= TICK;
            self.place = (self.place + 1) % PAST;
            let now = self.now();
            let heard = now.parts[3] > 0.0 || now.wave.1 - now.wave.0 > 1.0e-4;
            self.alive = if heard { PAST } else { self.alive.saturating_sub(1) };
            self.past[self.place] = now;
        }
        if self.alive == 0 {
            // If nothing remains, it is the same as at the beginning. The clock goes back too, so the next sound starts from the same picture
            (self.time, self.rest, self.alike) = (0.0, 0.0, [0.0; BANDS]);
        }
        self.alive > 0
    }
    fn now(&mut self) -> Slice {
        let at = |x: f32| {
            let (i, t) = (x as usize, x.fract());
            mix(self.bands[i.min(BANDS - 1)], self.bands[(i + 1).min(BANDS - 1)], t)
        };
        let step = (BANDS - 1) as f32 / TOP;
        // Mix in the neighbours to smooth the hills
        let rows = std::array::from_fn(|k| {
            let x = k as f32 * step;
            at(x) * 0.4 + 0.2 * (at((x - 1.0).max(0.0)) + at(x + 1.0)) + 0.1 * (at((x - 2.0).max(0.0)) + at(x + 2.0))
        });
        let most = |from: usize, to: usize| self.bands[from..to].iter().fold(0.0_f32, |a, b| a.max(*b));
        let notes = std::array::from_fn(|n| {
            // Which band the frequency of this note falls on. Only what sticks out above its neighbours counts as the note
            let x = (130.81 * 2.0_f32.powf(n as f32 / 12.0) / 20.0).ln() / 1000.0_f32.ln() * (BANDS - 1) as f32;
            let sharp = at(x) - 0.42 * (at(x - 2.2) + at(x + 2.2));
            (span(sharp, 0.05, 0.42) * 255.0) as u8
        });
        Slice { notes, rows, parts: [most(6, 28), most(28, 62), most(62, 92), most(4, 92)], wave: std::mem::take(&mut self.wave) }
    }
    fn slice(&self, back: usize) -> &Slice {
        &self.past[(self.place + PAST - back.min(PAST - 1)) % PAST]
    }
    /// Blends a moment between two slices of the memory
    fn between(&self, ago: f32, get: impl Fn(&Slice) -> f32) -> f32 {
        // The last slice was taken `rest` seconds ago. Nothing newer exists yet, so everything runs one slice late to keep the flow smooth
        let back = (ago.max(0.0) + TICK - self.rest).max(0.0) / TICK;
        let (i, t) = (back as usize, back.fract());
        mix(get(self.slice(i)), get(self.slice(i + 1)), t)
    }
    /// Level at pitch `row` (0 to 25), `ago` seconds ago (0 to 1)
    pub fn at(&self, row: f32, ago: f32) -> f32 {
        let row = row.clamp(0.0, TOP);
        let (k, t) = (row as usize, row.fract());
        let t = t * t * (3.0 - 2.0 * t);
        self.between(ago, |slice| mix(slice.rows[k], slice.rows[(k + 1).min(ROWS - 1)], t))
    }
    /// Level of low, middle, high or everything, `ago` seconds ago (0 to 1)
    pub fn part(&self, part: Part, ago: f32) -> f32 {
        self.between(ago, |slice| slice.parts[part as usize])
    }
    /// Splits the level of band `i` into what left and right share and what differs (0 to 1)
    pub fn halves(&self, i: f32) -> (f32, f32) {
        let (k, t) = (i as usize, i.fract());
        let next = (k + 1).min(BANDS - 1);
        let (loud, alike) = (mix(self.bands[k], self.bands[next], t), mix(self.alike[k], self.alike[next], t));
        // The shares of power that are the same and that differ. Taken as dB and subtracted from the level
        let part = |share: f32| (loud + 10.0 * share.max(1.0e-6).log10() / 50.0).clamp(0.0, 1.0);
        (part(0.5 + 0.5 * alike), part(0.5 - 0.5 * alike))
    }
    /// The lowest and the highest of the waveform, `ago` seconds ago
    pub fn peaks(&self, ago: f32) -> (f32, f32) {
        self.slice((ago.max(0.0) / TICK) as usize).wave
    }
    /// Strength of the note `n` semitones above C3, `ago` seconds ago (0 to 1)
    pub fn note(&self, n: usize, ago: f32) -> f32 {
        if n < NOTES { self.between(ago, |slice| f32::from(slice.notes[n]) / 255.0) } else { 0.0 }
    }
    /// How many seconds old the vertical line `column` from the right is. Lines are `every` seconds apart, and each one keeps its value as it flows
    pub fn age(&self, column: f32, every: f32) -> f32 {
        column * every + (self.time % f64::from(every)) as f32
    }
    /// The waveform that is playing now, left and right. It starts where the wave rises through 0, so that it looks still
    pub fn wave(&self) -> [(f32, f32); WAVE] {
        const LOOK: usize = 1024;
        let all: Vec<(f32, f32)> = self.ear.last(LOOK + WAVE * 3 + 1).collect();
        let mono = |i: usize| all[i].0 + all[i].1;
        // Picking the place that rises the most makes it likely to stop at the same place every time
        let start = (1..LOOK).filter(|&i| mono(i - 1) < 0.0 && mono(i) >= 0.0).max_by(|&a, &b| {
            let rise = |i: usize| (0..48).map(|k| mono(i + k)).sum::<f32>();
            rise(a).total_cmp(&rise(b))
        });
        let start = start.unwrap_or(0);
        std::array::from_fn(|i| all[start + i * 3])
    }
}
