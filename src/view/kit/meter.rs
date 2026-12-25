//! Meters. They turn the sound that is playing into the thickness and length of lines

use super::ear::{BANDS, Ear, band_hertz};
use crate::dsp::{Loudness as Measure, Part};
use crate::effect::Setup;
use super::{Entry, LARGE, digits};
use crate::view::Type;
use crate::view::gauge::{Gauge, Reads, Scale};
use crate::view::line::{Area, Point, at};
use crate::view::motion::{Spring, mix, span};
use crate::view::piece::{Key, Phase, Piece, Sound, Touch, around};
use crate::view::sheet::{ALARM, FAINT, HINT, INK, MARKS, NAME, SOFT, Sheet, Side, UNIT, VALUE};
use std::f32::consts::{PI, TAU};

pub const ALL: &[Entry] = &[
    Entry { name: ["Peak", "ピーク"], say: ["Fast up, slow down. Red means it clipped; tap to clear", "速く上がり、ゆっくり下がる。赤は割れた印"], make: || Box::new(Peak::new()) },
    Entry { name: ["Swell meter", "太るメーター"], say: ["Thick where the sound spends its time", "音がいた時間だけ、太くなる"], make: || Box::new(Swell::new()) },
    Entry { name: ["Reduction", "下げ幅"], say: ["Hangs from the top, and leaves a trail", "上から下がり、跡を残す"], make: || Box::new(Reduction::new()) },
    Entry { name: ["Needle", "針"], say: ["Slow like the old ones: 300 ms", "300 ミリ秒でゆっくり動く"], make: || Box::new(Needle::new()) },
    Entry { name: ["Ladder", "はしご"], say: ["Each rung grows as the level climbs", "上がるほど、段が大きくなる"], make: || Box::new(Ladder::new()) },
    Entry { name: ["Correlation", "そろい具合"], say: ["Right is mono safe, left will cancel", "右ならモノでも安全、左だと消える"], make: || Box::new(Correlation::new()) },
    Entry { name: ["Scope", "ひろがり"], say: ["Left against right, drawn as one line", "左と右を、1 本の線で"], make: || Box::new(Scope::default()) },
    Entry { name: ["Notes", "12 の音"], say: ["Which of the twelve notes are ringing", "12 の音の、どれが鳴っているか"], make: || Box::new(Notes::new()) },
    Entry { name: ["Stage", "置き場所"], say: ["Low in the middle, high outside, left to right", "低い音は内側、高い音は外側"], make: || Box::new(Stage::new()) },
    Entry { name: ["Tuner", "調律"], say: ["Tap to pluck the next string", "押すと、次の弦をはじく"], make: || Box::new(Tuner::new()) },
    Entry { name: ["Loudness", "聞こえる大きさ"], say: ["Tap a target. The big number is the last 3 seconds", "目標を選べる。大きな数字は直前の 3 秒"], make: || Box::new(Loudness::new(LARGE)) },
    Entry { name: ["Spectrum", "周波数"], say: ["The faint line remembers the loudest. Tap to forget", "薄い線は、いちばん大きかった所"], make: || Box::new(Spectrum::new(LARGE)) },
    Entry { name: ["History", "これまで"], say: ["The last six seconds. Hold to freeze", "直前の 6 秒。押している間は止まる"], make: || Box::new(History::new(LARGE)) },
    Entry { name: ["Spectrogram", "音の写真"], say: ["Time across, pitch up. Hold to freeze", "横が時間、縦が高さ。押すと止まる"], make: || Box::new(Spectrogram::new(LARGE)) },
];

/// How wide the wide ones are at their narrowest. Three columns of the window, and the space left and right. If the row has room, the window widens them
const BROAD: f32 = 382.0;

/// The looks that a product can use in its window. In parentheses, the left and right ends of what is drawn, used to line it up with the columns of the window
macro_rules! gauges {
    ($($name:ident $word:literal $reads:ident ($from:expr, $to:expr) $make:expr;)*) => {
        $(pub const $name: Gauge = Gauge { name: $word, reads: Reads::$reads, area: ($from, $to), make: $make };)*
    };
}
gauges! {
    PEAK "peak" Sound (51.0, 149.0) |_| Box::new(Peak { lift: 0.0, side: Some(51.0), ..Peak::new() });
    SWELL "swell" Sound (51.0, 149.0) |_| Box::new(Swell::new());
    NEEDLE "needle" Sound (13.0, 147.0) |_| Box::new(Needle::new());
    LADDER "ladder" Sound (10.0, 150.0) |_| Box::new(Ladder::new());
    CORRELATION "correlation" Sound (10.0, 150.0) |_| Box::new(Correlation::new());
    SCOPE "scope" Sound (16.0, 144.0) |_| Box::new(Scope::default());
    NOTES "notes" Sound (13.0, 147.0) |_| Box::new(Notes::new());
    STAGE "stage" Sound (-14.0, 174.0) |_| Box::new(Stage::new());
    LOUDNESS "loudness" Sound (16.0, BROAD - 16.0) |scale| Box::new(Loudness::new(scale.wide));
    SPECTRUM "spectrum" Sound (16.0, BROAD - 16.0) |scale| Box::new(Spectrum::new(scale.wide));
    HISTORY "history" Sound (16.0, BROAD - 16.0) |scale| Box::new(History::new(scale.wide));
    SPECTROGRAM "spectrogram" Sound (16.0, BROAD - 16.0) |scale| Box::new(Spectrogram::new(scale.wide));
    REDUCTION "reduction" Drop (31.0, 129.0) |scale| Box::new(Reduction { max: scale.max, key: None, side: Some(31.0), plot: (56.0, 129.0), ..Reduction::new() });
    TRACE "trace" Value (16.0, BROAD - 16.0) |scale| Box::new(Trace::new(*scale));
    LEVEL "level" Value (31.0, 129.0) |scale| Box::new(Level::new(*scale));
}

macro_rules! wide {
    ($high:expr) => {
        fn size(&self) -> (f32, f32) {
            (self.wide, $high)
        }
    };
}

const FLOOR: f32 = -60.0;

