//! ブラックホール。光る円盤が黒い穴を回り、裏側の光まで上へ曲がって見える。穴の大きさが、3 秒の聞こえる大きさ

use crate::dsp::{Filter, Loudness, Part};
use crate::effect::Setup;
use crate::view::gauge::Gauge;
use crate::view::kit::form::smooth;
use crate::view::kit::show::{HIGH, gauge, plot};
use crate::view::kit::{Entry, LARGE};
use crate::view::line::{Point, at};
use crate::view::motion::{Spring, mix, span};
use crate::view::piece::{Key, Phase, Piece, Sound, Touch};
use crate::view::plate::Plate;
use crate::view::sheet::{INK, Sheet};
use std::f32::consts::{PI, TAU};

pub const GAUGE: Gauge = gauge("black-hole", |scale| Box::new(Hole::new(scale.wide)));
pub const ENTRY: Entry = Entry {
    name: ["Black hole", "ブラックホール"],
    say: ["The hole grows with the last 3 seconds of loudness. The bass lights the disc. Drag to see it from above", "3 秒の聞こえる大きさで、穴が育つ。低い音で円盤が明るくなる。引くと、上から見られる"],
    make: || Box::new(Hole::new(LARGE)),
};

// ---- 光の道

/// 光が落ちずに回れる、ぎりぎりの遠さ。穴の影の半径になる。長さは、穴の重さを 1 とする
const EDGE: f32 = 5.196_152;
const TURNS: usize = 96; // 1 周を分ける数
const DEPTHS: usize = 24; // 1/r を分ける数
const DEEP: (f32, f32) = (0.012, 0.18); // 1/r の範囲。円盤は、この中にある

/// 円盤の上の点が、紙の上で穴からどれだけ離れて見えるか。見る人から測った角度と 1/r で引く。
/// 光の道の式 u″ = 3u² − u（u = 1/r）を解いたもの。見る向きや穴の大きさが変わっても、同じ表が使える
struct Bent(Vec<[f32; DEPTHS]>);

impl Bent {
    fn new() -> Self {
        // 紙の上の遠さ。影のふちの近くほど細かく
        let near = |i: usize, n: usize, most: f32| 1.0e-4 * (most / 1.0e-4_f32).powf(i as f32 / (n - 1) as f32);
        let inside = (0..32).map(|i| 0.02 + 0.15 * i as f32).chain((0..30).rev().map(|i| EDGE - near(i, 30, 0.45)));
        let aims: Vec<f32> = inside.chain((0..90).map(|i| EDGE + near(i, 90, 95.0))).collect();
        let paths: Vec<Vec<f32>> = aims.iter().map(|&aim| {
            let (mut u, mut v) = (0.0_f32, 1.0 / aim);
            let bend = |u: f32| 3.0 * u * u - u;
            let h = TAU / TURNS as f32 / 2.0;
            let mut path = vec![0.0];
            for _ in 0..TURNS {
                for _ in 0..2 {
                    let (a, b) = (v, bend(u));
                    let (c, d) = (v + 0.5 * h * b, bend(u + 0.5 * h * a));
                    let (e, f) = (v + 0.5 * h * d, bend(u + 0.5 * h * c));
                    let (g, i) = (v + h * f, bend(u + h * e));
                    // 落ちた光と、もう戻らない光は、そこで止める
                    if (-0.5..1.0).contains(&u) {
                        (u, v) = (u + h / 6.0 * (a + 2.0 * c + 2.0 * e + g), v + h / 6.0 * (b + 2.0 * d + 2.0 * f + i));
                    }
                }
                path.push(u);
            }
            path
        }).collect();
        Bent((0..=TURNS).map(|turn| std::array::from_fn(|k| {
            let u = mix(DEEP.0, DEEP.1, k as f32 / (DEPTHS - 1) as f32);
            // 遠くを狙うほど、u は小さい。間を取って、ちょうど u になる狙いを探す
            let i = paths.iter().position(|path| path[turn] <= u).unwrap_or(paths.len() - 1).max(1);
            let (a, b) = (paths[i - 1][turn], paths[i][turn]);
            mix(aims[i - 1], aims[i], span(-u, -a, -b)) * u
        })).collect())
    }
    /// 半径 `r` の点が、角度 `turn`（0〜2π）にあるときの、紙の上の遠さ
    fn far(&self, r: f32, turn: f32) -> f32 {
        let (x, y) = (turn / TAU * TURNS as f32, span(1.0 / r, DEEP.0, DEEP.1) * (DEPTHS - 1) as f32);
        let (i, k) = ((x as usize).min(TURNS - 1), (y as usize).min(DEPTHS - 2));
        let (s, t) = (x - i as f32, y - k as f32);
        let row = |i: usize| mix(self.0[i][k], self.0[i][k + 1], t);
        mix(row(i), row(i + 1), s) * r
    }
}

