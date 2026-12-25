//! Meters that compare before and after the product. The sound going in waits as long as the product is late, so a product with lookahead lines up too

use super::ear::{BANDS, Ear, band_hertz};
use super::{Entry, LARGE as BROAD, hertz_text};
use crate::view::gauge::{Gauge, Reads};
use crate::view::line::{Point, at};
use crate::view::motion::{Spring, mix, span};
use crate::view::piece::{Change, Key, Phase, Piece, Sound, Touch};
use crate::view::sheet::{FAINT, HINT, INK, MARKS, SOFT, Sheet, Side};
use std::collections::VecDeque;

const SIDE: f32 = 16.0;
/// Top and bottom of the graph, for the wide ones
const TOP: f32 = 22.0;
const FOOT: f32 = 150.0;
const HIGH: f32 = 180.0;
/// Points and seconds of the flowing waveform
const COLUMNS: usize = 156;
const LONG: f32 = 3.0;
/// The step in input level (dB) used to build the line of how it is turned down, and the bottom end
const NOTCH: f32 = 3.0;
const FLOOR: f32 = -60.0;
/// The lowest place in the frequency graphs (dB)
const QUIET: f32 = -90.0;

macro_rules! changes {
    ($($name:ident $word:literal [$en:literal, $ja:literal] [$say:literal, $setsumei:literal] ($left:expr, $right:expr) |$wide:pat_param| $make:expr;)*) => {
        $(pub const $name: Gauge = Gauge { name: $word, reads: Reads::Change, area: ($left, $right), make: |scale| { let $wide = scale.wide; Box::new($make) } };)*
        pub const CHANGE: &[Entry] = &[
            $(Entry { name: [$en, $ja], say: [$say, $setsumei], make: || { let $wide = BROAD; Box::new(Trial::new(Box::new($make))) } }),*
        ];
    };
}
changes! {
    OVERLAY "overlay" ["Before and after", "前と後"] ["Thin line in, thick line out. Hover to read a band", "細い線が入る音、太い線が出る音。なぞると数が出る"]
        (SIDE, BROAD - SIDE) |wide| Overlay::new(wide);
    DIFFERENCE "difference" ["What it does", "効き方の曲線"] ["The change in every band, measured from the sound itself", "帯ごとに、何 dB 変わったか。鳴っている音から測る"]
        (SIDE, BROAD - SIDE) |wide| Difference::new(wide);
    TRANSFER "transfer" ["In and out", "入りと出"] ["Level in across, level out up. The diagonal is no change", "横が入る大きさ、縦が出る大きさ。ななめの線なら変化なし"]
        (25.0, 135.0) |_| Transfer::new();
    GHOST "ghost" ["Ghost waveform", "元の波形"] ["The outline is the sound that came in. Hold to stop", "輪郭が、入った音。押している間は止まる"]
        (SIDE, BROAD - SIDE) |wide| Ghost::new(wide);
    RESIDUE "residue" ["Only the change", "変わった分だけ"] ["What was added or taken away, and how much of it", "足した分と引いた分だけを見せる。数は、元の音との比"]
        (SIDE, BROAD - SIDE) |wide| Residue::new(wide);
}

// ---- Shared ----

/// Makes the sound going in wait, so that it lines up with the sound coming out
#[derive(Default)]
struct Queue {
    late: usize,
    wait: VecDeque<(f32, f32)>,
    left: Vec<f32>,
    right: Vec<f32>,
}
impl Queue {
    fn line_up<'a>(&'a mut self, change: &Change<'a>) -> [Sound<'a>; 2] {
        if self.late != change.late {
            self.late = change.late;
            self.wait.clear();
            self.wait.resize(self.late, (0.0, 0.0));
        }
        let Sound { left, right, rate } = change.before;
        self.wait.extend(left.iter().copied().zip(right.iter().copied()));
        (self.left, self.right) = self.wait.drain(..self.wait.len() - self.late).unzip();
        [Sound { left: &self.left, right: &self.right, rate }, change.after]
    }
}

