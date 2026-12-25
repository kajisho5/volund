//! 音の絵。線・丸・面の「どこに、どれだけの太さで」の式だけでできていて、音の大きさがその式に入る。
//! 立体（`solid.rs`）は、引くと回る。グラフ（`graph.rs`）は、押している間止まる。どちらも、音が止まれば描くのをやめる

use super::field::Field;
use crate::view::line::{Area, Point, at};
use crate::view::motion::{Spring, mix, span};
use crate::view::piece::{Key, Phase, Piece, Sound, Touch};
use crate::view::plate::{Knot, Plate};
use crate::view::sheet::{INK, Sheet};
use std::f32::consts::{PI, TAU};

/// 式を書くときの大きさ。どの絵も、まんなかが (180, 165) の 360×330 として書く
pub const MID: Point = Point { x: 180.0, y: 165.0 };

/// 立体の中の場所。右、上、奥
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spot(pub f32, pub f32, pub f32);

impl Spot {
    pub fn plus(self, o: Spot) -> Spot {
        Spot(self.0 + o.0, self.1 + o.1, self.2 + o.2)
    }
    pub fn times(self, by: f32) -> Spot {
        Spot(self.0 * by, self.1 * by, self.2 * by)
    }
    pub fn dot(self, o: Spot) -> f32 {
        self.0 * o.0 + self.1 * o.1 + self.2 * o.2
    }
    pub fn long(self) -> f32 {
        self.dot(self).sqrt()
    }
    pub fn unit(self) -> Spot {
        self.times(1.0 / self.long().max(1.0e-6))
    }
    pub fn cross(self, o: Spot) -> Spot {
        Spot(self.1 * o.2 - self.2 * o.1, self.2 * o.0 - self.0 * o.2, self.0 * o.1 - self.1 * o.0)
    }
}

/// 立体を見る向き
#[derive(Clone, Copy)]
pub struct Eye {
    side: (f32, f32), // 横に回す角度の、sin と cos
    lift: (f32, f32), // 上から見下ろす角度の、sin と cos
    size: f32,
    dark: bool,
}

impl Eye {
    pub fn turn(&self, p: Spot) -> Spot {
        let ((s, c), (t, d)) = (self.side, self.lift);
        let q = Spot(c * p.0 + s * p.2, p.1, c * p.2 - s * p.0);
        Spot(q.0, d * q.1 + t * q.2, d * q.2 - t * q.1)
    }
    /// もう回してある場所を、紙の上へ。2 つめは近さ（まんなかが 1）
    pub fn flat(&self, p: Spot) -> (Point, f32) {
        let near = 4.2 / (4.2 + p.2).max(0.5);
        (at(MID.x + p.0 * self.size * near, MID.y - p.1 * self.size * near), near)
    }
    pub fn see(&self, p: Spot) -> (Point, f32) {
        self.flat(self.turn(p))
    }
    /// もう回してある向き `n` の面の、線の太さ。白い地では影が、黒い地では光が太くなる
    pub fn lit(&self, n: Spot) -> f32 {
        let light = n.unit().dot(Spot(-0.53, 0.66, -0.53)).clamp(0.0, 1.0);
        if self.dark { light } else { 1.0 - light }
    }
}

/// 絵 1 枚を描くのに要るもの
pub struct Scene<'a> {
    pub field: &'a Field,
    /// 音が鳴っている間だけ進む時計（秒）
    pub clock: f32,
    pub dark: bool,
    /// 縦に対する横の長さ。360×330 なら 1
    pub broad: f32,
    turn: (f32, f32),
}

/// 音の部分ごとの大きさ。0.1〜1
impl Scene<'_> {
    /// 高さ `k`（0〜25）の、`ago` 秒前
    pub fn band(&self, k: f32, ago: f32) -> f32 {
        0.1 + 0.9 * self.field.at(k, ago)
    }
    pub fn low(&self, ago: f32) -> f32 {
        0.1 + 0.9 * self.field.part(super::field::Part::Low, ago)
    }
    pub fn middle(&self, ago: f32) -> f32 {
        0.1 + 0.9 * self.field.part(super::field::Part::Middle, ago)
    }
    pub fn high(&self, ago: f32) -> f32 {
        0.1 + 0.9 * self.field.part(super::field::Part::High, ago)
    }
    pub fn all(&self, ago: f32) -> f32 {
        self.field.part(super::field::Part::All, ago)
    }
    /// 波形の、いちばん大きい所（0〜1）
    pub fn peak(&self, ago: f32) -> f32 {
        let (low, high) = self.field.peaks(ago);
        high.max(-low).min(1.0)
    }
    /// ゆっくり 1 周する角度。`seconds` 秒で 1 周
    pub fn round(&self, seconds: f32) -> f32 {
        (self.clock / seconds).fract() * TAU
    }
    /// 見る向き。`side` と `lift` に、引いて回した分を足す
    pub fn eye(&self, side: f32, lift: f32, size: f32) -> Eye {
        let lift = (lift + self.turn.1).clamp(-0.5 * PI, 0.5 * PI);
        Eye { side: (side + self.turn.0).sin_cos(), lift: lift.sin_cos(), size, dark: self.dark }
    }
    /// 横に広げた場所。左の端が 0、右の端が 1
    pub fn along(&self, t: f32) -> f32 {
        MID.x + (t - 0.5) * 328.0 * self.broad
    }
}