// ---- 部品

const QUIET: f32 = -70.0; // これより小さければ、音がないものとして扱う
const FLAT: f32 = 0.15; // 円盤を見下ろす角度（ラジアン）。0 で真横
const RINGS: usize = 31;

struct Hole {
    wide: f32,
    bent: Bent,
    rate: f32,
    measure: Loudness,
    low: Filter,
    power: [f32; 2], // 120 Hz より下と、全体の強さ
    heard: f32,      // 3 秒の LUFS
    since: f32,      // 前に音が届いてからの秒数
    size: Spring,    // 0〜1。穴の大きさ
    glow: Spring,    // 0〜1。円盤の明るさ
    share: f32,      // 低い音の割合
    clock: f32,
    pace: f32,
    tilt: Spring,
    goal: f32,
    held: Option<Point>,
}

impl Hole {
    fn new(wide: f32) -> Self {
        Hole {
            wide, bent: Bent::new(), rate: 0.0, measure: Loudness::default(), low: Filter::default(), power: [0.0; 2], heard: QUIET, since: 9.0,
            size: Spring::new(0.0), glow: Spring::new(0.0), share: 0.0, clock: 0.0, pace: 0.0, tilt: Spring::new(FLAT), goal: FLAT, held: None,
        }
    }

    /// 円盤の輪 1 本。`behind` なら、穴の下を回って届いた、裏側の光
    fn ring(&self, to: &mut Plate, k: usize, behind: bool) {
        let part = k as f32 / (RINGS - 1) as f32;
        let unit = mix(3.6, 8.6, self.size.at); // 穴の重さが何画素か
        let (lift, flat) = self.tilt.at.sin_cos();
        // 円盤の端。横からは幅いっぱい、上からは高さいっぱい
        let (wide, high) = (self.wide * 0.455, 99.0 / lift.max(0.05));
        let r = mix(6.0, (wide.powi(-6) + high.powi(-6)).powf(-1.0 / 6.0) / unit, part);
        // 内側ほど明るく、速い。回る速さは r の 1.5 乗に反比例する
        let light = mix(0.16, 1.0, self.glow.at) * (6.0 / r).powf(0.55) * smooth(1.04, 0.8, part);
        let slow = r.powf(-0.5);
        let layers = self.layers(part, 26.0 * slow * slow * slow);
        let dim = light * (1.0 - (3.0 / r).min(0.5)).powi(2) * if behind { 1.7 } else { 3.4 };
        let (cuts, squeeze) = if behind { (52, lift.max(0.03)) } else { (84, lift.max(0.03).sqrt()) };
        to.run((0..=cuts).map(|j| {
            // 横から見ると左右の端で急に曲がるので、そこを細かく取る
            let (s, c) = (j as f32 / cuts as f32 * TAU).sin_cos();
            let long = (s * s + c * c * squeeze * squeeze).sqrt();
            let (sin, cos) = (s / long, c * squeeze / long);
            let turn = (-sin * flat).acos();
            let up = (cos * cos + sin * sin * lift * lift).sqrt().max(1.0e-4);
            let (far, side) = if behind { (self.bent.far(r, TAU - turn), -1.0) } else { (self.bent.far(r, turn), 1.0) };
            let p = at(side * far * cos / up * unit, -side * far * sin * lift / up * unit);
            // こちらへ向かってくる左側は明るく、離れていく右側は暗い
            let toward = (1.0 + cos * flat * slow).powi(-4);
            let thick = (dim * toward * grain(&layers, (cos, sin))).clamp(0.0, 3.4);
            (p, thick.max(0.32), (0.3 + 0.7 * thick).min(1.0))
        }));
    }

