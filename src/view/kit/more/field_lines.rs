//! 磁力線。左右の音が、2 つの極。同じ音なら線が全部つながり、逆の音なら押し合って離れる

use crate::view::gauge::Gauge;
use crate::view::kit::form::smooth;
use crate::view::kit::show::{HIGH, gauge, plot};
use crate::view::kit::{Entry, LARGE};
use crate::view::line::{Point, at};
use crate::view::motion::{Spring, mix, span};
use crate::view::piece::{Phase, Piece, Sound, Touch};
use crate::view::plate::Plate;
use crate::view::sheet::{INK, Sheet};
use std::f32::consts::{PI, TAU};

pub const GAUGE: Gauge = gauge("field-lines", |scale| Box::new(Magnets::new(scale.wide)));
pub const ENTRY: Entry = Entry {
    name: ["Field lines", "磁力線"],
    say: ["Left and right are two poles. Lines join where the two sides agree, and push apart where they would cancel. Drag a pole", "左右の音が 2 つの極。同じ音ほど線がつながり、打ち消し合う音は押し合って離れる。極は動かせる"],
    make: || Box::new(Magnets::new(LARGE)),
};

const LINES: usize = 22; // 1 つの極の、上半分から出る線
const PAST: usize = 90; // 大きさを覚えておく数。1.5 秒
const FLY: f32 = 300.0; // 音の大きさが、線を伝わる速さ（1 秒に何画素）

struct Magnets {
    wide: f32,
    sums: [f32; 3], // 左×右、左、右の強さ
    peak: [f32; 2],
    alike: Spring, // 左右のそろい具合（−1〜1）
    level: [f32; 2],
    past: [[f32; PAST]; 2],
    place: usize,
    rest: f32,
    since: f32,
    poles: [[Spring; 2]; 2],
    goals: [Point; 2],
    held: Option<(usize, Point)>,
}

