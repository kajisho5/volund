//! ボタン。押した手ごたえを、線の太さと長さで返す

use super::{Entry, Push, SMALL, digits, enters, poured, rim};
use crate::view::line::{Area, Point, at};
use crate::view::motion::{Pose, Spring, ease, mix, span};
use crate::view::piece::{Key, Phase, Piece, Sound, Touch};
use crate::view::sheet::{ALARM, FAINT, INK, NAME, SOFT, Shade, Sheet, Side, UNIT, VALUE};
use std::f32::consts::{PI, TAU};

pub const ALL: &[Entry] = &[
    Entry { name: ["Press", "押す"], say: ["Ink opens from your finger, then falls away", "指の所から墨が広がり、離すと落ちる"], make: || Box::new(Press::new()) },
    Entry { name: ["Latch", "入り切り"], say: ["The underline grows until it is the button", "下の線が太くなって、ボタンになる"], make: || Box::new(Latch::new()) },
    Entry { name: ["Hold", "長押し"], say: ["Hold until the line closes. Let go early and it unwinds", "線が 1 周するまで押す。早く離すとほどける"], make: || Box::new(Hold::new()) },
    Entry { name: ["Listen", "押す間だけ"], say: ["It rings only while you hold it", "押している間だけ、線が鳴る"], make: || Box::new(Listen::new()) },
    Entry { name: ["Mute, solo, arm", "M・S・R"], say: ["Three latches in one row", "3 つの入り切りを 1 列に"], make: || Box::new(Strip::new()) },
    Entry { name: ["Learn", "学ぶ"], say: ["It listens for two seconds, then sets the value", "2 秒聴いて、値を決める"], make: || Box::new(Learn::new()) },
    Entry { name: ["Tap", "たたく"], say: ["Tap a tempo. The line breathes with it", "たたいた速さで、線が脈打つ"], make: || Box::new(Tap::new()) },
    Entry { name: ["Undo", "戻す・やり直す"], say: ["Every step is a line. Walk back and forth", "1 手が 1 本の線。前後に歩ける"], make: || Box::new(Undo::new()) },
    Entry { name: ["Compare", "くらべる"], say: ["The curve itself turns from A into B", "曲線そのものが、A から B に変わる"], make: || Box::new(Compare::new()) },
    Entry { name: ["Play", "再生"], say: ["One shape folds into the other", "三角が、2 本の棒に折れる"], make: || Box::new(Play::new()) },
    Entry { name: ["Menu", "メニュー"], say: ["Three lines cross into a close mark", "3 本の線が、閉じる印になる"], make: || Box::new(Menu::new()) },
    Entry { name: ["Add", "足す"], say: ["A plus swings into a tick", "＋が振れて、チェックになる"], make: || Box::new(Add::new()) },
    Entry { name: ["Record", "録音"], say: ["The dot squares up and the clock runs", "丸が四角になって、時計が進む"], make: || Box::new(Record::new()) },
    Entry { name: ["Save", "保存"], say: ["The word becomes the progress, then the answer", "文字が進み具合になり、答えになる"], make: || Box::new(Save::new()) },
];

const LOW: (f32, f32) = (160.0, 84.0);
const FACE: Area = Area { x0: 16.0, y0: 20.0, x1: 144.0, y1: 64.0 };
const MID: Point = at(80.0, 42.0);

fn face() -> Push {
    Push::new(FACE.x0, FACE.y0, FACE.x1, FACE.y1)
}
fn word(to: &mut Sheet, text: &str, shade: Shade) {
    to.text(text, at(MID.x, MID.y + 5.0), NAME, shade, Side::Middle);
}

// ---- 押す

struct Press {
    push: Push,
    ink: Pose,
    top: Spring,
}

impl Press {
    fn new() -> Self {
        Press { push: face(), ink: Pose::at((MID.x, MID.x)), top: Spring::new(FACE.y1) }
    }
    fn open(&mut self, x: f32) {
        let x = x.clamp(FACE.x0, FACE.x1);
        (self.ink, self.top) = (Pose::at((x, x)), Spring::new(FACE.y0));
    }
}

impl Piece for Press {
    fn size(&self) -> (f32, f32) {
        LOW
    }
    fn draw(&self, to: &mut Sheet) {
        to.frame(FACE, 1.2, INK);
        let (x0, x1) = self.ink.ends();
        poured(to, Area { x0, x1, y0: self.top.at, y1: FACE.y1 }, |to, shade| word(to, "Apply", shade));
    }
    fn step(&mut self, seconds: f32) -> bool {
        let wide = self.ink.step_at((FACE.x0, FACE.x1), (0.03, 0.03), 0.05, seconds) && self.top.at < FACE.y1;
        // 広がりきるまでは落とさない。速く押しても、押したことが見える
        let full = self.ink.ends().1 - self.ink.ends().0 > 110.0;
        let fall = !self.push.down && full && self.top.go(FACE.y1, 0.05, 0.05, seconds);
        wide || fall || (!self.push.down && self.top.at < FACE.y1)
    }
    fn touch(&mut self, touch: &Touch) {
        if touch.phase == Phase::Down && FACE.grown(6.0).has(touch.at) {
            self.open(touch.at.x);
        }
        self.push.touch(touch);
    }
    fn key(&mut self, key: Key, _: bool) -> bool {
        if enters(key) {
            self.open(MID.x);
        }
        enters(key)
    }
    fn says(&self) -> String {
        "Apply".into()
    }
}

