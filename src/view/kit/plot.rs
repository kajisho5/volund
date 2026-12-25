//! Decided by drawing. Grab a point and the line follows

use super::{Entry, Grip, LARGE, digits, hertz, hertz_text};
use crate::view::Type;
use crate::view::line::{Area, Point, at};
use crate::view::motion::{Spring, ease, mix, span};
use crate::view::piece::{Key, Phase, Piece, Sound, Touch, far};
use crate::view::sheet::{FAINT, GROUND, HINT, INK, MARKS, NAME, SOFT, Sheet, Side, UNIT};
use std::f32::consts::{PI, TAU};

pub const ALL: &[Entry] = &[
    Entry { name: ["Equaliser", "音質"], say: ["Drag a point. Drag the Q along to widen or narrow it", "点を上下左右に。Q を横に引くと、山の幅"], make: || Box::new(Bands::new()) },
    Entry { name: ["Compressor", "圧縮"], say: ["Drag the knee and the slope. The dot is the sound now", "折れ目と傾き。点は、いまの音"], make: || Box::new(Squash::new()) },
    Entry { name: ["Envelope", "音の形"], say: ["Attack, decay, sustain, release. Watch it play", "立ち上がりから余韻まで。鳴らしながら動かせる"], make: || Box::new(Shape::new()) },
    Entry { name: ["Drawn wave", "描く波"], say: ["Draw one turn of the wave with your finger", "1 周分の波を、指で描く"], make: || Box::new(Drawn::new()) },
    Entry { name: ["Steps", "刻み"], say: ["Paint across. Hits swell as the line passes", "なぞって入れる。通ると、ふくらむ"], make: || Box::new(Steps::new()) },
    Entry { name: ["Piano roll", "音符"], say: ["Tap to add, drag to move, pull the end to stretch", "押して足す、引いて動かす、端で伸ばす"], make: || Box::new(Roll::new()) },
    Entry { name: ["Patch", "つなぎ"], say: ["Pull a wire from left to right. Pull it off to cut", "左から右へ線を引く。抜くと切れる"], make: || Box::new(Patch::new()) },
    Entry { name: ["Pad", "面"], say: ["Two values at once. Throw it", "1 度に 2 つの値。投げてもいい"], make: || Box::new(Pad::new()) },
    Entry { name: ["Automation", "動きの線"], say: ["Tap to add a point, drag it, double tap to remove", "押して点を足す。2 回で消す"], make: || Box::new(Lane::new()) },
    Entry { name: ["Trim", "切り出し"], say: ["Pull the ends in. What is left stays bold", "両端を引く。残る所が濃い"], make: || Box::new(Trim::new()) },
    Entry { name: ["Keyboard", "鍵盤"], say: ["Slide across it. Lower on the key is louder", "すべらせて弾ける。下ほど強い"], make: || Box::new(Keys::new()) },
    Entry { name: ["Crossover", "帯域分け"], say: ["Move the walls. Tap a band to solo it", "壁を動かす。帯を押すと、それだけ残る"], make: || Box::new(Split::new()) },
];

const LEFT: f32 = 16.0;
const RIGHT: f32 = LARGE - 16.0;
const LONG: f32 = RIGHT - LEFT;

/// The mark of a point. Grows when it is held
fn knot(to: &mut Sheet, p: Point, grow: f32) {
    to.dot(p, 6.0 + 4.0 * grow, INK);
    to.dot(p, 2.6 - 0.6 * grow, GROUND);
}
/// Looks for a point nearby
fn nearest(points: impl Iterator<Item = Point>, p: Point, most: f32) -> Option<usize> {
    points.map(|q| far(p, q)).enumerate().filter(|&(_, d)| d < most).min_by(|a, b| a.1.total_cmp(&b.1)).map(|(i, _)| i)
}
/// Makes only the one that is held larger
fn swell(grow: &mut [Spring], held: Option<usize>, seconds: f32) -> bool {
    grow.iter_mut().enumerate().fold(false, |moving, (i, g)| g.swing(f32::from(held == Some(i)), 4.0, 0.08, 0.004, seconds) | moving)
}

// ---- Equaliser

const USUAL: [(f32, f32, f32); 4] = [(0.18, 0.62, 1.0), (0.4, 0.4, 1.4), (0.64, 0.6, 1.0), (0.86, 0.56, 0.8)];

struct Bands {
    want: [(f32, f32, f32); 4], // place, level (0 to 1), sharpness
    now: [[Spring; 2]; 4],
    grow: [Spring; 4],
    held: Option<(usize, Point)>,
    here: usize,
    wide: Option<f32>, // the last place, while Q is held
    q: Spring,
}

impl Bands {
    fn new() -> Self {
        Bands { want: USUAL, now: USUAL.map(|(x, y, _)| [Spring::new(x), Spring::new(y)]), grow: [Spring::new(0.0); 4], held: None, here: 0, wide: None, q: Spring::new(0.0) }
    }
    fn gain(v: f32) -> f32 {
        (v - 0.5) * 36.0
    }
    /// What one hill does at a certain frequency (dB). The same formula as an analog bell
    fn bell(hz: f32, mid: f32, gain: f32, q: f32) -> f32 {
        let a = 10.0_f32.powf(gain / 40.0);
        let w = hz / mid;
        let (re, up, down) = (1.0 - w * w, w * a / q, w / (a * q));
        10.0 * ((re * re + up * up) / (re * re + down * down)).log10()
    }
    fn curve(&self, x: f32) -> f32 {
        (0..4).map(|i| Self::bell(hertz(x), hertz(self.now[i][0].at.clamp(0.0, 1.0)), Self::gain(self.now[i][1].at), self.want[i].2)).sum()
    }
    fn y(db: f32) -> f32 {
        74.0 - (db / 20.0).clamp(-1.1, 1.1) * 58.0
    }
}