fn power(sound: &Sound) -> f32 {
    sound.left.iter().chain(sound.right).map(|x| x * x).sum::<f32>() / (sound.left.len() * 2).max(1) as f32
}
fn decibels(power: f32) -> f32 {
    10.0 * power.max(1.0e-12).log10()
}
/// `+2.1 dB`
fn signed(db: f32) -> String {
    let db = (db * 10.0).round() / 10.0;
    if db == 0.0 { "0.0 dB".into() } else { format!("{db:+.1} dB").replace('-', "−") }
}
/// The share of the way to go, with a time constant of `pace` seconds
fn toward(seconds: f32, pace: f32) -> f32 {
    1.0 - (-seconds / pace).exp()
}

/// Moves the height of each band toward the sound now. True if it moved. Lifts by 3 dB per octave, so that ordinary music looks flat
fn settle(level: &mut [f32; BANDS], ear: &Ear, seconds: f32) -> bool {
    let mut moving = false;
    for (i, level) in level.iter_mut().enumerate() {
        let now = (ear.bands[i] + 3.0 * (band_hertz(i as f32) / 1000.0).log2()).max(QUIET);
        if (now - *level).abs() > 0.05 {
            *level += (now - *level) * toward(seconds, if now > *level { 0.02 } else { 0.14 });
            moving = true;
        }
    }
    moving
}

/// The average level before and after. Stays as it was while there is no sound
#[derive(Default)]
struct Gain {
    power: [f32; 2],
    /// The words that were drawn
    text: String,
}
impl Gain {
    fn hear(&mut self, [before, after]: &[Sound; 2]) {
        let part = toward(before.left.len() as f32 / before.rate, 0.8);
        for (to, sound) in self.power.iter_mut().zip([before, after]) {
            *to += (power(sound) - *to) * part;
        }
    }
    /// The words to draw. True if they differ from the last ones
    fn write(&mut self, text: Option<String>) -> bool {
        let text = text.unwrap_or_default();
        let new = text != self.text;
        self.text = text;
        new
    }
    /// By how many dB it changed. None if there is no sound
    fn change(&self) -> Option<f32> {
        (self.power[0] > 1.0e-8).then(|| decibels(self.power[1]) - decibels(self.power[0]))
    }
}

/// Where a frequency sits across
fn along(wide: f32, i: f32) -> f32 {
    SIDE + (wide - 2.0 * SIDE) * i / (BANDS - 1) as f32
}
fn band_at(wide: f32, x: f32) -> usize {
    ((x - SIDE) / (wide - 2.0 * SIDE) * (BANDS - 1) as f32).round().clamp(0.0, (BANDS - 1) as f32) as usize
}
fn frequencies(to: &mut Sheet, wide: f32) {
    for (text, hz) in [("50", 50.0_f32), ("200", 200.0), ("1k", 1000.0), ("5k", 5000.0)] {
        let x = along(wide, (hz / 20.0).ln() / 1000.0_f32.ln() * (BANDS - 1) as f32);
        to.line(at(x, TOP), at(x, FOOT), 1.0, HINT);
        to.text(text, at(x, FOOT + 20.0), MARKS, SOFT, Side::Middle);
    }
}
/// The frequency and the change at the place under the mouse
fn readout(to: &mut Sheet, wide: f32, i: usize, change: f32) {
    let x = along(wide, i as f32);
    let (n, unit) = hertz_text(band_hertz(i as f32));
    to.line(at(x, TOP), at(x, FOOT), 2.0, INK);
    to.text(&format!("{n} {unit}, {}", signed(change)), at(x.clamp(76.0, wide - 76.0), 12.0), MARKS, INK, Side::Middle);
}

// ---- Frequencies before and after ----

