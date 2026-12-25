//! Choosing one of several. They all have the same "bold line below", and differ only in how it moves over. The motion is in `view::gait`

use super::{Entry, enters};
use crate::view::gait::{self, Gait, Walk};
use crate::view::line::Point;
use crate::view::motion::mix;
use crate::view::piece::{Key, Phase, Piece, Touch};
use crate::view::sheet::{NAME, Sheet, wide};
use std::f32::consts::TAU;

macro_rules! entries {
    ($($gait:ident $name:literal $japanese:literal $say:literal $say_japanese:literal)*) => {
        pub const ALL: &[Entry] = &[$(Entry { name: [$name, $japanese], say: [$say, $say_japanese], make: || Box::new(Pick::new(gait::$gait)) }),*];
    };
}

entries! {
    CHASE "Chase" "追いつく" "The front leaves first, the back catches up" "先が先に伸びて、後ろが追いつく"
    GATHER "Gather" "ためる" "It swells the moment you press, then goes" "押した瞬間に太くなり、力をためて出る"
    SWIM "Swim" "泳ぐ" "The line swims across as a wave" "線が波になって泳ぐ"
    WAVEFORM "Waveform" "波形" "The line is the sound you picked" "下の線が、選んだ音の波形になる"
    DROP "Drop" "しずく" "Only the weight flows, through a thin wire" "細い所を通って、太さだけが流れる"
    PLUCK "Pluck" "はじく" "The thin line is a string" "細い線が、弦になって揺れる"
    BOUNCE "Bounce" "跳ぶ" "It balls up and hops over" "玉になって、となりへ跳ぶ"
    ROLL "Roll" "転がる" "It curls into a wheel and rolls" "巻いて輪になり、転がる"
    SURGE "Surge" "うねる" "The gathered weight turns into height" "ためた太さが、波の高さに変わる"
    INCHWORM "Inchworm" "しゃくとり" "It arches, then reaches. Same length all the way" "山になって、前へ伸びる。長さは同じ"
    GRAINS "Grains" "粒" "It breaks up, flies, and joins again" "粒に割れて飛び、また 1 本になる"
    DENT "Dent" "へこむ" "The line sinks where you press" "押した所が沈み、滑り落ちてくる"
}

const W: f32 = 128.0;
const LEFT: f32 = 16.0;
const LINE: f32 = 46.0; // height of the line
const WORDS: [&str; 3] = ["Soft", "Warm", "Hard"];

struct Pick {
    walk: Walk,
    pressed: Option<usize>,
}

/// The shape of the distortion, for show
fn bend(i: usize, v: f32) -> f32 {
    match i {
        0 => (1.5 * v).tanh() / 1.5_f32.tanh(),
        1 => if v > 0.0 { (2.6 * v).tanh() } else { 0.62 * v },
        _ => (3.6 * v).clamp(-1.0, 1.0),
    }
}

impl Pick {
    fn new(gait: Gait) -> Self {
        let widths = WORDS.map(|w| wide(w, NAME));
        let gap = (W - widths.iter().sum::<f32>()) / 2.0;
        let mut x = 0.0;
        let places = widths.map(|w| {
            let from = x;
            x += w + gap;
            (from, from + w)
        });
        Pick { walk: Walk::new(gait, places.into(), W, 0), pressed: None }
    }
    fn near(&self, p: Point) -> usize {
        let far = |i: &usize| (p.x - LEFT - (self.walk.places()[*i].0 + self.walk.places()[*i].1) * 0.5).abs();
        (0..3).min_by(|a, b| far(a).total_cmp(&far(b))).unwrap_or(0)
    }
}

impl Piece for Pick {
    fn size(&self) -> (f32, f32) {
        (160.0, 78.0)
    }
    fn draw(&self, to: &mut Sheet) {
        let (from, now, u) = self.walk.turned();
        let wave = |phase: f32| {
            let v = (phase * TAU).sin();
            mix(bend(from, v), bend(now, v), u)
        };
        to.shifted(LEFT, LINE, |to| self.walk.draw(to, &WORDS, &wave));
    }
    fn step(&mut self, seconds: f32) -> bool {
        self.walk.step(seconds)
    }
    fn touch(&mut self, touch: &Touch) {
        match touch.phase {
            Phase::Down => self.pressed = Some(self.near(touch.at)),
            Phase::Up => {
                let i = self.near(touch.at);
                if self.pressed.take() == Some(i) {
                    self.walk.pick(i);
                }
            }
            Phase::Leave => self.pressed = None,
            _ => {}
        }
    }
    fn key(&mut self, key: Key, _: bool) -> bool {
        let now = self.walk.aim();
        match key {
            Key::Left => self.walk.pick(now.saturating_sub(1)),
            Key::Right => self.walk.pick((now + 1).min(2)),
            Key::Home => self.walk.pick(0),
            Key::End => self.walk.pick(2),
            _ if enters(key) => self.walk.pick((now + 1) % 3),
            _ => return false,
        }
        true
    }
    fn changed(&self) -> bool {
        self.walk.aim() != 0
    }
    fn reset(&mut self) {
        self.walk.pick(0);
    }
    fn says(&self) -> String {
        WORDS[self.walk.aim()].into()
    }
}