impl Piece for Bands {
    fn size(&self) -> (f32, f32) {
        (LARGE, 164.0)
    }
    fn grabs(&self, p: Point) -> bool {
        p.y < 140.0 || p.x > LARGE * 0.7
    }
    fn draw(&self, to: &mut Sheet) {
        for db in [-12.0, 0.0, 12.0] {
            to.line(at(LEFT, Self::y(db)), at(RIGHT, Self::y(db)), if db == 0.0 { 1.2 } else { 1.0 }, if db == 0.0 { FAINT } else { HINT });
        }
        // The larger the change, the thicker
        to.taper((0..=110).map(|i| i as f32 / 110.0).map(|x| {
            let db = self.curve(x);
            (at(LEFT + LONG * x, Self::y(db)), 3.0 + db.abs() * 0.26)
        }), INK);
        for i in 0..4 {
            let x = self.now[i][0].at;
            knot(to, at(LEFT + LONG * x, Self::y(self.curve(x))), self.grow[i].at);
        }
        let (x, y, q) = self.want[self.here];
        let (n, unit) = hertz_text(hertz(x));
        to.text(&format!("{n} {unit}"), at(LEFT, 154.0), UNIT, INK, Side::Left);
        to.text(&format!("{:+.1} dB", Self::gain(y)).replace('-', "−"), at(LARGE * 0.5, 154.0), UNIT, INK, Side::Middle);
        to.text(&format!("Q {q:.1}"), at(RIGHT, 154.0), UNIT, INK, Side::Right);
        // The width of the hill. Underlined, to show that it can be dragged
        let long = mix(8.0, 30.0, 1.0 - (q / 0.3).ln() / (8.0_f32 / 0.3).ln());
        to.line(at(RIGHT - 15.0 - long * 0.5, 160.0), at(RIGHT - 15.0 + long * 0.5, 160.0), 2.4 + 2.0 * self.q.at, INK);
    }
    fn step(&mut self, seconds: f32) -> bool {
        let mut moving = swell(&mut self.grow, self.held.map(|h| h.0), seconds);
        for (now, want) in self.now.iter_mut().zip(self.want) {
            moving |= now[0].go(want.0, 0.02, 0.0004, seconds);
            moving |= now[1].swing(want.1, 4.0, 0.08, 0.0006, seconds);
        }
        self.q.go(f32::from(self.wide.is_some()), 0.03, 0.004, seconds) || moving
    }
    fn touch(&mut self, touch: &Touch) {
        match touch.phase {
            Phase::Down if touch.at.y > 140.0 => {
                self.wide = (touch.at.x > LARGE * 0.7).then_some(touch.at.x);
                if touch.taps == 2 {
                    self.want[self.here].2 = USUAL[self.here].2;
                }
            }
            Phase::Move if self.wide.is_some() => {
                if let Some(last) = self.wide.replace(touch.at.x) {
                    let w = &mut self.want[self.here].2;
                    *w = (*w * 1.022_f32.powf((last - touch.at.x) * if touch.fine { 0.125 } else { 1.0 })).clamp(0.3, 8.0);
                }
            }
            Phase::Down => {
                let near = nearest((0..4).map(|i| at(LEFT + LONG * self.want[i].0, Self::y(self.curve(self.want[i].0)))), touch.at, 60.0);
                if let Some(i) = near {
                    self.here = i;
                    if touch.taps == 2 { self.want[i] = USUAL[i] } else { self.held = Some((i, touch.at)) }
                }
            }
            Phase::Move => {
                if let Some((i, last)) = self.held.replace((self.here, touch.at)) {
                    let by = if touch.fine { 0.125 } else { 1.0 };
                    self.want[i].0 = (self.want[i].0 + (touch.at.x - last.x) / LONG * by).clamp(0.0, 1.0);
                    self.want[i].1 = (self.want[i].1 - (touch.at.y - last.y) / 104.0 * by).clamp(0.0, 1.0);
                } else {
                    self.held = None;
                }
            }
            Phase::Up | Phase::Leave => (self.held, self.wide) = (None, None),
            Phase::Wheel => self.want[self.here].2 = (self.want[self.here].2 * 1.1_f32.powf(-touch.turn.y)).clamp(0.3, 8.0),
            Phase::Over => {}
        }
    }
    fn key(&mut self, key: Key, fine: bool) -> bool {
        let by = if fine { 0.002 } else { 0.02 };
        let w = &mut self.want[self.here];
        match key {
            Key::Left => w.0 = (w.0 - by).max(0.0),
            Key::Right => w.0 = (w.0 + by).min(1.0),
            Key::Up => w.1 = (w.1 + by).min(1.0),
            Key::Down => w.1 = (w.1 - by).max(0.0),
            Key::Enter => self.here = (self.here + 1) % 4,
            Key::Char('[') => w.2 = (w.2 / 1.15).max(0.3),
            Key::Char(']') => w.2 = (w.2 * 1.15).min(8.0),
            Key::Delete => *w = USUAL[self.here],
            _ => return false,
        }
        true
    }
    fn changed(&self) -> bool {
        self.want != USUAL
    }
    fn reset(&mut self) {
        (self.want, self.held, self.here, self.wide) = (USUAL, None, 0, None);
    }
    fn says(&self) -> String {
        let (x, y, _) = self.want[self.here];
        format!("Band {}, {:.0} Hz, {:+.1} dB", self.here + 1, hertz(x), Self::gain(y))
    }
}

// ---- Compressor

struct Squash {
    thresh: Grip,
    slope: Grip,
    now: [Spring; 2],
    grow: [Spring; 2],
    part: Option<usize>,
    env: f32,
    trail: Vec<f32>,
}

impl Squash {
    fn new() -> Self {
        Squash { thresh: Grip::new(0.6), slope: Grip::new(0.75), now: [Spring::new(0.6), Spring::new(0.75)], grow: [Spring::new(0.0); 2], part: None, env: 0.0, trail: vec![0.0; 24] }
    }
    /// From the level going in (0 to 1 is −60 to 0 dB), the level coming out. The knee is round
    fn curve(&self, x: f32) -> f32 {
        let (t, slope) = (self.now[0].at, 1.0 - self.now[1].at.clamp(0.0, 1.0));
        let (over, knee) = (x - t, 0.1);
        if over < -knee { x } else if over > knee { t + over * slope } else { x + (slope - 1.0) * (over + knee).powi(2) / (4.0 * knee) }
    }
    fn on(x: f32, y: f32) -> Point {
        at(20.0 + 120.0 * x, 140.0 - 120.0 * y)
    }
    fn ratio(&self) -> f32 {
        1.0 / (1.0 - self.slope.value).max(0.01)
    }
}

impl Piece for Squash {
    fn size(&self) -> (f32, f32) {
        (160.0, 184.0)
    }
    fn grabs(&self, p: Point) -> bool {
        p.y < 150.0
    }
    fn draw(&self, to: &mut Sheet) {
        to.line(Self::on(0.0, 0.0), Self::on(1.0, 1.0), 1.2, FAINT);
        to.path((0..=60).map(|i| i as f32 / 60.0).map(|x| Self::on(x, self.curve(x))), 4.5, INK);
        // The sound now runs along the line
        for (i, &x) in self.trail.iter().enumerate() {
            let near = i as f32 / self.trail.len() as f32;
            to.dot(Self::on(x, self.curve(x)), 9.0 * near * near, INK.times(near * near * 0.5));
        }
        let now = self.trail[self.trail.len() - 1];
        to.dot(Self::on(now, self.curve(now)), 5.5, INK);
        knot(to, Self::on(self.now[0].at, self.curve(self.now[0].at)), self.grow[0].at);
        knot(to, Self::on(1.0, self.curve(1.0)), self.grow[1].at);
        to.text(&format!("{} dB", digits(self.thresh.value * 60.0 - 60.0)).replace('-', "−"), at(20.0, 172.0), UNIT, INK, Side::Left);
        to.text(&if self.ratio() > 40.0 { "Limit".into() } else { format!("{:.1} : 1", self.ratio()) }, at(140.0, 172.0), UNIT, INK, Side::Right);
    }
    fn step(&mut self, seconds: f32) -> bool {
        swell(&mut self.grow, self.part, seconds);
        self.now[0].go(self.thresh.value, 0.022, 0.0004, seconds);
        self.now[1].go(self.slope.value, 0.022, 0.0004, seconds);
        self.trail.rotate_left(1);
        if let Some(last) = self.trail.last_mut() {
            *last = ((20.0 * self.env.max(1.0e-4).log10() + 60.0) / 60.0).clamp(0.0, 1.0);
        }
        true
    }
    fn hear(&mut self, sound: &Sound) {
        for (l, r) in sound.left.iter().zip(sound.right) {
            let x = l.abs().max(r.abs());
            self.env += (x - self.env) * if x > self.env { 0.05 } else { 0.000_35 };
        }
    }
    fn touch(&mut self, touch: &Touch) {
        if touch.phase == Phase::Down {
            let (a, b) = (Self::on(self.now[0].at, self.curve(self.now[0].at)), Self::on(1.0, self.curve(1.0)));
            self.part = Some(usize::from(far(touch.at, b) < far(touch.at, a)));
        }
        match self.part {
            Some(0) => self.thresh.drag(touch, at(0.5, -0.5), 120.0),
            Some(_) => self.slope.drag(touch, at(0.0, 1.0), 120.0 * (1.0 - self.thresh.value).max(0.2)),
            None if touch.phase == Phase::Wheel => self.thresh.drag(touch, at(0.5, -0.5), 120.0),
            None => {}
        }
        self.thresh.value = self.thresh.value.clamp(0.1, 0.95);
        if matches!(touch.phase, Phase::Up | Phase::Leave) {
            self.part = None;
        }
    }
    fn key(&mut self, key: Key, fine: bool) -> bool {
        match key {
            Key::Left | Key::Right => self.thresh.key(key, fine),
            Key::Up => self.slope.key(Key::Down, fine),
            Key::Down => self.slope.key(Key::Up, fine),
            _ => return false,
        };
        true
    }
    fn changed(&self) -> bool {
        self.thresh.changed() || self.slope.changed()
    }
    fn reset(&mut self) {
        self.thresh.reset();
        self.slope.reset();
    }
    fn says(&self) -> String {
        format!("Threshold {:.1} dB, ratio {:.1}", self.thresh.value * 60.0 - 60.0, self.ratio())
    }
}

// ---- Envelope

const FORM: [f32; 4] = [0.22, 0.36, 0.55, 0.5]; // attack, decay, sustain level, release

struct Shape {
    want: [f32; 4],
    now: [Spring; 4],
    grow: [Spring; 3],
    held: Option<(usize, Point)>,
    time: f32,
    here: usize,
}

