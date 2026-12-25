//! 枯山水。まっすぐな砂の筋が、石のまわりだけ輪になってよける。石 1 つが 1 オクターブで、強い所ほど大きい

use crate::dsp::Fft;
use crate::effect::Setup;
use crate::view::gauge::Gauge;
use crate::view::kit::show::{HIGH, gauge, plot};
use crate::view::kit::{Entry, LARGE, hertz_text};
use crate::view::line::{Point, at};
use crate::view::motion::{Spring, span};
use crate::view::piece::{Phase, Piece, Sound, Touch};
use crate::view::plate::{Knot, Plate};
use crate::view::sheet::{INK, Sheet};
use std::f32::consts::TAU;

pub const GAUGE: Gauge = gauge("rock-garden", |scale| Box::new(Garden::new(scale.wide)));
pub const ENTRY: Entry = Entry {
    name: ["Rock garden", "枯山水"],
    say: ["Ten stones, one for each octave, low on the left. The sand parts around the loud ones. Drag a stone to move it", "石 1 つが 1 オクターブ。左が低い音。強いほど大きく、砂の筋がよける。石は動かせる"],
    make: || Box::new(Garden::new(LARGE)),
};

const MANY: usize = 10;
const SIZE: usize = 8192;
const LINES: usize = 33;

struct Garden {
    wide: f32,
    rate: f32,
    ring: Vec<(f32, f32)>,
    place: usize,
    fresh: bool,
    since: f32,
    fft: Fft,
    fade: Vec<f32>, // 始まりと終わりを 0 へならす形
    power: [f32; MANY], // オクターブごとの強さ。いっぱいの正弦波が 1
    size: [Spring; MANY],
    spots: [[Spring; 2]; MANY],
    goals: [Point; MANY],
    held: Option<(usize, Point)>, // つかんだ石と、指からのずれ
}

/// `i` 番目の石の、まんなかの周波数。31.25 Hz〜16 kHz
fn middle(i: usize) -> f32 {
    1000.0 * 2.0_f32.powi(i as i32 - 5)
}