/// 線を `n` 本。`draw` は、何本めかと、線の上の場所（0〜1）から、太さと濃さを返す
pub fn lines(to: &mut Plate, n: usize, cuts: usize, draw: impl Fn(f32, f32) -> Knot) {
    for i in 0..n {
        to.run((0..=cuts).map(|j| draw(i as f32, j as f32 / cuts as f32)));
    }
}
/// 丸を `n` 個
pub fn dots(to: &mut Plate, n: usize, draw: impl Fn(f32) -> Knot) {
    for i in 0..n {
        let (p, r, shade) = draw(i as f32);
        to.dot(p, r, shade);
    }
}
/// 0 と 1 で、なめらかに止まる
pub fn smooth(from: f32, to: f32, x: f32) -> f32 {
    let t = ((x - from) / (to - from)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

type Draw = fn(&mut Plate, &Scene);

/// 動き
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hand {
    /// 引くと回る
    Turn,
    /// 押している間、止まる
    Hold,
}

pub struct Form {
    draw: Draw,
    hand: Hand,
    size: (f32, f32),
    plot: Area, // 板を置く所
    field: Field,
    clock: f32,
    /// 時計の進む速さ。音が鳴り始めると、ゆっくり 1 になる
    pace: f32,
    turn: [Spring; 2],
    goal: [f32; 2],
    held: Option<Point>,
}

impl Form {
    pub fn new(draw: Draw, hand: Hand, size: (f32, f32), plot: Area) -> Self {
        Form { draw, hand, size, plot, field: Field::default(), clock: 0.0, pace: 0.0, turn: [Spring::new(0.0); 2], goal: [0.0; 2], held: None }
    }
}

impl Piece for Form {
    fn size(&self) -> (f32, f32) {
        self.size
    }
    fn draw(&self, to: &mut Sheet) {
        let plot = self.plot;
        let (wide, high) = (plot.x1 - plot.x0, plot.y1 - plot.y0);
        let scale = high / 300.0;
        to.plate(plot, INK, |to| {
            let broad = wide / scale / 328.0;
            let scene = Scene { field: &self.field, clock: self.clock, dark: to.dark, broad, turn: (self.turn[0].at, self.turn[1].at) };
            to.placed(at(plot.x0 + wide * 0.5, plot.y0 + high * 0.5), scale, MID, |to| (self.draw)(to, &scene));
        });
    }
    fn step(&mut self, seconds: f32) -> bool {
        let still = self.hand == Hand::Hold && self.held.is_some();
        let alive = if still { false } else { self.field.step(seconds) };
        let goal = f32::from(alive && self.field.part(super::field::Part::All, 0.0) > 0.02);
        self.pace += (goal - self.pace) * (1.0 - (-seconds / 0.35).exp());
        if self.pace < 0.002 {
            self.pace = 0.0;
        }
        if !still {
            // 何日も鳴らしても、細かい動きが粗くならないように、12 分で初めに戻す。どの動きの 1 周もちょうど割り切れる
            self.clock = (self.clock + seconds * self.pace).rem_euclid(720.0);
        }
        let mut moving = false;
        for (turn, goal) in self.turn.iter_mut().zip(self.goal) {
            moving |= turn.go(goal, 0.045, 0.0005, seconds);
        }
        alive || moving || self.pace > 0.0 && !still
    }
    fn grabs(&self, _: Point) -> bool {
        true
    }
    fn touch(&mut self, touch: &Touch) {
        match touch.phase {
            Phase::Down => {
                if touch.taps == 2 {
                    self.reset();
                }
                self.held = Some(touch.at);
            }
            Phase::Move => {
                if let (Some(last), Hand::Turn) = (self.held, self.hand) {
                    let by = if touch.fine { 0.0015 } else { 0.012 };
                    self.goal[0] += (touch.at.x - last.x) * by;
                    self.goal[1] = (self.goal[1] - (touch.at.y - last.y) * by).clamp(-1.4, 1.4);
                    self.held = Some(touch.at);
                }
            }
            Phase::Up | Phase::Leave => self.held = None,
            Phase::Wheel | Phase::Over => {}
        }
    }
    fn key(&mut self, key: Key, fine: bool) -> bool {
        let by = if fine { 0.02 } else { 0.15 };
        match (key, self.hand) {
            (Key::Left, Hand::Turn) => self.goal[0] -= by,
            (Key::Right, Hand::Turn) => self.goal[0] += by,
            (Key::Up, Hand::Turn) => self.goal[1] = (self.goal[1] + by).min(1.4),
            (Key::Down, Hand::Turn) => self.goal[1] = (self.goal[1] - by).max(-1.4),
            (Key::Home | Key::Delete | Key::Backspace, Hand::Turn) => self.reset(),
            _ => return false,
        }
        true
    }
    fn hear(&mut self, sound: &Sound) {
        if self.hand == Hand::Turn || self.held.is_none() {
            self.field.hear(sound);
        }
    }
    fn changed(&self) -> bool {
        self.goal != [0.0; 2]
    }
    /// 近いほうへ回って戻る
    fn reset(&mut self) {
        let whole = (self.goal[0] / TAU).round() * TAU;
        self.turn[0].at -= whole;
        self.goal = [0.0; 2];
        self.clock = 0.0;
    }
    fn says(&self) -> String {
        let [side, lift] = self.goal.map(|v| v.to_degrees().round());
        if self.changed() { format!("Turned {side:.0}°, tilted {lift:.0}°") } else { String::new() }
    }
}

/// 段に合わせて、間をなめらかに
pub fn ramp(x: f32, points: &[(f32, f32)]) -> f32 {
    let after = points.iter().position(|p| p.0 >= x).unwrap_or(points.len() - 1).max(1);
    let (a, b) = (points[after - 1], points[after]);
    mix(a.1, b.1, span(x, a.0, b.0))
}