impl Magnets {
    fn new(wide: f32) -> Self {
        let goals = [Self::home(wide, 0), Self::home(wide, 1)];
        Magnets {
            wide, sums: [0.0; 3], peak: [0.0; 2], alike: Spring::new(1.0), level: [0.0; 2], past: [[0.0; PAST]; 2], place: 0, rest: 0.0, since: 9.0,
            poles: goals.map(|p| [Spring::new(p.x), Spring::new(p.y)]), goals, held: None,
        }
    }
    fn home(wide: f32, i: usize) -> Point {
        at(wide * [0.29, 0.71][i], HIGH * 0.5)
    }
    /// 出る向きが `part`（もう片方の極へ向かう向きが 0、反対が 1）の線の、つながり方。1 でつながり、−1 で離れる。
    /// つながる線の割合が、左右で同じ音の割合と等しくなる
    fn bond(&self, part: f32) -> f32 {
        let share = mix(-0.08, 1.08, 0.5 + 0.5 * self.alike.at);
        1.0 - 2.0 * smooth(share - 0.08, share + 0.08, part)
    }
    /// 左の極から出る線 1 本。左の極が (−1, 0)、右の極が (1, 0)。まんなかの線まで来たら、そこで終わる
    fn trace(part: f32, bond: f32, reach: f32) -> Vec<(f32, f32)> {
        let start = part * PI;
        let mut p = (-1.0 + 0.03 * start.cos(), 0.03 * start.sin());
        let field = |p: (f32, f32)| {
            let (a, b) = ((p.0 + 1.0) * (p.0 + 1.0) + p.1 * p.1, (p.0 - 1.0) * (p.0 - 1.0) + p.1 * p.1);
            let v = ((p.0 + 1.0) / a - bond * (p.0 - 1.0) / b, p.1 / a - bond * p.1 / b);
            let long = (v.0 * v.0 + v.1 * v.1).sqrt().max(1.0e-6);
            (v.0 / long, v.1 / long)
        };
        let mut line = vec![p];
        for _ in 0..64 {
            let far = ((p.0 + 1.0) * (p.0 + 1.0) + p.1 * p.1).sqrt();
            if far > reach {
                break;
            }
            let h = 0.045 + 0.085 * far;
            let v = field(p);
            let v = field((p.0 + 0.5 * h * v.0, p.1 + 0.5 * h * v.1));
            let next = (p.0 + h * v.0, p.1 + h * v.1);
            if next.0 >= 0.0 {
                let t = -p.0 / (next.0 - p.0);
                line.push((0.0, mix(p.1, next.1, t)));
                break;
            }
            p = next;
            line.push(p);
        }
        line
    }
    fn paint(&self, to: &mut Plate) {
        let [a, b] = self.poles.map(|p| at(p[0].at, p[1].at));
        let mid = at((a.x + b.x) * 0.5, (a.y + b.y) * 0.5);
        let half = at((b.x - a.x) * 0.5, (b.y - a.y) * 0.5);
        let unit = half.x.hypot(half.y).max(1.0);
        let reach = (self.wide + HIGH) / unit;
        for i in 0..LINES {
            let part = (i as f32 + 0.5) / LINES as f32;
            let line = Self::trace(part, self.bond(part), reach);
            for side in 0..2 {
                let (level, flip) = (&self.past[side], [1.0, -1.0][side]);
                for up in [1.0, -1.0] {
                    let mut gone = 0.0;
                    let mut last = line[0];
                    to.run(line.iter().map(|&p| {
                        gone += (p.0 - last.0).hypot(p.1 - last.1) * unit;
                        last = p;
                        let back = gone / FLY * 60.0;
                        let k = (back as usize).min(PAST - 2);
                        let read = |k: usize| level[(self.place + PAST - k) % PAST];
                        let loud = mix(read(k), read(k + 1), (back - k as f32).min(1.0));
                        let (x, y) = (p.0 * flip, p.1 * up);
                        (at(mid.x + half.x * x - half.y * y, mid.y + half.y * x + half.x * y), (0.7 + 3.8 * loud / (1.0 + gone / 260.0)).min(0.5 + 0.09 * gone), 0.42 + 0.58 * (4.0 * loud).min(1.0))
                    }));
                }
            }
        }
        // 引き合うときは、片方が輪になる。同じ極どうしなら、どちらも丸
        to.dot(a, 9.5, 1.0);
        to.dot(b, 9.5, 1.0);
        let hole = 6.4 * smooth(-0.1, 0.4, self.alike.at);
        if hole > 0.2 {
            to.face(&(0..32).map(|i| {
                let (s, c) = (i as f32 / 32.0 * TAU).sin_cos();
                at(b.x + hole * c, b.y + hole * s)
            }).collect::<Vec<_>>(), 0.0);
        }
    }
}

