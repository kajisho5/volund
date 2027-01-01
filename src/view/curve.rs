//! Curves that move the knobs of a product (`look` in a `[[place]]`, docs/spec.md 11.2): an equalizer, a compressor and the shape of a note.
//! The lines come from the same formulas as the sound (`volund::dsp`), so the picture cannot say anything else than what is heard

use crate::dsp::{Compressor, Filter};
use crate::effect::Setup;
use crate::view::kit::ear::{BANDS, Ear, band_hertz};
use crate::view::line::{Area, Point, at};
use crate::view::motion::{Spring, mix, span};
use crate::view::own::Knob;
use crate::view::piece::{Ask, Host, Key, Phase, Piece, Sound, Touch, far};
use crate::view::sheet::{FAINT, GROUND, HINT, INK, MARKS, NAME, SOFT, Sheet, Side, wide};

/// The most bands in one equalizer
pub const MOST_BANDS: usize = 8;
/// How wide each of them is by itself, and at the least
pub const EQ: (f32, f32) = (728.0, 360.0);
pub const ENVELOPE: (f32, f32) = (476.0, 240.0);
/// A keyboard has whole white keys, and at least one octave
pub const KEYBOARD: (f32, f32) = (728.0, 182.0);

/// How close to a point the finger has to be
const REACH: f32 = 40.0;
/// How much slower everything moves with Shift
const FINE: f32 = 0.125;
/// The Q of a band that names none
pub const USUAL_Q: f32 = 0.7;

/// What a band of an equalizer does
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Bend {
    LowCut,
    HighCut,
    LowShelf,
    HighShelf,
    Bell,
}
impl Bend {
    /// A cut has no amount
    pub const fn has_gain(self) -> bool {
        !matches!(self, Bend::LowCut | Bend::HighCut)
    }
}

/// How wide a band is
#[derive(Clone, Copy, Debug)]
pub enum Width {
    /// Always this Q
    Fixed(f32),
    /// The knob that moves it: its place in `OwnInfo::params`
    Knob(usize),
}

/// One band of an equalizer. The numbers are places in `OwnInfo::params`
#[derive(Clone, Copy, Debug)]
pub struct Band {
    pub bend: Bend,
    pub hz: usize,
    pub gain: Option<usize>,
    pub q: Width,
}

// ---- What they share ----

/// The knobs of a part, and where they stand (0 to 1)
struct Hands {
    knobs: Vec<Knob>,
    at: Vec<f32>,
}
impl Hands {
    fn new(knobs: &[Knob]) -> Self {
        Hands { knobs: knobs.to_vec(), at: knobs.iter().map(Knob::default).collect() }
    }
    fn take(&mut self, values: &[f32]) {
        for (to, from) in self.at.iter_mut().zip(values) {
            *to = *from;
        }
    }
    /// In the unit people read
    fn value(&self, i: usize) -> f32 {
        self.knobs[i].value(self.at[i])
    }
    fn text(&self, i: usize) -> String {
        self.knobs[i].text(self.at[i])
    }
    fn named(&self, i: usize) -> String {
        format!("{} {}", self.knobs[i].name(), self.text(i))
    }
    /// The lowest and the highest, in the unit people read
    fn ends(&self, i: usize) -> (f32, f32) {
        (self.knobs[i].value(0.0), self.knobs[i].value(1.0))
    }
    fn put(&mut self, i: usize, value: f32) {
        let (low, high) = self.ends(i);
        self.at[i] = self.knobs[i].place(value.clamp(low, high));
    }
    fn push(&mut self, i: usize, by: f32) {
        self.at[i] = (self.at[i] + by).clamp(0.0, 1.0);
    }
    fn home(&mut self, i: usize) {
        self.at[i] = self.knobs[i].default();
    }
    fn all_home(&mut self) {
        (0..self.at.len()).for_each(|i| self.home(i));
    }
    fn changed(&self) -> bool {
        self.knobs.iter().zip(&self.at).any(|(knob, at)| (knob.default() - at).abs() > 1e-4)
    }
}

/// The finger on a point: which one, where it was last, and where it wants to be. The goal is kept apart from the knobs, so that nothing is
/// lost when it leaves the range or when a knob has steps
#[derive(Clone, Copy)]
struct Held {
    point: usize,
    last: Point,
    goal: Point,
    from: f32, // for the threshold of the compressor: where it was at the press
}
impl Held {
    /// How far the finger moved since the last time
    fn moved(&mut self, touch: &Touch) -> Point {
        let by = if touch.fine { FINE } else { 1.0 };
        let moved = at((touch.at.x - self.last.x) * by, (touch.at.y - self.last.y) * by);
        self.last = touch.at;
        moved
    }
}

/// The mark of a point. It grows while it is held
fn knot(to: &mut Sheet, p: Point, grow: f32) {
    to.dot(p, 6.5 + 2.5 * grow, INK);
    to.dot(p, 2.6 + 0.4 * grow, GROUND);
}
fn nearest(points: &[Point], p: Point) -> Option<usize> {
    let all = points.iter().map(|q| far(*q, p)).enumerate().filter(|(_, d)| *d < REACH);
    all.min_by(|a, b| a.1.total_cmp(&b.1)).map(|(i, _)| i)
}
fn swell(grow: &mut [Spring], held: Option<usize>, seconds: f32) -> bool {
    grow.iter_mut().enumerate().fold(false, |moving, (i, g)| g.go(f32::from(held == Some(i)), 0.03, 0.004, seconds) | moving)
}
fn minus(text: String) -> String {
    text.replace('-', "−")
}