fn db(v: f32) -> f32 {
    20.0 * v.max(1.0e-6).log10()
}
fn top(side: &[f32]) -> f32 {
    side.iter().fold(0.0, |p, x| p.max(x.abs()))
}
/// The number below a meter
fn beneath(to: &mut Sheet, text: &str, side: Option<f32>) {
    to.text(text, at(side.unwrap_or(80.0), 180.0), NAME, INK, if side.is_some() { Side::Left } else { Side::Middle });
}
/// A number on a scale. Decimals only when there are any
fn brief(v: f32) -> String {
    let text = format!("{v:.1}");
    text.strip_suffix(".0").unwrap_or(&text).replace('-', "−")
}
/// A number, written with a minus sign
fn signed(v: f32) -> String {
    digits(v).replace('-', "−")
}

macro_rules! meter {
    ($size:expr) => {
        fn size(&self) -> (f32, f32) {
            $size
        }
    };
}

// ---- Peak

struct Peak {
    level: [f32; 2],
    hold: [(f32, f32); 2], // the level, and the seconds left to hold it
    clip: bool,
    side: Option<f32>, // the left edge of the numbers. Centered if there is none
    lift: f32, // the sample sound never goes over 0 dB, so lift it a little to show it clipping too
}

impl Peak {
    fn new() -> Self {
        Peak { level: [FLOOR; 2], hold: [(FLOOR, 0.0); 2], clip: false, side: None, lift: 0.6 }
    }
}

impl Piece for Peak {
    meter!((160.0, 190.0));
    fn draw(&self, to: &mut Sheet) {
        let y = |db: f32| mix(158.0, 26.0, ((db - FLOOR) / 66.0).clamp(0.0, 1.0));
        for db in [6.0, 0.0, -6.0, -18.0, -36.0, -60.0] {
            to.line(at(88.0, y(db)), at(94.0, y(db)), 1.2, FAINT);
            to.text(&format!("{db:.0}").replace('-', "−"), at(101.0, y(db) + 4.0), MARKS, SOFT, Side::Left);
        }
        for i in 0..2 {
            let x = 56.0 + 18.0 * i as f32;
            to.line(at(x, y(FLOOR)), at(x, y(6.0)), 1.2, FAINT);
            to.line(at(x, y(FLOOR)), at(x, y(self.level[i])), 10.0, INK);
            let h = self.hold[i].0;
            if h > FLOOR + 1.0 {
                to.line(at(x - 5.0, y(h)), at(x + 5.0, y(h)), 2.6, if h > 0.0 { ALARM } else { INK });
            }
        }
        if self.clip {
            to.block(Area { x0: 51.0, x1: 79.0, y0: 14.0, y1: 20.0 }, ALARM);
        }
        let most = self.hold[0].0.max(self.hold[1].0);
        let most = if most > FLOOR { signed(most) } else { "−∞".into() };
        beneath(to, &format!("{most} dB"), self.side);
    }
    fn step(&mut self, seconds: f32) -> bool {
        for i in 0..2 {
            self.level[i] = (self.level[i] - seconds * 26.0).max(FLOOR);
            let (h, wait) = &mut self.hold[i];
            *wait -= seconds;
            if *wait < 0.0 {
                *h = (*h - seconds * 18.0).max(self.level[i]);
            }
        }
        true
    }
    fn hear(&mut self, sound: &Sound) {
        for (i, side) in [sound.left, sound.right].into_iter().enumerate() {
            let now = db(top(side)) + self.lift;
            self.level[i] = self.level[i].max(now);
            if now >= self.hold[i].0 {
                self.hold[i] = (now, 1.2);
            }
            self.clip |= now > if self.lift > 0.0 { 0.4 } else { 0.0 };
        }
    }
    fn touch(&mut self, touch: &Touch) {
        self.clip &= touch.phase != Phase::Down;
    }
    // The clip mark is something that was measured. It is not a setting, so it does not count as a change
    fn reset(&mut self) {
        self.clip = false;
    }
    fn says(&self) -> String {
        format!("Peak {:.1} dB", self.hold[0].0.max(self.hold[1].0))
    }
}

// ---- Swell meter

const LEVELS: usize = 60;

struct Swell {
    seen: [f32; LEVELS],
}

impl Swell {
    fn new() -> Self {
        Swell { seen: [0.0; LEVELS] }
    }
}

impl Piece for Swell {
    meter!((160.0, 190.0));
    fn draw(&self, to: &mut Sheet) {
        let y = |i: f32| 162.0 - 140.0 * i / LEVELS as f32;
        to.line(at(80.0, y(0.0)), at(80.0, y(LEVELS as f32)), 1.2, FAINT);
        for db in [0, -12, -24, -48] {
            to.line(at(120.0, y((db + 60) as f32)), at(126.0, y((db + 60) as f32)), 1.2, FAINT);
            to.text(&format!("{db}").replace('-', "−"), at(132.0, y((db + 60) as f32) + 4.0), MARKS, SOFT, Side::Left);
        }
        // How long it was above that level
        let total = self.seen.iter().sum::<f32>().max(1.0e-6);
        let mut above = total;
        let points: Vec<_> = self.seen.iter().enumerate().map(|(i, &t)| {
            let point = (at(80.0, y(i as f32)), 58.0 * (above / total).max(0.0));
            above -= t;
            point
        }).take_while(|p| p.1 > 0.12).collect();
        to.taper(points, INK);
    }
    fn step(&mut self, seconds: f32) -> bool {
        let fall = (-seconds / 0.3).exp();
        self.seen.iter_mut().for_each(|t| *t *= fall);
        true
    }
    fn hear(&mut self, sound: &Sound) {
        for (l, r) in sound.left.iter().zip(sound.right) {
            self.seen[(db(l.abs().max(r.abs())) + 60.0).clamp(0.0, 59.0) as usize] += 1.0 / sound.rate;
        }
    }
}

// ---- Reduction

struct Reduction {
    key: Option<f32>, // in the sample, made from the level of the sound that arrives. In a product, the value that arrives is used as it is
    over: f32,
    max: f32,
    side: Option<f32>,
    plot: (f32, f32), // the left and right ends of where the line is drawn
    now: Spring,
    past: Vec<f32>,
    rest: f32,
}

impl Reduction {
    fn new() -> Self {
        Reduction { key: Some(0.0), over: 0.0, max: 18.0, side: None, plot: (38.0, 144.0), now: Spring::new(0.0), past: vec![0.0; 48], rest: 0.0 }
    }
}