impl Shape {
    fn new() -> Self {
        Shape { want: FORM, now: FORM.map(Spring::new), grow: [Spring::new(0.0); 3], held: None, time: 0.0, here: 0 }
    }
    /// The start, and where attack, decay, sustain and release end
    fn knots(&self) -> [Point; 5] {
        let [a, d, s, r] = self.now.map(|n| n.at);
        let (x1, x2) = (LEFT + 10.0 + 76.0 * a, 0.0);
        let x2 = x2 + x1 + 10.0 + 76.0 * d;
        let x3 = x2 + 54.0;
        let y = |v: f32| 116.0 - 94.0 * v;
        [at(LEFT, y(0.0)), at(x1, y(1.0)), at(x2, y(s)), at(x3, y(s)), at(x3 + 8.0 + 76.0 * r, y(0.0))]
    }
    fn curve(&self) -> Vec<Point> {
        let k = self.knots();
        let bend = |a: Point, b: Point, up: bool| (0..=20).map(move |i| i as f32 / 20.0).map(move |t| at(mix(a.x, b.x, t), mix(a.y, b.y, if up { 1.0 - (1.0 - t).powi(2) } else { (1.0 - (-3.6 * t).exp()) / (1.0 - (-3.6_f32).exp()) })));
        bend(k[0], k[1], true).chain(bend(k[1], k[2], false)).chain([k[3]]).chain(bend(k[3], k[4], false)).collect()
    }
    fn ms(v: f32) -> String {
        let ms = 10.0_f32.powf(v * 3.6);
        if ms >= 999.5 { format!("{} s", digits(ms / 1000.0)) } else { format!("{ms:.0} ms") }
    }
}

impl Piece for Shape {
    fn size(&self) -> (f32, f32) {
        (LARGE, 154.0)
    }
    fn grabs(&self, p: Point) -> bool {
        p.y < 128.0
    }
    fn draw(&self, to: &mut Sheet) {
        let points = self.curve();
        to.line(at(LEFT, 116.0), at(RIGHT, 116.0), 1.2, FAINT);
        to.path(points.iter().copied(), 1.8, INK);
        // Where it has passed turns thick, and gets thinner behind the tip
        let x = LEFT + (self.time / 2.4) * LONG;
        let mut bold: Vec<(Point, f32)> = points.iter().filter(|p| p.x < x && p.x > x - 110.0).map(|&p| (p, 6.5 * span(p.x, x - 110.0, x).powf(1.5))).collect();
        if let Some(i) = points.iter().position(|p| p.x >= x).filter(|&i| i > 0) {
            let (a, b) = (points[i - 1], points[i]);
            let p = at(x, mix(a.y, b.y, span(x, a.x, b.x)));
            bold.push((p, 6.5));
            to.taper(bold, INK);
            to.dot(p, 5.0, INK);
        } else {
            to.taper(bold, INK);
        }
        let k = self.knots();
        for (n, i) in [1, 2, 4].into_iter().enumerate() {
            knot(to, k[i], self.grow[n].at);
        }
        let texts = [format!("A {}", Self::ms(self.want[0])), format!("D {}", Self::ms(self.want[1])), format!("S {:.0}%", self.want[2] * 100.0), format!("R {}", Self::ms(self.want[3]))];
        for (i, text) in texts.iter().enumerate() {
            to.text(text, at(LEFT + LONG / 3.0 * i as f32, 144.0), UNIT, INK, [Side::Left, Side::Middle, Side::Middle, Side::Right][i]);
        }
    }
    fn step(&mut self, seconds: f32) -> bool {
        self.time = (self.time + seconds) % 2.9;
        swell(&mut self.grow, self.held.map(|h| h.0), seconds);
        for (now, want) in self.now.iter_mut().zip(self.want) {
            now.go(want, 0.02, 0.0004, seconds);
        }
        true
    }
    fn touch(&mut self, touch: &Touch) {
        let k = self.knots();
        match touch.phase {
            Phase::Down => {
                let near = nearest([k[1], k[2], k[4]].into_iter(), touch.at, 70.0);
                self.held = near.map(|i| (i, touch.at));
                self.here = near.map_or(self.here, |i| [0, 1, 3][i]);
                if touch.taps == 2 {
                    self.reset();
                }
            }
            Phase::Move => {
                if let Some((i, last)) = self.held {
                    self.held = Some((i, touch.at));
                    let by = if touch.fine { 0.125 } else { 1.0 };
                    let (dx, dy) = ((touch.at.x - last.x) / 76.0 * by, (touch.at.y - last.y) / 94.0 * by);
                    let place = [0, 1, 3][i];
                    self.want[place] = (self.want[place] + dx).clamp(0.0, 1.0);
                    if i == 1 {
                        self.want[2] = (self.want[2] - dy).clamp(0.0, 1.0);
                    }
                }
            }
            Phase::Up | Phase::Leave => self.held = None,
            _ => {}
        }
    }
    fn key(&mut self, key: Key, fine: bool) -> bool {
        let by = if fine { 0.002 } else { 0.02 };
        let v = &mut self.want[self.here];
        match key {
            Key::Left | Key::Down => *v = (*v - by).max(0.0),
            Key::Right | Key::Up => *v = (*v + by).min(1.0),
            Key::Enter => self.here = (self.here + 1) % 4,
            Key::Delete => *v = FORM[self.here],
            _ => return false,
        }
        true
    }
    fn changed(&self) -> bool {
        self.want != FORM
    }
    fn reset(&mut self) {
        (self.want, self.held) = (FORM, None);
    }
    fn says(&self) -> String {
        format!("Attack {}, decay {}, sustain {:.0}%, release {}", Self::ms(self.want[0]), Self::ms(self.want[1]), self.want[2] * 100.0, Self::ms(self.want[3]))
    }
}

// ---- Drawn wave

const WAVE: usize = 64;

struct Drawn {
    want: [f32; WAVE],
    now: [Spring; WAVE],
    last: Option<Point>,
    time: f32,
    drawn: bool,
}

fn first_wave(i: usize) -> f32 {
    let x = i as f32 / WAVE as f32 * TAU;
    0.62 * x.sin() + 0.24 * (2.0 * x).sin()
}

impl Drawn {
    fn new() -> Self {
        let want = std::array::from_fn(first_wave);
        Drawn { want, now: want.map(Spring::new), last: None, time: 0.0, drawn: false }
    }
    fn on(i: f32, v: f32) -> Point {
        at(LEFT + LONG * i / WAVE as f32, 66.0 - 50.0 * v)
    }
}

impl Piece for Drawn {
    fn size(&self) -> (f32, f32) {
        (LARGE, 132.0)
    }
    fn grabs(&self, _: Point) -> bool {
        true
    }
    fn draw(&self, to: &mut Sheet) {
        to.line(at(LEFT, 66.0), at(RIGHT, 66.0), 1.2, FAINT);
        let place = self.time * WAVE as f32;
        // The closer to the point that goes around, the thicker. The two ends are joined
        to.taper((0..=WAVE).map(|i| {
            let apart = (i as f32 - place).abs();
            let apart = apart.min(WAVE as f32 - apart);
            (Self::on(i as f32, self.now[i % WAVE].at), 3.0 + 6.0 * (-(apart / 5.0).powi(2)).exp())
        }), INK);
        let (a, t) = (place as usize % WAVE, place.fract());
        to.dot(Self::on(place, mix(self.now[a].at, self.now[(a + 1) % WAVE].at, t)), 7.0, INK);
    }
    fn step(&mut self, seconds: f32) -> bool {
        self.time = (self.time + seconds * 0.55) % 1.0;
        for (now, want) in self.now.iter_mut().zip(self.want) {
            now.swing(want, 5.0, 0.07, 0.002, seconds);
        }
        true
    }
    fn touch(&mut self, touch: &Touch) {
        match touch.phase {
            Phase::Down if touch.taps == 2 => self.reset(),
            Phase::Down | Phase::Move if touch.phase == Phase::Down || self.last.is_some() => {
                let from = self.last.replace(touch.at).unwrap_or(touch.at);
                let place = |p: Point| ((p.x - LEFT) / LONG * WAVE as f32, ((66.0 - p.y) / 50.0).clamp(-1.0, 1.0));
                let (a, b) = (place(from), place(touch.at));
                let (a, b) = if a.0 <= b.0 { (a, b) } else { (b, a) };
                let (from, to) = (a.0.round().max(0.0) as usize, b.0.round().max(0.0) as usize);
                for (i, want) in self.want.iter_mut().enumerate().take(to + 1).skip(from) {
                    *want = if b.0 - a.0 < 0.5 { b.1 } else { mix(a.1, b.1, span(i as f32, a.0, b.0)) };
                }
                self.drawn = true;
            }
            Phase::Up => {
                self.last = None;
                // Smooth the tremble of the hand, only once
                let old = self.want;
                self.want = std::array::from_fn(|i| 0.25 * old[(i + WAVE - 1) % WAVE] + 0.5 * old[i] + 0.25 * old[(i + 1) % WAVE]);
            }
            Phase::Leave => self.last = None,
            _ => {}
        }
    }
    fn changed(&self) -> bool {
        self.drawn
    }
    fn reset(&mut self) {
        (self.want, self.drawn, self.last) = (std::array::from_fn(first_wave), false, None);
    }
    fn says(&self) -> String {
        if self.drawn { "Your wave".into() } else { "First wave".into() }
    }
}