// ---- Equalizer ----

const EQ_HIGH: f32 = 236.0;
const FLOOR: f32 = 192.0;
const MIDDLE: f32 = 100.0;
const HALF: f32 = 84.0;
/// At the right, for the marks of the amounts
const MARGIN: f32 = 30.0;
/// Every how many pixels the line has a point
const GRAIN: f32 = 3.0;

fn hertz(x: f32) -> f32 {
    20.0 * 1000.0_f32.powf(x)
}
fn place_of(hz: f32) -> f32 {
    (hz.max(1.0) / 20.0).ln() / 1000.0_f32.ln()
}
/// A point is never closer to the left and right ends than this
const RIM: f32 = 8.0;

/// An equalizer. Its points move two knobs at once
pub fn eq(knobs: &[Knob], bands: &'static [Band], wide: f32) -> Box<dyn Piece> {
    let hands = Hands::new(knobs);
    // the largest amount decides the marks: 15 dB has them at 12, 24 dB at 24
    let most = bands.iter().filter_map(|band| band.gain).map(|i| hands.ends(i)).fold(3.0_f32, |most, (low, high)| most.max(high).max(-low));
    let mark = [3.0, 6.0, 12.0, 24.0].into_iter().find(|mark| mark * 1.25 >= most).unwrap_or(48.0);
    let mut eq = Eq {
        hands, bands, wide, mark, rate: 48_000.0, filters: vec![Filter::default(); bands.len()], line: Vec::new(), points: Vec::new(),
        grow: vec![Spring::new(0.0); bands.len()], here: 0, held: None, ear: Ear::default(), level: [-90.0; BANDS], fresh: false,
    };
    eq.bend();
    Box::new(eq)
}

struct Eq {
    hands: Hands,
    bands: &'static [Band],
    wide: f32,
    mark: f32, // the amount that has a mark (dB). The top is half as much again
    rate: f32,
    filters: Vec<Filter>,
    line: Vec<Point>,
    points: Vec<Point>,
    grow: Vec<Spring>,
    here: usize, // the band that was touched last. Its values are written below
    held: Option<Held>,
    ear: Ear,
    level: [f32; BANDS],
    fresh: bool, // the line is another one than in the last picture
}

impl Eq {
    fn long(&self) -> f32 {
        self.wide - MARGIN
    }
    /// From pixels to dB, downwards
    fn per_db(&self) -> f32 {
        HALF / (self.mark * 1.5)
    }
    fn y(&self, db: f32) -> f32 {
        MIDDLE - db * self.per_db()
    }
    fn q(&self, band: &Band) -> f32 {
        match band.q {
            Width::Fixed(q) => q,
            Width::Knob(i) => self.hands.value(i),
        }
    }
    fn db(&self, hz: f32) -> f32 {
        20.0 * self.filters.iter().map(|filter| filter.response(hz)).product::<f32>().max(1e-6).log10()
    }
    /// Works out the line and the points again. Called when a knob has moved, and not for every picture
    fn bend(&mut self) {
        let s = Setup::new(f64::from(self.rate), 2, false);
        for (i, band) in self.bands.iter().enumerate() {
            let (hz, q) = (self.hands.value(band.hz), self.q(band));
            let db = band.gain.map_or(0.0, |i| self.hands.value(i));
            let filter = &mut self.filters[i];
            filter.prepare(&s);
            match band.bend {
                Bend::LowCut => filter.high_pass(hz, q),
                Bend::HighCut => filter.low_pass(hz, q),
                Bend::LowShelf => filter.low_shelf(hz, q, db),
                Bend::HighShelf => filter.high_shelf(hz, q, db),
                Bend::Bell => filter.bell(hz, q, db),
            }
        }
        let (long, steps) = (self.long(), (self.long() / GRAIN).ceil());
        let point = |x: f32, db: f32| at(x * long, self.y(db));
        let line = (0..=steps as usize).map(|i| i as f32 / steps).map(|x| point(x, self.db(hertz(x)))).collect();
        let points = self.bands.iter().map(|band| {
            // on the line, even if its frequency is outside of the picture
            let x = place_of(self.hands.value(band.hz)).clamp(RIM / long, 1.0 - RIM / long);
            let p = point(x, self.db(hertz(x)));
            at(p.x, p.y.clamp(14.0, FLOOR - 8.0))
        });
        (self.points, self.line) = (points.collect(), line);
    }
    /// The frequencies between which a point can be drawn where it is, and the ends of the knob
    fn rims(&self, knob: usize) -> ([f32; 2], [f32; 2]) {
        let (low, high) = self.hands.ends(knob);
        ([hertz(RIM / self.long()), hertz(1.0 - RIM / self.long())], [low.max(1.0), high.max(1.0)])
    }
    /// Where the finger holds a frequency (pixels). What lies outside of the picture is within the last pixels, so that the finger gets there, and
    /// so that a point comes along at once when it is pulled out of there
    fn spot(&self, knob: usize) -> f32 {
        let (hz, long, ([low, high], [least, most])) = (self.hands.value(knob), self.long(), self.rims(knob));
        let part = |from: f32, to: f32| (hz.max(1.0) / from).ln() / (to / from).ln();
        if hz < low {
            RIM * part(least, low)
        } else if hz > high {
            long - RIM + RIM * part(high, most)
        } else {
            place_of(hz) * long
        }
    }
    fn put_spot(&mut self, knob: usize, x: f32) {
        let (long, ([low, high], [least, most])) = (self.long(), self.rims(knob));
        let hz = if x <= 0.0 {
            f32::MIN
        } else if x >= long {
            f32::MAX
        } else if x < RIM && least < low {
            least * (low / least).powf(x / RIM)
        } else if x > long - RIM && most > high {
            high * (most / high).powf((x - long + RIM) / RIM)
        } else {
            hertz(x / long)
        };
        self.hands.put(knob, hz);
    }
    fn widen(&mut self, i: usize, by: f32) {
        if let Width::Knob(q) = self.bands[i].q {
            let now = self.hands.value(q);
            self.hands.put(q, if by > 1.0 { now.max(0.05) * by } else { now * by }); // a knob that begins at 0 comes away from there
        }
    }
    fn band_home(&mut self, i: usize) {
        let band = self.bands[i];
        self.hands.home(band.hz);
        band.gain.iter().for_each(|&gain| self.hands.home(gain));
        if let Width::Knob(q) = band.q {
            self.hands.home(q);
        }
    }
    /// The amount, or for a cut the frequency, gives the band its name
    fn name(&self, i: usize) -> &'static str {
        self.hands.knobs[self.bands[i].gain.unwrap_or(self.bands[i].hz)].name()
    }
    fn texts(&self, i: usize) -> Vec<String> {
        let band = self.bands[i];
        let mut texts = vec![self.hands.text(band.hz)];
        texts.extend(band.gain.map(|gain| minus(format!("{:+.1} dB", self.hands.value(gain)))));
        if let Width::Knob(q) = band.q {
            texts.push(format!("Q {:.2}", self.hands.value(q)));
        }
        texts
    }
}