impl Piece for Reduction {
    meter!((160.0, 190.0));
    fn draw(&self, to: &mut Sheet) {
        let (left, right) = self.plot;
        let y = |v: f32| 30.0 + 124.0 * (v / self.max).clamp(0.0, 1.0);
        for v in [0.0, 1.0 / 6.0, 1.0 / 3.0, 2.0 / 3.0, 1.0].map(|v| v * self.max) {
            to.line(at(left, y(v)), at(right, y(v)), 1.0, HINT);
            to.text(&if v == 0.0 { "0".into() } else { format!("−{}", brief(v)) }, at(left - 6.0, y(v) + 4.0), MARKS, SOFT, Side::Right);
        }
        // The trail so far. Its right end joins the bold line of now
        let n = self.past.len() as f32;
        let x = |i: f32| left + (right - 12.0 - left) * (i + 1.0 - self.rest / 0.05) / n;
        let points = self.past.iter().enumerate().map(|(i, &v)| at(x(i as f32).max(left), y(v)));
        to.path(points, 1.8, INK);
        to.line(at(right - 6.0, y(0.0)), at(right - 6.0, y(self.now.at.max(0.1))), 12.0, INK);
        let now = if self.now.at < 0.05 { "0".into() } else { format!("−{}", digits(self.now.at)) };
        beneath(to, &format!("{now} dB"), self.side);
    }
    fn step(&mut self, seconds: f32) -> bool {
        let over = self.key.map_or(self.over, |env| (db(env) + 20.0).max(0.0) * 0.75);
        self.now.go(over, if over > self.now.at { 0.008 } else { 0.05 }, 0.01, seconds);
        self.rest += seconds;
        while self.rest > 0.05 {
            self.rest -= 0.05;
            self.past.rotate_left(1);
            if let Some(last) = self.past.last_mut() {
                *last = self.now.at;
            }
        }
        true
    }
    fn hear(&mut self, sound: &Sound) {
        let Some(env) = &mut self.key else {
            // The deepest place since the last frame
            self.over = sound.left.iter().copied().filter(|v| v.is_finite()).reduce(f32::max).unwrap_or(self.over);
            return;
        };
        for (l, r) in sound.left.iter().zip(sound.right) {
            let x = l.abs().max(r.abs());
            *env += (x - *env) * if x > *env { 0.02 } else { 0.000_25 };
        }
    }
    fn says(&self) -> String {
        format!("Reduction {:.1} dB", self.now.at)
    }
}

// ---- Needle

struct Needle {
    mean: f32,
    turn: Spring,
}

impl Needle {
    fn new() -> Self {
        Needle { mean: 0.0, turn: Spring::new(0.0) }
    }
    /// Where it is on the scale. Straight with the voltage, the same as on old VU meters
    fn place(vu: f32) -> f32 {
        (10.0_f32.powf(vu / 20.0) / 10.0_f32.powf(3.0 / 20.0)).clamp(0.0, 1.05)
    }
}

impl Piece for Needle {
    meter!((160.0, 150.0));
    fn draw(&self, to: &mut Sheet) {
        let foot = at(80.0, 128.0);
        let turn = |v: f32| (v - 0.5) * 0.25;
        let r = 80.0;
        to.arc(foot, r, turn(0.0), turn(Self::place(0.0)), 1.4, INK);
        to.arc(foot, r + 1.4, turn(Self::place(0.0)), turn(1.0), 4.2, INK);
        for vu in [-20_i32, -10, -7, -5, -3, 0, 3] {
            let v = turn(Self::place(vu as f32));
            to.line(around(foot, r, v), around(foot, r + 7.0, v), 1.4, INK);
            let p = around(foot, r + 16.0, v);
            to.text(&vu.abs().to_string(), at(p.x, p.y + 4.0), MARKS, SOFT, Side::Middle);
        }
        let v = turn(self.turn.at.max(0.0));
        to.taper([(around(foot, 22.0, v), 5.0), (around(foot, r - 3.0, v), 1.2)], INK);
        to.text("VU", at(80.0, 126.0), NAME, INK, Side::Middle);
    }
    fn step(&mut self, seconds: f32) -> bool {
        // 0 VU is −14 dB here
        let vu = db(self.mean * PI * 0.5 / 2.0_f32.sqrt()) + 14.0;
        self.turn.swing(Self::place(vu), 1.4, 0.09, 0.0008, seconds);
        true
    }
    fn hear(&mut self, sound: &Sound) {
        for (l, r) in sound.left.iter().zip(sound.right) {
            self.mean += ((l.abs() + r.abs()) * 0.5 - self.mean) / (0.05 * sound.rate);
        }
    }
}

// ---- Ladder

struct Ladder {
    level: [f32; 2],
    pops: [[f32; 14]; 2],
}

impl Ladder {
    fn new() -> Self {
        Ladder { level: [FLOOR; 2], pops: [[0.0; 14]; 2] }
    }
}

impl Piece for Ladder {
    meter!((160.0, 84.0));
    fn draw(&self, to: &mut Sheet) {
        for (pops, y, way) in [(&self.pops[0], 34.0, -1.0), (&self.pops[1], 38.0, 1.0)] {
            for (i, &on) in pops.iter().enumerate() {
                let x = 20.0 + 9.2 * i as f32;
                let high = 5.0 + 1.2 * i as f32;
                let shade = if i == 13 && on > 0.4 { ALARM } else { INK.times(0.2 + 0.8 * on.min(1.0)) };
                to.line(at(x, y), at(x, y + way * high * (0.6 + 0.4 * on)), 5.0, shade);
            }
        }
        for (i, text) in [(0, "−40"), (4, "−24"), (8, "−12"), (12, "0")] {
            to.text(text, at(20.0 + 9.2 * i as f32, 74.0), MARKS, SOFT, Side::Middle);
        }
    }
    fn step(&mut self, seconds: f32) -> bool {
        for side in 0..2 {
            self.level[side] = (self.level[side] - 34.0 * seconds).max(FLOOR);
            for i in 0..14 {
                let need = [-40.0, -36.0, -32.0, -28.0, -24.0, -20.0, -17.0, -14.0, -11.0, -8.0, -5.5, -3.0, -1.0, 1.0][i];
                let goal = f32::from(self.level[side] >= need);
                self.pops[side][i] += (goal - self.pops[side][i]) * (1.0 - (-seconds / if goal > 0.5 { 0.012 } else { 0.05 }).exp());
            }
        }
        true
    }
    fn hear(&mut self, sound: &Sound) {
        for (i, side) in [sound.left, sound.right].into_iter().enumerate() {
            self.level[i] = self.level[i].max(db(top(side)) + 1.5);
        }
    }
}

