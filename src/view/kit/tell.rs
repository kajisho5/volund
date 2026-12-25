//! Telling and arranging. They do not raise their voice: the motion of a line makes people notice

use super::{Entry, Grip, LARGE, Push, enters, poured, rim};
use crate::view::Type;
use crate::view::line::{Area, Point, at};
use crate::view::motion::{Spring, ease, mix, span};
use crate::view::piece::{Key, Phase, Piece, Touch, far};
use crate::view::sheet::{ALARM, FAINT, GROUND, INK, NAME, SOFT, Shade, Sheet, Side, UNIT, VALUE, wide};
use std::f32::consts::{PI, TAU};

pub const ALL: &[Entry] = &[
    Entry { name: ["Tooltip", "吹き出し"], say: ["Slide along. One label follows you", "すべらせると、1 つの札が付いてくる"], make: || Box::new(Tip::new()) },
    Entry { name: ["Toast", "お知らせ"], say: ["It leaves by itself. The line is the time left", "自分で消える。線が、残りの時間"], make: || Box::new(Toast::new()) },
    Entry { name: ["Dialog", "確かめる"], say: ["It opens out of a line, and closes into one", "1 本の線から開き、線に戻る"], make: || Box::new(Dialog::new()) },
    Entry { name: ["Banner", "帯の知らせ"], say: ["News that waits, and folds away when you are done", "読み終えたら、たたむ"], make: || Box::new(Banner::new()) },
    Entry { name: ["Progress", "進み具合"], say: ["Tap to run it", "押すと進む"], make: || Box::new(Progress::new()) },
    Entry { name: ["Working", "待ち"], say: ["Two ends chase each other", "2 つの端が、追いかけっこ"], make: || Box::new(Working::new()) },
    Entry { name: ["Offline", "つながらない"], say: ["The line is broken. Tap to try again", "線が切れている。押すと、つなぎ直す"], make: || Box::new(Offline::new()) },
    Entry { name: ["MIDI learn", "機材とつなぐ"], say: ["Tap, and it waits for a move on your controller", "押すと、手元の機材が動くのを待つ"], make: || Box::new(Midi::new()) },
    Entry { name: ["Installer", "入れる"], say: ["Three stops on one line", "1 本の線に、3 つの駅"], make: || Box::new(Install::new()) },
    Entry { name: ["Trial", "お試し"], say: ["One line a day. Tap to live a day", "1 日が 1 本。押すと 1 日たつ"], make: || Box::new(Trial::new()) },
    Entry { name: ["Accordion", "開閉"], say: ["One opens, the others make room", "1 つ開くと、ほかが場所を空ける"], make: || Box::new(Accordion::new()) },
    Entry { name: ["Divider", "仕切り"], say: ["Drag the wall. It remembers the middle", "壁を引く。まんなかで少し止まる"], make: || Box::new(Divider::new()) },
    Entry { name: ["Overview", "全体の地図"], say: ["Drag the window over the whole song", "曲全体の上で、窓を動かす"], make: || Box::new(Overview::new()) },
    Entry { name: ["Drop zone", "落とす所"], say: ["Carry the file onto the line", "ファイルを、線の上まで運ぶ"], make: || Box::new(Drop::new()) },
    Entry { name: ["Empty", "まだない"], say: ["Nothing yet, and what to do about it", "何もないときに、次にすることを出す"], make: || Box::new(Empty::new()) },
    Entry { name: ["Tour", "案内"], say: ["The frame glides from part to part", "枠が、部品から部品へ滑る"], make: || Box::new(Tour::new()) },
    Entry { name: ["Resize", "大きさ"], say: ["Pull the corner. Everything keeps its shape", "角を引く。形はそのまま"], make: || Box::new(Resize::new()) },
];

const LEFT: f32 = 16.0;
const RIGHT: f32 = LARGE - 16.0;
const LONG: f32 = RIGHT - LEFT;

/// A button of only a frame and words. When pressed, it fills with ink
struct Button {
    push: Push,
    ink: Spring,
}

impl Button {
    const fn new(x0: f32, y0: f32, x1: f32, y1: f32) -> Self {
        Button { push: Push::new(x0, y0, x1, y1), ink: Spring::new(0.0) }
    }
    fn draw(&self, to: &mut Sheet, text: &str, main: bool) {
        let area = self.push.area;
        let top = if main { mix(area.y0, area.y0 + 4.0, self.ink.at) } else { mix(area.y1, area.y0, self.ink.at) };
        if !main {
            to.frame(area, 1.2, INK);
        }
        let mid = self.push.mid();
        poured(to, Area { y0: top, ..area }, |to, shade| to.text(text, at(mid.x, mid.y + 5.0), NAME, shade, Side::Middle));
    }
    fn step(&mut self, seconds: f32) -> bool {
        self.ink.go(f32::from(self.push.down), 0.03, 0.004, seconds)
    }
}

// ---- Tooltip

struct Tip {
    values: [f32; 6],
    here: usize,
    place: Spring,
    half: Spring,
    show: Spring,
    open: bool,
}

const TIPS: [&str; 6] = ["Low 3.0 dB", "Punch 42%", "Body 0 dB", "Presence 1.5 dB", "Air 4 dB", "Out −2.0 dB"];

impl Tip {
    fn new() -> Self {
        Tip { values: [0.62, 0.42, 0.5, 0.56, 0.7, 0.4], here: 2, place: Spring::new(2.0), half: Spring::new(30.0), show: Spring::new(0.0), open: false }
    }
    fn x(i: f32) -> f32 {
        LEFT + LONG * (i + 0.5) / 6.0
    }
}

impl Piece for Tip {
    fn size(&self) -> (f32, f32) {
        (LARGE, 116.0)
    }
    fn grabs(&self, p: Point) -> bool {
        p.y > 44.0
    }
    fn draw(&self, to: &mut Sheet) {
        for (i, v) in self.values.into_iter().enumerate() {
            let x = Self::x(i as f32);
            let near = (1.0 - (self.place.at - i as f32).abs()).clamp(0.0, 1.0) * self.show.at;
            to.line(at(x, 102.0), at(x, 50.0), 1.2, FAINT);
            to.line(at(x, 102.0), at(x, 102.0 - 52.0 * v), 6.5 + 4.0 * near, INK);
        }
        let s = self.show.at.clamp(0.0, 1.0);
        if s > 0.01 {
            let x = Self::x(self.place.at);
            let mid = x.clamp(self.half.at + 4.0, LARGE - self.half.at - 4.0);
            let y = 30.0 + 6.0 * (1.0 - s);
            to.faded(s, |to| {
                let area = Area { x0: mid - self.half.at, x1: mid + self.half.at, y0: y - 14.0, y1: y + 11.0 };
                to.block(area, INK);
                to.fill([at(x - 6.0, area.y1 - 0.5), at(x + 6.0, area.y1 - 0.5), at(x, area.y1 + 6.5)], INK);
                to.within(area, |to| to.text(TIPS[self.here], at(mid, y + 3.0), Type { size: 13.0, ..NAME }, GROUND, Side::Middle));
            });
        }
    }
    fn step(&mut self, seconds: f32) -> bool {
        let half = wide(TIPS[self.here], Type { size: 13.0, ..NAME }) * 0.5 + 9.0;
        let a = self.show.go(f32::from(self.open), if self.open { 0.03 } else { 0.07 }, 0.004, seconds);
        let b = self.place.go(self.here as f32, 0.035, 0.003, seconds);
        self.half.go(half, 0.035, 0.05, seconds) || a || b
    }
    fn touch(&mut self, touch: &Touch) {
        let i = ((touch.at.x - LEFT) / LONG * 6.0).clamp(0.0, 5.0) as usize;
        match touch.phase {
            Phase::Over | Phase::Down | Phase::Move => {
                if !self.open {
                    // At first, it appears in place. When it moves on to the next, it slides
                    self.place = Spring::new(i as f32);
                }
                (self.here, self.open) = (i, true);
            }
            Phase::Up | Phase::Leave => self.open = false,
            Phase::Wheel => {}
        }
    }
    fn key(&mut self, key: Key, _: bool) -> bool {
        match key {
            Key::Left => self.here = self.here.saturating_sub(1),
            Key::Right => self.here = (self.here + 1).min(5),
            Key::Escape if self.open => self.open = false,
            _ => return false,
        }
        self.open = key != Key::Escape;
        true
    }
    fn reset(&mut self) {
        (self.here, self.open) = (2, false);
    }
    fn says(&self) -> String {
        TIPS[self.here].into()
    }
}