struct Overlay {
    wide: f32,
    queue: Queue,
    ears: [Ear; 2],
    level: [[f32; BANDS]; 2],
    gain: Gain,
    over: Option<f32>,
}
impl Overlay {
    fn new(wide: f32) -> Self {
        Overlay { wide, queue: Queue::default(), ears: Default::default(), level: [[QUIET; BANDS]; 2], gain: Gain::default(), over: None }
    }
}
impl Piece for Overlay {
    fn size(&self) -> (f32, f32) {
        (self.wide, HIGH)
    }
    fn draw(&self, to: &mut Sheet) {
        let x = |i: usize| along(self.wide, i as f32);
        let y = |db: f32| mix(FOOT, TOP, span(db, -78.0, 0.0));
        let [before, after] = &self.level;
        frequencies(to, self.wide);
        // Between before and after. Dark where it went up, light where it went down
        for i in (0..BANDS).step_by(2) {
            let (a, b) = (y(before[i]), y(after[i]));
            if (a - b).abs() > 1.0 {
                to.line(at(x(i), a), at(x(i), b), 1.6, if b < a { SOFT } else { FAINT });
            }
        }
        to.path((0..BANDS).map(|i| at(x(i), y(before[i]))), 1.4, SOFT);
        to.path((0..BANDS).map(|i| at(x(i), y(after[i]))), 3.4, INK);
        if let Some(over) = self.over {
            let i = band_at(self.wide, over);
            readout(to, self.wide, i, after[i] - before[i]);
        } else {
            to.text(&self.gain.text, at(self.wide - SIDE, 12.0), MARKS, INK, Side::Right);
        }
    }
    fn step(&mut self, seconds: f32) -> bool {
        let mut moving = self.gain.write(self.gain.change().map(signed));
        for (ear, level) in self.ears.iter_mut().zip(&mut self.level) {
            ear.listen();
            moving |= settle(level, ear, seconds);
        }
        moving
    }
    fn weigh(&mut self, change: &Change) {
        let both = self.queue.line_up(change);
        self.gain.hear(&both);
        self.ears.iter_mut().zip(&both).for_each(|(ear, sound)| ear.hear(sound));
    }
    fn grabs(&self, _: Point) -> bool {
        true
    }
    fn touch(&mut self, touch: &Touch) {
        self.over = follow(touch);
    }
    fn reset(&mut self) {
        *self = Overlay::new(self.wide);
    }
    fn says(&self) -> String {
        self.gain.change().map_or(String::new(), |change| format!("Change {}", signed(change)))
    }
}
fn follow(touch: &Touch) -> Option<f32> {
    (!matches!(touch.phase, Phase::Up | Phase::Leave)).then_some(touch.at.x)
}

// ---- The curve of what it does ----

struct Difference {
    wide: f32,
    queue: Queue,
    ears: [Ear; 2],
    power: [[f32; BANDS]; 2],
    /// By how many dB each band changed
    curve: [f32; BANDS],
    /// The end of the scale (dB)
    reach: Spring,
    over: Option<f32>,
}
impl Difference {
    fn new(wide: f32) -> Self {
        Difference { wide, queue: Queue::default(), ears: Default::default(), power: [[0.0; BANDS]; 2], curve: [0.0; BANDS], reach: Spring::new(6.0), over: None }
    }
    /// The smallest scale that the curve fits in now
    fn goal(&self) -> f32 {
        let most = self.curve.iter().fold(0.0_f32, |most, x| most.max(x.abs()));
        [6.0, 12.0, 24.0].into_iter().find(|reach| most <= *reach).unwrap_or(48.0)
    }
}
impl Piece for Difference {
    fn size(&self) -> (f32, f32) {
        (self.wide, HIGH)
    }
    fn draw(&self, to: &mut Sheet) {
        let middle = (TOP + FOOT) * 0.5;
        let x = |i: usize| along(self.wide, i as f32);
        let y = |db: f32| middle - (db / self.reach.at).clamp(-1.0, 1.0) * (FOOT - TOP) * 0.5;
        frequencies(to, self.wide);
        to.line(at(SIDE, middle), at(self.wide - SIDE, middle), 1.2, SOFT);
        for i in (0..BANDS).step_by(2) {
            to.line(at(x(i), middle), at(x(i), y(self.curve[i])), 1.6, FAINT);
        }
        to.path((0..BANDS).map(|i| at(x(i), y(self.curve[i]))), 3.4, INK);
        if let Some(over) = self.over {
            let i = band_at(self.wide, over);
            readout(to, self.wide, i, self.curve[i]);
        } else {
            to.text(&format!("±{:.0} dB", self.goal()), at(self.wide - SIDE, 12.0), MARKS, SOFT, Side::Right);
        }
    }
    fn step(&mut self, seconds: f32) -> bool {
        let part = toward(seconds, 0.35);
        for (ear, power) in self.ears.iter_mut().zip(&mut self.power) {
            ear.listen();
            power.iter_mut().zip(&ear.bands).for_each(|(to, db)| *to += (10.0_f32.powf(db * 0.1) - *to) * part);
        }
        let mut moving = false;
        for i in 0..BANDS {
            // In a band where nothing plays, the result of the division cannot be trusted. Keep the last value
            if self.power[0][i] > 1.0e-9 {
                let now = (decibels(self.power[1][i]) - decibels(self.power[0][i])).clamp(-48.0, 48.0);
                moving |= (now - self.curve[i]).abs() > 0.01;
                self.curve[i] = now;
            }
        }
        self.reach.go(self.goal(), 0.09, 0.01, seconds) || moving
    }
    fn weigh(&mut self, change: &Change) {
        let both = self.queue.line_up(change);
        self.ears.iter_mut().zip(&both).for_each(|(ear, sound)| ear.hear(sound));
    }
    fn grabs(&self, _: Point) -> bool {
        true
    }
    fn touch(&mut self, touch: &Touch) {
        self.over = follow(touch);
    }
    fn reset(&mut self) {
        *self = Difference::new(self.wide);
    }
}