// ---- Correlation

struct Correlation {
    sums: [f32; 3],
    now: Spring,
    slow: Spring,
}

impl Correlation {
    fn new() -> Self {
        Correlation { sums: [0.0; 3], now: Spring::new(1.0), slow: Spring::new(1.0) }
    }
}

impl Piece for Correlation {
    meter!((160.0, 84.0));
    fn draw(&self, to: &mut Sheet) {
        let x = |v: f32| 80.0 + 60.0 * v;
        to.line(at(x(-1.0), 38.0), at(x(1.0), 38.0), 1.2, FAINT);
        for v in [-1.0, 0.0, 1.0] {
            to.line(at(x(v), 32.0), at(x(v), 44.0), 1.2, FAINT);
        }
        // The range it went through lately becomes a bold line
        let (a, b) = (self.now.at.min(self.slow.at), self.now.at.max(self.slow.at));
        to.line(at(x(a), 38.0), at(x(b), 38.0), 6.5, if a < 0.0 { ALARM } else { INK });
        to.line(at(x(self.now.at), 25.0), at(x(self.now.at), 51.0), 3.0, INK);
        to.text("−1", at(x(-1.0), 72.0), MARKS, SOFT, Side::Middle);
        to.text("0", at(x(0.0), 72.0), MARKS, SOFT, Side::Middle);
        to.text("+1", at(x(1.0), 72.0), MARKS, SOFT, Side::Middle);
    }
    fn step(&mut self, seconds: f32) -> bool {
        let [lr, ll, rr] = self.sums;
        let v = if ll * rr > 1.0e-12 { (lr / (ll * rr).sqrt()).clamp(-1.0, 1.0) } else { 1.0 };
        self.now.go(v, 0.03, 0.002, seconds);
        self.slow.go(v, 0.35, 0.002, seconds);
        true
    }
    fn hear(&mut self, sound: &Sound) {
        for (&l, &r) in sound.left.iter().zip(sound.right) {
            for (sum, x) in self.sums.iter_mut().zip([l * r, l * l, r * r]) {
                *sum += (x - *sum) / (0.05 * sound.rate);
            }
        }
    }
    fn says(&self) -> String {
        format!("Correlation {:.2}", self.now.at)
    }
}

// ---- Scope

#[derive(Default)]
struct Scope {
    ear: Ear,
    size: f32,
}

impl Piece for Scope {
    meter!((160.0, 150.0));
    fn draw(&self, to: &mut Sheet) {
        let mid = at(80.0, 75.0);
        for (dx, dy) in [(1.0, 1.0), (1.0, -1.0)] {
            to.line(at(mid.x - 44.0 * dx, mid.y - 44.0 * dy), at(mid.x + 44.0 * dx, mid.y + 44.0 * dy), 1.0, HINT);
        }
        // Up is the sound that is the same left and right. The faster it moves, the thinner
        let mut last: Option<Point> = None;
        let points: Vec<_> = self.ear.last(1024).step_by(3).map(|(l, r)| {
            let p = at(mid.x + (r - l) * 44.0 * self.size, mid.y - (l + r) * 44.0 * self.size);
            let speed = last.replace(p).map_or(0.0, |q| crate::view::piece::far(p, q));
            (p, 2.6 / (1.0 + speed * 0.35) + 0.5)
        }).collect();
        to.taper(points, INK);
        to.text("L", at(28.0, 26.0), MARKS, SOFT, Side::Middle);
        to.text("R", at(132.0, 26.0), MARKS, SOFT, Side::Middle);
    }
    fn step(&mut self, seconds: f32) -> bool {
        let most = self.ear.last(1024).fold(0.05_f32, |p, (l, r)| p.max((l + r).abs()).max((l - r).abs()));
        let goal = (1.35 / most).min(6.0);
        self.size = if goal < self.size || self.size == 0.0 { goal } else { mix(goal, self.size, (-seconds / 0.5).exp()) };
        true
    }
    fn hear(&mut self, sound: &Sound) {
        self.ear.hear(sound);
    }
}

// ---- Notes

struct Notes {
    ear: Ear,
    level: [Spring; 12],
}

const LETTERS: [&str; 12] = ["C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B"];

impl Notes {
    fn new() -> Self {
        Notes { ear: Ear::default(), level: [Spring::new(0.0); 12] }
    }
}

impl Piece for Notes {
    meter!((160.0, 150.0));
    fn draw(&self, to: &mut Sheet) {
        let mid = at(80.0, 75.0);
        for (i, level) in self.level.iter().enumerate() {
            let (turn, v) = (i as f32 / 12.0, level.at.clamp(0.0, 1.0));
            to.taper([(around(mid, 19.0, turn), 2.0 + 2.0 * v), (around(mid, 23.0 + 26.0 * v, turn), 1.6 + 10.0 * v)], INK.times(0.4 + 0.6 * v));
            let p = around(mid, 63.0, turn);
            to.text(LETTERS[i], at(p.x, p.y + 4.0), Type { weight: mix(480.0, 640.0, v), ..MARKS }, INK.times(0.5 + 0.5 * v), Side::Middle);
        }
    }
    fn step(&mut self, seconds: f32) -> bool {
        self.ear.listen();
        let mut sums = [0.0_f32; 12];
        for (i, band) in self.ear.bands.iter().enumerate() {
            let hz = band_hertz(i as f32);
            // What is too low or too high does not count toward the notes
            if (240.0..2600.0).contains(&hz) {
                let key = 69.0 + 12.0 * (hz / 440.0).log2();
                let power = 10.0_f32.powf(band / 10.0);
                let (low, part) = (key.floor(), key.fract());
                sums[(low as i32).rem_euclid(12) as usize] += power * (1.0 - part);
                sums[(low as i32 + 1).rem_euclid(12) as usize] += power * part;
            }
        }
        let most = sums.iter().fold(1.0e-4_f32, |a, &b| a.max(b));
        for (level, sum) in self.level.iter_mut().zip(sums) {
            level.go((sum / most).powf(0.8), 0.07, 0.002, seconds);
        }
        true
    }
    fn hear(&mut self, sound: &Sound) {
        self.ear.hear(sound);
    }
    fn says(&self) -> String {
        let best = (0..12).max_by(|&a, &b| self.level[a].at.total_cmp(&self.level[b].at)).unwrap_or(0);
        format!("Strongest {}", LETTERS[best])
    }
}