impl Garden {
    fn new(wide: f32) -> Self {
        let goals: [Point; MANY] = std::array::from_fn(|i| Self::home(wide, i));
        Garden {
            wide, rate: 0.0, ring: vec![(0.0, 0.0); SIZE], place: 0, fresh: false, since: 9.0, fft: Fft::default(), fade: (0..SIZE).map(|i| 0.5 - 0.5 * (TAU * i as f32 / SIZE as f32).cos()).collect(), power: [0.0; MANY],
            size: [Spring::new(0.0); MANY], spots: goals.map(|p| [Spring::new(p.x), Spring::new(p.y)]), goals, held: None,
        }
    }
    /// 初めの並び。左から右へ高くなり、上下は、どの 3 つも一直線にならないようにずらす
    fn home(wide: f32, i: usize) -> Point {
        let y = [0.64, 0.33, 0.72, 0.45, 0.24, 0.62, 0.36, 0.74, 0.47, 0.28][i];
        at(16.0 + (wide - 32.0) * (i as f32 + 0.62) / (MANY as f32 + 0.24), 8.0 + (HIGH - 16.0) * y)
    }
    /// 1 オクターブごとの強さを測る
    fn listen(&mut self) -> [f32; MANY] {
        let past = self.ring[self.place..].iter().chain(&self.ring[..self.place]);
        let (mut re, mut im): (Vec<f32>, Vec<f32>) = past.zip(&self.fade).map(|(&(l, r), w)| (l * w, r * w)).unzip();
        self.fft.forward(&mut re, &mut im);
        // 左右を実部と虚部に入れてあるので、上下の対の 2 乗を足すと、左右の強さの合計になる
        let both = |k: usize| re[k] * re[k] + im[k] * im[k] + re[SIZE - k] * re[SIZE - k] + im[SIZE - k] * im[SIZE - k];
        let step = self.rate / SIZE as f32;
        std::array::from_fn(|i| {
            let (from, to) = (middle(i) / 2.0_f32.sqrt() / step, (middle(i) * 2.0_f32.sqrt() / step).min(SIZE as f32 * 0.5 - 1.0));
            let sum: f32 = (from.round().max(1.0) as usize..=to.round() as usize).map(|k| {
                // 端の 1 つは、帯にかかっている割合だけ数える
                let part = (k as f32 + 0.5).min(to) - (k as f32 - 0.5).max(from);
                both(k) * part.clamp(0.0, 1.0)
            }).sum();
            sum / (SIZE as f32 * SIZE as f32 * 0.375)
        })
    }
    /// 石の、見た目の半径
    fn stone(&self, i: usize) -> f32 {
        27.0 * self.size[i].at
    }
    /// 石 1 つが、離れた所の砂を押す分。石のすぐ脇で半径いっぱい、離れるほど小さい
    fn push(mid: Point, r: f32, p: Point) -> (f32, f32) {
        let (dx, dy) = (p.x - mid.x, p.y - mid.y);
        let far = (dx * dx + dy * dy).sqrt().max(1.0e-3);
        if far > 9.0 * r {
            return (0.0, 0.0);
        }
        let by = r * (-far / (1.9 * r)).exp() / far;
        (dx * by, dy * by)
    }
    /// 砂の筋が、石をよけてどこを通るか
    fn part(&self, stones: &[(Point, f32)], p: Point) -> Point {
        stones.iter().fold(p, |to, &(mid, r)| {
            let (dx, dy) = Self::push(mid, r, p);
            at(to.x + dx, to.y + dy)
        })
    }
    fn paint(&self, to: &mut Plate) {
        let area = plot(self.wide, HIGH);
        // 砂がよける半径は、石より 5 画素だけ広い。そこに、最初の輪が通る
        let stones: Vec<(Point, f32)> = (0..MANY).filter(|&i| self.stone(i) > 0.3).map(|i| {
            let r = self.stone(i);
            (at(self.spots[i][0].at, self.spots[i][1].at), r + 5.0 * span(r, 0.0, 6.0))
        }).collect();
        // ほかの石に押されて、輪がまんなかからずれる。その分だけ、先に戻しておく
        let mut mids: Vec<(Point, f32)> = stones.clone();
        for _ in 0..3 {
            mids = (0..stones.len()).map(|i| {
                let (p, r) = stones[i];
                let off = (0..stones.len()).filter(|&j| j != i).fold((0.0, 0.0), |off, j| {
                    let (dx, dy) = Self::push(mids[j].0, mids[j].1, mids[i].0);
                    (off.0 + dx, off.1 + dy)
                });
                (at(p.x - off.0, p.y - off.1), r)
            }).collect();
        }
        let stones = mids;
        let step = (area.y1 - area.y0) / LINES as f32;
        for n in 0..LINES {
            let y = area.y0 + (n as f32 + 0.5) * step;
            let knot = |p: Point| -> Knot { (p, 1.2, 1.0) };
            let mut line = Vec::with_capacity(256);
            let cuts = ((area.x1 - area.x0) / 6.5) as usize;
            let mut last = (area.x0, self.part(&stones, at(area.x0, y)));
            line.push(knot(last.1));
            for j in 1..=cuts {
                let x = area.x0 + (area.x1 - area.x0) * j as f32 / cuts as f32;
                let next = (x, self.part(&stones, at(x, y)));
                self.join(&stones, y, last, next, 6, &mut |p| line.push(knot(p)));
                last = next;
            }
            to.run(line);
        }
        for i in 0..MANY {
            let r = self.stone(i);
            if r > 0.3 {
                let (mid, turn) = (at(self.spots[i][0].at, self.spots[i][1].at), i as f32 * 2.4);
                // 片方が少し細い、丸い小石
                let (sin, cos) = turn.sin_cos();
                to.run((-2..=2).map(|k| {
                    let t = k as f32 * 0.5;
                    let far = r * t * (0.34 + 0.05 * (turn * 3.0).sin());
                    (at(mid.x + cos * far, mid.y + sin * far * 0.6), 2.0 * r * (0.83 + 0.07 * t - 0.17 * t * t), 1.0)
                }));
            }
        }
    }
    /// 石のすぐ脇では、筋が急に曲がる。離れすぎた 2 点の間を、半分ずつ細かくする
    fn join(&self, stones: &[(Point, f32)], y: f32, a: (f32, Point), b: (f32, Point), deep: usize, put: &mut impl FnMut(Point)) {
        let (dx, dy) = (b.1.x - a.1.x, b.1.y - a.1.y);
        if deep > 0 && dx * dx + dy * dy > 72.0 {
            let x = (a.0 + b.0) * 0.5;
            let mid = (x, self.part(stones, at(x, y)));
            self.join(stones, y, a, mid, deep - 1, put);
            self.join(stones, y, mid, b, deep - 1, put);
        } else {
            put(b.1);
        }
    }
}