impl Piece for Eq {
    fn size(&self) -> (f32, f32) {
        (self.wide, EQ_HIGH)
    }
    fn draw(&self, to: &mut Sheet) {
        let long = self.long();
        for (hz, text) in [(50.0, "50"), (100.0, "100"), (200.0, "200"), (500.0, "500"), (1e3, "1k"), (2e3, "2k"), (5e3, "5k"), (1e4, "10k")] {
            let x = place_of(hz) * long;
            to.line(at(x, 8.0), at(x, FLOOR), 1.0, HINT);
            to.text(text, at(x, 208.0), MARKS, SOFT, Side::Middle);
        }
        for db in [self.mark, 0.0, -self.mark] {
            to.line(at(0.0, self.y(db)), at(long, self.y(db)), 1.0, if db == 0.0 { FAINT } else { HINT });
            to.text(&if db == 0.0 { "0".into() } else { minus(format!("{db:+.0}")) }, at(self.wide, self.y(db) + 4.0), MARKS, SOFT, Side::Right);
        }
        if self.level.iter().any(|db| *db > -72.0) {
            let top = |i: usize| FLOOR - 170.0 * span(self.level[i], -72.0, 0.0);
            to.band((0..BANDS).map(|i| i as f32 / (BANDS - 1) as f32 * long).enumerate().map(|(i, x)| [at(x, FLOOR), at(x, top(i))]), HINT);
        }
        to.within(Area::of(0.0, 4.0, self.wide, FLOOR - 4.0), |to| to.path(self.line.iter().copied(), 4.0, INK));
        for (i, p) in self.points.iter().enumerate() {
            knot(to, *p, self.grow[i].at);
            let below = p.y > MIDDLE + 1.0 || p.y < 30.0;
            to.text(&(i + 1).to_string(), at(p.x, if below { p.y + 24.0 } else { p.y - 14.0 }), MARKS, INK, Side::Middle);
        }
        let name = format!("{}  {}", self.here + 1, self.name(self.here));
        to.text(&name, at(0.0, 230.0), NAME, INK, Side::Left);
        let mut x = (wide(&name, NAME) + 28.0).max(110.0);
        for text in self.texts(self.here) {
            to.text(&text, at(x, 230.0), NAME, SOFT, Side::Left);
            x += (wide(&text, NAME) + 18.0).max(72.0);
        }
    }
    fn step(&mut self, seconds: f32) -> bool {
        self.ear.listen();
        let mut moving = swell(&mut self.grow, self.held.map(|held| held.point), seconds) | std::mem::take(&mut self.fresh);
        for (i, level) in self.level.iter_mut().enumerate() {
            // as in the spectrum among the meters: higher bands are lifted by 3 dB per octave
            let now = (self.ear.bands[i] + 3.0 * (band_hertz(i as f32) / 1000.0).log2()).max(-90.0);
            let pace = if now > *level { 0.02 } else { 0.14 };
            let by = (now - *level) * (1.0 - (-seconds / pace).exp());
            *level += by;
            moving |= by.abs() > 0.02;
        }
        moving
    }
    fn hear(&mut self, sound: &Sound) {
        self.ear.hear(sound);
    }
    fn told(&mut self, host: &Host) {
        if self.rate != host.rate {
            self.rate = host.rate;
            self.bend(); // close to half the sample rate, the filters bend
            self.fresh = true;
        }
    }
    fn grabs(&self, p: Point) -> bool {
        nearest(&self.points, p).is_some()
    }
    fn touch(&mut self, touch: &Touch) {
        match touch.phase {
            Phase::Down => {
                if let Some(i) = nearest(&self.points, touch.at) {
                    let band = self.bands[i];
                    self.here = i;
                    let goal = at(self.spot(band.hz), band.gain.map_or(0.0, |gain| self.hands.value(gain)));
                    self.held = Some(Held { point: i, last: touch.at, goal, from: 0.0 });
                }
            }
            Phase::Move => {
                let Some(mut held) = self.held else { return };
                let by = held.moved(touch);
                let band = self.bands[held.point];
                // at its frequency, a shelf has half of its amount, and that is where the point is
                let twice = if matches!(band.bend, Bend::LowShelf | Bend::HighShelf) { 2.0 } else { 1.0 };
                held.goal = at(held.goal.x + by.x, held.goal.y - by.y * twice / self.per_db());
                self.held = Some(held);
                if by.x != 0.0 {
                    self.put_spot(band.hz, held.goal.x);
                }
                if let Some(gain) = band.gain.filter(|_| by.y != 0.0) {
                    self.hands.put(gain, held.goal.y);
                }
            }
            Phase::Up | Phase::Leave => self.held = None,
            Phase::Wheel => {
                self.here = nearest(&self.points, touch.at).unwrap_or(self.here);
                self.widen(self.here, 1.1_f32.powf(-touch.turn.y * if touch.fine { FINE } else { 1.0 }));
            }
            Phase::Over => return,
        }
        self.bend();
    }
    fn twice(&mut self, p: Point) -> bool {
        let Some(i) = nearest(&self.points, p) else { return false };
        (self.here, self.held) = (i, None);
        self.band_home(i);
        self.bend();
        true
    }
    fn key(&mut self, key: Key, fine: bool) -> bool {
        let by = if fine { 0.002 } else { 0.02 };
        let band = self.bands[self.here];
        match key {
            Key::Left => self.hands.push(band.hz, -by),
            Key::Right => self.hands.push(band.hz, by),
            Key::Up | Key::Down => {
                let Some(gain) = band.gain else { return true };
                self.hands.push(gain, if key == Key::Up { by } else { -by });
            }
            Key::Enter => self.here = (self.here + 1) % self.bands.len(),
            Key::Char('[') => self.widen(self.here, 1.0 / 1.15),
            Key::Char(']') => self.widen(self.here, 1.15),
            Key::Delete | Key::Backspace => self.band_home(self.here),
            _ => return false,
        }
        self.bend();
        true
    }
    fn set(&mut self, values: &[f32]) {
        self.hands.take(values);
        self.bend();
    }
    fn values(&self) -> &[f32] {
        &self.hands.at
    }
    fn changed(&self) -> bool {
        self.hands.changed()
    }
    fn reset(&mut self) {
        self.hands.all_home();
        self.bend();
    }
    fn says(&self) -> String {
        format!("{} {}", self.name(self.here), self.texts(self.here).join(", "))
    }
}