// ---- Stage

struct Stage {
    ear: Ear,
    level: [f32; BANDS],
    side: [f32; BANDS],
}

impl Stage {
    fn new() -> Self {
        Stage { ear: Ear::default(), level: [0.0; BANDS], side: [0.0; BANDS] }
    }
}

impl Piece for Stage {
    meter!((160.0, 150.0));
    fn draw(&self, to: &mut Sheet) {
        let foot = at(80.0, 122.0);
        for r in [36.0, 68.0, 100.0] {
            to.arc(foot, r, -0.19, 0.19, 1.0, HINT);
        }
        // From low bands to high ones, from the inside out. The thickness is the level
        let points = (4..BANDS - 6).map(|i| (around(foot, 14.0 + 92.0 * i as f32 / BANDS as f32, self.side[i] * 0.19 * 1.6), 0.4 + 13.0 * self.level[i]));
        to.taper(points, INK);
        to.text("L", at(20.0, 128.0), MARKS, SOFT, Side::Middle);
        to.text("R", at(140.0, 128.0), MARKS, SOFT, Side::Middle);
    }
    fn step(&mut self, seconds: f32) -> bool {
        self.ear.listen();
        for i in 0..BANDS {
            let goal = ((self.ear.bands[i] + 62.0) / 56.0).clamp(0.0, 1.0).powi(2);
            let pace = if goal > self.level[i] { 0.02 } else { 0.16 };
            self.level[i] += (goal - self.level[i]) * (1.0 - (-seconds / pace).exp());
            let side = (self.ear.sides[i] * 1.8).clamp(-0.6, 0.6);
            self.side[i] += (side - self.side[i]) * (1.0 - (-seconds / 0.12).exp());
        }
        // Joins smoothly with the neighbours
        for _ in 0..4 {
            for i in 1..BANDS - 1 {
                self.side[i] = 0.4 * self.side[i] + 0.3 * (self.side[i - 1] + self.side[i + 1]);
                self.level[i] = 0.8 * self.level[i] + 0.1 * (self.level[i - 1] + self.level[i + 1]);
            }
        }
        true
    }
    fn hear(&mut self, sound: &Sound) {
        self.ear.hear(sound);
    }
}

// ---- Tuner

struct Tuner {
    string: usize,
    time: f32,
    phase: f32,
    ring: Vec<f32>,
    found: Option<f32>,
    cents: Spring,
    loud: f32,
}

const STRINGS: [(&str, f32); 6] = [("E2", 82.41), ("A2", 110.0), ("D3", 146.83), ("G3", 196.0), ("B3", 246.94), ("E4", 329.63)];

impl Tuner {
    fn new() -> Self {
        Tuner { string: 0, time: 9.0, phase: 0.0, ring: vec![0.0; 2048], found: None, cents: Spring::new(-30.0), loud: 0.0 }
    }
    fn pluck(&mut self) {
        if self.time < 60.0 && self.loud > 0.0 {
            self.string = (self.string + 1) % 6;
        }
        (self.time, self.loud) = (0.0, 1.0);
    }
    /// The pitch. Lays the sound over itself, shifted, and looks for the shift that matches best
    fn pitch(&self, rate: f32) -> Option<f32> {
        let (n, most) = (1024, 640);
        let diff = |lag: usize| self.ring[..n].iter().zip(&self.ring[lag..]).map(|(a, b)| (a - b).powi(2)).sum::<f32>();
        let mut sum = 0.0;
        let scores: Vec<f32> = (0..most).map(|lag| {
            let d = diff(lag);
            sum += d;
            if lag == 0 || sum <= 0.0 { 1.0 } else { d * lag as f32 / sum }
        }).collect();
        let first = (40..most - 1).find(|&i| scores[i] < 0.12 && scores[i] <= scores[i + 1])?;
        let (a, b, c) = (scores[first - 1], scores[first], scores[first + 1]);
        let part = if (a - 2.0 * b + c).abs() > 1.0e-9 { 0.5 * (a - c) / (a - 2.0 * b + c) } else { 0.0 };
        Some(rate / (first as f32 + part))
    }
}