// ---- 入り切り

struct Latch {
    push: Push,
    on: bool,
    top: Spring,
}

impl Latch {
    fn new() -> Self {
        Latch { push: face(), on: false, top: Spring::new(FACE.y1 - 4.0) }
    }
}

impl Piece for Latch {
    fn size(&self) -> (f32, f32) {
        LOW
    }
    fn draw(&self, to: &mut Sheet) {
        poured(to, Area { y0: self.top.at.min(FACE.y1 - 1.0), ..FACE }, |to, shade| word(to, "Auto gain", shade));
    }
    fn step(&mut self, seconds: f32) -> bool {
        let goal = match (self.on, self.push.down) {
            (true, false) => FACE.y0,
            (true, true) => FACE.y0 + 5.0,
            (false, false) => FACE.y1 - 4.0,
            (false, true) => FACE.y1 - 10.0,
        };
        self.top.swing(goal, 4.0, 0.075, 0.04, seconds)
    }
    fn touch(&mut self, touch: &Touch) {
        self.on ^= self.push.touch(touch);
    }
    fn key(&mut self, key: Key, _: bool) -> bool {
        self.on ^= enters(key);
        enters(key)
    }
    fn changed(&self) -> bool {
        self.on
    }
    fn reset(&mut self) {
        self.on = false;
    }
    fn says(&self) -> String {
        format!("Auto gain {}", if self.on { "on" } else { "off" })
    }
}

// ---- 長押し

struct Hold {
    push: Push,
    way: f32,
    done: f32, // 決まったあとの残りの秒数
    fill: Spring,
}

impl Hold {
    fn new() -> Self {
        Hold { push: face(), way: 0.0, done: 0.0, fill: Spring::new(FACE.y1) }
    }
}

impl Piece for Hold {
    fn size(&self) -> (f32, f32) {
        LOW
    }
    fn grabs(&self, at: Point) -> bool {
        FACE.has(at)
    }
    fn draw(&self, to: &mut Sheet) {
        to.frame(FACE, 1.2, FAINT);
        poured(to, Area { y0: self.fill.at, ..FACE }, |to, shade| word(to, if self.done > 0.0 { "Cleared" } else { "Hold to clear" }, shade));
        if self.way > 0.0 && self.done <= 0.0 {
            let inner = Area { x0: FACE.x0 + 2.5, y0: FACE.y0 + 2.5, x1: FACE.x1 - 2.5, y1: FACE.y1 - 2.5 };
            to.path(rim(inner, 0.0, self.way.min(1.0)), 5.0, INK);
        }
    }
    fn step(&mut self, seconds: f32) -> bool {
        if self.done > 0.0 {
            self.done -= seconds;
            self.fill.go(FACE.y0, 0.03, 0.05, seconds);
            self.way = 0.0;
            return true;
        }
        let fall = self.fill.go(FACE.y1, 0.05, 0.05, seconds);
        let before = self.way;
        if self.push.down {
            self.way += seconds / 0.9;
            if self.way >= 1.0 {
                (self.done, self.push.down) = (1.1, false);
            }
        } else {
            self.way = (self.way - seconds * (1.2 + 3.0 * self.way)).max(0.0);
        }
        fall || self.way != before
    }
    fn touch(&mut self, touch: &Touch) {
        self.push.touch(touch);
    }
    fn key(&mut self, key: Key, _: bool) -> bool {
        if enters(key) {
            self.done = 1.1;
        }
        enters(key)
    }
    fn says(&self) -> String {
        if self.done > 0.0 { "Cleared".into() } else { "Hold to clear".into() }
    }
}

// ---- 押す間だけ

struct Listen {
    push: Push,
    loud: Spring,
    time: f32,
}

impl Listen {
    fn new() -> Self {
        Listen { push: face(), loud: Spring::new(0.0), time: 0.0 }
    }
}