// ---- In and out ----

/// Seconds for one point, and how many points to keep
const EACH: f32 = 0.02;
const POINTS: usize = 180;
const BINS: usize = (-FLOOR / NOTCH) as usize;

struct Transfer {
    queue: Queue,
    now: ([f32; 2], usize), // sum of the squares of the samples, and how many
    points: VecDeque<(f32, f32)>,
    /// For each input level, the average output level and its weight
    curve: [(f32, f32); BINS],
    fresh: bool,
}
impl Transfer {
    fn new() -> Self {
        Transfer { queue: Queue::default(), now: ([0.0; 2], 0), points: VecDeque::with_capacity(POINTS), curve: [(0.0, 0.0); BINS], fresh: false }
    }
}
impl Piece for Transfer {
    fn size(&self) -> (f32, f32) {
        (160.0, 156.0)
    }
    fn draw(&self, to: &mut Sheet) {
        let place = |before: f32, after: f32| at(mix(31.0, 135.0, span(before, FLOOR, 0.0)), mix(130.0, 20.0, span(after, FLOOR, 0.0)));
        to.line(place(FLOOR, FLOOR), place(0.0, 0.0), 1.2, SOFT);
        for db in [-40.0, -20.0, 0.0] {
            to.line(place(db, FLOOR), at(place(db, FLOOR).x, 135.0), 1.2, SOFT);
            to.line(place(FLOOR, db), at(26.0, place(FLOOR, db).y), 1.2, SOFT);
        }
        to.text("In", at(135.0, 150.0), MARKS, SOFT, Side::Right);
        to.text("Out", at(26.0, 12.0), MARKS, SOFT, Side::Left);
        to.dots(self.points.iter().map(|&(before, after)| (place(before, after), 1.1)), FAINT);
        let line: Vec<Point> = self.curve.iter().enumerate().filter(|(_, one)| one.1 > 0.0).map(|(i, one)| place(FLOOR + (i as f32 + 0.5) * NOTCH, one.0)).collect();
        if line.len() > 1 {
            to.path(line, 3.4, INK);
        }
        if let Some(&(before, after)) = self.points.back() {
            to.dot(place(before, after), 5.0, INK);
        }
    }
    fn step(&mut self, _: f32) -> bool {
        std::mem::take(&mut self.fresh)
    }
    fn weigh(&mut self, change: &Change) {
        let [before, after] = self.queue.line_up(change);
        let long = (before.rate * EACH) as usize;
        for i in 0..before.left.len() {
            for (to, sound) in self.now.0.iter_mut().zip([&before, &after]) {
                *to += (sound.left[i] * sound.left[i] + sound.right[i] * sound.right[i]) * 0.5;
            }
            self.now.1 += 1;
            if self.now.1 >= long.max(1) {
                let (sums, count) = std::mem::take(&mut self.now);
                let [before, after] = sums.map(|sum| decibels(sum / count as f32 * 2.0)); // a full sine is 0 dB
                if before <= FLOOR {
                    continue; // while nothing plays, keep what was there
                }
                if self.points.len() == POINTS {
                    self.points.pop_front();
                }
                self.points.push_back((before, after.max(FLOOR)));
                let bin = &mut self.curve[(((before - FLOOR) / NOTCH) as usize).min(BINS - 1)];
                bin.1 = (bin.1 + 1.0).min(24.0);
                bin.0 += (after.max(FLOOR) - bin.0) / bin.1;
                self.fresh = true;
            }
        }
    }
    fn reset(&mut self) {
        *self = Transfer::new();
    }
}

// ---- The waveform that came in ----