impl Piece for Magnets {
    fn size(&self) -> (f32, f32) {
        (self.wide, HIGH)
    }
    fn hear(&mut self, sound: &Sound) {
        for (&l, &r) in sound.left.iter().zip(sound.right) {
            self.sums = [self.sums[0] + l * r, self.sums[1] + l * l, self.sums[2] + r * r];
            self.peak = [self.peak[0].max(l.abs()), self.peak[1].max(r.abs())];
        }
        if !sound.left.is_empty() {
            self.since = 0.0;
        }
    }
    fn step(&mut self, seconds: f32) -> bool {
        self.since += seconds;
        self.sums = self.sums.map(|sum| sum * (-seconds / 0.3).exp());
        let [both, l, r] = self.sums;
        let sounds = l.max(r) > 0.01;
        // 片方だけの音は、どちらにもそろっていない
        let alike = if sounds { (both / (l * r).sqrt().max(1.0e-9)).clamp(-1.0, 1.0) } else { 1.0 };
        let mut moving = self.alike.go(alike, 0.12, 0.002, seconds);
        self.rest = (self.rest + seconds).min(1.5);
        while self.rest >= 1.0 / 60.0 {
            self.rest -= 1.0 / 60.0;
            self.place = (self.place + 1) % PAST;
            for side in 0..2 {
                let now = if self.since < 0.25 { span(20.0 * self.peak[side].max(1.0e-6).log10(), -54.0, 0.0) } else { 0.0 };
                self.level[side] = if now > self.level[side] { mix(self.level[side], now, 0.7) } else { (self.level[side] - 0.022).max(now) };
                self.past[side][self.place] = self.level[side];
            }
            self.peak = [0.0; 2];
        }
        for (pole, goal) in self.poles.iter_mut().zip(self.goals) {
            moving |= pole[0].go(goal.x, 0.04, 0.02, seconds);
            moving |= pole[1].go(goal.y, 0.04, 0.02, seconds);
        }
        moving || self.past.iter().flatten().any(|&level| level > 0.0)
    }
    fn draw(&self, to: &mut Sheet) {
        to.plate(plot(self.wide, HIGH), INK, |to| to.placed(at(0.0, 0.0), 1.0, at(0.0, 0.0), |to| self.paint(to)));
    }
    fn grabs(&self, _: Point) -> bool {
        true
    }
    fn touch(&mut self, touch: &Touch) {
        match touch.phase {
            Phase::Down if touch.taps == 2 => self.reset(),
            Phase::Down => {
                let [a, b] = self.goals.map(|p| (p.x - touch.at.x).hypot(p.y - touch.at.y));
                let i = usize::from(b < a);
                self.held = Some((i, at(self.goals[i].x - touch.at.x, self.goals[i].y - touch.at.y)));
            }
            Phase::Move => {
                if let Some((i, off)) = self.held {
                    let to = at((touch.at.x + off.x).clamp(30.0, self.wide - 30.0), (touch.at.y + off.y).clamp(24.0, HIGH - 24.0));
                    let other = self.goals[1 - i];
                    // 2 つの極は、重ならない
                    if (to.x - other.x).hypot(to.y - other.y) > 44.0 {
                        self.goals[i] = to;
                    }
                }
            }
            Phase::Up | Phase::Leave => self.held = None,
            Phase::Wheel | Phase::Over => {}
        }
    }
    fn changed(&self) -> bool {
        (0..2).any(|i| self.goals[i] != Self::home(self.wide, i))
    }
    fn reset(&mut self) {
        self.goals = [Self::home(self.wide, 0), Self::home(self.wide, 1)];
        (self.held, self.sums) = (None, [0.0; 3]);
    }
    fn says(&self) -> String {
        format!("{:+.2}", self.alike.at)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::play;
    use crate::view::kit::nature::Dice;

    /// 音を聞かせて、そろい具合と、つながった線の数を返す
    fn hear(mut wave: impl FnMut(f32) -> [f32; 2]) -> (f32, usize) {
        let mut magnets = Magnets::new(LARGE);
        play(&mut magnets, 3.0, &mut wave);
        let joined = (0..LINES).filter(|&i| {
            let part = (i as f32 + 0.5) / LINES as f32;
            let line = Magnets::trace(part, magnets.bond(part), 400.0);
            // まんなかの線に、まっすぐ着いたものだけが、もう片方とつながる
            line[line.len() - 1].0 == 0.0 && magnets.bond(part) > 0.0
        }).count();
        (magnets.alike.at, joined)
    }

    #[test]
    fn the_same_sound_joins_every_line() {
        let tone = |time: f32| (TAU * (440.0 * time).fract()).sin() * 0.5;
        let (alike, joined) = hear(|time| [tone(time); 2]);
        assert!(alike > 0.99);
        assert_eq!(joined, LINES);
        let (alike, joined) = hear(|time| [tone(time), -tone(time)]);
        assert!(alike < -0.99);
        assert_eq!(joined, 0);
    }

    #[test]
    fn two_different_noises_join_half() {
        let mut dice = Dice(3);
        let (alike, joined) = hear(|_| [dice.within(-0.5, 0.5), dice.within(-0.5, 0.5)]);
        assert!(alike.abs() < 0.05, "{alike}");
        assert!((LINES / 2 - 1..=LINES / 2 + 1).contains(&joined), "{joined}");
    }

    #[test]
    fn it_rests_without_sound() {
        let mut magnets = Magnets::new(LARGE);
        play(&mut magnets, 1.0, |time| [(TAU * 440.0 * time).sin() * 0.5, 0.0]);
        play(&mut magnets, 6.0, |_| [0.0; 2]);
        assert!(!magnets.step(0.02));
        assert_eq!(magnets.says(), "+1.00");
    }
}