impl Piece for Listen {
    fn size(&self) -> (f32, f32) {
        LOW
    }
    fn grabs(&self, at: Point) -> bool {
        FACE.has(at)
    }
    fn draw(&self, to: &mut Sheet) {
        to.text("Listen", at(MID.x, MID.y + 1.0), NAME, INK, Side::Middle);
        let loud = self.loud.at;
        to.path(
            (0..=96).map(|i| {
                let s = i as f32 / 96.0;
                let hump = (PI * s).sin().powi(2);
                let wave = (s * TAU * 5.0 - self.time * 26.0).sin() * 0.7 + (s * TAU * 11.0 + self.time * 17.0).sin() * 0.3;
                at(mix(FACE.x0, FACE.x1, s), 60.0 + wave * hump * loud * 9.0)
            }),
            mix(4.0, 2.6, loud.clamp(0.0, 1.0)),
            INK,
        );
    }
    fn step(&mut self, seconds: f32) -> bool {
        self.time = (self.time + seconds) % 1000.0;
        self.loud.go(if self.push.down { 1.0 } else { 0.0 }, if self.push.down { 0.02 } else { 0.09 }, 0.004, seconds) || self.push.down
    }
    fn touch(&mut self, touch: &Touch) {
        self.push.touch(touch);
    }
    fn key(&mut self, key: Key, _: bool) -> bool {
        if enters(key) {
            self.loud = Spring { at: 1.0, speed: 6.0 };
        }
        enters(key)
    }
    fn says(&self) -> String {
        if self.push.down { "Listening".into() } else { "Listen".into() }
    }
}

// ---- M・S・R

struct Strip {
    keys: [Push; 3],
    on: [bool; 3],
    tops: [Spring; 3],
    here: usize,
}

impl Strip {
    fn new() -> Self {
        let key = |i: usize| Push::new(16.0 + 44.0 * i as f32, 22.0, 56.0 + 44.0 * i as f32, 62.0);
        Strip { keys: [key(0), key(1), key(2)], on: [false; 3], tops: [Spring::new(58.5); 3], here: 0 }
    }
}

impl Piece for Strip {
    fn size(&self) -> (f32, f32) {
        LOW
    }
    fn draw(&self, to: &mut Sheet) {
        for (i, letter) in ["M", "S", "R"].into_iter().enumerate() {
            let area = self.keys[i].area;
            let ink = Area { y0: self.tops[i].at.min(area.y1 - 1.0), ..area };
            let mid = self.keys[i].mid();
            if i == 2 && self.on[2] {
                // 録音できる状態だけは、人が気づく必要がある
                to.text(letter, at(mid.x, mid.y + 5.0), NAME, INK, Side::Middle);
                to.block(ink, ALARM);
                to.within(ink, |to| to.text(letter, at(mid.x, mid.y + 5.0), NAME, crate::view::sheet::GROUND, Side::Middle));
            } else {
                poured(to, ink, |to, shade| to.text(letter, at(mid.x, mid.y + 5.0), NAME, shade, Side::Middle));
            }
        }
    }
    fn step(&mut self, seconds: f32) -> bool {
        (0..3).fold(false, |moving, i| {
            let area = self.keys[i].area;
            let goal = if self.on[i] { area.y0 + if self.keys[i].down { 4.0 } else { 0.0 } } else { area.y1 - if self.keys[i].down { 9.0 } else { 3.5 } };
            self.tops[i].swing(goal, 4.0, 0.075, 0.04, seconds) | moving
        })
    }
    fn touch(&mut self, touch: &Touch) {
        for i in 0..3 {
            if self.keys[i].touch(touch) {
                self.on[i] ^= true;
                self.here = i;
            }
        }
    }
    fn key(&mut self, key: Key, _: bool) -> bool {
        match key {
            Key::Left => self.here = self.here.saturating_sub(1),
            Key::Right => self.here = (self.here + 1).min(2),
            Key::Char('m' | 'M') => self.on[0] ^= true,
            Key::Char('s' | 'S') => self.on[1] ^= true,
            Key::Char('r' | 'R') => self.on[2] ^= true,
            _ if enters(key) => self.on[self.here] ^= true,
            _ => return false,
        }
        true
    }
    fn changed(&self) -> bool {
        self.on != [false; 3]
    }
    fn reset(&mut self) {
        self.on = [false; 3];
    }
    fn says(&self) -> String {
        ["Mute", "Solo", "Arm"].iter().zip(self.on).map(|(name, on)| format!("{name} {}", if on { "on" } else { "off" })).collect::<Vec<_>>().join(", ")
    }
}

// ---- 学ぶ

struct Learn {
    push: Push,
    left: f32, // 聴く残りの秒数
    time: f32,
    peak: f32,
    value: f32,
    learned: bool,
    fill: Spring,
}

impl Learn {
    fn new() -> Self {
        Learn { push: face(), left: 0.0, time: 0.0, peak: 0.0, value: -18.0, learned: false, fill: Spring::new(0.0) }
    }
    fn start(&mut self) {
        (self.left, self.peak, self.time) = (2.0, 0.0, 0.0);
    }
}