// ---- Compressor ----

const SQUARE: f32 = 200.0;
/// The quietest level shown (dB)
const QUIET: f32 = -60.0;

/// What a compressor does to each level. `knee` is the place of its knob, if it has one
pub fn compressor(knobs: &[Knob], knee: Option<usize>) -> Box<dyn Piece> {
    let mut it = Squeeze { hands: Hands::new(knobs), knee, sound: Compressor::default(), grow: [Spring::new(0.0); 2], held: None, here: 0, peak: 0.0, now: QUIET };
    it.bend();
    Box::new(it)
}

const THRESHOLD: usize = 0;
const RATIO: usize = 1;

struct Squeeze {
    hands: Hands,
    knee: Option<usize>,
    sound: Compressor,
    grow: [Spring; 2],
    held: Option<Held>,
    here: usize,
    peak: f32, // the loudest since the last picture
    now: f32,  // the level of the sound now (dB)
}

/// The place of a level going in and a level coming out
fn on(level: f32, out: f32) -> Point {
    let side = |db: f32| (db.max(QUIET) - QUIET) / -QUIET * SQUARE;
    at(side(level), SQUARE + 4.0 - side(out))
}

impl Squeeze {
    fn bend(&mut self) {
        let knee = self.knee.map_or(0.0, |i| self.hands.value(i));
        self.sound.set(self.hands.value(THRESHOLD), self.hands.value(RATIO), knee);
    }
    fn out(&self, level: f32) -> f32 {
        level - self.sound.curve(level)
    }
    /// The bend, and the right end
    fn points(&self) -> [Point; 2] {
        let threshold = self.hands.value(THRESHOLD).clamp(QUIET, 0.0);
        [on(threshold, self.out(threshold)), on(0.0, self.out(0.0))]
    }
    /// How far the line is above the threshold at the right end, without the knee
    fn rise(&self) -> f32 {
        -self.hands.value(THRESHOLD) / self.hands.value(RATIO).max(1.0)
    }
    fn round(&mut self, by: f32) {
        if let Some(knee) = self.knee {
            self.hands.push(knee, by);
        }
    }
    fn home(&mut self, point: usize) {
        self.hands.home(point);
        if point == THRESHOLD {
            self.knee.iter().for_each(|&knee| self.hands.home(knee));
        }
    }
}