// ---- Toast

struct Toast {
    save: Button,
    undo: Button,
    left: f32,
    way: Spring,
    undone: bool,
}

const STAY: f32 = 4.0;

impl Toast {
    fn new() -> Self {
        Toast { save: Button::new(LEFT, 14.0, LEFT + 128.0, 54.0), undo: Button::new(RIGHT - 84.0, 80.0, RIGHT - 10.0, 114.0), left: 0.0, way: Spring::new(0.0), undone: false }
    }
}

impl Piece for Toast {
    fn size(&self) -> (f32, f32) {
        (LARGE, 132.0)
    }
    fn draw(&self, to: &mut Sheet) {
        self.save.draw(to, "Rename", false);
        let t = self.way.at;
        if t < 0.005 {
            return;
        }
        to.within(Area { x0: 0.0, y0: 66.0, x1: LARGE, y1: 132.0 }, |to| {
            to.shifted(0.0, 66.0 * (1.0 - t), |to| {
                to.block(Area { x0: LEFT, x1: RIGHT, y0: 74.0, y1: 122.0 }, INK);
                to.text(if self.undone { "Put back" } else { "Renamed to Warm bus" }, at(LEFT + 14.0, 102.0), NAME, GROUND, Side::Left);
                if !self.undone {
                    let area = self.undo.push.area;
                    let mid = self.undo.push.mid();
                    to.line(at(area.x0 + 10.0, 109.0), at(area.x1 - 10.0, 109.0), mix(1.6, 5.0, self.undo.ink.at), GROUND);
                    to.text("Undo", at(mid.x, 102.0), NAME, GROUND, Side::Middle);
                }
                let part = (self.left / STAY).clamp(0.0, 1.0);
                to.line(at(LEFT, 120.0), at(LEFT + LONG * part, 120.0), 4.0, GROUND.times(0.55));
            });
        });
    }
    fn step(&mut self, seconds: f32) -> bool {
        // While it is pressed, time stops
        if !self.undo.push.down {
            self.left = (self.left - seconds).max(0.0);
        }
        let a = self.save.step(seconds) | self.undo.step(seconds);
        self.way.go(f32::from(self.left > 0.0), 0.055, 0.003, seconds) || a || self.left > 0.0
    }
    fn touch(&mut self, touch: &Touch) {
        if self.save.push.touch(touch) {
            self.key(Key::Enter, false);
        }
        if self.left > 0.0 && !self.undone && self.undo.push.touch(touch) {
            (self.undone, self.left) = (true, 1.2);
        }
    }
    fn key(&mut self, key: Key, _: bool) -> bool {
        match key {
            _ if enters(key) => (self.left, self.undone) = (STAY, false),
            Key::Escape if self.left > 0.0 => self.left = 0.0,
            _ => return false,
        }
        true
    }
    fn reset(&mut self) {
        self.left = 0.0;
    }
    fn says(&self) -> String {
        if self.left <= 0.0 { "Rename".into() } else if self.undone { "Put back".into() } else { "Renamed. Undo available".into() }
    }
}

// ---- Dialog

struct Dialog {
    open: bool,
    way: Spring,
    ask: Button,
    keys: [Button; 2],
    gone: Option<bool>,
}

impl Dialog {
    fn new() -> Self {
        Dialog { open: false, way: Spring::new(0.0), ask: Button::new(LARGE * 0.5 - 74.0, 66.0, LARGE * 0.5 + 74.0, 106.0), keys: [Button::new(48.0, 112.0, 164.0, 148.0), Button::new(180.0, 112.0, 296.0, 148.0)], gone: None }
    }
}

impl Piece for Dialog {
    fn size(&self) -> (f32, f32) {
        (LARGE, 172.0)
    }
    fn draw(&self, to: &mut Sheet) {
        let t = self.way.at.clamp(0.0, 1.0);
        to.faded(1.0 - 0.8 * t, |to| {
            self.ask.draw(to, "Delete preset", false);
            if let Some(gone) = self.gone {
                to.text(if gone { "Deleted" } else { "Kept" }, at(LARGE * 0.5, 134.0), UNIT, SOFT, Side::Middle);
            }
        });
        if t < 0.01 {
            return;
        }
        let (across, down) = (ease(span(t, 0.0, 0.5)), ease(span(t, 0.35, 1.0)));
        let (w, h) = (mix(6.0, 140.0, across), mix(2.0, 72.0, down));
        let area = Area { x0: LARGE * 0.5 - w, x1: LARGE * 0.5 + w, y0: 86.0 - h, y1: 86.0 + h };
        to.block(area, if down > 0.0 { GROUND } else { INK });
        to.frame(area, mix(4.0, 2.0, down), INK);
        to.within(area, |to| {
            to.faded(span(t, 0.6, 1.0), |to| {
                to.text("Delete \"Warm bus\"?", at(48.0, 50.0), Type { size: 17.0, ..NAME }, INK, Side::Left);
                to.text("Two songs still use it.", at(48.0, 74.0), Type { size: 13.0, ..UNIT }, INK.times(0.7), Side::Left);
                self.keys[0].draw(to, "Keep", false);
                self.keys[1].draw(to, "Delete", true);
            });
        });
    }
    fn step(&mut self, seconds: f32) -> bool {
        let a = self.ask.step(seconds) | self.keys[0].step(seconds) | self.keys[1].step(seconds);
        self.way.go(f32::from(self.open), 0.055, 0.003, seconds) || a
    }
    fn touch(&mut self, touch: &Touch) {
        if !self.open {
            self.open = self.ask.push.touch(touch);
            return;
        }
        for i in 0..2 {
            if self.keys[i].push.touch(touch) {
                (self.open, self.gone) = (false, Some(i == 1));
            }
        }
    }
    fn key(&mut self, key: Key, _: bool) -> bool {
        match key {
            _ if enters(key) && !self.open => self.open = true,
            Key::Enter => (self.open, self.gone) = (false, Some(true)),
            Key::Escape if self.open => (self.open, self.gone) = (false, Some(false)),
            _ => return false,
        }
        true
    }
    fn changed(&self) -> bool {
        self.gone.is_some() || self.open
    }
    fn reset(&mut self) {
        (self.gone, self.open) = (None, false);
    }
    fn says(&self) -> String {
        match (self.open, self.gone) {
            (true, _) => "Delete Warm bus? Two songs still use it",
            (_, Some(true)) => "Deleted",
            (_, Some(false)) => "Kept",
            _ => "Delete preset",
        }
        .into()
    }
}