struct Ghost {
    wide: f32,
    queue: Queue,
    past: Vec<[(f32, f32); 2]>, // the lowest and the highest, before and after
    now: [(f32, f32); 2],
    count: usize,
    held: bool,
    fresh: bool,
}
impl Ghost {
    fn new(wide: f32) -> Self {
        Ghost { wide, queue: Queue::default(), past: vec![[(0.0, 0.0); 2]; COLUMNS], now: Default::default(), count: 0, held: false, fresh: false }
    }
}
impl Piece for Ghost {
    fn size(&self) -> (f32, f32) {
        (self.wide, 132.0)
    }
    fn draw(&self, to: &mut Sheet) {
        let x = |i: usize| SIDE + (self.wide - 2.0 * SIDE) * i as f32 / (COLUMNS - 1) as f32;
        let y = |v: f32| 66.0 - 54.0 * v.clamp(-1.0, 1.0);
        to.line(at(SIDE, 66.0), at(self.wide - SIDE, 66.0), 1.2, FAINT);
        let band = |which: usize| self.past.iter().enumerate().map(move |(i, one)| [at(x(i), y(one[which].1) - 0.6), at(x(i), y(one[which].0) + 0.6)]);
        to.band(band(0), HINT);
        to.band(band(1), INK);
        for side in 0..2 {
            to.path(band(0).map(|ends| ends[side]), 1.2, SOFT);
        }
        if self.held {
            to.line(at(self.wide - SIDE, 12.0), at(self.wide - SIDE, 120.0), 2.0, INK);
        }
    }
    fn step(&mut self, _: f32) -> bool {
        std::mem::take(&mut self.fresh)
    }
    fn weigh(&mut self, change: &Change) {
        let both = self.queue.line_up(change);
        let each = (both[0].rate * LONG / COLUMNS as f32) as usize;
        for i in 0..both[0].left.len() {
            for (to, sound) in self.now.iter_mut().zip(&both) {
                let v = (sound.left[i] + sound.right[i]) * 0.5;
                *to = (to.0.min(v), to.1.max(v));
            }
            self.count += 1;
            if self.count >= each.max(1) {
                self.count = 0;
                let now = std::mem::take(&mut self.now);
                if !self.held && (now != [(0.0, 0.0); 2] || self.past.iter().any(|one| *one != [(0.0, 0.0); 2])) {
                    self.past.rotate_left(1);
                    self.past[COLUMNS - 1] = now;
                    self.fresh = true;
                }
            }
        }
    }
    fn grabs(&self, _: Point) -> bool {
        true
    }
    fn touch(&mut self, touch: &Touch) {
        self.held = matches!(touch.phase, Phase::Down | Phase::Move);
        self.fresh = true;
    }
    fn reset(&mut self) {
        *self = Ghost::new(self.wide);
    }
}

// ---- Only the change ----

struct Residue {
    wide: f32,
    queue: Queue,
    ears: [Ear; 2], // the original sound, and the change
    level: [[f32; BANDS]; 2],
    gain: Gain,
}
impl Residue {
    fn new(wide: f32) -> Self {
        Residue { wide, queue: Queue::default(), ears: Default::default(), level: [[QUIET; BANDS]; 2], gain: Gain::default() }
    }
    /// The change next to the original sound. Below −100 dBFS, nothing changed
    fn amount(&self) -> String {
        self.gain.change().filter(|_| self.gain.power[1] > 1.0e-10).map_or("No change".into(), signed)
    }
}
impl Piece for Residue {
    fn size(&self) -> (f32, f32) {
        (self.wide, HIGH)
    }
    fn draw(&self, to: &mut Sheet) {
        let x = |i: usize| along(self.wide, i as f32);
        let y = |db: f32| mix(FOOT, TOP, span(db, -78.0, 0.0));
        frequencies(to, self.wide);
        for i in (0..BANDS).step_by(2) {
            to.line(at(x(i), FOOT), at(x(i), y(self.level[1][i])), 2.6, INK);
        }
        to.path((0..BANDS).map(|i| at(x(i), y(self.level[0][i]))), 1.4, SOFT);
        to.text(&self.gain.text, at(self.wide - SIDE, 12.0), MARKS, INK, Side::Right);
    }
    fn step(&mut self, seconds: f32) -> bool {
        let text = self.gain.change().map(|_| self.amount());
        let mut moving = self.gain.write(text);
        for (ear, level) in self.ears.iter_mut().zip(&mut self.level) {
            ear.listen();
            moving |= settle(level, ear, seconds);
        }
        moving
    }
    fn weigh(&mut self, change: &Change) {
        let [before, after] = self.queue.line_up(change);
        let less = |a: &[f32], b: &[f32]| -> Vec<f32> { a.iter().zip(b).map(|(a, b)| a - b).collect() };
        let (left, right) = (less(after.left, before.left), less(after.right, before.right));
        let both = [before, Sound { left: &left, right: &right, rate: after.rate }];
        self.gain.hear(&both);
        self.ears.iter_mut().zip(&both).for_each(|(ear, sound)| ear.hear(sound));
    }
    fn reset(&mut self) {
        *self = Residue::new(self.wide);
    }
    fn says(&self) -> String {
        if self.gain.change().is_some() { format!("Changed part: {}", self.amount()) } else { String::new() }
    }
}

