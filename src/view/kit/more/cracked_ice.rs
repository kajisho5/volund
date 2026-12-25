//! 割れる氷。音が 0 dBFS で割れるたびに、ひびが 1 本走る。ひびは氷の粒の境目を通り、前のひびで止まる

use crate::view::gauge::Gauge;
use crate::view::kit::form::smooth;
use crate::view::kit::nature::Dice;
use crate::view::kit::show::{HIGH, gauge};
use crate::view::kit::{Entry, LARGE, digits};
use crate::view::line::{Area, Point, at};
use crate::view::motion::{Spring, mix, span};
use crate::view::piece::{Phase, Piece, Sound, Touch};
use crate::view::plate::Plate;
use crate::view::sheet::{ALARM, INK, SOFT, Sheet, Side, UNIT, VALUE, wide};
use std::f32::consts::TAU;

pub const GAUGE: Gauge = gauge("cracked-ice", |scale| Box::new(Ice::new(scale.wide)));
pub const ENTRY: Entry = Entry {
    name: ["Cracked ice", "割れる氷"],
    say: ["One crack for each time the sound clips. They stay until you press twice. Press for a crack that heals", "音が割れるたびに、ひびが 1 本。2 回押すまで残る。押すと、離すまでのひびが走る"],
    make: || Box::new(Ice::new(LARGE)),
};

const GRAIN: f32 = 12.5; // 氷の粒の、1 辺
const RUN: f32 = 0.2; // ひびが走り切る秒数
const MOST: usize = 48; // 覚えておくひびの数。数は、そのあとも数える
const FULL: f32 = 0.999_9; // これ以上が 3 標本続いたら、割れている

/// ひび 1 本。粒の境目を通る枝の集まり
struct Crack {
    /// 通る点、走り始める時刻（0〜1）、根もとと先の太さ
    arms: Vec<(Vec<usize>, f32, f32, f32)>,
    age: f32,
}

struct Ice {
    wide: f32,
    spots: Vec<Point>,           // 粒の角
    near: Vec<Vec<usize>>,       // 角ごとの、つながる角
    cracks: Vec<Crack>,
    broken: Vec<bool>, // ひびの通った角
    count: usize,
    held: Option<Crack>,
    heal: Spring, // 押して走らせたひびの濃さ
    streak: [usize; 2],
    wait: f32, // 前に割れてからの秒数。0.02 秒の中で続く分は、1 回と数える
    peak: f32,
    level: Spring, // 0〜1。1 が 0 dBFS
    db: f32,
    since: f32,
}