// ---- Banner

struct Banner {
    open: bool,
    way: Spring,
    close: Push,
}

impl Banner {
    fn new() -> Self {
        Banner { open: true, way: Spring::new(1.0), close: Push::new(LARGE - 60.0, 12.0, LARGE - 16.0, 62.0) }
    }
}

impl Piece for Banner {
    fn size(&self) -> (f32, f32) {
        (LARGE, 92.0)
    }
    fn draw(&self, to: &mut Sheet) {
        let t = self.way.at.clamp(0.0, 1.0);
        let area = Area { x0: LEFT, x1: RIGHT, y0: 14.0, y1: mix(18.0, 62.0, t) };
        to.block(area, INK);
        to.within(area, |to| {
            to.shifted(0.0, -30.0 * (1.0 - t), |to| {
                to.text("Version 1.4 is ready", at(LEFT + 14.0, 43.0), NAME, GROUND, Side::Left);
                let mid = self.close.mid();
                for way in [-1.0, 1.0] {
                    to.line(at(mid.x - 5.0, mid.y - 5.0 * way + 1.0), at(mid.x + 5.0, mid.y + 5.0 * way + 1.0), 2.0, GROUND);
                }
            });
        });
        let y = mix(42.0, 82.0, t);
        to.text(if self.open { "Your work goes on underneath" } else { "Tap to bring it back" }, at(LEFT, y), UNIT, SOFT, Side::Left);
    }
    fn step(&mut self, seconds: f32) -> bool {
        self.way.go(f32::from(self.open), 0.06, 0.003, seconds)
    }
    fn touch(&mut self, touch: &Touch) {
        if self.close.touch(touch) && self.open {
            self.open = false;
        } else if touch.phase == Phase::Up && !self.open {
            self.open = true;
        }
    }
    fn key(&mut self, key: Key, _: bool) -> bool {
        self.open ^= enters(key);
        enters(key)
    }
    fn changed(&self) -> bool {
        !self.open
    }
    fn reset(&mut self) {
        self.open = true;
    }
    fn says(&self) -> String {
        if self.open { "Version 1.4 is ready".into() } else { "Folded away".into() }
    }
}

// ---- Progress

struct Progress {
    way: f32,
    on: bool,
    shown: Spring,
}

impl Progress {
    fn new() -> Self {
        Progress { way: 0.62, on: false, shown: Spring::new(0.62) }
    }
}

impl Piece for Progress {
    fn size(&self) -> (f32, f32) {
        (160.0, 96.0)
    }
    fn draw(&self, to: &mut Sheet) {
        let v = self.shown.at.clamp(0.0, 1.0);
        to.text(&format!("{:.0}%", v * 100.0), at(16.0, 48.0), VALUE, INK, Side::Left);
        to.text(if v >= 0.999 { "Done" } else { "Rendering" }, at(144.0, 46.0), UNIT, SOFT, Side::Right);
        // Thick as far as it has come. At the tip, the fine line being written can be seen
        let x = 16.0 + 128.0 * v;
        to.line(at(16.0, 68.0), at(144.0, 68.0), 1.2, FAINT);
        to.line(at(16.0, 68.0), at(x, 68.0), 6.5, INK);
        if self.on {
            for i in 0..4 {
                let k = i as f32;
                to.line(at(x + 4.0 + k * 5.0, 68.0 - 5.0 + k), at(x + 4.0 + k * 5.0, 68.0 + 5.0 - k), 1.6, INK.times(0.8 - 0.2 * k));
            }
        }
    }
    fn step(&mut self, seconds: f32) -> bool {
        if self.on {
            // The speed is uneven, as in a real bounce
            self.way += seconds * (0.16 + 0.2 * (self.way * 23.0).sin().max(-0.6));
            if self.way >= 1.0 {
                (self.way, self.on) = (1.0, false);
            }
        }
        self.shown.go(self.way, 0.05, 0.0006, seconds) || self.on
    }
    fn touch(&mut self, touch: &Touch) {
        if touch.phase == Phase::Up {
            self.key(Key::Enter, false);
        }
    }
    fn key(&mut self, key: Key, _: bool) -> bool {
        if enters(key) {
            if self.way >= 1.0 || !self.on && self.way == 0.62 {
                (self.way, self.shown) = (0.0, Spring::new(0.0));
                self.on = true;
            } else {
                self.on ^= true;
            }
        }
        enters(key)
    }
    fn changed(&self) -> bool {
        self.way != 0.62
    }
    fn reset(&mut self) {
        (self.way, self.on) = (0.62, false);
    }
    fn says(&self) -> String {
        format!("{:.0}%", self.way * 100.0)
    }
}

// ---- Working

struct Working {
    time: f32,
    done: bool,
    turn: Spring,
}

impl Working {
    fn new() -> Self {
        Working { time: 0.0, done: false, turn: Spring::new(0.0) }
    }
}

impl Piece for Working {
    fn size(&self) -> (f32, f32) {
        (160.0, 96.0)
    }
    fn draw(&self, to: &mut Sheet) {
        let mid = at(80.0, 38.0);
        let t = self.time * 0.8;
        // The front and the back take turns speeding up
        let (lead, trail) = (t.floor() + ease(span(t.fract(), 0.0, 0.62)), t.floor() + ease(span(t.fract(), 0.34, 1.0)));
        let d = self.turn.at.clamp(0.0, 1.0);
        let base = self.time * 0.45;
        to.arc(mid, 18.0, 0.0, 1.0, 1.2, FAINT.times(1.0 - d));
        if d < 0.98 {
            to.arc(mid, 18.0, base + trail - 0.03, base + mix(lead + 0.03, trail + 1.0, d), 5.0, INK);
        } else {
            to.arc(mid, 18.0, 0.0, 1.0, 5.0, INK);
        }
        if d > 0.3 {
            let s = span(d, 0.3, 1.0);
            let (a, b, c) = (at(72.5, 38.5), at(78.0, 44.0), at(88.0, 32.5));
            let mut points = vec![a, at(mix(a.x, b.x, span(s, 0.0, 0.4)), mix(a.y, b.y, span(s, 0.0, 0.4)))];
            if s > 0.4 {
                points.push(at(mix(b.x, c.x, span(s, 0.4, 1.0)), mix(b.y, c.y, span(s, 0.4, 1.0))));
            }
            to.path(points, 3.6, INK);
        }
        to.text(if self.done { "Ready" } else { "Scanning" }, at(80.0, 84.0), NAME, INK, Side::Middle);
    }
    fn step(&mut self, seconds: f32) -> bool {
        self.time = (self.time + seconds) % 100.0;
        let moving = self.turn.go(f32::from(self.done), 0.09, 0.003, seconds);
        !self.done || moving
    }
    fn touch(&mut self, touch: &Touch) {
        self.done ^= touch.phase == Phase::Up;
    }
    fn key(&mut self, key: Key, _: bool) -> bool {
        self.done ^= enters(key);
        enters(key)
    }
    fn changed(&self) -> bool {
        self.done
    }
    fn reset(&mut self) {
        self.done = false;
    }
    fn says(&self) -> String {
        if self.done { "Ready".into() } else { "Scanning".into() }
    }
}