impl Piece for Squeeze {
    fn size(&self) -> (f32, f32) {
        (SQUARE + 24.0, SQUARE + 44.0)
    }
    fn draw(&self, to: &mut Sheet) {
        for db in [-48.0, -36.0, -24.0, -12.0] {
            to.line(on(db, QUIET), on(db, 0.0), 1.0, HINT);
            to.line(on(QUIET, db), on(0.0, db), 1.0, HINT);
        }
        for db in [-48.0, -24.0, 0.0] {
            to.text(&minus(format!("{db:.0}")), at(SQUARE + 4.0, on(0.0, db).y + 4.0), MARKS, SOFT, Side::Left);
        }
        to.line(on(QUIET, QUIET), on(0.0, 0.0), 1.2, FAINT);
        to.path((0..=120).map(|i| QUIET + i as f32 * 0.5).map(|level| on(level, self.out(level))), 4.0, INK);
        if self.now > QUIET {
            let p = on(self.now, self.out(self.now));
            to.line(at(p.x, SQUARE + 4.0), p, 1.2, FAINT);
            to.dot(p, 4.0, INK);
        }
        for (p, grow) in self.points().into_iter().zip(self.grow) {
            knot(to, p, grow.at);
        }
        to.text(&self.hands.text(THRESHOLD), at(0.0, SQUARE + 32.0), NAME, INK, Side::Left);
        to.text(&format!("{:.1} : 1", self.hands.value(RATIO)), at(SQUARE, SQUARE + 32.0), NAME, INK, Side::Right);
    }
    fn step(&mut self, seconds: f32) -> bool {
        let heard = 20.0 * std::mem::take(&mut self.peak).max(1e-6).log10();
        let next = if heard > self.now { heard.min(0.0) } else { (self.now - 40.0 * seconds).max(heard).max(QUIET) }; // falls by 40 dB a second
        let moves = next != self.now;
        self.now = next;
        swell(&mut self.grow, self.held.map(|held| held.point), seconds) | moves
    }
    fn hear(&mut self, sound: &Sound) {
        self.peak = sound.left.iter().chain(sound.right).fold(self.peak, |peak, x| peak.max(x.abs()));
    }
    fn grabs(&self, p: Point) -> bool {
        nearest(&self.points(), p).is_some()
    }
    fn touch(&mut self, touch: &Touch) {
        match touch.phase {
            Phase::Down => {
                if let Some(point) = nearest(&self.points(), touch.at) {
                    self.here = point;
                    // for the threshold, the goal is how far the finger went each way. For the ratio, its y is the level at the right end
                    let goal = if point == THRESHOLD { at(0.0, 0.0) } else { at(0.0, self.rise()) };
                    self.held = Some(Held { point, last: touch.at, goal, from: self.hands.value(THRESHOLD) });
                }
            }
            Phase::Move => {
                let Some(mut held) = self.held else { return };
                let by = held.moved(touch);
                let db = -QUIET / SQUARE;
                if held.point == THRESHOLD {
                    // The bend is on the diagonal, so right and up are the same. Along the diagonal they count once, and against each other they
                    // cancel out. Counted from the press: in small steps, the finger goes now one way and now the other
                    held.goal = at(held.goal.x + by.x, held.goal.y - by.y);
                    let Point { x, y } = held.goal;
                    let along = if x * y < 0.0 { x + y } else if x.abs() > y.abs() { x } else { y };
                    self.hands.put(THRESHOLD, held.from + along * db);
                } else {
                    held.goal.y -= by.y * db;
                    let over = -self.hands.value(THRESHOLD);
                    if over > 0.0 && by.y != 0.0 {
                        self.hands.put(RATIO, over / held.goal.y.max(1e-3));
                    }
                }
                self.held = Some(held);
            }
            Phase::Up | Phase::Leave => self.held = None,
            Phase::Wheel => self.round(-touch.turn.y * if touch.fine { 0.02 * FINE } else { 0.02 }),
            Phase::Over => return,
        }
        self.bend();
    }
    fn twice(&mut self, p: Point) -> bool {
        let Some(point) = nearest(&self.points(), p) else { return false };
        (self.here, self.held) = (point, None);
        self.home(point);
        self.bend();
        true
    }
    fn key(&mut self, key: Key, fine: bool) -> bool {
        let by = if fine { 0.002 } else { 0.02 };
        match key {
            Key::Left => self.hands.push(THRESHOLD, -by),
            Key::Right => self.hands.push(THRESHOLD, by),
            Key::Up => self.hands.push(RATIO, -by), // up is where the line goes
            Key::Down => self.hands.push(RATIO, by),
            Key::Char('[') => self.round(-by),
            Key::Char(']') => self.round(by),
            _ => return false,
        }
        self.bend();
        true
    }
    fn set(&mut self, values: &[f32]) {
        self.hands.take(values);
        self.bend();
    }
    fn values(&self) -> &[f32] {
        &self.hands.at
    }
    fn changed(&self) -> bool {
        self.hands.changed()
    }
    fn reset(&mut self) {
        self.hands.all_home();
        self.bend();
    }
    fn says(&self) -> String {
        (0..self.hands.knobs.len()).map(|i| self.hands.named(i)).collect::<Vec<_>>().join(", ")
    }
}

// ---- The shape of a note ----

const TOP: f32 = 14.0;
const FOOT: f32 = 236.0;

/// Which knobs the shape of a note has: their places in `OwnInfo::params`
#[derive(Clone, Copy, Debug, Default)]
pub struct Stages {
    pub attack: Option<usize>,
    pub decay: Option<usize>,
    pub sustain: Option<usize>,
    pub release: Option<usize>,
}