// ---- Steps

const LANES: usize = 4;
const BEATS: [[u8; 16]; LANES] = [
    [1, 0, 0, 0, 0, 0, 1, 0, 1, 0, 0, 0, 0, 0, 0, 1],
    [0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0],
    [1, 0, 1, 0, 1, 0, 1, 0, 1, 0, 1, 0, 1, 0, 1, 1],
    [0, 0, 0, 0, 0, 0, 0, 1, 0, 0, 1, 0, 0, 0, 0, 0],
];

struct Steps {
    on: [[bool; 16]; LANES],
    size: [[Spring; 16]; LANES],
    time: f32,
    paint: Option<bool>,
    here: (usize, usize),
}

impl Steps {
    fn new() -> Self {
        let on = BEATS.map(|lane| lane.map(|v| v == 1));
        Steps { on, size: on.map(|lane| lane.map(|v| Spring::new(f32::from(v)))), time: 0.0, paint: None, here: (0, 0) }
    }
    fn cell(p: Point) -> Option<(usize, usize)> {
        let (c, r) = ((p.x - LEFT) / (LONG / 16.0), (p.y - 14.0) / 25.0);
        ((0.0..16.0).contains(&c) && (0.0..LANES as f32).contains(&r)).then_some((r as usize, c as usize))
    }
}

impl Piece for Steps {
    fn size(&self) -> (f32, f32) {
        (LARGE, 128.0)
    }
    fn grabs(&self, p: Point) -> bool {
        Self::cell(p).is_some()
    }
    fn draw(&self, to: &mut Sheet) {
        let one = LONG / 16.0;
        for (r, lane) in self.size.iter().enumerate() {
            for (c, size) in lane.iter().enumerate() {
                let (mid, v) = (at(LEFT + one * (c as f32 + 0.5), 26.0 + 25.0 * r as f32), size.at);
                to.line(at(mid.x - 1.5, mid.y), at(mid.x + 1.5, mid.y), 3.0, if c % 4 == 0 { FAINT } else { HINT.times(1.6) });
                if v > 0.02 {
                    let half = (one * 0.5 - 1.4) * v;
                    to.block(Area { x0: mid.x - half, x1: mid.x + half, y0: mid.y - half, y1: mid.y + half }, INK);
                }
            }
        }
        let x = LEFT + LONG * self.time;
        to.line(at(x, 118.0), at(x + 1.0, 118.0), 5.0, INK);
        to.line(at(LEFT, 118.0), at(x, 118.0), 2.0, INK);
        to.line(at(LEFT, 118.0), at(RIGHT, 118.0), 1.2, HINT);
    }
    fn step(&mut self, seconds: f32) -> bool {
        let before = (self.time * 16.0) as usize;
        self.time = (self.time + seconds / 2.14) % 1.0;
        let now = (self.time * 16.0) as usize;
        for r in 0..LANES {
            for c in 0..16 {
                if now != before && c == now && self.on[r][c] {
                    self.size[r][c].speed += 16.0;
                }
                self.size[r][c].swing(f32::from(self.on[r][c]), 4.4, 0.09, 0.004, seconds);
            }
        }
        true
    }
    fn touch(&mut self, touch: &Touch) {
        match (touch.phase, Self::cell(touch.at)) {
            (Phase::Down, Some((r, c))) => {
                self.on[r][c] ^= true;
                (self.paint, self.here) = (Some(self.on[r][c]), (r, c));
            }
            (Phase::Move, Some((r, c))) => {
                if let Some(on) = self.paint {
                    (self.on[r][c], self.here) = (on, (r, c));
                }
            }
            (Phase::Up | Phase::Leave, _) => self.paint = None,
            _ => {}
        }
    }
    fn key(&mut self, key: Key, _: bool) -> bool {
        let (r, c) = &mut self.here;
        match key {
            Key::Left => *c = c.saturating_sub(1),
            Key::Right => *c = (*c + 1).min(15),
            Key::Up => *r = r.saturating_sub(1),
            Key::Down => *r = (*r + 1).min(LANES - 1),
            _ if super::enters(key) => self.on[*r][*c] ^= true,
            _ => return false,
        }
        true
    }
    fn changed(&self) -> bool {
        self.on != BEATS.map(|lane| lane.map(|v| v == 1))
    }
    fn reset(&mut self) {
        self.on = BEATS.map(|lane| lane.map(|v| v == 1));
    }
    fn says(&self) -> String {
        let (r, c) = self.here;
        format!("{}, step {}, {}", ["Kick", "Snare", "Hat", "Clap"][r], c + 1, if self.on[r][c] { "on" } else { "off" })
    }
}

// ---- Piano roll

#[derive(Clone, Copy, PartialEq)]
struct Note {
    row: i32,
    from: f32, // in sixteenth notes
    long: f32,
}

struct Roll {
    notes: Vec<Note>,
    shown: Vec<[Spring; 3]>,
    pops: Vec<Spring>,
    held: Option<(usize, bool, Point, Note)>, // which one, whether by its end, where it was pressed, its shape before
    time: f32,
}

const PITCHES: i32 = 8;

impl Roll {
    fn usual() -> Vec<Note> {
        [(6, 0.0, 3.0), (4, 3.0, 1.0), (3, 4.0, 4.0), (5, 8.0, 2.0), (2, 10.0, 2.0), (1, 12.0, 4.0)].map(|(row, from, long)| Note { row, from, long }).to_vec()
    }
    fn new() -> Self {
        let notes = Self::usual();
        let mut roll = Roll { shown: vec![], pops: vec![], notes: vec![], held: None, time: 0.0 };
        notes.into_iter().for_each(|n| roll.add(n, 0.0));
        roll
    }
    fn add(&mut self, n: Note, pop: f32) {
        self.notes.push(n);
        self.shown.push([Spring::new(n.row as f32), Spring::new(n.from), Spring::new(n.long)]);
        self.pops.push(Spring::new(pop));
    }
    fn remove(&mut self, i: usize) {
        self.notes.remove(i);
        self.shown.remove(i);
        self.pops.remove(i);
        self.held = None; // the number that is held no longer matches
    }
    fn place(p: Point) -> (f32, i32) {
        ((p.x - LEFT) / LONG * 16.0, ((p.y - 12.0) / 16.0).floor() as i32)
    }
}