// ---- Offline

struct Offline {
    trying: f32,
    tries: u32,
    join: Spring,
    on: bool,
    time: f32,
}

impl Offline {
    fn new() -> Self {
        Offline { trying: 0.0, tries: 0, join: Spring::new(0.0), on: false, time: 0.0 }
    }
}

impl Piece for Offline {
    fn size(&self) -> (f32, f32) {
        (160.0, 124.0)
    }
    fn draw(&self, to: &mut Sheet) {
        let gap = 17.0 * (1.0 - self.join.at.clamp(0.0, 1.1));
        // The broken ends seem about to touch, but do not
        let near = if self.trying > 0.0 { 11.0 * (self.time * 9.0).sin().abs() } else { 0.0 };
        let gap = (gap - near).max(0.0);
        let droop = |x: f32| 5.0 * (1.0 - self.join.at) * x * x;
        to.path((0..=16).map(|i| i as f32 / 16.0).map(|s| at(mix(20.0, 80.4 - gap, s), 44.0 + droop(s))), 5.0, if self.on { INK } else { ALARM });
        to.path((0..=16).map(|i| i as f32 / 16.0).map(|s| at(mix(140.0, 79.6 + gap, s), 44.0 + droop(s))), 5.0, if self.on { INK } else { ALARM });
        to.dot(at(20.0, 44.0), 6.5, INK);
        to.dot(at(140.0, 44.0), 6.5, INK);
        if self.on {
            let t = (self.time * 0.9) % 1.0;
            to.dot(at(mix(20.0, 140.0, t), 44.0), 7.0 * (PI * t).sin(), INK);
        }
        to.text(if self.on { "Connected" } else if self.trying > 0.0 { "Trying" } else { "No connection" }, at(80.0, 88.0), NAME, INK, Side::Middle);
        to.text(if self.on || self.trying > 0.0 { "" } else { "Tap to try again" }, at(80.0, 108.0), UNIT, SOFT, Side::Middle);
    }
    fn step(&mut self, seconds: f32) -> bool {
        self.time += seconds;
        let tried = self.trying > 0.0;
        if tried {
            self.trying -= seconds;
            if self.trying <= 0.0 {
                self.tries += 1;
                // In the sample, it connects on the 2nd try
                self.on = self.tries >= 2;
            }
        }
        self.join.swing(f32::from(self.on), 3.0, 0.11, 0.004, seconds) || tried || self.on
    }
    fn touch(&mut self, touch: &Touch) {
        if touch.phase == Phase::Up {
            self.key(Key::Enter, false);
        }
    }
    fn key(&mut self, key: Key, _: bool) -> bool {
        if enters(key) && self.trying <= 0.0 {
            if self.on { self.reset() } else { (self.trying, self.time) = (1.2, 0.0) }
        }
        enters(key)
    }
    fn changed(&self) -> bool {
        self.on || self.tries > 0 || self.trying > 0.0
    }
    fn reset(&mut self) {
        (self.on, self.tries, self.trying) = (false, 0, 0.0);
    }
    fn says(&self) -> String {
        if self.on { "Connected".into() } else { "No connection".into() }
    }
}

// ---- MIDI learn

struct Midi {
    wait: Option<f32>,
    linked: bool,
    value: Spring,
    time: f32,
}

impl Midi {
    fn new() -> Self {
        Midi { wait: None, linked: false, value: Spring::new(0.4), time: 0.0 }
    }
}

impl Piece for Midi {
    fn size(&self) -> (f32, f32) {
        (160.0, 124.0)
    }
    fn draw(&self, to: &mut Sheet) {
        let mid = at(80.0, 46.0);
        to.arc(mid, 28.0, -0.375, 0.375, 1.2, FAINT);
        to.arc(mid, 28.0, -0.375, -0.375 + 0.75 * self.value.at.clamp(0.02, 1.0), 6.5, INK);
        if self.wait.is_some() {
            // Rings gather inward, as if listening closely
            for i in 0..3 {
                let t = (self.time * 0.9 + i as f32 / 3.0) % 1.0;
                to.arc(mid, mix(44.0, 32.0, t), -0.36, 0.36, 1.6, INK.times((PI * t).sin() * 0.8));
            }
        }
        let say = if self.wait.is_some() { "Move something" } else if self.linked { "CC 74" } else { "Learn" };
        to.text(say, at(80.0, 96.0), NAME, INK, Side::Middle);
        if self.linked && self.wait.is_none() {
            to.line(at(60.0, 104.0), at(100.0, 104.0), 4.0, INK);
        }
    }
    fn step(&mut self, seconds: f32) -> bool {
        self.time += seconds;
        if let Some(left) = &mut self.wait {
            *left -= seconds;
            if *left <= 0.0 {
                (self.wait, self.linked, self.time) = (None, true, 0.0);
            }
            return true;
        }
        // Once linked, a sample controller turns the knob for just 3 seconds
        let goal = if self.linked && self.time < 3.0 { 0.5 + 0.42 * (self.time * 3.2).sin() } else { 0.4 };
        self.value.go(goal, 0.03, 0.001, seconds) || (self.linked && self.time < 3.0)
    }
    fn touch(&mut self, touch: &Touch) {
        if touch.phase == Phase::Up {
            self.key(Key::Enter, false);
        }
    }
    fn key(&mut self, key: Key, _: bool) -> bool {
        match key {
            _ if enters(key) => (self.wait, self.time) = (if self.wait.is_some() { None } else { Some(2.2) }, 9.0),
            Key::Escape if self.wait.is_some() => self.wait = None,
            _ => return false,
        }
        true
    }
    fn changed(&self) -> bool {
        self.linked || self.wait.is_some()
    }
    fn reset(&mut self) {
        (self.linked, self.wait) = (false, None);
    }
    fn says(&self) -> String {
        if self.wait.is_some() { "Waiting for a controller".into() } else if self.linked { "Linked to CC 74".into() } else { "Learn".into() }
    }
}

// ---- Installer

struct Install {
    way: f32,
    on: bool,
    pops: [Spring; 3],
}

const STOPS: [&str; 3] = ["Download", "Check", "Install"];

impl Install {
    fn new() -> Self {
        Install { way: 0.0, on: false, pops: [Spring::new(0.0); 3] }
    }
}