impl Ice {
    fn new(wide: f32) -> Self {
        // 六角の升目の角を、でたらめに少しずつずらす。となりと 3 本ずつつながったまま、不ぞろいな粒になる
        let area = Self::area(wide);
        let (across, down) = (GRAIN * 3.0_f32.sqrt() * 0.5, GRAIN * 1.5);
        let columns = ((area.x1 - area.x0) / across) as usize + 4;
        let rows = ((area.y1 - area.y0) / down) as usize + 3;
        let mut dice = Dice(0x1ce_cafe);
        let mut spots = Vec::new();
        let mut near = vec![Vec::new(); columns * rows];
        for j in 0..rows {
            for i in 0..columns {
                let low = (i + j) % 2 == 0;
                let p = at(area.x0 + (i as f32 - 1.5) * across, area.y0 + (j as f32 - 0.6) * down + if low { GRAIN * 0.5 } else { 0.0 });
                spots.push(at(p.x + GRAIN * dice.within(-0.36, 0.36), p.y + GRAIN * dice.within(-0.36, 0.36)));
                let k = j * columns + i;
                if i + 1 < columns {
                    near[k].push(k + 1);
                    near[k + 1].push(k);
                }
                if low && j + 1 < rows {
                    near[k].push(k + columns);
                    near[k + columns].push(k);
                }
            }
        }
        let broken = vec![false; spots.len()];
        Ice {
            wide, spots, near, cracks: Vec::new(), broken, count: 0, held: None, heal: Spring::new(0.0), streak: [0; 2], wait: 1.0, peak: 0.0, level: Spring::new(0.0),
            db: -120.0, since: 9.0,
        }
    }
    fn area(wide: f32) -> Area {
        Area { x0: 16.0, y0: 42.0, x1: wide - 16.0, y1: HIGH - 8.0 }
    }
    fn inside(&self, k: usize) -> bool {
        Self::area(self.wide).grown(2.0).has(self.spots[k])
    }
    /// 前のひびか、氷の端に当たるまで、まっすぐに近い境目を選んで進む
    fn walk(&self, dice: &mut Dice, from: usize, turn: f32, most: usize, own: &mut Vec<usize>) -> Vec<usize> {
        let mut path = vec![from];
        let (mut here, mut turn) = (from, turn);
        while path.len() < most {
            let p = self.spots[here];
            let next = self.near[here].iter().copied().filter(|k| !own.contains(k)).map(|k| {
                let q = self.spots[k];
                let off = ((q.y - p.y).atan2(q.x - p.x) - turn + 0.5 * TAU).rem_euclid(TAU) - 0.5 * TAU;
                (k, off.abs() + dice.within(0.0, 0.5))
            }).min_by(|a, b| a.1.total_cmp(&b.1));
            let Some((k, off)) = next else { break };
            if off > 1.9 {
                break;
            }
            path.push(k);
            own.push(k);
            if self.broken[k] || !self.inside(k) {
                break;
            }
            turn += dice.within(-0.16, 0.16);
            here = k;
        }
        path
    }
    /// `spot` からひびを 1 本走らせる。両側へ伸び、ところどころで枝分かれする
    fn crack(&self, spot: Point, seed: u32) -> Crack {
        let mut dice = Dice(seed.wrapping_mul(0x9e37_79b9) | 1);
        (0..4).for_each(|_| {
            dice.roll();
        });
        let far = |k: usize| (self.spots[k].x - spot.x).hypot(self.spots[k].y - spot.y);
        let free = (0..self.spots.len()).filter(|&k| self.inside(k) && !self.broken[k]);
        let Some(from) = free.min_by(|&a, &b| far(a).total_cmp(&far(b))) else {
            return Crack { arms: Vec::new(), age: 0.0 };
        };
        let turn = dice.roll() * TAU;
        let mut own = vec![from];
        let mut arms = Vec::new();
        for side in 0..2 {
            let turn = turn + 0.5 * TAU * side as f32 + dice.within(-0.5, 0.5);
            let path = self.walk(&mut dice, from, turn, 60, &mut own);
            arms.push((path, 0.0, 4.4, 1.6));
        }
        for i in 0..2 {
            let main = arms[i].0.clone();
            let mut k = 3;
            while k + 2 < main.len() {
                let (a, b) = (self.spots[main[k - 1]], self.spots[main[k]]);
                let lean = if dice.roll() < 0.5 { 0.9 } else { -0.9 };
                let most = 4 + (dice.roll() * 9.0) as usize;
                let path = self.walk(&mut dice, main[k], (b.y - a.y).atan2(b.x - a.x) + lean, most, &mut own);
                if path.len() > 2 {
                    arms.push((path, k as f32 / main.len() as f32 * 0.7, 2.4, 0.8));
                }
                k += 4 + (dice.roll() * 6.0) as usize;
            }
        }
        Crack { arms, age: 0.0 }
    }
    fn clip(&mut self) {
        self.count += 1;
        if self.cracks.len() >= MOST {
            return;
        }
        // 走り始める所は、まだ割れていない所へ順に散らす
        let n = self.count as f32;
        let area = Self::area(self.wide);
        let spot = at(mix(area.x0, area.x1, (0.18 + n * 0.754_877_7).fract()), mix(area.y0, area.y1, (0.02 + n * 0.569_840_3).fract()));
        let crack = self.crack(spot, self.count as u32);
        for &k in crack.arms.iter().flat_map(|arm| &arm.0) {
            self.broken[k] = true;
        }
        self.cracks.push(crack);
    }
    fn paint(&self, to: &mut Plate, crack: &Crack, shade: f32) {
        let now = crack.age / RUN;
        for (path, start, root, tip) in &crack.arms {
            let gone = span(now, *start, 1.0);
            let far = gone * (path.len() - 1) as f32;
            if far <= 0.0 {
                continue;
            }
            let whole = far as usize;
            let thick = |k: f32| mix(*root, *tip, k / far.max(1.0));
            let ends = (whole + 1 < path.len()).then(|| {
                let (a, b, t) = (self.spots[path[whole]], self.spots[path[whole + 1]], far.fract());
                (at(mix(a.x, b.x, t), mix(a.y, b.y, t)), thick(far), shade)
            });
            to.run((0..=whole).map(|k| (self.spots[path[k]], thick(k as f32), shade)).chain(ends));
        }
    }
}

