//! 一万の粒：水に落ちたインク、集まって散る粒

use super::field::Part;
use super::fire::{Air, curl};
use super::form::smooth;
use super::nature::{Cue, Dice, Life};
use crate::view::line::{Point, at};
use crate::view::motion::mix;
use crate::view::plate::Plate;
use std::f32::consts::{PI, TAU};

// ---- 水に落ちたインク

/// インクの粒の数。古いものから使い回す
const DROPS: usize = 20_000;
/// 1 粒が見えている秒数
const STAY: f32 = 6.5;

#[derive(Clone, Copy)]
struct Speck {
    at: Point,
    left: f32, // 残りの秒数
}

/// 水に落ちたインク。インクは水より重く、集まっている所ほど速く沈む。沈む流れが渦を作り、渦がインクを広げる
pub struct Plume {
    size: (f32, f32),
    water: Air,
    specks: Vec<Speck>,
    next: usize,
    /// 落ちている途中の滴。場所、残りの秒数、強さ
    pours: Vec<(Point, f32, f32)>,
    clock: f32,
    dice: Dice,
}

impl Plume {
    pub fn new(wide: f32, high: f32) -> Self {
        let none = Speck { at: at(0.0, 0.0), left: 0.0 };
        Plume { size: (wide, high), water: Air::new((wide, high), 100, 66), specks: vec![none; DROPS], next: 0, pours: vec![], clock: 0.0, dice: Dice(5) }
    }
    /// `count` 粒を、半径 `r` の丸の中に落とす
    fn drop(&mut self, p: Point, r: f32, count: usize) {
        for _ in 0..count {
            let (s, c) = (self.dice.roll() * TAU).sin_cos();
            let far = r * self.dice.roll().sqrt();
            self.specks[self.next] = Speck { at: at(p.x + c * far, p.y + s * far), left: STAY * self.dice.within(0.6, 1.0) };
            self.next = (self.next + 1) % DROPS;
        }
    }
}

impl Life for Plume {
    fn step(&mut self, cue: &Cue) -> bool {
        let (w, h) = self.size;
        let (dt, finger) = (cue.seconds, cue.finger);
        self.clock += dt;
        for (hit, more) in [(cue.hits[0], 1.0), (cue.hits[1], 0.45)] {
            if hit > 0.0 && self.pours.len() < 6 {
                let x = w * (0.5 + 0.34 * (self.clock * 0.83).sin() + self.dice.within(-0.12, 0.12));
                self.pours.push((at(x, h * 0.03), 0.3, more * (0.5 + 0.5 * hit)));
            }
        }
        // 1 滴は、少しの間つづけて流れこむ。先がふくらんで、うしろが細い茎になる
        for (p, left, power) in std::mem::take(&mut self.pours) {
            let r = 3.0 + 5.0 * power * (left / 0.3);
            self.drop(p, r, (9000.0 * dt * power) as usize);
            self.water.push(p, (30.0 * (self.clock * 5.0 + p.x).sin(), 130.0 + 190.0 * power), r * 1.7, 0.0);
            if left > dt {
                self.pours.push((p, left - dt, power));
            }
        }
        if finger.fresh {
            self.pours.push((finger.at, 0.3, 1.0));
        } else if finger.down {
            // 押している間は、細く流れ出る
            self.drop(finger.at, 2.6, 80);
            self.water.push(finger.at, finger.speed, 17.0, 0.0);
        }
        let water = &mut self.water;
        // どこにどれだけインクがあるか。重さになる
        water.heat.fill(0.0);
        let most = (water.wide - 2, water.high - 2);
        for speck in self.specks.iter().filter(|speck| speck.left > 0.0) {
            let (x, y) = ((speck.at.x / water.cell.0 - 0.5).max(0.0), (speck.at.y / water.cell.1 - 0.5).max(0.0));
            let (i, j) = ((x as usize).min(most.0), (y as usize).min(most.1));
            let (s, t) = ((x - i as f32).min(1.0), (y - j as f32).min(1.0));
            let k = j * water.wide + i;
            let heavy = speck.left / STAY;
            for (k, part) in [(k, (1.0 - s) * (1.0 - t)), (k + 1, s * (1.0 - t)), (k + water.wide, (1.0 - s) * t), (k + water.wide + 1, s * t)] {
                water.heat[k] += part * heavy;
            }
        }
        for (k, ink) in water.heat.iter().enumerate().filter(|one| *one.1 > 0.0) {
            water.flow[1][k] += (ink * 2.6).min(120.0) * dt;
        }
        water.carry(dt);
        water.settle();
        water.fade((-dt * 0.3).exp(), 1.0, 0.0);
        let mut moving = false;
        let t = self.clock * 0.5;
        for (i, speck) in self.specks.iter_mut().enumerate().filter(|one| one.1.left > 0.0) {
            speck.left -= dt;
            let p = speck.at;
            let a = self.water.at(p);
            let b = self.water.at(at(p.x + a.0 * dt * 0.5, p.y + a.1 * dt * 0.5));
            // 升目より細かい渦。広がるほど効いて、糸のようにほどける
            let c = curl(p.x * 1.5, p.y * 1.5, t);
            let by = 13.0 * (1.0 - speck.left / STAY) + 0.16 * (b.0.abs() + b.1.abs());
            let jog = 1.5 * dt.sqrt();
            // 粒ごとに、流れへの乗りやすさが違う。遅れる粒が、あとに薄い幕を引く
            let slip = 1.0 - 0.75 * (i as f32 * 0.618_034).fract().powi(2);
            let b = (b.0 * slip, b.1 * slip);
            speck.at = at(p.x + (b.0 + c.0 * by) * dt + self.dice.within(-jog, jog), p.y + (b.1 + c.1 * by) * dt + self.dice.within(-jog, jog));
            if speck.at.y > h + 3.0 || speck.at.x < -3.0 || speck.at.x > w + 3.0 {
                speck.left = 0.0;
            }
            moving = true;
        }
        moving || !self.water.still()
    }
    fn draw(&self, to: &mut Plate) {
        for speck in self.specks.iter().filter(|speck| speck.left > 0.0) {
            // 若いうちは濃く締まり、古くなると、広くにじんで消える
            let fresh = speck.left / STAY;
            to.add(speck.at, 2.3 - 1.1 * fresh, 0.13 * smooth(0.0, 0.7, fresh) * (0.4 + 0.6 * fresh));
        }
    }
}