impl Piece for Garden {
    fn size(&self) -> (f32, f32) {
        (self.wide, HIGH)
    }
    fn hear(&mut self, sound: &Sound) {
        if self.rate != sound.rate {
            self.rate = sound.rate;
            self.fft.prepare(&Setup::new(f64::from(sound.rate), 2, false), SIZE);
        }
        for (&l, &r) in sound.left.iter().zip(sound.right) {
            self.ring[self.place] = (l, r);
            self.place = (self.place + 1) % SIZE;
        }
        if !sound.left.is_empty() {
            (self.fresh, self.since) = (true, 0.0);
        }
    }
    fn step(&mut self, seconds: f32) -> bool {
        self.since += seconds;
        let now = if std::mem::take(&mut self.fresh) {
            Some(self.listen())
        } else {
            (self.since > 0.25).then_some([0.0; MANY])
        };
        let mut moving = false;
        for i in 0..MANY {
            if let Some(now) = now {
                self.power[i] += (now[i] - self.power[i]) * (1.0 - (-seconds / 0.35).exp());
            }
            let goal = span(10.0 * self.power[i].max(1.0e-12).log10(), -57.0, -11.0);
            moving |= self.size[i].go(goal, 0.09, 0.0005, seconds);
            moving |= self.spots[i][0].go(self.goals[i].x, 0.045, 0.02, seconds);
            moving |= self.spots[i][1].go(self.goals[i].y, 0.045, 0.02, seconds);
        }
        moving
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
                let far = |i: usize| (self.goals[i].x - touch.at.x).hypot(self.goals[i].y - touch.at.y) - self.stone(i);
                let near = (0..MANY).min_by(|&a, &b| far(a).total_cmp(&far(b)));
                self.held = near.filter(|&i| far(i) < 16.0).map(|i| (i, at(self.goals[i].x - touch.at.x, self.goals[i].y - touch.at.y)));
            }
            Phase::Move => {
                if let Some((i, off)) = self.held {
                    let area = plot(self.wide, HIGH);
                    let mut to = at(touch.at.x + off.x, touch.at.y + off.y);
                    // ほかの石には、輪 2 本分までしか近づかない
                    for j in (0..MANY).filter(|&j| j != i && self.stone(j) > 0.3) {
                        let (dx, dy) = (to.x - self.goals[j].x, to.y - self.goals[j].y);
                        let (far, least) = (dx.hypot(dy).max(0.1), self.stone(i) + self.stone(j) + 18.0);
                        if far < least {
                            to = at(self.goals[j].x + dx / far * least, self.goals[j].y + dy / far * least);
                        }
                    }
                    self.goals[i] = at(to.x.clamp(area.x0, area.x1), to.y.clamp(area.y0, area.y1));
                }
            }
            Phase::Up | Phase::Leave => self.held = None,
            Phase::Wheel | Phase::Over => {}
        }
    }
    fn changed(&self) -> bool {
        (0..MANY).any(|i| self.goals[i] != Self::home(self.wide, i))
    }
    fn reset(&mut self) {
        self.goals = std::array::from_fn(|i| Self::home(self.wide, i));
        (self.held, self.power) = (None, [0.0; MANY]);
        self.ring.fill((0.0, 0.0));
    }
    fn says(&self) -> String {
        let most = (0..MANY).max_by(|&a, &b| self.power[a].total_cmp(&self.power[b])).filter(|&i| self.power[i] > 1.0e-5);
        most.map_or(String::new(), |i| {
            let (number, unit) = hertz_text(middle(i));
            format!("Most around {number} {unit}, {:.0} dB", 10.0 * self.power[i].log10())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::play;
    use crate::view::kit::nature::Dice;

    /// 1 オクターブごとに同じ強さの雑音（ピンクの雑音）なら、10 個の石が同じ大きさ
    #[test]
    fn pink_noise_makes_ten_equal_stones() {
        let mut garden = Garden::new(LARGE);
        // たくさんの正弦波を、周波数の比で等しく並べる。1 オクターブに 12 本
        let mut dice = Dice(7);
        let tones: Vec<(f32, f32)> = (-12..120).map(|n| (middle(0) / 2.0_f32.sqrt() * 2.0_f32.powf((n as f32 + 0.5) / 12.0), dice.roll())).collect();
        let mut sums = [0.0; MANY];
        let mut time = 0.0;
        for frame in 0..270 {
            play(&mut garden, 1.0 / 60.0, |t| [tones.iter().map(|&(hertz, phase)| (TAU * (hertz * (time + t) + phase).fract()).sin() * 0.04).sum(); 2]);
            time += 1.0 / 60.0;
            if frame >= 30 {
                garden.listen().iter().zip(&mut sums).for_each(|(now, sum)| *sum += now / 240.0);
            }
        }
        let db = sums.map(|sum| 10.0 * sum.log10());
        let (low, high) = db.iter().fold((0.0_f32, -200.0_f32), |a, &v| (a.0.min(v), a.1.max(v)));
        assert!(high - low < 1.0, "{db:.1?}");
        // 1 本が 0.04 の正弦波 12 本分の強さ
        assert!((db[5] - 10.0 * (12.0_f32 * 0.04 * 0.04).log10()).abs() < 0.5, "{db:.1?}");
    }

    /// 125 Hz だけなら、石は 1 つ
    #[test]
    fn one_tone_makes_one_stone() {
        let mut garden = Garden::new(LARGE);
        play(&mut garden, 3.0, |time| [(TAU * (125.0 * time).fract()).sin() * 0.5; 2]);
        let seen: Vec<usize> = (0..MANY).filter(|&i| garden.stone(i) > 0.3).collect();
        assert_eq!(seen, [2], "{:?}", garden.power);
        assert_eq!(garden.says(), "Most around 125 Hz, -6 dB");
        play(&mut garden, 8.0, |_| [0.0; 2]);
        assert!(garden.size.iter().all(|size| size.at == 0.0));
        assert!(!garden.step(0.02));
    }

    /// 石をよけた筋は、石の中を通らない
    #[test]
    fn the_sand_goes_around_a_stone() {
        let garden = Garden::new(LARGE);
        let stones = [(at(100.0, 100.0), 20.0)];
        for n in 0..200 {
            let p = garden.part(&stones, at(80.0 + 0.2 * n as f32, 100.3));
            assert!((p.x - 100.0).hypot(p.y - 100.0) > 19.9);
        }
        let far = garden.part(&stones, at(300.0, 100.0));
        assert!((far.x - 300.0).abs() < 0.2);
    }
}
