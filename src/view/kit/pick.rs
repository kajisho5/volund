//! いくつかから 1 つを選ぶ。どれも同じ「下の太い線」で、移り方だけが違う

use super::{Entry, enters};
use crate::view::Type;
use crate::view::line::{Point, at};
use crate::view::motion::{ease, mix, span};
use crate::view::piece::{Key, Phase, Piece, Touch};
use crate::view::sheet::{FAINT, INK, NAME, PLAIN, Sheet, Side, between, wide};
use std::f32::consts::{PI, TAU};

macro_rules! entries {
    ($($kind:ident $long:literal $name:literal $japanese:literal $say:literal $say_japanese:literal)*) => {
        #[derive(Clone, Copy, Debug, PartialEq)]
        enum Way { $($kind),* }
        pub const ALL: &[Entry] = &[$(Entry { name: [$name, $japanese], say: [$say, $say_japanese], make: || Box::new(Pick::new(Way::$kind, $long)) }),*];
    };
}

entries! {
    Chase 0.42 "Chase" "追いつく" "The front leaves first, the back catches up" "先が先に伸びて、後ろが追いつく"
    Gather 0.5 "Gather" "ためる" "It swells the moment you press, then goes" "押した瞬間に太くなり、力をためて出る"
    Swim 0.62 "Swim" "泳ぐ" "The line swims across as a wave" "線が波になって泳ぐ"
    Shape 0.5 "Waveform" "波形" "The line is the sound you picked" "下の線が、選んだ音の波形になる"
    Drop 0.56 "Drop" "しずく" "Only the weight flows, through a thin wire" "細い所を通って、太さだけが流れる"
    Pluck 0.95 "Pluck" "はじく" "The thin line is a string" "細い線が、弦になって揺れる"
    Bounce 0.58 "Bounce" "跳ぶ" "It balls up and hops over" "玉になって、となりへ跳ぶ"
    Roll 0.72 "Roll" "転がる" "It curls into a wheel and rolls" "巻いて輪になり、転がる"
    Surge 0.7 "Surge" "うねる" "The gathered weight turns into height" "ためた太さが、波の高さに変わる"
    Inch 0.66 "Inchworm" "しゃくとり" "It arches, then reaches. Same length all the way" "山になって、前へ伸びる。長さは同じ"
    Grains 0.6 "Grains" "粒" "It breaks up, flies, and joins again" "粒に割れて飛び、また 1 本になる"
    Dent 0.8 "Dent" "へこむ" "The line sinks where you press" "押した所が沈み、滑り落ちてくる"
}

const W: f32 = 128.0;
const LEFT: f32 = 16.0;
const LINE: f32 = 46.0; // 線の高さ
const THICK: f32 = 4.0;
const WORDS: [&str; 3] = ["Soft", "Warm", "Hard"];

type Ends = (f32, f32);

struct Pick {
    way: Way,
    long: f32,
    places: [Ends; 3],
    from: usize,
    to: usize,
    next: Option<usize>, // 動いている途中で選ばれたもの
    time: f32,
    pressed: Option<usize>,
}

/// ある時刻の、線の形
#[derive(Default)]
struct Shape {
    lines: Vec<Vec<(Point, f32)>>,
    dot: Option<(Point, f32)>,
    /// 選んだ側に、どれだけ移ったか
    on: f32,
    /// 細い線の曲がり
    thin: Option<Box<dyn Fn(f32) -> f32>>,
}