/// The shape of a note. The longer a time, the further right its point
pub fn envelope(knobs: &[Knob], stages: Stages, wide: f32) -> Box<dyn Piece> {
    Box::new(Shape { hands: Hands::new(knobs), stages, wide, grow: [Spring::new(0.0); 3], held: None, here: 0 })
}

struct Shape {
    hands: Hands,
    stages: Stages,
    wide: f32,
    grow: [Spring; 3],
    held: Option<Held>,
    here: usize, // the knob that the keys move
}

/// A point that can be dragged: where it is, the knob sideways, the knob up and down
type Corner = (Point, usize, Option<usize>);

impl Shape {
    /// How long a time is at the most, and how long the note is held
    fn lengths(&self) -> (f32, f32) {
        let times = [self.stages.attack, self.stages.decay, self.stages.release].iter().flatten().count() as f32;
        let held = if self.is_held() { self.wide * if times > 2.0 { 0.2 } else { 0.27 } } else { 0.0 };
        (((self.wide - 12.0 - held) / times.max(1.0)).min(self.wide * 0.5), held)
    }
    /// With a decay and nothing to hold, the note is over after the decay
    fn is_held(&self) -> bool {
        self.stages.decay.is_none() || self.stages.sustain.is_some()
    }
    fn far(&self, knob: Option<usize>) -> f32 {
        let most = self.lengths().0;
        knob.map_or(0.0, |i| mix(most * 0.12, most, self.hands.at[i]))
    }
    /// The level while the key is down, as a height
    fn level(&self) -> f32 {
        let level = match self.stages {
            Stages { sustain: Some(i), .. } => self.hands.at[i],
            Stages { decay: Some(_), .. } => 0.0,
            _ => 1.0,
        };
        mix(FOOT, TOP, level)
    }
    /// Where the attack, the decay, the held part and the release end
    fn ends(&self) -> [Point; 4] {
        let up = self.far(self.stages.attack);
        let down = up + self.far(self.stages.decay);
        let held = down + self.lengths().1;
        [at(up, TOP), at(down, self.level()), at(held, self.level()), at(held + self.far(self.stages.release), FOOT)]
    }
    fn corners(&self) -> Vec<Corner> {
        let ([up, down, _, gone], Stages { attack, decay, sustain, release }) = (self.ends(), self.stages);
        let all = [attack.map(|i| (up, i, None)), decay.map(|i| (down, i, sustain)), release.map(|i| (gone, i, None))];
        all.into_iter().flatten().collect()
    }
    fn places(&self) -> Vec<Point> {
        self.corners().iter().map(|corner| corner.0).collect()
    }
    /// How far a knob goes for one pixel
    fn pace(&self) -> f32 {
        1.0 / (self.lengths().0 * 0.88)
    }
}

impl Piece for Shape {
    fn size(&self) -> (f32, f32) {
        (self.wide, 280.0)
    }
    fn draw(&self, to: &mut Sheet) {
        to.line(at(0.0, FOOT), at(self.wide, FOOT), 1.2, FAINT);
        let [up, down, held, gone] = self.ends();
        let bend = |a: Point, b: Point, rises: bool| {
            (0..=24).map(|i| i as f32 / 24.0).map(move |t| {
                let way = if rises { 1.0 - (1.0 - t).powi(2) } else { (1.0 - (-3.6 * t).exp()) / 0.972_68 };
                at(mix(a.x, b.x, t), mix(a.y, b.y, way))
            })
        };
        for p in [up, held] {
            if p.x > 0.0 && p.y < FOOT {
                to.line(at(p.x, FOOT), p, 1.0, HINT);
            }
        }
        let mut line = vec![at(0.0, FOOT)];
        line.extend(bend(at(0.0, FOOT), up, true));
        if self.stages.decay.is_some() {
            line.extend(bend(up, down, false));
        }
        line.push(held);
        line.extend(bend(held, gone, false));
        line.dedup(); // without a knob for it, a stage has no length
        to.path(line, 4.0, INK);
        for ((p, ..), grow) in self.corners().into_iter().zip(self.grow) {
            knot(to, p, grow.at);
        }
        let (count, room) = (self.hands.knobs.len(), self.wide / self.hands.knobs.len() as f32 - 8.0);
        for i in 0..count {
            let side = if i == 0 { Side::Left } else if i + 1 == count { Side::Right } else { Side::Middle };
            let x = if i == 0 { 0.0 } else { self.wide * i as f32 / (count - 1) as f32 };
            to.fitted(&self.hands.named(i), at(x, 268.0), NAME, INK, side, room);
        }
    }
    fn step(&mut self, seconds: f32) -> bool {
        swell(&mut self.grow, self.held.map(|held| held.point), seconds)
    }
    fn grabs(&self, p: Point) -> bool {
        nearest(&self.places(), p).is_some()
    }
    fn touch(&mut self, touch: &Touch) {
        match touch.phase {
            Phase::Down => {
                if let Some(point) = nearest(&self.places(), touch.at) {
                    let (_, time, level) = self.corners()[point];
                    self.here = time;
                    self.held = Some(Held { point, last: touch.at, goal: at(self.hands.at[time], level.map_or(0.0, |i| self.hands.at[i])), from: 0.0 });
                }
            }
            Phase::Move => {
                let Some(mut held) = self.held else { return };
                let by = held.moved(touch);
                held.goal = at(held.goal.x + by.x * self.pace(), held.goal.y - by.y / (FOOT - TOP));
                self.held = Some(held);
                let (_, time, level) = self.corners()[held.point];
                self.hands.at[time] = held.goal.x.clamp(0.0, 1.0);
                if let Some(level) = level {
                    self.hands.at[level] = held.goal.y.clamp(0.0, 1.0);
                }
            }
            Phase::Up | Phase::Leave => self.held = None,
            Phase::Wheel => {
                let knob = nearest(&self.places(), touch.at).map_or(self.here, |point| self.corners()[point].1);
                self.here = knob;
                self.hands.push(knob, -touch.turn.y * if touch.fine { 0.02 * FINE } else { 0.02 });
            }
            Phase::Over => {}
        }
    }
    fn twice(&mut self, p: Point) -> bool {
        let Some(point) = nearest(&self.places(), p) else { return false };
        let (_, time, level) = self.corners()[point];
        (self.here, self.held) = (time, None);
        self.hands.home(time);
        level.iter().for_each(|&level| self.hands.home(level));
        true
    }
    fn key(&mut self, key: Key, fine: bool) -> bool {
        let by = if fine { 0.002 } else { 0.02 };
        match key {
            Key::Left | Key::Down => self.hands.push(self.here, -by),
            Key::Right | Key::Up => self.hands.push(self.here, by),
            Key::Enter => self.here = (self.here + 1) % self.hands.knobs.len(),
            Key::Delete | Key::Backspace => self.hands.home(self.here),
            _ => return false,
        }
        true
    }
    fn set(&mut self, values: &[f32]) {
        self.hands.take(values);
    }
    fn values(&self) -> &[f32] {
        &self.hands.at
    }
    fn changed(&self) -> bool {
        self.hands.changed()
    }
    fn reset(&mut self) {
        self.hands.all_home();
    }
    fn says(&self) -> String {
        (0..self.hands.knobs.len()).map(|i| self.hands.named(i)).collect::<Vec<_>>().join(", ")
    }
}