impl Piece for Learn {
    fn size(&self) -> (f32, f32) {
        (160.0, 106.0)
    }
    fn draw(&self, to: &mut Sheet) {
        to.frame(FACE, 1.2, if self.left > 0.0 { FAINT } else { INK });
        let done = self.fill.at.clamp(0.0, 1.0);
        let ink = Area { x1: mix(FACE.x0, FACE.x1, done), ..FACE };
        poured(to, ink, |to, shade| word(to, if self.left > 0.0 { "Listening" } else { "Learn" }, shade));
        if self.left > 0.0 {
            // 先の端と後ろの端が、追いかけっこをしながら回る
            let t = self.time * 0.9;
            let inner = Area { x0: FACE.x0 + 2.0, y0: FACE.y0 + 2.0, x1: FACE.x1 - 2.0, y1: FACE.y1 - 2.0 };
            let long = 0.16 + 0.1 * (t * TAU).sin();
            to.path(rim(inner, t, t + long), 4.0, INK);
        }
        to.text("Threshold", at(FACE.x0, 86.0), UNIT, SOFT, Side::Left);
        to.text(&format!("{} dB", digits(if self.left > 0.0 { 20.0 * self.peak.max(1.0e-3).log10() } else { self.value })), at(FACE.x1, 86.0), UNIT, INK, Side::Right);
    }
    fn step(&mut self, seconds: f32) -> bool {
        self.time += seconds;
        if self.left > 0.0 {
            self.left -= seconds;
            if self.left <= 0.0 {
                self.value = (20.0 * self.peak.max(1.0e-3).log10() - 6.0).max(-60.0);
                (self.learned, self.fill) = (true, Spring::new(1.0));
            }
            return true;
        }
        self.fill.go(0.0, 0.09, 0.002, seconds)
    }
    fn hear(&mut self, sound: &Sound) {
        if self.left > 0.0 {
            self.peak = sound.left.iter().chain(sound.right).fold(self.peak, |peak, x| peak.max(x.abs()));
        }
    }
    fn touch(&mut self, touch: &Touch) {
        if self.push.touch(touch) {
            self.start();
        }
    }
    fn key(&mut self, key: Key, _: bool) -> bool {
        if enters(key) {
            self.start();
        }
        enters(key)
    }
    fn changed(&self) -> bool {
        self.learned
    }
    fn reset(&mut self) {
        (self.learned, self.value, self.left) = (false, -18.0, 0.0);
    }
    fn says(&self) -> String {
        format!("Threshold {} dB", digits(self.value))
    }
}

// ---- たたく

struct Tap {
    push: Push,
    bpm: f32,
    time: f32,
    beat: f32, // 拍の中の場所
    taps: Vec<f32>,
    hit: Spring,
}

impl Tap {
    fn new() -> Self {
        Tap { push: Push::new(16.0, 14.0, 144.0, 136.0), bpm: 120.0, time: 0.0, beat: 0.0, taps: Vec::new(), hit: Spring::new(0.0) }
    }
    fn tap(&mut self) {
        if self.taps.last().is_some_and(|last| self.time - last > 2.2) {
            self.taps.clear();
        }
        self.taps.push(self.time);
        if self.taps.len() > 8 {
            self.taps.remove(0);
        }
        if let [first, .., last] = self.taps[..] {
            self.bpm = (60.0 * (self.taps.len() - 1) as f32 / (last - first)).clamp(30.0, 300.0);
        }
        (self.beat, self.hit) = (0.0, Spring::new(1.0));
    }
}

impl Piece for Tap {
    fn size(&self) -> (f32, f32) {
        SMALL
    }
    fn draw(&self, to: &mut Sheet) {
        to.text(&format!("{:.1}", self.bpm), at(80.0, 66.0), VALUE, INK, Side::Middle);
        to.text("BPM", at(80.0, 84.0), UNIT, SOFT, Side::Middle);
        let pulse = (-self.beat * 5.0).exp();
        let half = 20.0 + 44.0 * pulse;
        to.line(at(80.0 - half, 102.0), at(80.0 + half, 102.0), 2.0 + 7.0 * pulse + 4.0 * self.hit.at, INK);
        to.text("Tap", at(80.0, 130.0), NAME, INK, Side::Middle);
    }
    fn step(&mut self, seconds: f32) -> bool {
        self.time += seconds;
        self.beat = (self.beat + seconds * self.bpm / 60.0) % 1.0;
        self.hit.go(0.0, 0.03, 0.004, seconds);
        true
    }
    fn touch(&mut self, touch: &Touch) {
        self.push.touch(touch);
        if touch.phase == Phase::Down {
            self.tap();
        }
    }
    fn key(&mut self, key: Key, fine: bool) -> bool {
        let by = if fine { 0.1 } else { 1.0 };
        match key {
            Key::Up | Key::Right => self.bpm = (self.bpm + by).min(300.0),
            Key::Down | Key::Left => self.bpm = (self.bpm - by).max(30.0),
            _ if enters(key) => self.tap(),
            _ => return false,
        }
        true
    }
    fn changed(&self) -> bool {
        (self.bpm - 120.0).abs() > 0.05
    }
    fn reset(&mut self) {
        self.bpm = 120.0;
        self.taps.clear();
    }
    fn says(&self) -> String {
        format!("{:.1} BPM", self.bpm)
    }
}