impl Piece for Roll {
    fn size(&self) -> (f32, f32) {
        (LARGE, 152.0)
    }
    fn grabs(&self, _: Point) -> bool {
        true
    }
    fn draw(&self, to: &mut Sheet) {
        let x = |v: f32| LEFT + LONG * v / 16.0;
        for r in 0..=PITCHES {
            to.line(at(LEFT, 12.0 + 16.0 * r as f32), at(RIGHT, 12.0 + 16.0 * r as f32), 1.0, HINT);
        }
        for c in 0..=4 {
            to.line(at(x(c as f32 * 4.0), 12.0), at(x(c as f32 * 4.0), 140.0), 1.0, HINT.times(1.6));
        }
        let now = self.time * 16.0;
        for (i, [row, from, long]) in self.shown.iter().enumerate() {
            let y = 20.0 + 16.0 * row.at;
            let ring = if now >= from.at && now < from.at + long.at { 1.0 } else { 0.0 };
            let held = self.held.is_some_and(|h| h.0 == i);
            let thick = (9.0 + 4.0 * ring + if held { 3.0 } else { 0.0 }) * (1.0 - self.pops[i].at);
            if thick > 0.3 {
                to.line(at(x(from.at) + 1.0, y), at(x(from.at + long.at) - 1.0, y), thick, INK);
            }
        }
        to.line(at(x(now), 12.0), at(x(now), 140.0), 1.6, INK);
    }
    fn step(&mut self, seconds: f32) -> bool {
        self.time = (self.time + seconds / 2.14) % 1.0;
        for (i, note) in self.notes.iter().enumerate() {
            for (now, want) in self.shown[i].iter_mut().zip([note.row as f32, note.from, note.long]) {
                now.go(want, 0.022, 0.003, seconds);
            }
            self.pops[i].go(0.0, 0.03, 0.004, seconds);
        }
        true
    }
    fn touch(&mut self, touch: &Touch) {
        let (c, r) = Self::place(touch.at);
        match touch.phase {
            Phase::Down => {
                // The end can be grabbed from a little outside too
                let hit = self.notes.iter().position(|n| n.row == r && (n.from - 0.2..n.from + n.long + 0.4).contains(&c));
                match hit {
                    Some(i) if touch.taps == 2 => self.remove(i),
                    Some(i) => {
                        let n = self.notes[i];
                        self.held = Some((i, c > n.from + n.long - 0.7, touch.at, n));
                    }
                    None if (0..PITCHES).contains(&r) => {
                        let n = Note { row: r, from: c.floor().clamp(0.0, 15.0), long: 1.0 };
                        self.add(n, 1.0);
                        self.held = Some((self.notes.len() - 1, true, touch.at, n));
                    }
                    None => {}
                }
            }
            Phase::Move => {
                if let Some((i, end, from, old)) = self.held {
                    let dx = (touch.at.x - from.x) / LONG * 16.0;
                    let step = |v: f32| if touch.fine { v } else { v.round() };
                    if end {
                        self.notes[i].long = step(old.long + dx).clamp(1.0, 16.0 - old.from);
                    } else {
                        self.notes[i].from = step(old.from + dx).clamp(0.0, 16.0 - old.long);
                        self.notes[i].row = (old.row + ((touch.at.y - from.y) / 16.0).round() as i32).clamp(0, PITCHES - 1);
                    }
                }
            }
            Phase::Up | Phase::Leave => self.held = None,
            _ => {}
        }
    }
    fn key(&mut self, key: Key, _: bool) -> bool {
        match key {
            Key::Up => self.notes.iter_mut().for_each(|n| n.row = (n.row - 1).max(0)),
            Key::Down => self.notes.iter_mut().for_each(|n| n.row = (n.row + 1).min(PITCHES - 1)),
            Key::Backspace if !self.notes.is_empty() => self.remove(self.notes.len() - 1),
            _ => return false,
        }
        true
    }
    fn changed(&self) -> bool {
        self.notes != Self::usual()
    }
    fn reset(&mut self) {
        let time = self.time;
        *self = Roll { time, ..Roll::new() };
        self.pops.iter_mut().for_each(|p| *p = Spring::new(1.0));
    }
    fn says(&self) -> String {
        format!("{} notes", self.notes.len())
    }
}

// ---- Patch

struct Patch {
    wires: Vec<(usize, usize, f32, Spring)>, // out, in, amount, sag
    held: Option<(usize, Point)>,
    time: f32,
    drag: Option<(usize, f32)>, // the wire whose amount is being changed, and the last height
}

const OUTS: [&str; 4] = ["LFO", "Envelope", "Velocity", "Wheel"];
const INS: [&str; 4] = ["Cutoff", "Pitch", "Drive", "Level"];
const PORTS: (f32, f32) = (96.0, LARGE - 84.0);

impl Patch {
    fn new() -> Self {
        Patch { wires: vec![(0, 0, 0.7, Spring::new(1.0)), (1, 3, 0.45, Spring::new(1.0))], held: None, time: 0.0, drag: None }
    }
    fn y(i: usize) -> f32 {
        28.0 + 34.0 * i as f32
    }
    /// A wire that sags
    fn wire(a: Point, b: Point, sag: f32, t: f32) -> Point {
        let s = ease(t);
        at(mix(a.x, b.x, t), mix(a.y, b.y, s) + sag * 16.0 * (PI * t).sin())
    }
}

impl Piece for Patch {
    fn size(&self) -> (f32, f32) {
        (LARGE, 160.0)
    }
    fn grabs(&self, _: Point) -> bool {
        true
    }
    fn draw(&self, to: &mut Sheet) {
        for i in 0..4 {
            let y = Self::y(i);
            let (used, fed) = (self.wires.iter().any(|w| w.0 == i), self.wires.iter().any(|w| w.1 == i));
            to.text(OUTS[i], at(PORTS.0 - 14.0, y + 5.0), NAME, INK.times(if used { 1.0 } else { 0.6 }), Side::Right);
            to.text(INS[i], at(PORTS.1 + 14.0, y + 5.0), NAME, INK.times(if fed { 1.0 } else { 0.6 }), Side::Left);
            to.arc(at(PORTS.0, y), 5.0, 0.0, 1.0, 1.4, INK);
            to.arc(at(PORTS.1, y), 5.0, 0.0, 1.0, 1.4, INK);
        }
        for (a, b, amount, sag) in &self.wires {
            let (p, q) = (at(PORTS.0, Self::y(*a)), at(PORTS.1, Self::y(*b)));
            // The amount is the thickness of the wire. What flows through it runs along as a bulge
            to.taper((0..=48).map(|i| i as f32 / 48.0).map(|t| {
                let flow = (0.5 + 0.5 * (TAU * (t * 2.0 - self.time * 1.4)).sin()).powi(4);
                (Self::wire(p, q, sag.at, t), 1.2 + amount * (4.0 + 5.0 * flow))
            }), INK);
            to.dot(p, 5.0, INK);
            to.dot(q, 5.0, INK);
        }
        if let Some((a, p)) = self.held {
            let from = at(PORTS.0, Self::y(a));
            to.path((0..=32).map(|i| Self::wire(from, p, 0.7, i as f32 / 32.0)), 3.0, INK);
            to.dot(from, 5.0, INK);
            to.dot(p, 6.5, INK);
        }
    }
    fn step(&mut self, seconds: f32) -> bool {
        self.time = (self.time + seconds) % 100.0;
        self.wires.iter_mut().for_each(|w| {
            w.3.swing(1.0, 2.2, 0.16, 0.004, seconds);
        });
        true
    }
    fn touch(&mut self, touch: &Touch) {
        let row = |y: f32| (((y - 11.0) / 34.0).max(0.0) as usize).min(3);
        match touch.phase {
            Phase::Down => {
                if touch.at.x < PORTS.0 + 22.0 {
                    self.held = Some((row(touch.at.y), touch.at));
                } else if touch.at.x > PORTS.1 - 22.0 {
                    // Grabbed on the input side, the wire comes off
                    if let Some(i) = self.wires.iter().rposition(|w| w.1 == row(touch.at.y)) {
                        let (a, ..) = self.wires.remove(i);
                        (self.held, self.drag) = (Some((a, touch.at)), None);
                    }
                } else {
                    let near = self.wires.iter().enumerate().map(|(i, w)| {
                        let (p, q) = (at(PORTS.0, Self::y(w.0)), at(PORTS.1, Self::y(w.1)));
                        (i, (0..=24).map(|k| far(Self::wire(p, q, w.3.at, k as f32 / 24.0), touch.at)).fold(f32::MAX, f32::min))
                    }).filter(|n| n.1 < 24.0).min_by(|a, b| a.1.total_cmp(&b.1));
                    self.drag = near.map(|(i, _)| (i, touch.at.y));
                }
            }
            Phase::Move => {
                if let Some((_, p)) = &mut self.held {
                    *p = touch.at;
                }
                if let Some((i, y)) = &mut self.drag {
                    self.wires[*i].2 = (self.wires[*i].2 + (*y - touch.at.y) / 90.0).clamp(0.05, 1.0);
                    *y = touch.at.y;
                }
            }
            Phase::Up => {
                if let Some((a, p)) = self.held.take() {
                    let b = row(p.y);
                    if p.x > PORTS.1 - 34.0 && !self.wires.iter().any(|w| (w.0, w.1) == (a, b)) {
                        self.wires.push((a, b, 0.6, Spring::new(2.6)));
                    }
                }
                self.drag = None;
            }
            Phase::Leave => (self.held, self.drag) = (None, None),
            _ => {}
        }
    }
    fn key(&mut self, key: Key, _: bool) -> bool {
        let last = self.wires.last_mut();
        match (key, last) {
            (Key::Up, Some(w)) => w.2 = (w.2 + 0.05).min(1.0),
            (Key::Down, Some(w)) => w.2 = (w.2 - 0.05).max(0.05),
            (Key::Backspace, Some(_)) => self.wires.truncate(self.wires.len() - 1),
            _ => return false,
        }
        true
    }
    fn changed(&self) -> bool {
        let now: Vec<_> = self.wires.iter().map(|w| (w.0, w.1, w.2)).collect();
        now != [(0, 0, 0.7), (1, 3, 0.45)]
    }
    fn reset(&mut self) {
        let time = self.time;
        *self = Patch { time, ..Patch::new() };
    }
    fn says(&self) -> String {
        self.wires.iter().map(|w| format!("{} to {} {:.0}%", OUTS[w.0], INS[w.1], w.2 * 100.0)).collect::<Vec<_>>().join(", ")
    }
}