// ---- 集まって散る粒

const MANY: usize = 10_000;
/// 1 つの形でいる秒数
const HOLD: f32 = 3.6;

/// 一万の粒。集まって形になり、低い音で散り、また次の形に集まる
pub struct Swarm {
    size: (f32, f32),
    grains: Vec<([f32; 3], [f32; 3])>, // 場所と速さ
    clock: f32,
    turn: f32,
    dice: Dice,
}

impl Swarm {
    pub fn new(wide: f32, high: f32) -> Self {
        let grains = (0..MANY).map(|i| (home(0, i, 0.0, |_| 0.0), [0.0; 3])).collect();
        Swarm { size: (wide, high), grains, clock: 0.0, turn: 0.0, dice: Dice(17) }
    }
    /// 奥行きのある場所を、画面へ。3 つ目は、近いほど大きい倍率
    fn show(&self, [x, y, z]: [f32; 3], (s, c): (f32, f32)) -> (Point, f32) {
        let (w, h) = self.size;
        let (x, z) = (x * c + z * s, z * c - x * s);
        let (y, z) = (y * 0.94 - z * 0.34, z * 0.94 + y * 0.34);
        let near = 3.4 / (3.4 + z);
        let r = h * 0.34;
        (at(w * 0.5 + x * r * near, h * 0.5 - y * r * near), near)
    }
}