impl Piece for Install {
    fn size(&self) -> (f32, f32) {
        (LARGE, 92.0)
    }
    fn draw(&self, to: &mut Sheet) {
        let x = |i: f32| LEFT + 34.0 + (LONG - 68.0) * i * 0.5;
        to.line(at(x(0.0), 34.0), at(x(2.0), 34.0), 1.2, FAINT);
        // The line grows from stop to stop. `way` is 0 to 3, one stop for each step of 1
        to.line(at(x(0.0), 34.0), at(x((self.way - 0.4).clamp(0.0, 2.0)), 34.0), 4.0, INK);
        for i in 0..3 {
            let p = at(x(i as f32), 34.0);
            let g = self.pops[i].at;
            to.dot(p, 11.0, GROUND);
            to.arc(p, 11.0, 0.0, 1.0, 1.4, INK.times(0.5 + 0.5 * g.clamp(0.0, 1.0)));
            let part = span(self.way - i as f32, 0.0, 1.0);
            if part > 0.0 && part < 1.0 {
                to.arc(p, 11.0, 0.0, part, 4.0, INK);
            }
            if g > 0.02 {
                to.dot(p, 12.5 * g, INK);
                to.path([at(p.x - 4.6 * g, p.y + 0.3), at(p.x - 1.2 * g, p.y + 3.8 * g), at(p.x + 5.2 * g, p.y - 3.8 * g)], 2.2, GROUND);
            }
            to.text(STOPS[i], at(p.x, 70.0), NAME, INK.times(if self.way > i as f32 { 1.0 } else { 0.55 }), Side::Middle);
        }
    }
    fn step(&mut self, seconds: f32) -> bool {
        if self.on {
            self.way += seconds * [0.55, 1.2, 0.8][(self.way as usize).min(2)];
            if self.way >= 3.0 {
                (self.way, self.on) = (3.0, false);
            }
        }
        let mut moving = self.on;
        for i in 0..3 {
            moving |= self.pops[i].swing(f32::from(self.way >= i as f32 + 1.0), 3.4, 0.09, 0.004, seconds);
        }
        moving
    }
    fn touch(&mut self, touch: &Touch) {
        if touch.phase == Phase::Up {
            self.key(Key::Enter, false);
        }
    }
    fn key(&mut self, key: Key, _: bool) -> bool {
        if enters(key) {
            if self.way >= 3.0 {
                self.way = 0.0;
            }
            self.on ^= true;
        }
        enters(key)
    }
    fn changed(&self) -> bool {
        self.way > 0.0
    }
    fn reset(&mut self) {
        (self.way, self.on) = (0.0, false);
    }
    fn says(&self) -> String {
        if self.way >= 3.0 { "Installed".into() } else { STOPS[self.way as usize].into() }
    }
}

// ---- Trial

struct Trial {
    day: u32,
    fall: [Spring; 14],
}

impl Trial {
    fn new() -> Self {
        Trial { day: 5, fall: std::array::from_fn(|i| Spring::new(f32::from(i < 5))) }
    }
}

impl Piece for Trial {
    fn size(&self) -> (f32, f32) {
        (LARGE, 92.0)
    }
    fn draw(&self, to: &mut Sheet) {
        let left = 14 - self.day;
        to.text(&if left == 0 { "Trial over".into() } else { format!("{left} {} left", if left == 1 { "day" } else { "days" }) }, at(LEFT, 30.0), NAME, INK, Side::Left);
        to.text("Buy", at(RIGHT, 30.0), NAME, INK, Side::Right);
        to.line(at(RIGHT - wide("Buy", NAME), 36.0), at(RIGHT, 36.0), if left <= 3 { 4.0 } else { 1.6 }, INK);
        let one = LONG / 14.0;
        for (i, f) in self.fall.iter().enumerate() {
            let x = LEFT + one * (i as f32 + 0.5);
            // Days that are over fall down and get low
            let shade = if left <= 3 && i as u32 >= self.day { ALARM } else { INK.times(1.0 - 0.65 * f.at.clamp(0.0, 1.0)) };
            to.line(at(x, 78.0), at(x, 78.0 - mix(28.0, 6.0, f.at)), 8.0, shade);
        }
    }
    fn step(&mut self, seconds: f32) -> bool {
        (0..14).fold(false, |moving, i| self.fall[i].swing(f32::from((i as u32) < self.day), 3.4, 0.1, 0.004, seconds) | moving)
    }
    fn touch(&mut self, touch: &Touch) {
        if touch.phase == Phase::Up {
            self.key(Key::Enter, false);
        }
    }
    fn key(&mut self, key: Key, _: bool) -> bool {
        match key {
            Key::Left => self.day = self.day.saturating_sub(1),
            Key::Right => self.day = (self.day + 1).min(14),
            _ if enters(key) => self.day = if self.day == 14 { 0 } else { self.day + 1 },
            _ => return false,
        }
        true
    }
    fn changed(&self) -> bool {
        self.day != 5
    }
    fn reset(&mut self) {
        self.day = 5;
    }
    fn says(&self) -> String {
        format!("{} of 14 days left", 14 - self.day)
    }
}

// ---- Accordion

struct Accordion {
    open: Option<usize>,
    way: [Spring; 3],
}

const PARTS: [(&str, [&str; 3]); 3] = [
    ("Input", ["Gain −3.0 dB", "High pass 40 Hz", "Phase normal"]),
    ("Character", ["Drive 14.9 dB", "Shape warm", "Mix 62%"]),
    ("Output", ["Ceiling −1.0 dB", "Dither on", "Width 110%"]),
];

impl Accordion {
    fn new() -> Self {
        Accordion { open: Some(1), way: [Spring::new(0.0), Spring::new(1.0), Spring::new(0.0)] }
    }
    fn y(&self, i: usize) -> f32 {
        10.0 + 37.0 * i as f32 + self.way[..i].iter().map(|w| 74.0 * w.at).sum::<f32>()
    }
}

impl Piece for Accordion {
    fn size(&self) -> (f32, f32) {
        (LARGE, 206.0)
    }
    fn draw(&self, to: &mut Sheet) {
        for (i, (name, lines)) in PARTS.into_iter().enumerate() {
            let (y, w) = (self.y(i), self.way[i].at.clamp(0.0, 1.1));
            to.text(name, at(LEFT, y + 22.0), NAME, INK, Side::Left);
            // The upright line of the + falls over, and it becomes a −
            let mid = at(RIGHT - 9.0, y + 17.0);
            to.line(at(mid.x - 7.0, mid.y), at(mid.x + 7.0, mid.y), 2.4, INK);
            let (sin, cos) = (PI * 0.5 * (1.0 - w.min(1.0))).sin_cos();
            to.line(at(mid.x - 7.0 * cos, mid.y - 7.0 * sin), at(mid.x + 7.0 * cos, mid.y + 7.0 * sin), 2.4, INK);
            to.line(at(LEFT, y + 34.0), at(RIGHT, y + 34.0), 1.2, FAINT);
            to.line(at(LEFT, y + 34.0), at(mix(LEFT, RIGHT, w.min(1.0)), y + 34.0), 4.0, INK.times(w.min(1.0)));
            if w > 0.02 {
                to.within(Area { x0: 0.0, x1: LARGE, y0: y + 37.0, y1: y + 34.0 + 74.0 * w }, |to| {
                    for (n, line) in lines.into_iter().enumerate() {
                        let come = span(w, 0.2 * n as f32, 0.55 + 0.2 * n as f32);
                        to.text(line, at(LEFT + 14.0 * come, y + 55.0 + 20.0 * n as f32), UNIT, INK.times(0.75 * come), Side::Left);
                    }
                });
            }
        }
    }
    fn step(&mut self, seconds: f32) -> bool {
        (0..3).fold(false, |moving, i| self.way[i].go(f32::from(self.open == Some(i)), 0.055, 0.002, seconds) | moving)
    }
    fn touch(&mut self, touch: &Touch) {
        if touch.phase == Phase::Up
            && let Some(i) = (0..3).find(|&i| (self.y(i)..self.y(i) + 37.0).contains(&touch.at.y))
        {
            self.open = if self.open == Some(i) { None } else { Some(i) };
        }
    }
    fn key(&mut self, key: Key, _: bool) -> bool {
        self.open = match key {
            Key::Up => Some(self.open.map_or(2, |i| i.saturating_sub(1))),
            Key::Down => Some(self.open.map_or(0, |i| (i + 1).min(2))),
            Key::Escape if self.open.is_some() => None,
            _ => return false,
        };
        true
    }
    fn changed(&self) -> bool {
        self.open != Some(1)
    }
    fn reset(&mut self) {
        self.open = Some(1);
    }
    fn says(&self) -> String {
        self.open.map_or("All closed", |i| PARTS[i].0).into()
    }
}