// ---- Sample ----

/// For showing a part on its own. The "after" sound is made by a stand-in that lowers the bass and holds down the loud parts of the sound that arrives
struct Trial {
    piece: Box<dyn Piece>,
    low: [f32; 2],
    loud: f32,
}
impl Trial {
    fn new(piece: Box<dyn Piece>) -> Self {
        Trial { piece, low: [0.0; 2], loud: 0.0 }
    }
}
impl Piece for Trial {
    fn size(&self) -> (f32, f32) {
        self.piece.size()
    }
    fn draw(&self, to: &mut Sheet) {
        self.piece.draw(to);
    }
    fn step(&mut self, seconds: f32) -> bool {
        self.piece.step(seconds)
    }
    fn hear(&mut self, sound: &Sound) {
        let slow = 1.0 - (-std::f32::consts::TAU * 220.0 / sound.rate).exp();
        let [fall, rise] = [0.12, 0.003].map(|seconds| toward(1.0 / sound.rate, seconds));
        let (left, right): (Vec<f32>, Vec<f32>) = sound.left.iter().zip(sound.right).map(|(&l, &r)| {
            let [l, r] = [(l, 0), (r, 1)].map(|(x, c)| {
                self.low[c] += (x - self.low[c]) * slow;
                (x - self.low[c]) * 1.7 + self.low[c] * 0.55
            });
            let now = l.abs().max(r.abs());
            self.loud += (now - self.loud) * if now > self.loud { rise } else { fall };
            let gain = (0.22 / self.loud.max(0.22)).powf(0.7);
            (l * gain, r * gain)
        }).unzip();
        self.piece.weigh(&Change { before: *sound, after: Sound { left: &left, right: &right, rate: sound.rate }, late: 0 });
    }
    fn grabs(&self, p: Point) -> bool {
        self.piece.grabs(p)
    }
    fn touch(&mut self, touch: &Touch) {
        self.piece.touch(touch);
    }
    fn key(&mut self, key: Key, fine: bool) -> bool {
        self.piece.key(key, fine)
    }
    fn changed(&self) -> bool {
        self.piece.changed()
    }
    fn reset(&mut self) {
        self.piece.reset();
        (self.low, self.loud) = ([0.0; 2], 0.0);
    }
    fn says(&self) -> String {
        self.piece.says()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: f32 = 48000.0;

    /// Stacks tones of equal strength, a third of an octave apart. `gain` is how many times to multiply each one
    fn tones(gain: impl Fn(f32) -> f32) -> Vec<f32> {
        let hertz: Vec<f32> = (0..24).map(|i| 60.0 * 2.0_f32.powf(i as f32 / 3.0)).filter(|hz| *hz < 16000.0).collect();
        let long = 96_000;
        let mut out = vec![0.0; long];
        for (n, hz) in hertz.iter().enumerate() {
            let (step, by) = (f64::from(*hz) / f64::from(RATE), 0.03 * gain(*hz));
            for (i, to) in out.iter_mut().enumerate() {
                *to += ((i as f64 * step + n as f64 * 0.37).fract() * std::f64::consts::TAU).sin() as f32 * by;
            }
        }
        out
    }
    /// `after` comes out `late` samples later than `before`. Handed over one window frame (800 samples) at a time
    fn feed(piece: &mut dyn Piece, before: &[f32], after: &[f32], late: usize) {
        let mut out = vec![0.0; late];
        out.extend(after);
        for (before, after) in before.chunks(800).zip(out.chunks(800)) {
            let sound = |x| Sound { left: x, right: x, rate: RATE };
            piece.weigh(&Change { before: sound(before), after: sound(&after[..before.len()]), late });
            piece.step(1.0 / 60.0);
        }
    }

    #[test]
    fn before_and_after_the_curve_matches_the_true_answer() {
        let gain = |hz: f32| if hz < 500.0 { -9.0 } else if hz < 4000.0 { 0.0 } else { 4.5 };
        let (before, after) = (tones(|_| 1.0), tones(|hz| 10.0_f32.powf(gain(hz) / 20.0)));
        for late in [0, 37, 2048, 20_000] {
            let mut piece = Difference::new(BROAD);
            feed(&mut piece, &before, &after, late);
            for hz in [120.0, 240.0, 960.0, 1920.0, 7680.0] {
                let i = ((hz / 20.0_f32).ln() / 1000.0_f32.ln() * (BANDS - 1) as f32).round() as usize;
                assert!((piece.curve[i] - gain(hz)).abs() < 0.3, "late by {late}, {hz} Hz: {} dB, the answer is {} dB", piece.curve[i], gain(hz));
            }
            assert_eq!(piece.goal(), 12.0);
        }
    }

    /// For a product that only delays, the change is 0. If the delay is not reported, it is not
    #[test]
    fn before_and_after_a_delay_alone_leaves_a_change_of_0() {
        let sound = tones(|_| 1.0);
        for late in [0, 1, 4096] {
            let mut piece = Residue::new(BROAD);
            feed(&mut piece, &sound, &sound, late);
            assert!(piece.level[1].iter().all(|db| *db <= QUIET + 0.1), "late by {late}");
            assert_eq!(piece.says(), "Changed part: No change");
        }
        let mut piece = Residue::new(BROAD);
        let one = |x| Sound { left: x, right: x, rate: RATE };
        for (before, after) in sound[1..].chunks(800).zip(sound.chunks(800)) {
            piece.weigh(&Change { before: one(before), after: one(&after[..before.len()]), late: 0 });
            piece.step(1.0 / 60.0);
        }
        assert!(piece.gain.change().unwrap() > -60.0, "it is out of line, but counts as unchanged");
    }

    #[test]
    fn before_and_after_the_change_in_level_and_the_in_out_line() {
        let sound = tones(|_| 1.0);
        let half: Vec<f32> = sound.iter().map(|x| x * 0.5).collect();
        let mut piece = Overlay::new(BROAD);
        feed(&mut piece, &sound, &half, 512);
        assert!((piece.gain.change().unwrap() + 6.02).abs() < 0.05, "{:?}", piece.gain.change());
        assert_eq!(piece.says(), "Change −6.0 dB");
        // A product that halves everything above −20 dB. The level rises slowly from −50 dB to 0 dB
        let line = |db: f32| if db < -20.0 { db } else { -20.0 + (db + 20.0) * 0.5 };
        let [before, after]: [Vec<f32>; 2] = [|db| db, line].map(|out: fn(f32) -> f32| {
            (0..192_000).map(|i| (i as f32 * 0.13).sin() * 10.0_f32.powf(out(-50.0 + 50.0 * i as f32 / 192_000.0) / 20.0)).collect()
        });
        let mut piece = Transfer::new();
        feed(&mut piece, &before, &after, 256);
        for (i, (db, count)) in piece.curve.iter().enumerate().filter(|(_, one)| one.1 > 2.0) {
            let middle = FLOOR + (i as f32 + 0.5) * NOTCH;
            assert!((db - line(middle)).abs() < 0.8, "input {middle} dB: {db} dB ({count} points), the answer is {} dB", line(middle));
        }
        assert!(piece.curve.iter().filter(|one| one.1 > 2.0).count() >= 15);
    }

    #[test]
    fn before_and_after_no_sound_means_no_math_and_no_redraw() {
        for entry in CHANGE {
            let mut piece = (entry.make)();
            let quiet = [0.0; 800];
            let mut last = true;
            for _ in 0..200 {
                piece.hear(&Sound { left: &quiet, right: &quiet, rate: RATE });
                last = piece.step(1.0 / 60.0);
            }
            assert!(!last, "{}", entry.name[0]);
        }
    }
}