fn damp(t: f32, pace: f32) -> f32 {
    if t <= 0.0 { 0.0 } else { 1.0 - (1.0 + t / pace) * (-t / pace).exp() }
}
fn bump(t: f32, a: f32, b: f32) -> f32 {
    (PI * span(t, a, b)).sin()
}
fn smooth(t: f32, a: f32, b: f32) -> f32 {
    ease(span(t, a, b))
}
fn out(x: f32) -> f32 {
    1.0 - (1.0 - x.clamp(0.0, 1.0)).powi(3)
}
fn flat(a: f32, b: f32, thick: f32) -> Vec<(Point, f32)> {
    vec![(at(a, 0.0), thick), (at(b, 0.0), thick)]
}
fn bent(a: f32, b: f32, thick: f32, y: impl Fn(f32, f32) -> f32) -> Vec<(Point, f32)> {
    (0..=48).map(|i| i as f32 / 48.0).map(|s| (at(mix(a, b, s), y(mix(a, b, s), s)), thick)).collect()
}
/// 接している所 `x` から、長さ `long` を向き `way` へ。`curl` は丸め具合で、1 なら輪
fn curled(x: f32, long: f32, way: f32, curl: f32, turn: f32) -> Vec<(Point, f32)> {
    let bend = TAU * curl.max(1.0e-4) / long;
    let r = 1.0 / bend;
    let (sin, cos) = turn.sin_cos();
    (0..=64)
        .map(|i| {
            let s = i as f32 / 64.0 * long * bend;
            let (px, py) = (way * s.sin() * r, -(1.0 - s.cos()) * r + r);
            let (px, py) = if turn == 0.0 { (px, py - r) } else { (px * cos - py * sin, px * sin + py * cos - r) };
            (at(x + px, -py), THICK)
        })
        .collect()
}

impl Pick {
    fn new(way: Way, long: f32) -> Self {
        let widths = WORDS.map(|w| wide(w, NAME));
        let gap = (W - widths.iter().sum::<f32>()) / 2.0;
        let mut x = 0.0;
        let places = widths.map(|w| {
            let from = x;
            x += w + gap;
            (from, from + w)
        });
        Pick { way, long, places, from: 0, to: 0, next: None, time: 9.0, pressed: None }
    }

    fn pick(&mut self, i: usize) {
        if self.time < self.long {
            self.next = (i != self.to).then_some(i);
        } else if i != self.to {
            (self.from, self.to, self.time) = (self.to, i, 0.0);
        }
    }