// ---- 戻す・やり直す

const STEPS: [f32; 9] = [0.3, 0.44, 0.38, 0.7, 0.62, 0.85, 0.55, 0.72, 0.5];

struct Undo {
    now: usize,
    spot: Spring,
    keys: [Push; 2],
    kick: [Spring; 2],
}

impl Undo {
    fn new() -> Self {
        Undo { now: 8, spot: Spring::new(8.0), keys: [Push::new(16.0, 88.0, 76.0, 136.0), Push::new(84.0, 88.0, 144.0, 136.0)], kick: [Spring::new(0.0); 2] }
    }
    fn go(&mut self, i: usize) {
        self.now = if i == 0 { self.now.saturating_sub(1) } else { (self.now + 1).min(STEPS.len() - 1) };
        self.kick[i] = Spring::new(1.0);
    }
}

impl Piece for Undo {
    fn size(&self) -> (f32, f32) {
        SMALL
    }
    fn draw(&self, to: &mut Sheet) {
        for (i, v) in STEPS.into_iter().enumerate() {
            let near = (1.0 - (i as f32 - self.spot.at).abs()).clamp(0.0, 1.0);
            let past = i as f32 <= self.spot.at + 0.5;
            let x = 24.0 + 14.0 * i as f32;
            to.line(at(x, 74.0), at(x, 74.0 - 52.0 * v), mix(if past { 3.0 } else { 1.2 }, 9.0, near), if past { INK } else { FAINT });
        }
        for (i, key) in self.keys.iter().enumerate() {
            let way = if i == 0 { -1.0 } else { 1.0 };
            let mid = at(key.mid().x + way * (4.0 * self.kick[i].at + if key.down { 2.0 } else { 0.0 }), key.mid().y);
            let live = if i == 0 { self.now > 0 } else { self.now + 1 < STEPS.len() };
            let shade = if live { INK } else { INK.times(0.28) };
            // 曲がって戻る矢印
            let arc = |t: f32| at(mid.x + way * (-9.0 + 18.0 * t), mid.y + 4.0 - 9.0 * (PI * t).sin());
            to.path((0..=16).map(|i| arc(i as f32 / 16.0)), 2.6, shade);
            let tip = arc(1.0);
            to.path([at(tip.x - way * 8.5, tip.y - 1.0), tip, at(tip.x + way * 1.4, tip.y - 8.6)], 2.6, shade);
        }
    }
    fn step(&mut self, seconds: f32) -> bool {
        let a = self.spot.go(self.now as f32, 0.04, 0.003, seconds);
        let b = self.kick[0].go(0.0, 0.05, 0.004, seconds);
        self.kick[1].go(0.0, 0.05, 0.004, seconds) || a || b
    }
    fn touch(&mut self, touch: &Touch) {
        for i in 0..2 {
            if self.keys[i].touch(touch) {
                self.go(i);
            }
        }
        if touch.phase == Phase::Down && touch.at.y < 80.0 {
            self.now = ((touch.at.x - 17.0) / 14.0).clamp(0.0, 8.0) as usize;
        }
    }
    fn key(&mut self, key: Key, _: bool) -> bool {
        match key {
            Key::Left => self.go(0),
            Key::Right => self.go(1),
            _ => return false,
        }
        true
    }
    fn changed(&self) -> bool {
        self.now != 8
    }
    fn reset(&mut self) {
        self.now = 8;
    }
    fn says(&self) -> String {
        format!("Step {} of 9", self.now + 1)
    }
}

// ---- くらべる

struct Compare {
    b: bool,
    copied: bool,
    turn: Spring,
    line: Pose,
    keys: [Push; 3],
    kick: Spring,
}

impl Compare {
    fn new() -> Self {
        Compare { b: false, copied: false, turn: Spring::new(0.0), line: Pose::at((22.0, 52.0)), keys: [Push::new(16.0, 92.0, 58.0, 140.0), Push::new(102.0, 92.0, 144.0, 140.0), Push::new(62.0, 92.0, 98.0, 140.0)], kick: Spring::new(0.0) }
    }
    fn curve(x: f32, b: f32) -> f32 {
        let bell = |mid: f32, wide: f32| (-((x - mid) / wide).powi(2)).exp();
        mix(0.8 * bell(0.25, 0.12) - 0.55 * bell(0.7, 0.1), -0.6 * bell(0.2, 0.1) + 0.9 * bell(0.62, 0.16), b)
    }
}