// ---- Pad

struct Pad {
    want: (f32, f32),
    now: [Spring; 2],
    speed: (f32, f32),
    trail: Vec<Point>,
    held: Option<Point>,
}

impl Pad {
    fn new() -> Self {
        Pad { want: (0.4, 0.6), now: [Spring::new(0.4), Spring::new(0.6)], speed: (0.0, 0.0), trail: vec![Self::on(0.4, 0.6); 26], held: None }
    }
    fn on(x: f32, y: f32) -> Point {
        at(20.0 + 120.0 * x, 140.0 - 120.0 * y)
    }
}

impl Piece for Pad {
    fn size(&self) -> (f32, f32) {
        (160.0, 184.0)
    }
    fn grabs(&self, p: Point) -> bool {
        p.y < 152.0
    }
    fn draw(&self, to: &mut Sheet) {
        to.frame(Area { x0: 14.0, y0: 14.0, x1: 146.0, y1: 146.0 }, 1.2, FAINT);
        let p = Self::on(self.now[0].at, self.now[1].at);
        to.line(at(p.x, 14.0), at(p.x, 146.0), 1.0, HINT.times(1.6));
        to.line(at(14.0, p.y), at(146.0, p.y), 1.0, HINT.times(1.6));
        let n = self.trail.len() as f32;
        to.taper(self.trail.iter().enumerate().map(|(i, &p)| (p, 15.0 * (i as f32 / n).powi(2))).chain([(p, 15.0)]), INK);
        to.dot(p, if self.held.is_some() { 11.0 } else { 7.5 }, INK);
        to.text(&format!("Tone {:.0}", self.want.0 * 100.0), at(16.0, 172.0), UNIT, INK, Side::Left);
        to.text(&format!("Space {:.0}", self.want.1 * 100.0), at(144.0, 172.0), UNIT, INK, Side::Right);
    }
    fn step(&mut self, seconds: f32) -> bool {
        if self.held.is_none() && (self.speed.0.abs() + self.speed.1.abs()) > 0.02 {
            // Thrown, it bounces off the walls until it stops
            for (v, s) in [(&mut self.want.0, &mut self.speed.0), (&mut self.want.1, &mut self.speed.1)] {
                *v += *s * seconds;
                if !(0.0..=1.0).contains(v) {
                    *v = v.clamp(0.0, 1.0);
                    *s *= -0.7;
                }
                *s *= (-seconds / 0.5).exp();
            }
        } else if self.held.is_none() {
            self.speed = (0.0, 0.0);
        } else {
            let fade = (-seconds / 0.06).exp();
            self.speed = (self.speed.0 * fade, self.speed.1 * fade);
        }
        let a = self.now[0].go(self.want.0, 0.016, 0.0006, seconds);
        let b = self.now[1].go(self.want.1, 0.016, 0.0006, seconds);
        let p = Self::on(self.now[0].at, self.now[1].at);
        let still = self.trail.iter().all(|q| far(*q, p) < 0.05);
        self.trail.rotate_left(1);
        if let Some(last) = self.trail.last_mut() {
            *last = p;
        }
        a || b || !still || self.held.is_some()
    }
    fn touch(&mut self, touch: &Touch) {
        let place = |p: Point| (((p.x - 20.0) / 120.0).clamp(0.0, 1.0), ((140.0 - p.y) / 120.0).clamp(0.0, 1.0));
        match touch.phase {
            Phase::Down if touch.taps == 2 => self.reset(),
            Phase::Down => (self.held, self.want, self.speed) = (Some(touch.at), place(touch.at), (0.0, 0.0)),
            Phase::Move => {
                if self.held.is_some() {
                    let (new, old) = (place(touch.at), self.want);
                    let by = |a: f32, b: f32, s: f32| mix(s, (a - b) * 60.0, 0.4).clamp(-6.0, 6.0);
                    self.speed = (by(new.0, old.0, self.speed.0), by(new.1, old.1, self.speed.1));
                    self.want = new;
                }
            }
            Phase::Up | Phase::Leave => self.held = None,
            _ => {}
        }
    }
    fn key(&mut self, key: Key, fine: bool) -> bool {
        let by = if fine { 0.002 } else { 0.02 };
        match key {
            Key::Left => self.want.0 = (self.want.0 - by).max(0.0),
            Key::Right => self.want.0 = (self.want.0 + by).min(1.0),
            Key::Up => self.want.1 = (self.want.1 + by).min(1.0),
            Key::Down => self.want.1 = (self.want.1 - by).max(0.0),
            Key::Delete => self.reset(),
            _ => return false,
        }
        true
    }
    fn changed(&self) -> bool {
        self.want != (0.4, 0.6)
    }
    fn reset(&mut self) {
        (self.want, self.speed, self.held) = ((0.4, 0.6), (0.0, 0.0), None);
    }
    fn says(&self) -> String {
        format!("Tone {:.0}, space {:.0}", self.want.0 * 100.0, self.want.1 * 100.0)
    }
}

// ---- Automation

struct Lane {
    points: Vec<(f32, f32)>,
    now: Vec<[Spring; 2]>,
    grow: Vec<Spring>,
    held: Option<usize>,
    time: f32,
}

const FIRST: [(f32, f32); 5] = [(0.0, 0.25), (0.28, 0.72), (0.5, 0.4), (0.74, 0.86), (1.0, 0.3)];

impl Lane {
    fn new() -> Self {
        Lane { points: FIRST.to_vec(), now: FIRST.iter().map(|&(x, y)| [Spring::new(x), Spring::new(y)]).collect(), grow: vec![Spring::new(0.0); 5], held: None, time: 0.0 }
    }
    fn on(x: f32, y: f32) -> Point {
        at(LEFT + LONG * x, 108.0 - 88.0 * y)
    }
    fn curve(&self, x: f32) -> f32 {
        let i = self.now.iter().position(|p| p[0].at >= x).unwrap_or(self.now.len() - 1).max(1);
        let (a, b) = (self.now[i - 1], self.now[i]);
        mix(a[1].at, b[1].at, ease(span(x, a[0].at, b[0].at)))
    }
}