// ---- A keyboard ----

/// One white key (pixels)
const WHITE: f32 = 26.0;
const LONG: f32 = 88.0;
const SHORT: f32 = 54.0;
/// How many white keys are between this one and the C below, for each of the 12, and whether it is black
const ROW: [(u8, bool); 12] = [(0, false), (0, true), (1, false), (1, true), (2, false), (3, false), (3, true), (4, false), (4, true), (5, false), (5, true), (6, false)];
const MIDDLE_C: u8 = 60;

/// A keyboard to play with the mouse. It also shows the keys that come from the host
pub fn keyboard(wide: f32) -> Box<dyn Piece> {
    let whites = ((wide / WHITE).round() as u8).clamp(7, 70);
    Box::new(Board { whites, low: MIDDLE_C - 12 * (whites / 7).div_ceil(2).min(5), lit: [0; 4], down: None, asks: Vec::new(), turned: 0.0, fresh: false })
}

struct Board {
    whites: u8,
    low: u8, // the lowest key, always a C
    lit: [u32; 4],
    down: Option<u8>,
    asks: Vec<Ask>,
    turned: f32,
    fresh: bool,
}

impl Board {
    fn long(&self) -> f32 {
        f32::from(self.whites) * WHITE
    }
    /// The keys that are shown, with what is taken up by each. Black ones come last: they lie on top
    fn keys(&self) -> Vec<(u8, bool, Area)> {
        let mut keys: Vec<_> = (self.low..=127).map(|key| {
            let (octave, (row, black)) = ((key - self.low) / 12, ROW[usize::from(key % 12)]);
            let x = f32::from(octave * 7 + row) * WHITE;
            (key, black, if black { Area::of(x + WHITE * 0.7, 0.0, WHITE * 0.6, SHORT) } else { Area::of(x, 0.0, WHITE, LONG) })
        }).take_while(|(.., area)| area.x0 + WHITE * 0.5 < self.long()).filter(|(_, black, area)| !black || area.x1 < self.long()).collect();
        keys.sort_by_key(|(_, black, _)| *black);
        keys
    }
    /// The key there, and how hard it is pressed: the closer to its front, the harder
    fn find(&self, p: Point) -> Option<(u8, f32)> {
        let keys = self.keys();
        let (key, _, area) = keys.iter().rev().find(|(.., area)| (area.x0..area.x1).contains(&p.x) && (area.y0..area.y1).contains(&p.y))?;
        Some((*key, mix(0.35, 1.0, p.y / area.y1)))
    }
    fn lift(&mut self) {
        self.asks.extend(self.down.take().map(|key| Ask::Play(key, None)));
    }
    fn is_lit(&self, key: u8) -> bool {
        self.down == Some(key) || self.lit[usize::from(key / 32)] >> (key % 32) & 1 == 1
    }
    fn press(&mut self, p: Point) {
        if let Some((key, force)) = self.find(p).filter(|(key, _)| self.down != Some(*key)) {
            self.lift();
            self.down = Some(key);
            self.asks.push(Ask::Play(key, Some(force)));
        }
    }
}