/// `n` 番目の形の、`i` 番目の粒の場所。大きさはおよそ 1
fn home(n: usize, i: usize, t: f32, loud: impl Fn(f32) -> f32) -> [f32; 3] {
    let u = (i as f32 + 0.5) / MANY as f32;
    let turn = i as f32 * 2.399_963; // 黄金の角。どこも同じ混み具合になる
    let v = (i as f32 * 0.618_034).fract();
    match n % 6 {
        // 玉
        0 => {
            let y = 1.0 - 2.0 * u;
            let r = (1.0 - y * y).sqrt() * (1.0 + 0.32 * loud(u * 25.0));
            [r * turn.cos(), y * (1.0 + 0.32 * loud(u * 25.0)), r * turn.sin()]
        }
        // 渦の銀河
        1 => {
            let r = 1.5 * u.sqrt();
            let arm = (i % 3) as f32 * TAU / 3.0 + r * 3.6 + (v - 0.5) * 0.9 / (0.4 + r);
            [r * arm.cos(), 0.42 * loud(u * 25.0) * (v * 37.0).sin() * (1.2 - r * 0.6), r * arm.sin()]
        }
        // 波の布
        2 => {
            let (x, z) = ((i % 125) as f32 / 124.0 * 2.0 - 1.0, (i / 125) as f32 / 79.0 * 2.0 - 1.0);
            [x * 1.75, 0.5 * loud((x + 1.0) * 12.5) * (z * 5.0 - t * 2.4).sin() + 0.12 * (x * 4.0 + t * 1.7).sin() - 0.1, z * 1.1]
        }
        // 太い輪
        3 => {
            let (a, b) = (TAU * v, turn);
            let r = 0.36 + 0.24 * loud(v * 25.0);
            [(1.05 + r * b.cos()) * a.cos(), r * b.sin(), (1.05 + r * b.cos()) * a.sin()]
        }
        // 二重のらせん
        4 => {
            let x = u * 2.0 - 1.0;
            let a = x * 7.0 + (i % 2) as f32 * PI;
            let r = 0.5 + 0.3 * loud(u * 25.0);
            let off = |k: f32| 0.07 * (i as f32 * k).sin();
            [x * 1.9 + off(12.9), r * a.cos() + off(78.2), r * a.sin() + off(37.7)]
        }
        // 箱
        _ => {
            let (a, b) = (v * 2.0 - 1.0, (i as f32 * 0.754_877_7).fract() * 2.0 - 1.0);
            let side = 0.82 + 0.16 * loud(v * 25.0);
            let k = if i.is_multiple_of(2) { side } else { -side };
            [[k, a * 0.82, b * 0.82], [a * 0.82, k, b * 0.82], [a * 0.82, b * 0.82, k]][i / 2 % 3]
        }
    }
}

impl Life for Swarm {
    fn step(&mut self, cue: &Cue) -> bool {
        let (dt, finger) = (cue.seconds, cue.finger);
        let loud = cue.field.part(Part::All, 0.0);
        let heard = loud > 0.02;
        if heard {
            self.clock += dt;
            self.turn += dt * 0.28;
        }
        let n = (self.clock / HOLD) as usize;
        let t = self.clock;
        // 低い音で、まんなかから散る。強さは粒ごとに違う
        let blow = 1.15 * cue.hits[0];
        let (s, c) = self.turn.sin_cos();
        let push = if finger.down { Some(finger.at) } else { None };
        let slow = (-dt * 5.2).exp();
        let mut moving = heard;
        let mut grains = std::mem::take(&mut self.grains);
        for (i, (p, v)) in grains.iter_mut().enumerate() {
            let goal = home(n, i, t, |row| cue.field.at(row, 0.0));
            // 粒ごとに、集まる速さを変える。先に着くものと、あとから来るもの
            let pace = 13.0 + 26.0 * (i as f32 * 0.37).fract();
            for k in 0..3 {
                v[k] = (v[k] + (goal[k] - p[k]) * pace * dt) * slow;
            }
            if blow > 0.0 {
                let far = (p[0] * p[0] + p[1] * p[1] + p[2] * p[2]).sqrt().max(0.2);
                let by = blow * self.dice.roll().powi(3) * 2.6 / far;
                for k in 0..3 {
                    v[k] += p[k] * by + self.dice.within(-0.3, 0.3) * blow;
                }
            }
            if let Some(q) = push {
                // 指のまわりは、よける
                let (seen, _) = self.show(*p, (s, c));
                let (dx, dy) = (seen.x - q.x, seen.y - q.y);
                let near = (-(dx * dx + dy * dy) / 900.0).exp();
                if near > 0.01 {
                    let long = dx.hypot(dy).max(1.0);
                    let (x, y) = (dx / long * near * 34.0 * dt, -dy / long * near * 34.0 * dt);
                    *v = [v[0] + x * c, v[1] + y, v[2] + x * s];
                }
            }
            for k in 0..3 {
                p[k] += v[k] * dt * 3.0;
            }
            moving |= v[0].abs() + v[1].abs() + v[2].abs() > 0.004;
        }
        if !moving {
            // 着いたら、ぴったり合わせて止まる
            for (i, (p, v)) in grains.iter_mut().enumerate() {
                (*p, *v) = (home(n, i, t, |row| cue.field.at(row, 0.0)), [0.0; 3]);
            }
        }
        self.grains = grains;
        moving
    }
    fn draw(&self, to: &mut Plate) {
        let way = self.turn.sin_cos();
        for (p, _) in &self.grains {
            let (seen, near) = self.show(*p, way);
            // 手前ほど大きく濃い
            to.add(seen, 0.62 * near, mix(0.22, 1.0, smooth(0.78, 1.25, near)));
        }
    }
}