impl Piece for Compare {
    fn size(&self) -> (f32, f32) {
        SMALL
    }
    fn draw(&self, to: &mut Sheet) {
        to.line(at(16.0, 52.0), at(144.0, 52.0), 1.2, FAINT);
        let t = self.turn.at;
        to.path((0..=64).map(|i| i as f32 / 64.0).map(|x| at(16.0 + 128.0 * x, 52.0 - 34.0 * Self::curve(x, t))), 4.0, INK);
        let near = |b: f32| (1.0 - (self.turn.at.clamp(0.0, 1.0) - b).abs()).clamp(0.0, 1.0);
        to.text("A", at(37.0, 120.0), NAME, INK.times(0.55 + 0.45 * near(0.0)), Side::Middle);
        to.text("B", at(123.0, 120.0), NAME, INK.times(0.55 + 0.45 * near(1.0)), Side::Middle);
        let (x0, x1) = self.line.ends();
        to.line(at(x0, 130.0), at(x1, 130.0), 4.0, INK);
        // まんなかの矢印は、いまの側をもう一方に写す
        let way = if self.b { -1.0 } else { 1.0 };
        let x = 80.0 + way * 8.0 * self.kick.at;
        to.line(at(x - 8.0, 115.0), at(x + 8.0, 115.0), 1.8, if self.copied { FAINT } else { INK });
        to.path([at(x + way * 2.5, 109.5), at(x + way * 8.0, 115.0), at(x + way * 2.5, 120.5)], 1.8, if self.copied { FAINT } else { INK });
    }
    fn step(&mut self, seconds: f32) -> bool {
        let goal = if self.copied { self.turn.at } else { f32::from(self.b) };
        let a = self.turn.swing(goal, 2.6, 0.1, 0.002, seconds);
        let b = self.line.step(if self.b { (108.0, 138.0) } else { (22.0, 52.0) }, seconds);
        self.kick.go(0.0, 0.05, 0.004, seconds) || a || b
    }
    fn touch(&mut self, touch: &Touch) {
        if self.keys[0].touch(touch) {
            self.b = false;
        }
        if self.keys[1].touch(touch) {
            self.b = true;
        }
        if self.keys[2].touch(touch) && !self.copied {
            (self.copied, self.kick) = (true, Spring::new(1.0));
        }
    }
    fn key(&mut self, key: Key, _: bool) -> bool {
        match key {
            Key::Left => self.b = false,
            Key::Right => self.b = true,
            Key::Enter => (self.copied, self.kick) = (true, Spring::new(1.0)),
            _ => return false,
        }
        true
    }
    fn changed(&self) -> bool {
        self.b || self.copied
    }
    fn reset(&mut self) {
        (self.b, self.copied) = (false, false);
    }
    fn says(&self) -> String {
        format!("{}{}", if self.b { "B" } else { "A" }, if self.copied { ", both the same" } else { "" })
    }
}

// ---- 再生

struct Play {
    push: Push,
    on: bool,
    turn: Spring,
    place: f32,
}

impl Play {
    fn new() -> Self {
        Play { push: Push::new(44.0, 16.0, 116.0, 84.0), on: false, turn: Spring::new(0.0), place: 0.0 }
    }
}

impl Piece for Play {
    fn size(&self) -> (f32, f32) {
        (160.0, 122.0)
    }
    fn draw(&self, to: &mut Sheet) {
        let (x, y, t) = (80.0, 50.0, self.turn.at);
        let size = if self.push.down { 0.9 } else { 1.0 };
        let p = |a: (f32, f32), b: (f32, f32)| at(x + mix(a.0, b.0, t) * size, y + mix(a.1, b.1, t) * size);
        // 三角をまんなかで 2 つに分け、それぞれを棒にする
        to.fill([p((-15.0, -22.0), (-16.0, -20.0)), p((2.5, -11.0), (-5.0, -20.0)), p((2.5, 11.0), (-5.0, 20.0)), p((-15.0, 22.0), (-16.0, 20.0))], INK);
        to.fill([p((2.0, -11.3), (5.0, -20.0)), p((20.0, 0.0), (16.0, -20.0)), p((20.0, 0.0), (16.0, 20.0)), p((2.0, 11.3), (5.0, 20.0))], INK);
        to.line(at(16.0, 104.0), at(144.0, 104.0), 1.2, FAINT);
        to.line(at(16.0, 104.0), at(16.0 + 128.0 * self.place, 104.0), 4.0, INK);
    }
    fn step(&mut self, seconds: f32) -> bool {
        if self.on {
            self.place = (self.place + seconds / 8.0) % 1.0;
        }
        self.turn.swing(f32::from(self.on), 3.6, 0.07, 0.002, seconds) || self.on
    }
    fn touch(&mut self, touch: &Touch) {
        self.on ^= self.push.touch(touch);
        if touch.phase == Phase::Down && touch.at.y > 92.0 {
            self.place = ((touch.at.x - 16.0) / 128.0).clamp(0.0, 1.0);
        }
    }
    fn key(&mut self, key: Key, _: bool) -> bool {
        match key {
            Key::Left => self.place = (self.place - 0.05).max(0.0),
            Key::Right => self.place = (self.place + 0.05).min(1.0),
            _ if enters(key) => self.on ^= true,
            _ => return false,
        }
        true
    }
    fn changed(&self) -> bool {
        self.on || self.place > 0.0
    }
    fn reset(&mut self) {
        (self.on, self.place) = (false, 0.0);
    }
    fn says(&self) -> String {
        if self.on { "Playing".into() } else { "Stopped".into() }
    }
}