// ---- Divider

struct Divider {
    grip: Grip,
    raw: f32,
    wall: Spring,
    grow: Spring,
}

impl Divider {
    fn new() -> Self {
        Divider { grip: Grip::new(0.5), raw: 0.5, wall: Spring::new(0.5), grow: Spring::new(0.0) }
    }
}

impl Piece for Divider {
    fn size(&self) -> (f32, f32) {
        (LARGE, 140.0)
    }
    fn grabs(&self, p: Point) -> bool {
        (LEFT + LONG * self.wall.at - p.x).abs() < 26.0
    }
    fn draw(&self, to: &mut Sheet) {
        let x = LEFT + LONG * self.wall.at;
        let high = 116.0;
        // The waveform is on the left, a bundle of lines on the right. Both are drawn anew to fit the width
        to.within(Area { x0: LEFT, x1: x - 6.0, y0: 0.0, y1: 140.0 }, |to| {
            let w = (x - 6.0 - LEFT).max(1.0);
            to.path((0..=64).map(|i| i as f32 / 64.0).map(|s| at(LEFT + w * s, 68.0 + 40.0 * (s * TAU * 3.0).sin() * (PI * s).sin())), 4.0, INK);
        });
        to.within(Area { x0: x + 6.0, x1: RIGHT, y0: 0.0, y1: 140.0 }, |to| {
            let w = (RIGHT - x - 6.0).max(1.0);
            for i in 0..12 {
                let v = 0.3 + 0.6 * (i as f32 * 1.7).sin().abs();
                let px = x + 6.0 + w * (i as f32 + 0.5) / 12.0;
                to.line(at(px, 116.0), at(px, 116.0 - 92.0 * v), (w / 12.0 * 0.5).clamp(1.0, 10.0), INK);
            }
        });
        let g = self.grow.at;
        to.line(at(x, 68.0 - high * 0.5), at(x, 68.0 + high * 0.5), 1.6 + 2.0 * g, INK);
        to.line(at(x, 68.0 - 13.0 - 6.0 * g), at(x, 68.0 + 13.0 + 6.0 * g), 7.0 + 2.0 * g, INK);
    }
    fn step(&mut self, seconds: f32) -> bool {
        let a = self.wall.go(self.grip.value, 0.018, 0.0004, seconds);
        self.grow.swing(f32::from(self.grip.held()), 4.0, 0.08, 0.004, seconds) || a
    }
    fn touch(&mut self, touch: &Touch) {
        self.grip.value = self.raw;
        self.grip.drag(touch, at(1.0, 0.0), LONG);
        self.raw = self.grip.value.clamp(0.15, 0.85);
        self.grip.value = if (self.raw - 0.5).abs() < 0.02 { 0.5 } else { self.raw };
    }
    fn key(&mut self, key: Key, fine: bool) -> bool {
        let used = self.grip.key(key, fine);
        self.grip.value = self.grip.value.clamp(0.15, 0.85);
        self.raw = self.grip.value;
        used
    }
    fn changed(&self) -> bool {
        self.grip.changed()
    }
    fn reset(&mut self) {
        self.grip.reset();
        self.raw = 0.5;
    }
    fn says(&self) -> String {
        format!("Left {:.0}%", self.grip.value * 100.0)
    }
}

// ---- Overview

struct Overview {
    place: Grip,
    now: Spring,
    off: f32,
    held: bool,
}

const WINDOW: f32 = 0.18;

fn song(x: f32) -> f32 {
    let part = if x < 0.16 { 0.3 } else if x < 0.42 { 0.72 } else if x < 0.55 { 0.4 } else if x < 0.86 { 0.95 } else { 0.25 };
    part * (0.45 + 0.55 * (x * 420.0).sin().abs().powf(0.6)) * (0.7 + 0.3 * (x * 53.0).sin().abs())
}

impl Overview {
    fn new() -> Self {
        Overview { place: Grip::new(0.36), now: Spring::new(0.36), off: 0.0, held: false }
    }
}

impl Piece for Overview {
    fn size(&self) -> (f32, f32) {
        (LARGE, 150.0)
    }
    fn grabs(&self, p: Point) -> bool {
        p.y > 100.0
    }
    fn draw(&self, to: &mut Sheet) {
        let from = self.now.at;
        // Above is what is inside the window, enlarged
        for i in 0..78 {
            let s = (i as f32 + 0.5) / 78.0;
            let high = 1.5 + 38.0 * song(from + WINDOW * s);
            let x = LEFT + LONG * s;
            to.line(at(x, 50.0 - high), at(x, 50.0 + high), 2.4, INK);
        }
        for i in 0..156 {
            let s = (i as f32 + 0.5) / 156.0;
            let on = span(s, from - 0.004, from + 0.004) * (1.0 - span(s, from + WINDOW - 0.004, from + WINDOW + 0.004));
            let high = 1.0 + 13.0 * song(s);
            let x = LEFT + LONG * s;
            to.line(at(x, 120.0 - high), at(x, 120.0 + high), 1.2, INK.times(0.28 + 0.72 * on));
        }
        let (a, b) = (LEFT + LONG * from, LEFT + LONG * (from + WINDOW));
        to.frame(Area { x0: a, x1: b, y0: 102.0, y1: 138.0 }, if self.held { 3.0 } else { 1.8 }, INK);
    }
    fn step(&mut self, seconds: f32) -> bool {
        self.now.go(self.place.value, if self.held { 0.014 } else { 0.05 }, 0.0003, seconds)
    }
    fn touch(&mut self, touch: &Touch) {
        let v = (touch.at.x - LEFT) / LONG;
        match touch.phase {
            Phase::Down if touch.taps == 2 => self.place.reset(),
            Phase::Down if touch.at.y > 96.0 => {
                let inside = (self.place.value..self.place.value + WINDOW).contains(&v);
                (self.held, self.off) = (true, if inside { v - self.place.value } else { WINDOW * 0.5 });
                self.place.value = (v - self.off).clamp(0.0, 1.0 - WINDOW);
            }
            Phase::Move if self.held => self.place.value = (v - self.off).clamp(0.0, 1.0 - WINDOW),
            Phase::Up | Phase::Leave => self.held = false,
            Phase::Wheel => self.place.value = (self.place.value + (touch.turn.x + touch.turn.y) * 0.02).clamp(0.0, 1.0 - WINDOW),
            _ => {}
        }
    }
    fn key(&mut self, key: Key, fine: bool) -> bool {
        let used = self.place.key(key, fine);
        self.place.value = self.place.value.min(1.0 - WINDOW);
        used
    }
    fn changed(&self) -> bool {
        self.place.changed()
    }
    fn reset(&mut self) {
        self.place.reset();
    }
    fn says(&self) -> String {
        format!("From {:.0}% to {:.0}%", self.place.value * 100.0, (self.place.value + WINDOW) * 100.0)
    }
}

// ---- Drop zone

struct Drop {
    file: [Spring; 2],
    held: Option<Point>, // how far from its place it was gripped
    want: Point,
    open: Spring,
    took: Option<f32>,
}

const HOME: Point = at(58.0, 62.0);
const HOLE: Area = Area { x0: 128.0, y0: 14.0, x1: LARGE - 16.0, y1: 112.0 };