impl Piece for Lane {
    fn size(&self) -> (f32, f32) {
        (LARGE, 128.0)
    }
    fn grabs(&self, _: Point) -> bool {
        true
    }
    fn draw(&self, to: &mut Sheet) {
        to.line(at(LEFT, 108.0), at(RIGHT, 108.0), 1.2, FAINT);
        to.taper((0..=120).map(|i| i as f32 / 120.0).map(|x| (Self::on(x, self.curve(x)), 2.4 + 5.0 * (-((x - self.time) / 0.05).powi(2)).exp())), INK);
        for (p, g) in self.now.iter().zip(&self.grow) {
            knot(to, Self::on(p[0].at, p[1].at), g.at);
        }
        let x = LEFT + LONG * self.time;
        to.line(at(x, 14.0), at(x, 114.0), 1.4, INK);
    }
    fn step(&mut self, seconds: f32) -> bool {
        self.time = (self.time + seconds / 4.3) % 1.0;
        swell(&mut self.grow, self.held, seconds);
        for (now, want) in self.now.iter_mut().zip(&self.points) {
            now[0].go(want.0, 0.02, 0.0005, seconds);
            now[1].swing(want.1, 4.6, 0.08, 0.001, seconds);
        }
        true
    }
    fn touch(&mut self, touch: &Touch) {
        let place = (((touch.at.x - LEFT) / LONG).clamp(0.0, 1.0), ((108.0 - touch.at.y) / 88.0).clamp(0.0, 1.0));
        match touch.phase {
            Phase::Down => {
                let near = nearest(self.points.iter().map(|p| Self::on(p.0, p.1)), touch.at, 26.0);
                match near {
                    Some(i) if touch.taps == 2 && i > 0 && i + 1 < self.points.len() => {
                        self.points.remove(i);
                        self.now.remove(i);
                        self.grow.remove(i);
                        self.held = None;
                    }
                    Some(i) => self.held = Some(i),
                    None if self.points.len() < 14 => {
                        let i = self.points.iter().position(|p| p.0 > place.0).unwrap_or(self.points.len() - 1).max(1);
                        let y = self.curve(place.0);
                        self.points.insert(i, place);
                        self.now.insert(i, [Spring::new(place.0), Spring::new(y)]);
                        self.grow.insert(i, Spring::new(0.0));
                        self.held = Some(i);
                    }
                    None => {}
                }
            }
            Phase::Move => {
                if let Some(i) = self.held {
                    let last = self.points.len() - 1;
                    // The two ends move only up and down. The points in between do not pass their neighbours
                    let x = if i == 0 { 0.0 } else if i == last { 1.0 } else {
                        // If the gap is too narrow to fit in, the middle of the two
                        let (a, b) = (self.points[i - 1].0, self.points[i + 1].0);
                        if b - a > 0.02 { place.0.clamp(a + 0.01, b - 0.01) } else { (a + b) * 0.5 }
                    };
                    self.points[i] = (x, place.1);
                }
            }
            Phase::Up | Phase::Leave => self.held = None,
            _ => {}
        }
    }
    fn changed(&self) -> bool {
        self.points != FIRST
    }
    fn reset(&mut self) {
        let time = self.time;
        *self = Lane { time, ..Lane::new() };
    }
    fn says(&self) -> String {
        format!("{} points", self.points.len())
    }
}

// ---- Trim

struct Trim {
    ends: [f32; 2],
    now: [Spring; 2],
    grow: [Spring; 2],
    held: Option<usize>,
    time: f32,
}

fn clip_height(x: f32) -> f32 {
    let hits = [0.06, 0.24, 0.31, 0.5, 0.68, 0.84];
    hits.iter().map(|h| if x >= *h { (-(x - h) * 17.0).exp() } else { 0.0 }).fold(0.0, f32::max) * (0.62 + 0.38 * (x * 311.0).sin().abs())
}

impl Trim {
    fn new() -> Self {
        Trim { ends: [0.22, 0.8], now: [Spring::new(0.22), Spring::new(0.8)], grow: [Spring::new(0.0); 2], held: None, time: 0.0 }
    }
}

impl Piece for Trim {
    fn size(&self) -> (f32, f32) {
        (LARGE, 128.0)
    }
    fn grabs(&self, _: Point) -> bool {
        true
    }
    fn draw(&self, to: &mut Sheet) {
        let [a, b] = self.now.map(|n| n.at);
        let x = |v: f32| LEFT + LONG * v;
        for i in 0..104 {
            let v = (i as f32 + 0.5) / 104.0;
            let high = 1.5 + 42.0 * clip_height(v);
            // Close to a cut, it fades out
            let on = span(v, a - 0.012, a + 0.012) * (1.0 - span(v, b - 0.012, b + 0.012));
            let play = (-((v - mix(a, b, self.time)) / 0.02).powi(2)).exp() * on;
            to.line(at(x(v), 58.0 - high), at(x(v), 58.0 + high), 1.8 + 1.2 * play, INK.times(0.2 + 0.8 * on));
        }
        for (i, e) in [a, b].into_iter().enumerate() {
            let g = self.grow[i].at;
            to.line(at(x(e), 8.0), at(x(e), 108.0), 3.0 + 2.5 * g, INK);
            let way = if i == 0 { 1.0 } else { -1.0 };
            to.fill([at(x(e), 8.0), at(x(e) + way * (9.0 + 3.0 * g), 8.0), at(x(e), 18.0 + 3.0 * g)], INK);
        }
        to.text(&format!("{:.2} s", (self.ends[1] - self.ends[0]) * 3.2), at(LARGE * 0.5, 122.0), UNIT, INK, Side::Middle);
    }
    fn step(&mut self, seconds: f32) -> bool {
        self.time = (self.time + seconds / (3.2 * (self.ends[1] - self.ends[0])).max(0.1)) % 1.0;
        swell(&mut self.grow, self.held, seconds);
        for i in 0..2 {
            self.now[i].go(self.ends[i], 0.018, 0.0004, seconds);
        }
        true
    }
    fn touch(&mut self, touch: &Touch) {
        let v = ((touch.at.x - LEFT) / LONG).clamp(0.0, 1.0);
        match touch.phase {
            Phase::Down if touch.taps == 2 => self.reset(),
            Phase::Down => self.held = Some(usize::from((v - self.ends[1]).abs() < (v - self.ends[0]).abs())),
            Phase::Move => match self.held {
                Some(0) => self.ends[0] = v.min(self.ends[1] - 0.03),
                Some(_) => self.ends[1] = v.max(self.ends[0] + 0.03),
                None => {}
            },
            Phase::Up | Phase::Leave => self.held = None,
            _ => {}
        }
    }
    fn key(&mut self, key: Key, _: bool) -> bool {
        match key {
            Key::Left => self.ends[0] = (self.ends[0] - 0.01).max(0.0),
            Key::Right => self.ends[0] = (self.ends[0] + 0.01).min(self.ends[1] - 0.03),
            Key::Down => self.ends[1] = (self.ends[1] - 0.01).max(self.ends[0] + 0.03),
            Key::Up => self.ends[1] = (self.ends[1] + 0.01).min(1.0),
            _ => return false,
        }
        true
    }
    fn changed(&self) -> bool {
        self.ends != [0.22, 0.8]
    }
    fn reset(&mut self) {
        (self.ends, self.held) = ([0.22, 0.8], None);
    }
    fn says(&self) -> String {
        format!("{:.2} to {:.2} seconds", self.ends[0] * 3.2, self.ends[1] * 3.2)
    }
}

// ---- Keyboard

struct Keys {
    down: Option<usize>,
    force: f32,
    press: [Spring; 24],
    ring: [f32; 24],
    octave: i32,
}

const WHITES: [usize; 7] = [0, 2, 4, 5, 7, 9, 11];

impl Keys {
    fn new() -> Self {
        Keys { down: None, force: 0.0, press: [Spring::new(0.0); 24], ring: [0.0; 24], octave: 3 }
    }
    fn area(key: usize) -> (Area, bool) {
        let one = LONG / 14.0;
        let (octave, step) = (key / 12, key % 12);
        if let Some(i) = WHITES.iter().position(|&w| w == step) {
            let x = LEFT + one * (i + 7 * octave) as f32;
            (Area { x0: x, x1: x + one, y0: 14.0, y1: 104.0 }, false)
        } else {
            let after = WHITES.iter().filter(|&&w| w < step).count();
            let x = LEFT + one * (after + 7 * octave) as f32;
            (Area { x0: x - one * 0.3, x1: x + one * 0.3, y0: 14.0, y1: 68.0 }, true)
        }
    }
    fn find(p: Point) -> Option<(usize, f32)> {
        let hit = |black: bool| (0..24).find(|&k| Self::area(k).1 == black && Self::area(k).0.has(p));
        hit(true).or_else(|| hit(false)).map(|k| (k, span(p.y, 14.0, Self::area(k).0.y1)))
    }
    fn hit(&mut self, key: Option<(usize, f32)>) {
        if key.map(|k| k.0) != self.down {
            if let Some((k, force)) = key {
                (self.ring[k], self.force) = (0.3 + 0.7 * force, force);
            }
            self.down = key.map(|k| k.0);
        }
    }
}