    /// 円盤のむら。内側ほど速く回るので、筋が巻いていく。巻きすぎる前に、12 秒ごとの 2 枚を入れ替える。
    /// 1 枚は、1 周に 2・5・11 回の波。それぞれの、いまのずれ（cos と sin）と強さを返す
    fn layers(&self, part: f32, speed: f32) -> [Wave; 6] {
        std::array::from_fn(|i| {
            let lap = 0.5 * (i / 3) as f32;
            let t = (self.clock / 12.0 + lap).fract();
            let (many, wind, size) = [(2.0, 5.0, 0.28), (5.0, -9.0, 0.19), (11.0, 23.0, 0.15)][i % 3];
            let (sin, cos) = (wind * part + 7.0 * lap - many * speed * t * 12.0).sin_cos();
            let size = size * (1.0 - (2.0 * t - 1.0).abs());
            (cos * size, sin * size)
        })
    }
}

type Wave = (f32, f32);

/// 輪の上の向き `(cos, sin)` での、むら。何倍角かは、掛け算で作る
fn grain(layers: &[Wave; 6], one: Wave) -> f32 {
    let by = |a: Wave, b: Wave| (a.0 * b.0 - a.1 * b.1, a.0 * b.1 + a.1 * b.0);
    let two = by(one, one);
    let five = by(by(two, two), one);
    let eleven = by(by(five, five), one);
    let wave = |of: Wave, i: usize| of.1 * (layers[i].0 + layers[i + 3].0) + of.0 * (layers[i].1 + layers[i + 3].1);
    1.0 + wave(two, 0) + wave(five, 1) + wave(eleven, 2)
}