impl Drop {
    fn new() -> Self {
        Drop { file: [Spring::new(HOME.x), Spring::new(HOME.y)], held: None, want: HOME, open: Spring::new(0.0), took: None }
    }
}

impl Piece for Drop {
    fn size(&self) -> (f32, f32) {
        (LARGE, 126.0)
    }
    fn grabs(&self, p: Point) -> bool {
        self.took.is_none() && far(p, at(self.file[0].at, self.file[1].at)) < 40.0
    }
    fn draw(&self, to: &mut Sheet) {
        let g = self.open.at;
        // As it comes near, the dotted line joins up and gets thick
        let area = HOLE.grown(3.0 * g - 3.0);
        for i in 0..28 {
            let s = i as f32 / 28.0;
            to.path(rim(area, s, s + mix(0.018, 0.0358, g.clamp(0.0, 1.0))), mix(1.6, 4.5, g.clamp(0.0, 1.0)), INK);
        }
        let mid = at((HOLE.x0 + HOLE.x1) * 0.5, 63.0);
        match self.took {
            None => to.text("Drop a sound here", at(mid.x, mid.y + 5.0), NAME, INK.times(0.6 * (1.0 - g.clamp(0.0, 1.0))), Side::Middle),
            Some(t) => {
                // The sound that was received spreads out as a waveform
                let wide = ease(span(t, 0.0, 0.5));
                for i in 0..40 {
                    let s = (i as f32 + 0.5) / 40.0;
                    let x = mix(mid.x, HOLE.x0 + 12.0 + (HOLE.x1 - HOLE.x0 - 24.0) * s, wide);
                    let high = 1.0 + 30.0 * song(s) * ease(span(t, 0.2 + s * 0.3, 0.6 + s * 0.3));
                    to.line(at(x, mid.y - high), at(x, mid.y + high), 2.4, INK);
                }
            }
        }
        if self.took.is_none() {
            let (x, y) = (self.file[0].at, self.file[1].at);
            let lift = if self.held.is_some() { 1.0 } else { 0.0 };
            let (w, h) = (24.0 + 2.0 * lift, 30.0 + 2.0 * lift);
            to.block(Area { x0: x - w, x1: x + w, y0: y - h, y1: y + h }, INK);
            to.fill([at(x + w - 13.0, y - h - 0.5), at(x + w + 0.5, y - h - 0.5), at(x + w + 0.5, y - h + 13.0)], GROUND);
            for (i, high) in [5.0, 11.0, 7.0, 13.0, 6.0].into_iter().enumerate() {
                to.line(at(x - 12.0 + 6.0 * i as f32, y - high + 2.0), at(x - 12.0 + 6.0 * i as f32, y + high + 2.0), 2.4, GROUND);
            }
        }
    }
    fn step(&mut self, seconds: f32) -> bool {
        let near = self.held.is_some() && HOLE.grown(12.0).has(self.want);
        let mut moving = self.open.swing(f32::from(near || self.took.is_some()), 3.4, 0.09, 0.004, seconds);
        if let Some(t) = &mut self.took {
            *t += seconds;
            moving |= *t < 1.2;
        }
        let pace = if self.held.is_some() { 0.014 } else { 0.07 };
        moving |= self.file[0].go(self.want.x, pace, 0.05, seconds);
        self.file[1].go(self.want.y, pace, 0.05, seconds) || moving
    }
    fn touch(&mut self, touch: &Touch) {
        match touch.phase {
            Phase::Down if self.took.is_some() => self.reset(),
            Phase::Down if self.grabs(touch.at) => {
                self.held = Some(at(self.file[0].at - touch.at.x, self.file[1].at - touch.at.y));
                self.want = at(self.file[0].at, self.file[1].at);
            }
            Phase::Move => {
                if let Some(off) = self.held {
                    self.want = at(touch.at.x + off.x, touch.at.y + off.y);
                }
            }
            Phase::Up => {
                if self.held.take().is_some() {
                    if HOLE.has(self.want) {
                        self.took = Some(0.0);
                    }
                    self.want = HOME;
                }
            }
            Phase::Leave => (self.held, self.want) = (None, HOME),
            _ => {}
        }
    }
    fn key(&mut self, key: Key, _: bool) -> bool {
        if enters(key) {
            self.took = if self.took.is_some() { None } else { Some(0.0) };
        }
        enters(key)
    }
    fn changed(&self) -> bool {
        self.took.is_some()
    }
    fn reset(&mut self) {
        (self.took, self.held, self.want) = (None, None, HOME);
    }
    fn says(&self) -> String {
        if self.took.is_some() { "Sound loaded".into() } else { "Drop a sound here".into() }
    }
}

// ---- Empty

struct Empty {
    make: Button,
    count: usize,
    rows: [Spring; 3],
    time: f32,
}

impl Empty {
    fn new() -> Self {
        Empty { make: Button::new(RIGHT - 118.0, 14.0, RIGHT, 52.0), count: 0, rows: [Spring::new(0.0); 3], time: 0.0 }
    }
}

impl Piece for Empty {
    fn size(&self) -> (f32, f32) {
        (LARGE, 140.0)
    }
    fn draw(&self, to: &mut Sheet) {
        to.text("Snapshots", at(LEFT, 38.0), NAME, INK, Side::Left);
        self.make.draw(to, "Take one", self.count == 0);
        // While there is nothing, the line breathes as if asleep
        let none = 1.0 - self.rows[0].at.clamp(0.0, 1.0);
        if none > 0.01 {
            let breath = 5.0 * none * (self.time * 1.7).sin();
            to.path((0..=48).map(|i| i as f32 / 48.0).map(|s| at(mix(LEFT, RIGHT, s), 84.0 - breath * (PI * s).sin().powi(2))), 1.6, INK.times(0.5 * none));
            to.text("Nothing saved yet. A snapshot keeps every knob.", at(LEFT, 114.0), UNIT, SOFT.times(none), Side::Left);
        }
        for (i, row) in self.rows.iter().enumerate() {
            let v = row.at.clamp(0.0, 1.0);
            let y = 82.0 + 23.0 * i as f32;
            to.text(["Before the chorus", "Louder drums", "Quiet end"][i], at(LEFT + 14.0, y), NAME, INK.times(v), Side::Left);
            to.line(at(LEFT + 2.0, y - 5.0 - 8.0 * v), at(LEFT + 2.0, y - 5.0 + 8.0 * v), 4.0, INK.times(v));
        }
    }
    fn step(&mut self, seconds: f32) -> bool {
        self.time += seconds;
        let mut moving = self.make.step(seconds) || self.count == 0;
        for i in 0..3 {
            moving |= self.rows[i].go(f32::from(i < self.count), 0.07, 0.003, seconds);
        }
        moving
    }
    fn touch(&mut self, touch: &Touch) {
        if self.make.push.touch(touch) {
            self.key(Key::Enter, false);
        }
    }
    fn key(&mut self, key: Key, _: bool) -> bool {
        match key {
            _ if enters(key) => self.count = if self.count == 3 { 0 } else { self.count + 1 },
            Key::Backspace => self.count = self.count.saturating_sub(1),
            _ => return false,
        }
        true
    }
    fn changed(&self) -> bool {
        self.count != 0
    }
    fn reset(&mut self) {
        self.count = 0;
    }
    fn says(&self) -> String {
        if self.count == 0 { "Nothing saved yet".into() } else { format!("{} snapshots", self.count) }
    }
}