impl Piece for Ice {
    fn size(&self) -> (f32, f32) {
        (self.wide, HIGH)
    }
    fn hear(&mut self, sound: &Sound) {
        for (&l, &r) in sound.left.iter().zip(sound.right) {
            self.wait += 1.0 / sound.rate;
            for (c, x) in [l.abs(), r.abs()].into_iter().enumerate() {
                self.peak = self.peak.max(x);
                self.streak[c] = if x >= FULL { self.streak[c] + 1 } else { 0 };
                if self.streak[c] == 3 {
                    if self.wait > 0.02 {
                        self.clip();
                    }
                    self.wait = 0.0;
                }
            }
        }
        if !sound.left.is_empty() {
            self.since = 0.0;
        }
    }
    fn step(&mut self, seconds: f32) -> bool {
        self.since += seconds;
        let now = if self.since > 0.25 { 0.0 } else { std::mem::take(&mut self.peak) };
        self.db = (20.0 * now.max(1.0e-6).log10()).max(self.db - 24.0 * seconds);
        let goal = span(self.db, -48.0, 0.0);
        let mut moving = self.level.go(goal, if goal > self.level.at { 0.02 } else { 0.09 }, 0.001, seconds);
        moving |= self.heal.go(f32::from(self.held.is_some()), 0.05, 0.004, seconds);
        for crack in self.cracks.iter_mut().chain(&mut self.held) {
            moving |= crack.age < RUN;
            crack.age = (crack.age + seconds).min(RUN);
        }
        moving || self.db > -48.0
    }
    fn draw(&self, to: &mut Sheet) {
        let area = Self::area(self.wide);
        let count = self.count.to_string();
        let shade = if self.count > 0 { ALARM } else { INK };
        to.text(&count, at(16.0, 30.0), VALUE, shade, Side::Left);
        to.text(if self.count == 1 { "crack" } else { "cracks" }, at(22.0 + wide(&count, VALUE), 30.0), UNIT, SOFT, Side::Left);
        let peak = if self.db > -48.0 { format!("{} dB", digits(self.db.min(0.0))).replace('-', "−") } else { "−∞ dB".into() };
        to.text(&peak, at(self.wide - 16.0, 30.0), UNIT, SOFT, Side::Right);
        let whole = |to: &mut Sheet, shade, draw: &dyn Fn(&mut Plate)| to.plate(area, shade, |to| to.placed(at(0.0, 0.0), 1.0, at(0.0, 0.0), |to| draw(to)));
        whole(to, INK, &|to| {
            // 粒の境目。音が大きいほど、まんなかから外へ、力のかかった所が濃くなる。端まで届くと 0 dBFS
            let (mid, half) = (at(self.wide * 0.5, (area.y0 + area.y1) * 0.5), at((area.x1 - area.x0) * 0.5, (area.y1 - area.y0) * 0.5));
            let load = |p: Point| {
                let far = ((p.x - mid.x) / half.x).hypot((p.y - mid.y) / half.y * 0.72);
                smooth(self.level.at * 1.25 + 0.02, self.level.at * 1.25 - 0.22, far)
            };
            for (k, near) in self.near.iter().enumerate() {
                for &n in near.iter().filter(|&&n| n > k) {
                    let (p, q) = (self.spots[k], self.spots[n]);
                    let press = load(at((p.x + q.x) * 0.5, (p.y + q.y) * 0.5));
                    to.line(p, q, mix(0.7, 1.2, press), mix(0.3, 0.85, press));
                }
            }
            if let Some(crack) = &self.held {
                self.paint(to, crack, self.heal.at);
            }
        });
        if !self.cracks.is_empty() {
            whole(to, ALARM, &|to| self.cracks.iter().for_each(|crack| self.paint(to, crack, 1.0)));
        }
    }
    fn grabs(&self, _: Point) -> bool {
        true
    }
    fn touch(&mut self, touch: &Touch) {
        match touch.phase {
            Phase::Down if touch.taps == 2 => self.reset(),
            Phase::Down => {
                let seed = (touch.at.x * 7.0 + touch.at.y * 131.0).abs() as u32;
                self.held = Some(self.crack(touch.at, seed));
            }
            Phase::Up | Phase::Leave => self.held = None,
            _ => {}
        }
    }
    fn changed(&self) -> bool {
        self.count > 0
    }
    fn reset(&mut self) {
        (self.count, self.held, self.streak) = (0, None, [0; 2]);
        self.cracks.clear();
        self.broken.fill(false);
    }
    fn says(&self) -> String {
        if self.count == 1 { "1 crack".into() } else { format!("{} cracks", self.count) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::play;

    /// 0.3 秒ごとに 1 か所、5 か所だけ割った音
    fn five(time: f32) -> [f32; 2] {
        let hot = (1..=5).any(|k| (time - 0.3 * k as f32).abs() < 0.001);
        let x = (TAU * (300.0 * time).fract()).sin();
        [if hot { (x * 4.0).clamp(-1.0, 1.0) } else { x * 0.7 }, x * 0.5]
    }

    /// 割れた所の数だけ、ひびが増える。同じ音なら、同じひび
    #[test]
    fn five_clips_make_five_cracks() {
        let hear = || {
            let mut ice = Ice::new(LARGE);
            play(&mut ice, 2.0, five);
            ice
        };
        let (a, b) = (hear(), hear());
        assert_eq!((a.count, a.cracks.len()), (5, 5));
        assert_eq!(a.says(), "5 cracks");
        for (a, b) in a.cracks.iter().zip(&b.cracks) {
            assert!(!a.arms.is_empty() && a.age >= RUN - 1.0e-4);
            assert!(a.arms.iter().zip(&b.arms).all(|(a, b)| a.0 == b.0));
        }
    }

    /// −0.1 dBFS まで大きくても、割れていなければ、ひびは入らない
    #[test]
    fn a_loud_clean_sound_does_not_crack() {
        let mut ice = Ice::new(LARGE);
        play(&mut ice, 2.0, |time| [(TAU * (300.0 * time).fract()).sin() * 0.988_5; 2]);
        assert_eq!(ice.count, 0);
        assert!((ice.db + 0.1).abs() < 0.02, "{}", ice.db);
        play(&mut ice, 4.0, |_| [0.0; 2]);
        assert!(!ice.step(0.02));
    }

    /// ひびは、前のひびを越えない
    #[test]
    fn a_crack_stops_at_an_older_one() {
        let mut ice = Ice::new(LARGE);
        (0..12).for_each(|_| ice.clip());
        for (n, crack) in ice.cracks.iter().enumerate().skip(1) {
            let old: Vec<usize> = ice.cracks[..n].iter().flat_map(|crack| crack.arms.iter().flat_map(|arm| arm.0.clone())).collect();
            for (path, ..) in &crack.arms {
                assert!(path[..path.len() - 1].iter().all(|k| !old.contains(k)));
            }
        }
    }
}