impl Piece for Hole {
    fn size(&self) -> (f32, f32) {
        (self.wide, HIGH)
    }
    fn hear(&mut self, sound: &Sound) {
        if self.rate != sound.rate {
            self.rate = sound.rate;
            let setup = Setup::new(f64::from(sound.rate), 2, false);
            self.measure.prepare(&setup);
            self.low.prepare(&setup);
            self.low.low_pass(120.0, std::f32::consts::FRAC_1_SQRT_2);
        }
        for (&l, &r) in sound.left.iter().zip(sound.right) {
            self.measure.next([l, r]);
            for (c, x) in [l, r].into_iter().enumerate() {
                let low = self.low.next(c, x);
                self.power[0] += low * low;
                self.power[1] += x * x;
            }
        }
        if !sound.left.is_empty() {
            (self.since, self.heard) = (0.0, self.measure.short_term().max(QUIET));
        }
    }
    fn step(&mut self, seconds: f32) -> bool {
        self.since += seconds;
        if self.since > 0.25 {
            (self.heard, self.power) = (QUIET, [0.0; 2]);
        }
        self.power = self.power.map(|power| power * (-seconds / 0.3).exp());
        let sounds = self.power[1] > 0.03; // 0.3 秒ほどの平均が、-60 dBFS より上
        self.share = if sounds { (self.power[0] / self.power[1]).min(1.0) } else { 0.0 };
        let goal = f32::from(sounds);
        self.pace += (goal - self.pace) * (1.0 - (-seconds / 0.5).exp());
        if self.pace < 0.002 {
            self.pace = 0.0;
        }
        self.clock = (self.clock + seconds * self.pace).rem_euclid(720.0);
        let mut moving = self.size.go(span(self.heard, -48.0, -8.0), 0.25, 0.0005, seconds);
        moving |= self.glow.go(if sounds { 0.3 + 0.7 * self.share } else { 0.0 }, 0.12, 0.002, seconds);
        moving |= self.tilt.go(self.goal, 0.06, 0.0005, seconds);
        moving || self.pace > 0.0
    }
    fn draw(&self, to: &mut Sheet) {
        let area = plot(self.wide, HIGH);
        let mid = at(self.wide * 0.5, (area.y0 + area.y1) * 0.5 + 8.0); // 裏の光が上へふくらむ分だけ、下げる
        to.plate(area, INK, |to| to.placed(mid, 1.0, at(0.0, 0.0), |to| {
            let shadow = EDGE * mix(3.6, 8.6, self.size.at);
            if to.dark {
                to.run((0..=96).map(|j| {
                    let (s, c) = (j as f32 / 96.0 * TAU).sin_cos();
                    (at(c * shadow, s * shadow), 1.2, 1.0)
                }));
            }
            (0..RINGS).step_by(3).for_each(|k| self.ring(to, k, true));
            (0..RINGS).for_each(|k| self.ring(to, k, false));
            // 穴の中は、いつも黒い。白い地では、手前を通る輪のほうが白く抜ける
            if !to.dark {
                to.wash(|to, row, y, px| {
                    if y.abs() < shadow + px {
                        for (i, dense) in row.iter_mut().enumerate() {
                            let x = to.x(i);
                            let inside = ((shadow - (x * x + y * y).sqrt()) / px + 0.5).clamp(0.0, 1.0);
                            let old = f32::from(*dense);
                            *dense = (old + inside * (255.0 - 2.0 * old) + 0.5) as u8;
                        }
                    }
                });
            }
        }));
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
                if let Some(last) = self.held.replace(touch.at) {
                    let by = if touch.fine { 0.0005 } else { 0.004 };
                    self.goal = (self.goal + (touch.at.x - last.x - touch.at.y + last.y) * by).clamp(0.0, 0.5 * PI);
                } else {
                    self.held = None;
                }
            }
            Phase::Up | Phase::Leave => self.held = None,
            Phase::Wheel | Phase::Over => {}
        }
    }
    fn key(&mut self, key: Key, fine: bool) -> bool {
        let by = if fine { 0.01 } else { 0.08 };
        match key {
            Key::Left | Key::Down => self.goal = (self.goal - by).max(0.0),
            Key::Right | Key::Up => self.goal = (self.goal + by).min(0.5 * PI),
            Key::Home | Key::Delete | Key::Backspace => self.reset(),
            _ => return false,
        }
        true
    }
    fn changed(&self) -> bool {
        self.goal != FLAT
    }
    fn reset(&mut self) {
        (self.goal, self.heard, self.power, self.clock) = (FLAT, QUIET, [0.0; 2], 0.0);
        self.measure.reset();
    }
    fn says(&self) -> String {
        if self.heard > QUIET { format!("{:.1} LUFS, {:.0} % low", self.heard, self.share * 100.0) } else { "−∞ LUFS".into() }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::play;

    fn tone(hertz: f32, time: f32) -> f32 {
        (TAU * (hertz * time).fract()).sin()
    }

    /// 左右同じ 997 Hz・−23 dBFS は、−23.0 LUFS
    #[test]
    fn the_hole_is_as_large_as_it_is_loud() {
        let mut hole = Hole::new(LARGE);
        play(&mut hole, 4.0, |time| [tone(997.0, time) * 10.0_f32.powf(-23.0 / 20.0); 2]);
        assert!((hole.heard + 23.0).abs() < 0.1, "{}", hole.heard);
        assert!(hole.share < 0.01);
        let small = hole.size.at;
        play(&mut hole, 4.0, |time| [tone(997.0, time) * 0.5; 2]);
        assert!(hole.size.at > small + 0.2);
    }

    /// 60 Hz と 1 kHz を同じ強さで入れると、低い音は半分
    #[test]
    fn half_of_two_equal_tones_is_low() {
        let mut hole = Hole::new(LARGE);
        play(&mut hole, 3.0, |time| [(tone(60.0, time) + tone(1000.0, time)) * 0.2; 2]);
        assert!((hole.share - 0.5).abs() < 0.03, "{}", hole.share);
    }

    /// 遠くでは光はまっすぐ。近くでは、影のふちより内側には、裏の光は来ない
    #[test]
    fn light_bends_only_near_the_hole() {
        let bent = Bent::new();
        assert!((bent.far(80.0, PI / 2.0) / 80.0 - 1.0).abs() < 0.03);
        assert!(bent.far(7.0, PI * 0.95) > 7.0 * (PI * 0.95).sin() + 3.0);
        for turn in [1.1, 1.3, 1.6] {
            let far = bent.far(10.0, PI * turn);
            assert!(far > EDGE - 0.4 && far < 9.0, "{turn}：{far}");
        }
    }

    /// 音が止まると、止まって、初めの言葉に戻る
    #[test]
    fn it_rests_without_sound() {
        let mut hole = Hole::new(LARGE);
        play(&mut hole, 2.0, |time| [tone(80.0, time) * 0.5; 2]);
        assert!(hole.step(0.02));
        play(&mut hole, 9.0, |_| [0.0; 2]);
        assert!(!hole.step(0.02));
        assert_eq!(hole.says(), "−∞ LUFS");
    }
}