impl Piece for Tuner {
    meter!((160.0, 150.0));
    fn draw(&self, to: &mut Sheet) {
        let near = (1.0 - self.cents.at.abs() / 5.0).clamp(0.0, 1.0) * (self.loud * 8.0).min(1.0);
        let (name, _) = STRINGS[self.string];
        to.text(name, at(80.0, 62.0), Type { size: 40.0, weight: mix(420.0, 640.0, near), gap: -1.0 }, INK, Side::Middle);
        // The string itself. The more it shakes, the thicker it looks, and once in tune it is straight and thick
        let swing = self.loud * 7.0 * (1.0 - near);
        to.path((0..=64).map(|i| i as f32 / 64.0).map(|s| at(16.0 + 128.0 * s, 88.0 + swing * (PI * s).sin() * (self.time * 70.0).cos())), mix(1.6, 6.5, near), INK);
        let x = 80.0 + self.cents.at.clamp(-50.0, 50.0) * 1.2;
        for c in [-50, -25, 0, 25, 50] {
            to.line(at(80.0 + c as f32 * 1.2, 106.0), at(80.0 + c as f32 * 1.2, if c == 0 { 118.0 } else { 112.0 }), 1.2, FAINT);
        }
        to.line(at(x, 103.0), at(x, 121.0), 4.0, INK);
        let say = if self.found.is_none() { "Tap to pluck".into() } else if near > 0.2 { "In tune".into() } else { format!("{:+.0} cents", self.cents.at.round() + 0.0).replace('-', "−").replace("+0 ", "0 ") };
        to.text(&say, at(80.0, 140.0), UNIT, if near > 0.2 { INK } else { SOFT }, Side::Middle);
    }
    fn step(&mut self, seconds: f32) -> bool {
        self.time += seconds;
        self.loud *= (-seconds / 1.6).exp();
        if self.loud < 0.01 {
            self.loud = 0.0;
            return false;
        }
        // The string of the sample: starts out of tune and comes closer little by little. The pitch is measured from this sound
        let rate = 44100.0;
        let start = [-34.0, 28.0, -22.0, 41.0, -46.0, 18.0][self.string];
        let n = ((seconds * rate) as usize).min(2048);
        for i in 0..n {
            let t = self.time + i as f32 / rate;
            let off = start * (-(t / 0.9).powi(2)).exp();
            self.phase = (self.phase + STRINGS[self.string].1 * 2.0_f32.powf(off / 1200.0) / rate) % 1.0;
            let p = self.phase * TAU;
            self.ring.push((p.sin() + 0.5 * (2.0 * p).sin() + 0.25 * (3.0 * p + 0.4).sin()) * self.loud);
        }
        self.ring.drain(..n);
        self.found = self.pitch(rate);
        if let Some(hz) = self.found {
            self.cents.go(1200.0 * (hz / STRINGS[self.string].1).log2().clamp(-0.1, 0.1), 0.05, 0.02, seconds);
        }
        true
    }
    fn touch(&mut self, touch: &Touch) {
        if touch.phase == Phase::Down {
            self.pluck();
        }
    }
    fn key(&mut self, key: Key, _: bool) -> bool {
        if super::enters(key) {
            self.pluck();
        }
        super::enters(key)
    }
    fn changed(&self) -> bool {
        self.string != 0
    }
    fn reset(&mut self) {
        (self.string, self.found, self.loud) = (0, None, 0.0);
        self.cents = Spring::new(-30.0);
    }
    fn says(&self) -> String {
        format!("{}, {:+.0} cents", STRINGS[self.string].0, self.cents.at)
    }
}

// ---- Loudness

struct Loudness {
    wide: f32,
    measure: Measure,
    rate: f32,
    heard: [f32; 3], // the last 0.4 seconds, the last 3 seconds, and all of it (LUFS). −∞ if there is nothing
    now: Spring,
    short: Spring,
    target: usize,
    mark: Spring,
}

const QUIET: f32 = -70.0; // anything quieter than this counts as no sound
const TARGETS: [(&str, f32); 3] = [("Stream", -14.0), ("Podcast", -16.0), ("TV", -24.0)];

impl Loudness {
    fn new(wide: f32) -> Self {
        Loudness {
            wide, measure: Measure::default(), rate: 0.0, heard: [f32::NEG_INFINITY; 3], now: Spring::new(QUIET), short: Spring::new(QUIET), target: 0,
            mark: Spring::new(-14.0),
        }
    }
}

impl Piece for Loudness {
    wide!(128.0);
    fn draw(&self, to: &mut Sheet) {
        let [_, short, whole] = self.heard;
        let now = if short > QUIET { signed(self.short.at) } else { "−∞".into() };
        to.text(&now, at(16.0, 48.0), Type { size: 38.0, ..VALUE }, INK, Side::Left);
        let wide = crate::view::sheet::wide(&now, Type { size: 38.0, ..VALUE });
        to.text("LUFS", at(22.0 + wide, 48.0), UNIT, SOFT, Side::Left);
        to.text("Whole", at(self.wide - 72.0, 32.0), UNIT, SOFT, Side::Right);
        to.text(&if whole > QUIET { signed(whole) } else { "−∞".into() }, at(self.wide - 16.0, 32.0), NAME, INK, Side::Right);
        to.text("Off target", at(self.wide - 72.0, 52.0), UNIT, SOFT, Side::Right);
        let off = whole - TARGETS[self.target].1;
        let text = if whole > QUIET { format!("{}{}", if off > 0.0 { "+" } else { "" }, signed(off)) } else { "–".into() };
        to.text(&text, at(self.wide - 16.0, 52.0), NAME, if off > 1.0 { ALARM } else { INK }, Side::Right);
        let x = |v: f32| mix(16.0, self.wide - 16.0, ((v + 40.0) / 40.0).clamp(0.0, 1.0));
        to.line(at(16.0, 74.0), at(self.wide - 16.0, 74.0), 1.2, FAINT);
        to.line(at(16.0, 74.0), at(x(self.short.at), 74.0), 9.0, INK);
        to.line(at(x(self.now.at) - 2.0, 74.0), at(x(self.now.at) + 2.0, 74.0), 15.0, INK);
        to.line(at(x(self.mark.at), 62.0), at(x(self.mark.at), 86.0), 1.6, INK);
        for (i, (name, v)) in TARGETS.into_iter().enumerate() {
            to.text(&format!("{name} {v:.0}").replace('-', "−"), at([16.0, self.wide * 0.5, self.wide - 16.0][i], 114.0), NAME, INK.times(if i == self.target { 1.0 } else { 0.55 }), [Side::Left, Side::Middle, Side::Right][i]);
        }
    }
    fn step(&mut self, seconds: f32) -> bool {
        self.now.go(self.heard[0].max(QUIET), 0.06, 0.02, seconds);
        self.short.go(self.heard[1].max(QUIET), 0.12, 0.005, seconds);
        self.mark.go(TARGETS[self.target].1, 0.05, 0.02, seconds);
        true
    }
    fn hear(&mut self, sound: &Sound) {
        if self.rate != sound.rate {
            self.rate = sound.rate;
            self.measure.prepare(&Setup::new(f64::from(sound.rate), 2, false));
        }
        sound.left.iter().zip(sound.right).for_each(|(&l, &r)| self.measure.next([l, r]));
        self.heard = [self.measure.momentary(), self.measure.short_term(), self.measure.integrated()];
    }
    fn touch(&mut self, touch: &Touch) {
        if touch.phase == Phase::Up && touch.at.y > 92.0 {
            self.target = ((touch.at.x / self.wide * 3.0) as usize).min(2);
        }
    }
    fn key(&mut self, key: Key, _: bool) -> bool {
        match key {
            Key::Left => self.target = self.target.saturating_sub(1),
            Key::Right => self.target = (self.target + 1).min(2),
            _ => return false,
        }
        true
    }
    fn changed(&self) -> bool {
        self.target != 0
    }
    fn reset(&mut self) {
        self.target = 0;
        self.measure.reset();
        self.heard = [f32::NEG_INFINITY; 3];
    }
    fn says(&self) -> String {
        if self.heard[1] > QUIET { format!("{:.1} LUFS", self.heard[1]) } else { "−∞ LUFS".into() }
    }
}