impl Piece for Keys {
    fn size(&self) -> (f32, f32) {
        (LARGE, 136.0)
    }
    fn grabs(&self, p: Point) -> bool {
        Self::find(p).is_some()
    }
    fn draw(&self, to: &mut Sheet) {
        for black in [false, true] {
            for k in 0..24 {
                let (area, is) = Self::area(k);
                if is != black {
                    continue;
                }
                let (p, ring) = (self.press[k].at, self.ring[k]);
                if black {
                    to.block(area.grown(1.5), GROUND);
                    to.block(Area { y0: 14.0, y1: area.y1 + 3.0 * p, ..area }, INK);
                    if ring > 0.02 {
                        to.block(Area { y0: area.y1 - 44.0 * ring, x0: area.x0 + 3.0, x1: area.x1 - 3.0, y1: area.y1 - 3.0 }, GROUND.times(0.85));
                    }
                } else {
                    to.line(at(area.x1, 14.0), at(area.x1, 104.0), 1.0, FAINT);
                    // The harder it is played, the higher the ink rises, and it goes down until the note has ended
                    if ring > 0.01 {
                        to.block(Area { x0: area.x0 + 1.0, x1: area.x1 - 1.0, y0: 104.0 - 90.0 * ring, y1: 104.0 }, INK);
                    }
                }
            }
        }
        to.line(at(LEFT, 14.0), at(RIGHT, 14.0), 1.6, INK);
        to.line(at(LEFT, 104.0), at(RIGHT, 104.0), 4.0, INK);
        to.line(at(LEFT, 14.0), at(LEFT, 104.0), 1.0, FAINT);
        let name = |k: usize| format!("{}{}", ["C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B"][k % 12], self.octave + (k / 12) as i32);
        let loudest = (0..24).max_by(|&a, &b| self.ring[a].total_cmp(&self.ring[b])).unwrap_or(0);
        if self.ring[loudest] > 0.02 {
            to.text(&format!("{}, {:.0}", name(loudest), 1.0 + 126.0 * self.force), at(LARGE * 0.5, 127.0), UNIT, INK, Side::Middle);
        }
        to.text(&name(0), at(LEFT, 127.0), MARKS, SOFT, Side::Left);
        to.text(&name(23), at(RIGHT, 127.0), MARKS, SOFT, Side::Right);
    }
    fn step(&mut self, seconds: f32) -> bool {
        let mut moving = false;
        for k in 0..24 {
            let on = self.down == Some(k);
            moving |= self.press[k].go(f32::from(on), 0.02, 0.004, seconds);
            if self.ring[k] > 0.0 {
                self.ring[k] *= (-seconds / if on { 1.4 } else { 0.16 }).exp();
                if self.ring[k] < 0.008 {
                    self.ring[k] = 0.0;
                }
                moving = true;
            }
        }
        moving
    }
    fn touch(&mut self, touch: &Touch) {
        match touch.phase {
            Phase::Down => self.hit(Self::find(touch.at)),
            Phase::Move => self.hit(Self::find(at(touch.at.x, touch.at.y.clamp(15.0, 103.0)))),
            Phase::Up | Phase::Leave => self.down = None,
            _ => {}
        }
    }
    fn key(&mut self, key: Key, _: bool) -> bool {
        match key {
            Key::Left => self.octave = (self.octave - 1).max(0),
            Key::Right => self.octave = (self.octave + 1).min(6),
            Key::Char(c) => {
                // The computer keyboard can play it too (the row of A is the white keys, the row above it the black keys)
                let Some(k) = "awsedftgyhujk".find(c.to_ascii_lowercase()) else { return false };
                (self.ring[k], self.force) = (0.8, 0.7);
            }
            _ => return false,
        }
        true
    }
    fn changed(&self) -> bool {
        self.octave != 3
    }
    fn reset(&mut self) {
        (self.octave, self.down) = (3, None);
    }
    fn says(&self) -> String {
        format!("Octave {}", self.octave)
    }
}

// ---- Crossover

struct Split {
    walls: [f32; 3],
    now: [Spring; 3],
    grow: [Spring; 3],
    held: Option<usize>,
    solo: Option<usize>,
    on: [Spring; 4],
    level: [f32; 4],
    ear: super::ear::Ear,
}

const WALLS: [f32; 3] = [0.26, 0.55, 0.8];

impl Split {
    fn new() -> Self {
        Split { walls: WALLS, now: WALLS.map(Spring::new), grow: [Spring::new(0.0); 3], held: None, solo: None, on: [Spring::new(1.0); 4], level: [0.0; 4], ear: super::ear::Ear::default() }
    }
    fn band(&self, x: f32) -> usize {
        self.walls.iter().filter(|&&w| w < x).count()
    }
}

impl Piece for Split {
    fn size(&self) -> (f32, f32) {
        (LARGE, 140.0)
    }
    fn grabs(&self, p: Point) -> bool {
        self.walls.iter().any(|w| (LEFT + LONG * w - p.x).abs() < 18.0)
    }
    fn draw(&self, to: &mut Sheet) {
        let x = |v: f32| LEFT + LONG * v;
        let edge = |i: usize| if i == 0 { 0.0 } else if i == 4 { 1.0 } else { self.now[i - 1].at };
        for i in 0..4 {
            let (a, b) = (x(edge(i)) + 5.0, x(edge(i + 1)) - 5.0);
            // The louder the band, the thicker the line
            to.line(at(a, 64.0), at(b.max(a), 64.0), 1.2 + 84.0 * self.level[i], INK.times(0.14 + 0.86 * self.on[i].at));
            // When the band is too narrow for its name, the name fades out
            let name = ["Low", "Low mid", "High mid", "High"][i];
            let room = span(b - a, crate::view::sheet::wide(name, UNIT) - 12.0, crate::view::sheet::wide(name, UNIT));
            to.text(name, at((a + b) * 0.5, 130.0), UNIT, INK.times((0.5 + 0.5 * self.on[i].at) * room), Side::Middle);
        }
        for (i, w) in self.now.iter().enumerate() {
            let g = self.grow[i].at;
            to.line(at(x(w.at), 16.0), at(x(w.at), 112.0), 2.0 + 3.0 * g, INK);
            if g > 0.05 {
                let (n, unit) = hertz_text(hertz(w.at));
                to.text(&format!("{n} {unit}"), at(x(w.at).clamp(50.0, LARGE - 50.0), 12.0), Type { size: 12.0, ..NAME }, INK.times(g), Side::Middle);
            }
        }
    }
    fn step(&mut self, seconds: f32) -> bool {
        self.ear.listen();
        swell(&mut self.grow, self.held, seconds);
        let mut sums = [0.0_f32; 4];
        for i in 0..super::ear::BANDS {
            let v = i as f32 / (super::ear::BANDS - 1) as f32;
            let lift = 3.0 * (super::ear::band_hertz(i as f32) / 1000.0).log2();
            let band = self.band(v);
            sums[band] = sums[band].max(self.ear.bands[i] + lift);
        }
        for i in 0..3 {
            self.now[i].go(self.walls[i], 0.018, 0.0004, seconds);
        }
        for i in 0..4 {
            let goal = span(sums[i], -44.0, 8.0).powi(2);
            let pace = if goal > self.level[i] { 0.02 } else { 0.13 };
            self.level[i] += (goal - self.level[i]) * (1.0 - (-seconds / pace).exp());
            self.on[i].go(f32::from(self.solo.is_none_or(|s| s == i)), 0.04, 0.004, seconds);
        }
        true
    }
    fn hear(&mut self, sound: &Sound) {
        self.ear.hear(sound);
    }
    fn touch(&mut self, touch: &Touch) {
        let v = ((touch.at.x - LEFT) / LONG).clamp(0.02, 0.98);
        match touch.phase {
            Phase::Down if touch.taps == 2 => self.reset(),
            Phase::Down => self.held = nearest(self.walls.iter().map(|w| at(LEFT + LONG * w, touch.at.y)), touch.at, 18.0),
            Phase::Move => {
                if let Some(i) = self.held {
                    let (low, high) = (if i == 0 { 0.02 } else { self.walls[i - 1] + 0.05 }, if i == 2 { 0.98 } else { self.walls[i + 1] - 0.05 });
                    self.walls[i] = v.clamp(low, high);
                }
            }
            Phase::Up => {
                if self.held.take().is_none() && far(touch.at, touch.from) < 8.0 {
                    let band = self.band(v);
                    self.solo = if self.solo == Some(band) { None } else { Some(band) };
                }
            }
            Phase::Leave => self.held = None,
            _ => {}
        }
    }
    fn key(&mut self, key: Key, _: bool) -> bool {
        match key {
            Key::Char(c @ '1'..='4') => {
                let band = c as usize - '1' as usize;
                self.solo = if self.solo == Some(band) { None } else { Some(band) };
            }
            _ => return false,
        }
        true
    }
    fn changed(&self) -> bool {
        self.walls != WALLS || self.solo.is_some()
    }
    fn reset(&mut self) {
        (self.walls, self.solo, self.held) = (WALLS, None, None);
    }
    fn says(&self) -> String {
        self.solo.map_or("All bands".into(), |i| format!("Only {}", ["low", "low mid", "high mid", "high"][i]))
    }
}