    fn shape(&self, t: f32) -> Shape {
        let (f, g) = (self.places[self.from], self.places[self.to]);
        let ahead = g.0 > f.0;
        let way = if ahead { 1.0 } else { -1.0 };
        let (lf, lg) = (f.1 - f.0, g.1 - g.0);
        let slide = |t: f32, lead: f32, trail: f32| {
            let (a, b) = if ahead { (trail, lead) } else { (lead, trail) };
            (mix(f.0, g.0, damp(t, a)), mix(f.1, g.1, damp(t, b)))
        };
        let middle = |u: f32| mix((f.0 + f.1) * 0.5, (g.0 + g.1) * 0.5, u);
        let wave = move |x: f32, s: f32| (PI * s).sin().max(0.0).powf(0.7) * (way * x / 10.5 * TAU - t * 38.0).sin();
        match self.way {
            Way::Chase => {
                let (a, b) = slide(t, 0.028, 0.062);
                Shape { lines: vec![flat(a, b, THICK * (lg / (b - a)).clamp(0.4, 1.0))], on: damp(t, 0.05), ..Default::default() }
            }
            Way::Gather => {
                let u = t - 0.085;
                let (a, b) = slide(u, 0.024, 0.05);
                let thick = if u < 0.0 { mix(THICK, 9.5, out(t / 0.07)) } else { mix(9.5, THICK, damp(u, 0.05)) };
                Shape { lines: vec![flat(a, b, thick)], on: damp(u, 0.045), ..Default::default() }
            }
            Way::Swim => {
                let u = smooth(t, 0.05, 0.5);
                let half = mix(lf, lg, u) * 0.5 + 5.0 * bump(t, 0.02, 0.56);
                let high = 6.4 * smooth(t, 0.0, 0.12) * (1.0 - smooth(t, 0.36, 0.6));
                Shape { lines: vec![bent(middle(u) - half, middle(u) + half, mix(THICK, 2.6, high / 6.4), |x, s| high * wave(x, s))], on: u, ..Default::default() }
            }
            Way::Shape => {
                let u = smooth(t, 0.0, 0.4);
                let form = |i: usize, v: f32| match i {
                    0 => (1.5 * v).tanh() / 1.5_f32.tanh(),
                    1 => if v > 0.0 { (2.6 * v).tanh() } else { 0.62 * v },
                    _ => (3.6 * v).clamp(-1.0, 1.0),
                };
                let high = 5.0 * (1.0 + 0.35 * bump(t, 0.0, 0.4));
                let y = |_: f32, s: f32| {
                    let v = (s * TAU * 2.0).sin();
                    -high * mix(form(self.from, v), form(self.to, v), u)
                };
                Shape { lines: vec![bent(mix(f.0, g.0, u), mix(f.1, g.1, u), 2.6, y)], on: u, ..Default::default() }
            }
            Way::Drop => {
                let u = smooth(t, 0.0, 0.5);
                if u >= 1.0 {
                    return Shape { lines: vec![flat(g.0, g.1, THICK)], on: 1.0, ..Default::default() };
                }
                let gone = smooth(t, 0.0, 0.34);
                let come = smooth(t, 0.16, 0.5);
                let back = if ahead { (mix(f.0, f.1, gone), f.1) } else { (f.0, mix(f.1, f.0, gone)) };
                let front = if ahead { (g.0, mix(g.0, g.1, come)) } else { (mix(g.1, g.0, come), g.1) };
                let (p, q) = if ahead { (f.1, g.0) } else { (f.0, g.1) };
                let m = mix(p, q, smooth(t, 0.02, 0.42));
                let big = 8.5 * bump(t, 0.0, 0.46);
                let bead = (-28..=28).map(|i| i as f32 * 0.5).map(|dx| (at(m + dx, 0.0), big * (-(dx / 6.5).powi(2)).exp())).filter(|(p, w)| (0.0..=W).contains(&p.x) && *w > 0.1).collect();
                let mut lines = vec![bead];
                if back.1 - back.0 > 0.2 {
                    lines.push(flat(back.0, back.1, THICK));
                }
                if front.1 - front.0 > 0.2 {
                    lines.push(flat(front.0, front.1, THICK));
                }
                Shape { lines, on: u, ..Default::default() }
            }
            Way::Pluck => {
                let string = move |x: f32| (-t / 0.2).exp() * smooth(t, 0.0, 0.03) * (9.0 * (PI * x / W).sin() * (t * 44.0).cos() + 3.4 * (3.0 * PI * x / W).sin() * (t * 112.0).cos());
                let (a, b) = slide(t, 0.03, 0.05);
                Shape { lines: vec![bent(a, b, THICK, |x, _| string(x))], on: damp(t, 0.045), thin: (t < self.long).then(|| Box::new(string) as _), ..Default::default() }
            }
            Way::Bounce => {
                let (p, q) = if ahead { (f.1 - 2.6, g.0 + 2.6) } else { (f.0 + 2.6, g.1 - 2.6) };
                if t < 0.13 {
                    let u = span(t, 0.0, 0.13).powi(3);
                    let (a, b) = if ahead { (mix(f.0, p - 2.6, u), f.1) } else { (f.0, mix(f.1, p + 2.6, u)) };
                    Shape { lines: vec![flat(a, b, mix(THICK, 5.2, u))], ..Default::default() }
                } else if t < 0.36 {
                    let u = span(t, 0.13, 0.36);
                    Shape { dot: Some((at(mix(p, q, u), -60.0 * u * (1.0 - u)), 3.1)), on: u, ..Default::default() }
                } else {
                    let u = damp(t - 0.36, 0.034);
                    let (a, b) = if ahead { (g.0, mix(g.0 + 5.2, g.1, u)) } else { (mix(g.1 - 5.2, g.0, u), g.1) };
                    Shape { lines: vec![flat(a, b, mix(5.6, THICK, u))], on: 1.0, ..Default::default() }
                }
            }
            Way::Roll => {
                let (p, q) = if ahead { (f.1, g.0) } else { (f.0, g.1) };
                if t < 0.2 {
                    Shape { lines: vec![curled(p, lf, -way, 0.9 * smooth(t, 0.0, 0.2), 0.0)], ..Default::default() }
                } else if t < 0.46 {
                    let edge = ease(0.03 / 0.32);
                    let v = (smooth(t, 0.17, 0.49) - edge) / (1.0 - 2.0 * edge);
                    Shape { lines: vec![curled(mix(p, q, v), mix(lf, lg, v), -way, 0.9, way * v * TAU * 1.1)], on: v, ..Default::default() }
                } else {
                    Shape { lines: vec![curled(q, lg, way, 0.9 * (1.0 - smooth(t, 0.46, 0.68)), 0.0)], on: 1.0, ..Default::default() }
                }
            }
            Way::Surge => {
                let u = smooth(t, 0.09, 0.5);
                let half = mix(lf, lg, u) * 0.5 + 4.0 * bump(t, 0.1, 0.54);
                let high = smooth(t, 0.08, 0.19) * (1.0 - smooth(t, 0.4, 0.56));
                let charge = out(span(t, 0.0, 0.08)) * (1.0 - smooth(t, 0.1, 0.3));
                let thick = mix(mix(THICK, 9.5, charge), 2.8, high) + 2.6 * bump(t, 0.46, 0.68);
                Shape { lines: vec![bent(middle(u) - half, middle(u) + half, thick, |x, s| 6.6 * high * wave(x, s))], on: u, ..Default::default() }
            }
            Way::Inch => {
                let (u, v) = (smooth(t, 0.0, 0.26), smooth(t, 0.24, 0.6));
                let long = mix(lf, lg, v);
                let ((b0, b1), (a0, a1)) = if ahead { ((f.0, g.0), (f.1, g.1)) } else { ((f.1, g.1), (f.0, g.0)) };
                let back = mix(b0, b1, mix(0.42 * u, 1.0, v));
                let front = mix(a0, a1, smooth(t, 0.16, 0.52));
                let apart = (front - back).abs();
                let high = (long * long - apart * apart).max(0.0).sqrt() * 0.42;
                Shape { lines: vec![bent(back, front, THICK, |_, s| -high * (PI * s).sin().max(0.0).powf(1.4))], on: v, ..Default::default() }
            }
            Way::Grains => {
                let n = 6;
                let mut on = 0.0;
                let lines = (0..n)
                    .map(|i| {
                        let j = if ahead { n - 1 - i } else { i } as f32;
                        let u = smooth(t, 0.02 + i as f32 * 0.034, 0.3 + i as f32 * 0.034);
                        on += u / n as f32;
                        let place = |j: f32| mix(mix(f.0, f.1, j / n as f32), mix(g.0, g.1, j / n as f32), u);
                        let gap = -0.15 + 1.05 * smooth(t, 0.0, 0.08) * (1.0 - smooth(t, 0.46, 0.56));
                        let y = -9.0 * (PI * u).sin() * if i % 2 == 1 { 0.55 } else { 1.0 };
                        vec![(at(place(j) + gap, y), THICK), (at(place(j + 1.0) - gap, y), THICK)]
                    })
                    .collect();
                Shape { lines, on, ..Default::default() }
            }
            Way::Dent => {
                let m = (g.0 + g.1) * 0.5;
                let deep = 9.0 * if t < 0.1 { out(t / 0.1) } else if t < 0.34 { 1.0 } else { (-(t - 0.34) / 0.085).exp() * ((t - 0.34) * 32.0).cos() };
                let sag = move |x: f32| deep * (PI * 0.5 * if x < m { x / m } else { (W - x) / (W - m) }.clamp(0.0, 1.0)).sin().powf(1.6);
                let u = if t < 0.05 { 0.0 } else if t < 0.33 { span(t, 0.05, 0.33).powi(3) * 0.35 + 0.65 * smooth(t, 0.05, 0.33) } else { 1.0 };
                Shape { lines: vec![bent(mix(f.0, g.0, u), mix(f.1, g.1, u), THICK, |x, _| sag(x))], on: u, thin: (t < self.long).then(|| Box::new(sag) as _), ..Default::default() }
            }
        }
    }
}