// ---- メニュー

struct Menu {
    push: Push,
    on: bool,
    turn: Spring,
}

impl Menu {
    fn new() -> Self {
        Menu { push: Push::new(48.0, 12.0, 112.0, 76.0), on: false, turn: Spring::new(0.0) }
    }
}

impl Piece for Menu {
    fn size(&self) -> (f32, f32) {
        LOW
    }
    fn draw(&self, to: &mut Sheet) {
        let t = self.turn.at;
        // 先に真ん中に集まり、それから回る
        let (join, turn) = (ease(span(t, 0.0, 0.5)), (t - 0.4).max(0.0) / 0.6);
        let long = if self.push.down { 13.0 } else { 15.0 };
        for way in [-1.0, 1.0] {
            let angle = way * turn * PI * 0.25;
            let (sin, cos) = angle.sin_cos();
            let y = MID.y + way * 9.0 * (1.0 - join);
            to.line(at(MID.x - cos * long, y - sin * long), at(MID.x + cos * long, y + sin * long), 4.0, INK);
        }
        let rest = long * (1.0 - join);
        if rest > 0.3 {
            to.line(at(MID.x - rest, MID.y), at(MID.x + rest, MID.y), 4.0, INK);
        }
    }
    fn step(&mut self, seconds: f32) -> bool {
        self.turn.swing(f32::from(self.on), 2.6, 0.1, 0.002, seconds)
    }
    fn touch(&mut self, touch: &Touch) {
        self.on ^= self.push.touch(touch);
    }
    fn key(&mut self, key: Key, _: bool) -> bool {
        self.on ^= enters(key);
        enters(key)
    }
    fn changed(&self) -> bool {
        self.on
    }
    fn reset(&mut self) {
        self.on = false;
    }
    fn says(&self) -> String {
        if self.on { "Close".into() } else { "Menu".into() }
    }
}

// ---- 足す

struct Add {
    push: Push,
    on: bool,
    turn: Spring,
}

impl Add {
    fn new() -> Self {
        Add { push: Push::new(48.0, 12.0, 112.0, 76.0), on: false, turn: Spring::new(0.0) }
    }
}

impl Piece for Add {
    fn size(&self) -> (f32, f32) {
        LOW
    }
    fn draw(&self, to: &mut Sheet) {
        let t = self.turn.at;
        let size = if self.push.down { 0.88 } else { 1.0 };
        let p = |a: (f32, f32), b: (f32, f32)| at(MID.x + mix(a.0, b.0, t) * size, MID.y + mix(a.1, b.1, t) * size);
        to.path([p((-15.0, 0.0), (-15.0, 1.0)), p((0.0, 0.0), (-5.0, 11.0)), p((15.0, 0.0), (16.0, -12.0))], 4.0, INK);
        let rest = 1.0 - t.clamp(0.0, 1.0);
        if rest > 0.02 {
            to.line(p((0.0, -15.0), (-5.0, 11.0)), p((0.0, 15.0), (-5.0, 11.0)), 4.0, INK);
        }
    }
    fn step(&mut self, seconds: f32) -> bool {
        self.turn.swing(f32::from(self.on), 3.0, 0.09, 0.002, seconds)
    }
    fn touch(&mut self, touch: &Touch) {
        self.on ^= self.push.touch(touch);
    }
    fn key(&mut self, key: Key, _: bool) -> bool {
        self.on ^= enters(key);
        enters(key)
    }
    fn changed(&self) -> bool {
        self.on
    }
    fn reset(&mut self) {
        self.on = false;
    }
    fn says(&self) -> String {
        if self.on { "Added".into() } else { "Add".into() }
    }
}

// ---- 録音

struct Record {
    push: Push,
    on: bool,
    turn: Spring,
    time: f32,
}

impl Record {
    fn new() -> Self {
        Record { push: Push::new(44.0, 10.0, 116.0, 78.0), on: false, turn: Spring::new(0.0), time: 0.0 }
    }
}