// ---- Spectrum

struct Spectrum {
    wide: f32,
    ear: Ear,
    level: [f32; BANDS],
    most: [f32; BANDS],
    over: Option<f32>,
}

impl Spectrum {
    fn new(wide: f32) -> Self {
        Spectrum { wide, ear: Ear::default(), level: [-90.0; BANDS], most: [-90.0; BANDS], over: None }
    }
}

impl Piece for Spectrum {
    wide!(156.0);
    fn draw(&self, to: &mut Sheet) {
        let x = |i: f32| 16.0 + (self.wide - 32.0) * i / (BANDS - 1) as f32;
        let y = |db: f32| mix(126.0, 16.0, span(db, -78.0, 0.0));
        for (text, hz) in [("50", 50.0_f32), ("200", 200.0), ("1k", 1000.0), ("5k", 5000.0)] {
            let i = (hz / 20.0).ln() / 1000.0_f32.ln() * (BANDS - 1) as f32;
            to.line(at(x(i), 16.0), at(x(i), 126.0), 1.0, HINT);
            to.text(text, at(x(i), 146.0), MARKS, SOFT, Side::Middle);
        }
        to.path((0..BANDS).map(|i| at(x(i as f32), y(self.most[i]))), 1.2, FAINT);
        // The louder the band, the thicker
        to.taper((0..BANDS).map(|i| (at(x(i as f32), y(self.level[i])), 1.6 + 5.4 * span(self.level[i], -60.0, -10.0))), INK);
        if let Some(over) = self.over {
            let i = ((over - 16.0) / (self.wide - 32.0) * (BANDS - 1) as f32).clamp(0.0, (BANDS - 1) as f32);
            let (n, unit) = super::hertz_text(band_hertz(i));
            to.line(at(x(i), 16.0), at(x(i), 126.0), 2.0, INK);
            to.text(&format!("{n} {unit}, {:.0} dB", self.level[i as usize]).replace('-', "−"), at(x(i).clamp(76.0, self.wide - 76.0), 12.0), MARKS, INK, Side::Middle);
        }
    }
    fn step(&mut self, seconds: f32) -> bool {
        self.ear.listen();
        for i in 0..BANDS {
            // Lifts higher bands more, so that ordinary music looks flat (3 dB per octave)
            let now = self.ear.bands[i] + 3.0 * (band_hertz(i as f32) / 1000.0).log2();
            let pace = if now > self.level[i] { 0.02 } else { 0.14 };
            self.level[i] += (now.max(-90.0) - self.level[i]) * (1.0 - (-seconds / pace).exp());
            self.most[i] = self.most[i].max(self.level[i]);
        }
        true
    }
    fn hear(&mut self, sound: &Sound) {
        self.ear.hear(sound);
    }
    fn grabs(&self, _: Point) -> bool {
        true
    }
    fn touch(&mut self, touch: &Touch) {
        match touch.phase {
            Phase::Down => (self.over, self.most) = (Some(touch.at.x), [-90.0; BANDS]),
            Phase::Move | Phase::Over => self.over = Some(touch.at.x),
            Phase::Up | Phase::Leave => self.over = None,
            Phase::Wheel => {}
        }
    }
    fn reset(&mut self) {
        self.most = [-90.0; BANDS];
    }
}

// ---- History

struct History {
    wide: f32,
    past: Vec<(f32, f32)>, // the lowest and the highest
    now: (f32, f32),
    rest: f32,
    held: bool,
}

const COLUMNS: usize = 156;

impl History {
    fn new(wide: f32) -> Self {
        History { wide, past: vec![(0.0, 0.0); COLUMNS], now: (0.0, 0.0), rest: 0.0, held: false }
    }
}

impl Piece for History {
    wide!(112.0);
    fn draw(&self, to: &mut Sheet) {
        let x = |i: usize| 16.0 + (self.wide - 32.0) * i as f32 / (COLUMNS - 1) as f32;
        let y = |v: f32| 56.0 - 42.0 * v.clamp(-1.0, 1.0);
        to.line(at(16.0, 56.0), at(self.wide - 16.0, 56.0), 1.2, FAINT);
        to.band(self.past.iter().enumerate().map(|(i, p)| [at(x(i), y(p.1) - 0.6), at(x(i), y(p.0) + 0.6)]), INK);
        if self.held {
            to.line(at(self.wide - 16.0, 14.0), at(self.wide - 16.0, 98.0), 2.0, INK);
        }
    }
    fn step(&mut self, seconds: f32) -> bool {
        self.rest += seconds;
        let one = 6.0 / COLUMNS as f32;
        while self.rest > one {
            self.rest -= one;
            if !self.held {
                self.past.rotate_left(1);
                self.past[COLUMNS - 1] = std::mem::take(&mut self.now);
            }
        }
        true
    }
    fn hear(&mut self, sound: &Sound) {
        for (l, r) in sound.left.iter().zip(sound.right) {
            let v = (l + r) * 0.5;
            self.now = (self.now.0.min(v), self.now.1.max(v));
        }
    }
    fn touch(&mut self, touch: &Touch) {
        self.held = matches!(touch.phase, Phase::Down | Phase::Move);
    }
    fn grabs(&self, _: Point) -> bool {
        true
    }
}

// ---- Spectrogram

struct Spectrogram {
    wide: f32,
    ear: Ear,
    dense: Vec<u8>,
    rest: f32,
    held: bool,
}

const ROWS: usize = 48;
const TIMES: usize = 156;

impl Spectrogram {
    fn new(wide: f32) -> Self {
        Spectrogram { wide, ear: Ear::default(), dense: vec![0; ROWS * TIMES], rest: 0.0, held: false }
    }
}