impl Piece for Pick {
    fn size(&self) -> (f32, f32) {
        (160.0, 78.0)
    }
    fn draw(&self, to: &mut Sheet) {
        let (a, b) = self.places[self.to];
        let shape = match self.way {
            _ if self.time < self.long => self.shape(self.time),
            Way::Shape => Pick { from: self.to, ..*self }.shape(99.0),
            _ => Shape { lines: vec![flat(a, b, THICK)], ..Default::default() },
        };
        for (i, word) in WORDS.into_iter().enumerate() {
            let on = if i == self.to { shape.on } else if i == self.from { 1.0 - shape.on } else { 0.0 }.clamp(0.0, 1.0);
            let on = if self.time >= self.long { f32::from(i == self.to) } else { on };
            let how = Type { weight: between(PLAIN, NAME, on).weight, ..NAME };
            to.text(word, at(LEFT + (self.places[i].0 + self.places[i].1) * 0.5, LINE - 13.0), how, INK.times(0.6 + 0.4 * on), Side::Middle);
        }
        to.shifted(LEFT, LINE, |to| {
            match &shape.thin {
                Some(bend) => to.path((0..=64).map(|i| i as f32 / 64.0 * W).map(|x| at(x, bend(x))), 1.2, FAINT),
                None => to.line(at(0.0, 0.0), at(W, 0.0), 1.2, FAINT),
            }
            for line in shape.lines {
                match line[..] {
                    [(a, thick), (b, _)] if a.y == b.y => to.line(a, b, thick, INK),
                    _ => to.taper(line, INK),
                }
            }
            if let Some((p, r)) = shape.dot {
                to.dot(p, r, INK);
            }
        });
    }
    fn step(&mut self, seconds: f32) -> bool {
        if self.time >= self.long {
            return match self.next.take() {
                Some(next) => {
                    self.pick(next);
                    true
                }
                None => false,
            };
        }
        // 次が決まっていれば、残りは急いで済ませる
        self.time += seconds * if self.next.is_some() { 4.0 } else { 1.0 };
        true
    }
    fn touch(&mut self, touch: &Touch) {
        let i = (0..3).min_by(|&a, &b| {
            let far = |i: usize| (touch.at.x - LEFT - (self.places[i].0 + self.places[i].1) * 0.5).abs();
            far(a).total_cmp(&far(b))
        });
        match touch.phase {
            Phase::Down => self.pressed = i,
            Phase::Up => {
                let same = self.pressed == i;
                if let Some(i) = self.pressed.take().filter(|_| same) {
                    self.pick(i);
                }
            }
            Phase::Leave => self.pressed = None,
            _ => {}
        }
    }
    fn key(&mut self, key: Key, _: bool) -> bool {
        let now = self.next.unwrap_or(self.to);
        match key {
            Key::Left => self.pick(now.saturating_sub(1)),
            Key::Right => self.pick((now + 1).min(2)),
            Key::Home => self.pick(0),
            Key::End => self.pick(2),
            _ if enters(key) => self.pick((now + 1) % 3),
            _ => return false,
        }
        true
    }
    fn changed(&self) -> bool {
        self.next.unwrap_or(self.to) != 0
    }
    fn reset(&mut self) {
        self.pick(0);
    }
    fn says(&self) -> String {
        WORDS[self.next.unwrap_or(self.to)].into()
    }
}