impl Piece for Record {
    fn size(&self) -> (f32, f32) {
        (160.0, 112.0)
    }
    fn draw(&self, to: &mut Sheet) {
        let mid = at(80.0, 44.0);
        let t = self.turn.at.clamp(-0.1, 1.2);
        to.arc(mid, 25.0, 0.0, 1.0, 1.2, FAINT);
        if self.on {
            let turn = self.time * 0.5;
            to.arc(mid, 25.0, turn, turn + 0.22, 3.0, ALARM);
        }
        // 丸と四角の間は、角の丸さだけを変える
        let (r, power) = (mix(15.0, 12.0, t) * if self.push.down { 0.88 } else { 1.0 }, mix(2.0, 9.0, t.clamp(0.0, 1.0)));
        to.fill(
            (0..64).map(|i| (i as f32 / 64.0 * TAU).sin_cos()).map(|(sin, cos)| {
                let size = r / (sin.abs().powf(power) + cos.abs().powf(power)).powf(1.0 / power);
                at(mid.x + sin * size, mid.y - cos * size)
            }),
            if self.on { ALARM } else { INK },
        );
        to.text(&format!("{}:{:04.1}", self.time as u32 / 60, self.time % 60.0), at(80.0, 98.0), NAME, if self.on { INK } else { SOFT }, Side::Middle);
    }
    fn step(&mut self, seconds: f32) -> bool {
        if self.on {
            self.time += seconds;
        }
        self.turn.swing(f32::from(self.on), 3.4, 0.08, 0.002, seconds) || self.on
    }
    fn touch(&mut self, touch: &Touch) {
        if self.push.touch(touch) {
            self.key(Key::Enter, false);
        }
    }
    fn key(&mut self, key: Key, _: bool) -> bool {
        if enters(key) {
            self.on ^= true;
            if self.on {
                self.time = 0.0;
            }
        }
        enters(key)
    }
    fn changed(&self) -> bool {
        self.on || self.time > 0.0
    }
    fn reset(&mut self) {
        (self.on, self.time) = (false, 0.0);
    }
    fn says(&self) -> String {
        format!("{} {:.1} seconds", if self.on { "Recording" } else { "Stopped" }, self.time)
    }
}

// ---- 保存

struct Save {
    push: Push,
    time: Option<f32>,
}

impl Save {
    fn new() -> Self {
        Save { push: face(), time: None }
    }
}

const WAIT: f32 = 1.5;

impl Piece for Save {
    fn size(&self) -> (f32, f32) {
        LOW
    }
    fn draw(&self, to: &mut Sheet) {
        let t = self.time.unwrap_or(-1.0);
        // 枠が 1 本の線につぶれ、線が進み具合になり、また枠に開く
        let shut = ease(span(t, 0.0, 0.22)) * (1.0 - ease(span(t, 0.3 + WAIT, 0.55 + WAIT)));
        let half = mix(22.0, 1.0, shut);
        let area = Area { x0: FACE.x0, y0: MID.y - half, x1: FACE.x1, y1: MID.y + half };
        if shut < 0.98 {
            to.frame(area, 1.2, INK);
        }
        if shut > 0.02 {
            to.line(at(FACE.x0, MID.y), at(FACE.x1, MID.y), 1.2, FAINT);
            // 進みは、はじめ速く、途中でためらい、最後に追いつく
            let x = span(t, 0.2, 0.2 + WAIT);
            let way = 0.62 * ease(x * 1.8) + 0.38 * ease(span(x, 0.7, 1.0));
            to.line(at(FACE.x0, MID.y), at(mix(FACE.x0, FACE.x1, way), MID.y), 5.0, INK.times(ease(shut * 2.0)));
        }
        let saved = t > 0.3 + WAIT;
        to.within(area, |to| {
            to.faded(1.0 - ease(shut * 1.6), |to| {
                if saved {
                    let draw = ease(span(t, 0.45 + WAIT, 0.7 + WAIT));
                    let (a, b, c) = (at(47.0, 42.5), at(52.0, 47.5), at(61.0, 36.5));
                    let first = span(draw, 0.0, 0.4);
                    let mut points = vec![a, at(mix(a.x, b.x, first), mix(a.y, b.y, first))];
                    if draw > 0.4 {
                        points.push(at(mix(b.x, c.x, span(draw, 0.4, 1.0)), mix(b.y, c.y, span(draw, 0.4, 1.0))));
                    }
                    to.path(points, 2.4, INK);
                    to.text("Saved", at(68.0, 47.0), NAME, INK, Side::Left);
                } else {
                    word(to, "Save", INK);
                }
            });
        });
    }
    fn step(&mut self, seconds: f32) -> bool {
        let Some(t) = &mut self.time else { return false };
        *t += seconds;
        if *t > 2.2 + WAIT {
            self.time = None;
        }
        true
    }
    fn touch(&mut self, touch: &Touch) {
        if self.push.touch(touch) && self.time.is_none() {
            self.time = Some(0.0);
        }
    }
    fn key(&mut self, key: Key, _: bool) -> bool {
        if enters(key) && self.time.is_none() {
            self.time = Some(0.0);
        }
        enters(key)
    }
    fn says(&self) -> String {
        match self.time {
            None => "Save",
            Some(t) if t < 0.3 + WAIT => "Saving",
            Some(_) => "Saved",
        }
        .into()
    }
}