// ---- Tour

struct Tour {
    step: usize,
    area: [Spring; 4],
    show: Spring,
}

const SPOTS: [(Area, &str); 4] = [
    (Area { x0: 20.0, y0: 14.0, x1: 88.0, y1: 82.0 }, "Start here. Turn it until it hurts, then back off."),
    (Area { x0: 116.0, y0: 34.0, x1: 224.0, y1: 66.0 }, "Pick the kind of dirt."),
    (Area { x0: 250.0, y0: 14.0, x1: 324.0, y1: 82.0 }, "Watch how loud you have become."),
    (Area { x0: 8.0, y0: 8.0, x1: LARGE - 8.0, y1: 88.0 }, "That is all of it."),
];

impl Tour {
    fn new() -> Self {
        let a = SPOTS[0].0;
        Tour { step: 0, area: [a.x0, a.y0, a.x1, a.y1].map(Spring::new), show: Spring::new(1.0) }
    }
}

impl Piece for Tour {
    fn size(&self) -> (f32, f32) {
        (LARGE, 148.0)
    }
    fn draw(&self, to: &mut Sheet) {
        let [x0, y0, x1, y1] = self.area.map(|a| a.at);
        let frame = Area { x0, y0, x1, y1 };
        let mini = |to: &mut Sheet, shade: Shade| {
            to.arc(at(54.0, 49.0), 23.0, -0.375, 0.375, 1.2, shade.times(0.5));
            to.arc(at(54.0, 49.0), 23.0, -0.375, 0.1, 5.0, shade);
            to.text("Soft", at(126.0, 50.0), NAME, shade, Side::Left);
            to.text("Hard", at(186.0, 50.0), NAME, shade.times(0.6), Side::Left);
            to.line(at(126.0, 60.0), at(218.0, 60.0), 1.2, shade.times(0.5));
            to.line(at(126.0, 60.0), at(154.0, 60.0), 4.0, shade);
            for (i, v) in [0.8, 0.7].into_iter().enumerate() {
                to.line(at(276.0 + 20.0 * i as f32, 76.0), at(276.0 + 20.0 * i as f32, 20.0), 1.2, shade.times(0.5));
                to.line(at(276.0 + 20.0 * i as f32, 76.0), at(276.0 + 20.0 * i as f32, 76.0 - 56.0 * v), 9.0, shade);
            }
        };
        to.faded(0.25, |to| mini(to, INK));
        to.within(frame, |to| {
            to.block(frame, GROUND);
            mini(to, INK);
        });
        to.frame(frame.grown(3.0), 3.0, INK);
        to.text(SPOTS[self.step].1, at(LEFT, 116.0), Type { size: 13.0, ..NAME }, INK.times(self.show.at), Side::Left);
        for i in 0..4 {
            let on = i == self.step;
            to.line(at(LEFT + 20.0 * i as f32, 134.0), at(LEFT + 14.0 + 20.0 * i as f32, 134.0), if on { 4.0 } else { 1.2 }, if on { INK } else { FAINT });
        }
        to.text(if self.step == 3 { "Again" } else { "Next" }, at(RIGHT, 138.0), NAME, INK, Side::Right);
    }
    fn step(&mut self, seconds: f32) -> bool {
        let a = SPOTS[self.step].0;
        // The edge on the side it moves to arrives first
        let ahead = a.x0 > self.area[0].at;
        let mut moving = false;
        for (i, goal) in [a.x0, a.y0, a.x1, a.y1].into_iter().enumerate() {
            let pace = match i {
                0 => if ahead { 0.075 } else { 0.045 },
                2 => if ahead { 0.045 } else { 0.075 },
                _ => 0.06,
            };
            moving |= self.area[i].go(goal, pace, 0.03, seconds);
        }
        self.show.go(1.0, 0.09, 0.004, seconds) || moving
    }
    fn touch(&mut self, touch: &Touch) {
        if touch.phase == Phase::Up {
            self.key(Key::Right, false);
        }
    }
    fn key(&mut self, key: Key, _: bool) -> bool {
        self.step = match key {
            Key::Left => (self.step + 3) % 4,
            Key::Right => (self.step + 1) % 4,
            _ if enters(key) => (self.step + 1) % 4,
            Key::Escape if self.step != 0 => 0,
            _ => return false,
        };
        self.show = Spring::new(0.0);
        true
    }
    fn changed(&self) -> bool {
        self.step != 0
    }
    fn reset(&mut self) {
        (self.step, self.show) = (0, Spring::new(0.0));
    }
    fn says(&self) -> String {
        SPOTS[self.step].1.into()
    }
}

// ---- Resize

struct Resize {
    grip: Grip,
    size: Spring,
}

impl Resize {
    fn new() -> Self {
        Resize { grip: Grip::new(0.4), size: Spring::new(0.4) }
    }
    fn zoom(v: f32) -> f32 {
        0.5 + v
    }
}

impl Piece for Resize {
    fn size(&self) -> (f32, f32) {
        (LARGE, 206.0)
    }
    fn grabs(&self, p: Point) -> bool {
        let z = Self::zoom(self.size.at);
        far(p, at(14.0 + 208.0 * z, 12.0 + 112.0 * z)) < 46.0
    }
    fn draw(&self, to: &mut Sheet) {
        let z = Self::zoom(self.size.at);
        let (w, h) = (208.0 * z, 112.0 * z);
        let o = at(14.0, 12.0);
        let p = |x: f32, y: f32| at(o.x + x * z, o.y + y * z);
        to.frame(Area { x0: o.x, y0: o.y, x1: o.x + w, y1: o.y + h }, 1.2, INK);
        // The parts inside grow as formulas. At any size, the lines do not blur
        for (i, v) in [0.62, 0.35, 0.8].into_iter().enumerate() {
            let mid = p(40.0 + 64.0 * i as f32, 48.0);
            to.arc(mid, 22.0 * z, -0.375, 0.375, 1.0, FAINT);
            to.arc(mid, 22.0 * z, -0.375, -0.375 + 0.75 * v, 4.4 * z, INK);
            to.text(["Drive", "Tone", "Mix"][i], at(mid.x, mid.y + 44.0 * z), Type { size: 11.5 * z, ..NAME }, INK, Side::Middle);
        }
        let g = if self.grip.held() { 1.0 } else { 0.0 };
        for i in 1..=3 {
            let d = i as f32 * (5.0 + g);
            to.line(at(o.x + w - d, o.y + h - 2.0), at(o.x + w - 2.0, o.y + h - d), 1.6 + g, INK);
        }
        to.text(&format!("{:.0}%", Self::zoom(self.grip.value) * 100.0), at(LARGE - 14.0, 24.0), UNIT, INK, Side::Right);
    }
    fn step(&mut self, seconds: f32) -> bool {
        self.size.go(self.grip.value, 0.018, 0.0006, seconds)
    }
    fn touch(&mut self, touch: &Touch) {
        self.grip.drag(touch, at(0.88, 0.47), 236.0);
    }
    fn key(&mut self, key: Key, fine: bool) -> bool {
        self.grip.key(key, fine)
    }
    fn changed(&self) -> bool {
        self.grip.changed()
    }
    fn reset(&mut self) {
        self.grip.reset();
    }
    fn says(&self) -> String {
        format!("{:.0}%", Self::zoom(self.grip.value) * 100.0)
    }
}