impl Piece for Spectrogram {
    wide!(156.0);
    fn draw(&self, to: &mut Sheet) {
        to.cells(Area { x0: 16.0, y0: 14.0, x1: self.wide - 16.0, y1: 134.0 }, TIMES, self.dense.clone(), INK);
        to.text("4 seconds", at(16.0, 150.0), MARKS, SOFT, Side::Left);
        to.text("now", at(self.wide - 16.0, 150.0), MARKS, SOFT, Side::Right);
    }
    fn step(&mut self, seconds: f32) -> bool {
        self.rest += seconds;
        let one = 4.0 / TIMES as f32;
        if self.rest < one || self.held {
            self.rest = self.rest.min(one);
            return true;
        }
        self.ear.listen();
        while self.rest >= one {
            self.rest -= one;
            for row in 0..ROWS {
                let line = &mut self.dense[row * TIMES..(row + 1) * TIMES];
                line.rotate_left(1);
                let i = (ROWS - 1 - row) * 2;
                let now = self.ear.bands[i].max(self.ear.bands[i + 1]) + 3.0 * (band_hertz(i as f32) / 1000.0).log2();
                line[TIMES - 1] = (span(now, -62.0, -12.0).powf(1.5) * 255.0) as u8;
            }
        }
        true
    }
    fn hear(&mut self, sound: &Sound) {
        self.ear.hear(sound);
    }
    fn touch(&mut self, touch: &Touch) {
        self.held = matches!(touch.phase, Phase::Down | Phase::Move);
    }
    fn grabs(&self, _: Point) -> bool {
        true
    }
}

// ---- Values the product decides

/// The ends of the scale, and the value now
struct Known {
    scale: Scale,
    last: f32,
    now: Spring,
}

impl Known {
    fn new(scale: Scale) -> Self {
        // Until something arrives, 0, or the end closest to 0
        let rest = 0.0_f32.clamp(scale.min, scale.max);
        Known { scale, last: rest, now: Spring::new(rest) }
    }
    fn hear(&mut self, sound: &Sound) {
        self.last = sound.left.iter().rev().copied().find(|v| v.is_finite()).unwrap_or(self.last);
    }
    fn step(&mut self, seconds: f32) {
        self.now.go(self.last, 0.03, (self.scale.max - self.scale.min) * 0.0005, seconds);
    }
    /// Where it is on the scale. 0 to 1
    fn place(&self, v: f32) -> f32 {
        ((v - self.scale.min) / (self.scale.max - self.scale.min)).clamp(0.0, 1.0)
    }
    fn text(&self) -> String {
        // Shows the value that arrived, not a number on the way to it. How wide the scale is decides how fine the number is
        let wide = self.scale.max - self.scale.min;
        let digits = if wide >= 100.0 { 0 } else if wide >= 10.0 { 1 } else { 2 };
        let text = format!("{:.digits$}", self.last);
        let text = if text.trim_start_matches(['-', '0', '.']).is_empty() { text.replace('-', "") } else { text.replace('-', "−") };
        if self.scale.unit.is_empty() { text } else { format!("{text} {}", self.scale.unit) }
    }
}

/// How it moved in the last 6 seconds
struct Trace {
    wide: f32,
    known: Known,
    past: Vec<f32>,
    rest: f32,
    held: bool,
}

impl Trace {
    fn new(scale: Scale) -> Self {
        let known = Known::new(scale);
        Trace { wide: scale.wide, past: vec![known.last; COLUMNS], known, rest: 0.0, held: false }
    }
}

impl Piece for Trace {
    wide!(112.0);
    fn draw(&self, to: &mut Sheet) {
        let x = |i: usize| 16.0 + (self.wide - 96.0) * i as f32 / (COLUMNS - 1) as f32;
        let y = |v: f32| mix(98.0, 14.0, self.known.place(v));
        for (v, high) in [(self.known.scale.max, 14.0), (self.known.scale.min, 98.0)] {
            to.line(at(16.0, high), at(self.wide - 80.0, high), 1.0, HINT);
            to.text(&brief(v), at(self.wide - 72.0, high + 4.0), MARKS, SOFT, Side::Left);
        }
        to.path(self.past.iter().enumerate().map(|(i, &v)| at(x(i), y(v))), 2.4, INK);
        to.dot(at(self.wide - 80.0, y(self.known.now.at)), 5.0, INK);
        to.text(&self.known.text(), at(self.wide - 72.0, 60.0), NAME, INK, Side::Left);
    }
    fn step(&mut self, seconds: f32) -> bool {
        self.known.step(seconds);
        self.rest += seconds;
        let one = 6.0 / COLUMNS as f32;
        while self.rest > one {
            self.rest -= one;
            if !self.held {
                self.past.rotate_left(1);
                self.past[COLUMNS - 1] = self.known.now.at;
            }
        }
        true
    }
    fn hear(&mut self, sound: &Sound) {
        self.known.hear(sound);
    }
    fn touch(&mut self, touch: &Touch) {
        self.held = matches!(touch.phase, Phase::Down | Phase::Move);
    }
    fn grabs(&self, _: Point) -> bool {
        true
    }
    fn says(&self) -> String {
        self.known.text()
    }
}

/// Only the value now, as one line. If there are both minus and plus, it grows from 0
struct Level {
    known: Known,
}

impl Level {
    fn new(scale: Scale) -> Self {
        Level { known: Known::new(scale) }
    }
}

impl Piece for Level {
    meter!((160.0, 84.0));
    fn draw(&self, to: &mut Sheet) {
        let x = |v: f32| mix(31.0, 129.0, self.known.place(v));
        let zero = 0.0_f32.clamp(self.known.scale.min, self.known.scale.max);
        to.line(at(31.0, 48.0), at(129.0, 48.0), 1.2, FAINT);
        to.line(at(x(zero), 42.0), at(x(zero), 54.0), 1.2, FAINT);
        let (a, b) = (x(zero).min(x(self.known.now.at)), x(zero).max(x(self.known.now.at)));
        to.line(at(a - 1.0, 48.0), at(b + 1.0, 48.0), 6.5, INK);
        to.text(&self.known.text(), at(31.0, 30.0), NAME, INK, Side::Left);
        to.text(&brief(self.known.scale.min), at(31.0, 72.0), MARKS, SOFT, Side::Left);
        to.text(&brief(self.known.scale.max), at(129.0, 72.0), MARKS, SOFT, Side::Right);
    }
    fn step(&mut self, seconds: f32) -> bool {
        self.known.step(seconds);
        true
    }
    fn hear(&mut self, sound: &Sound) {
        self.known.hear(sound);
    }
    fn says(&self) -> String {
        self.known.text()
    }
}