impl Piece for Board {
    fn size(&self) -> (f32, f32) {
        (self.long(), LONG + 24.0)
    }
    fn draw(&self, to: &mut Sheet) {
        let (keys, long) = (self.keys(), self.long());
        for (key, _, area) in keys.iter().filter(|(_, black, _)| !black) {
            if self.is_lit(*key) {
                to.block(Area::of(area.x0 + 1.0, LONG - 62.0, WHITE - 2.0, 62.0), INK.times(0.75));
            }
            to.line(at(area.x0, 0.0), at(area.x0, LONG), 1.0, FAINT);
            if key % 12 == 0 {
                to.text(&format!("C{}", i16::from(key / 12) - 1), at(area.x0 + 3.0, LONG + 18.0), MARKS, SOFT, Side::Left);
            }
        }
        to.line(at(long, 0.0), at(long, LONG), 1.0, FAINT);
        to.line(at(0.0, LONG), at(long, LONG), 3.0, INK);
        for (key, _, area) in keys.iter().filter(|(_, black, _)| *black) {
            to.block(Area::of(area.x0 - 1.5, 0.0, area.x1 - area.x0 + 3.0, SHORT + 1.5), GROUND);
            to.block(*area, INK);
            if self.is_lit(*key) {
                to.block(Area::of(area.x0 + 3.0, 12.0, area.x1 - area.x0 - 6.0, SHORT - 15.0), GROUND.times(0.75));
            }
        }
        to.line(at(0.0, 0.0), at(long, 0.0), 1.6, INK);
    }
    fn step(&mut self, _: f32) -> bool {
        std::mem::take(&mut self.fresh)
    }
    fn told(&mut self, host: &Host) {
        self.fresh |= self.lit != host.lit;
        self.lit = host.lit;
    }
    fn grabs(&self, p: Point) -> bool {
        self.find(p).is_some()
    }
    fn touch(&mut self, touch: &Touch) {
        match touch.phase {
            Phase::Down => self.press(touch.at),
            // once on the keys, the finger slides from one to the next, even when it is a little above or below them
            Phase::Move if self.down.is_some() => self.press(at(touch.at.x, touch.at.y.clamp(0.0, LONG - 1.0))),
            Phase::Up | Phase::Leave => self.lift(),
            // another octave. Not with a key down: it would be another key
            Phase::Wheel if self.down.is_none() => {
                self.turned -= touch.turn.y;
                if self.turned.abs() >= 1.0 {
                    let to = i16::from(self.low) + if self.turned > 0.0 { 12 } else { -12 };
                    let most = 120 - 12 * i16::from(self.whites.div_ceil(7) - 1);
                    (self.low, self.turned) = (to.clamp(0, most.max(0)) as u8, 0.0);
                }
            }
            Phase::Move | Phase::Over | Phase::Wheel => {}
        }
    }
    fn twice(&mut self, p: Point) -> bool {
        self.press(p); // two notes, and nothing to put back
        true
    }
    fn ask(&mut self) -> Option<Ask> {
        if self.asks.is_empty() { None } else { Some(self.asks.remove(0)) }
    }
    fn says(&self) -> String {
        "Keyboard".into()
    }
}

// ---- A and B ----

const CELL: f32 = 44.0;
const COPY: f32 = 2.0 * CELL + 28.0;

/// Two states of all the knobs, to compare them
pub fn compare() -> Box<dyn Piece> {
    Box::new(Sides { second: false, line: Spring::new(0.0), asks: Vec::new() })
}

struct Sides {
    second: bool,
    line: Spring,
    asks: Vec<Ask>,
}

impl Sides {
    fn press(&mut self, p: Point) {
        if p.x < 2.0 * CELL {
            self.asks.push(Ask::Side(p.x >= CELL));
        } else if p.x >= COPY - 8.0 {
            self.asks.push(Ask::Copy);
        }
    }
}

impl Piece for Sides {
    fn size(&self) -> (f32, f32) {
        (COPY + 68.0, 34.0)
    }
    fn draw(&self, to: &mut Sheet) {
        for (i, name) in ["A", "B"].into_iter().enumerate() {
            let shade = if self.second == (i == 1) { INK } else { SOFT };
            to.text(name, at((i as f32 + 0.5) * CELL, 16.0), NAME, shade, Side::Middle);
        }
        to.line(at(0.0, 30.0), at(2.0 * CELL, 30.0), 1.2, FAINT);
        let x = self.line.at * CELL;
        to.line(at(x, 30.0), at(x + CELL, 30.0), 4.0, INK);
        to.text(if self.second { "Copy to A" } else { "Copy to B" }, at(COPY, 16.0), NAME, SOFT, Side::Left);
    }
    fn step(&mut self, seconds: f32) -> bool {
        self.line.go(f32::from(self.second), 0.03, 0.004, seconds)
    }
    fn told(&mut self, host: &Host) {
        self.second = host.second;
    }
    fn grabs(&self, p: Point) -> bool {
        p.x < 2.0 * CELL || p.x >= COPY - 8.0
    }
    fn touch(&mut self, touch: &Touch) {
        if touch.phase == Phase::Down {
            self.press(touch.at);
        }
    }
    fn twice(&mut self, p: Point) -> bool {
        self.press(p);
        true
    }
    fn key(&mut self, key: Key, _: bool) -> bool {
        self.asks.push(match key {
            Key::Left => Ask::Side(false),
            Key::Right => Ask::Side(true),
            Key::Enter => Ask::Side(!self.second),
            Key::Char('c' | 'C') => Ask::Copy,
            _ => return false,
        });
        true
    }
    fn ask(&mut self) -> Option<Ask> {
        if self.asks.is_empty() { None } else { Some(self.asks.remove(0)) }
    }
    fn says(&self) -> String {
        if self.second { "B" } else { "A" }.into()
    }
}
