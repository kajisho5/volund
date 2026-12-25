//! 音を測る、平らなグラフ。どれも、押している間は止まる

use super::ear::BANDS;
use super::field::WAVE;
use super::form::{MID, Scene, dots, lines, smooth};
use crate::view::line::{Point, at};
use crate::view::motion::mix;
use crate::view::plate::{Knot, Plate};
use std::f32::consts::{PI, TAU};

/// 上下の端。どのグラフも、同じ高さに収める
const TOP: f32 = 36.0;
const FOOT: f32 = 294.0;

fn round(turn: f32, r: f32) -> Point {
    let (s, c) = turn.sin_cos();
    at(MID.x + s * r, MID.y - c * r)
}
/// 周波数の目盛り。100 Hz・1 kHz・10 kHz の所に、短い線
fn marks(to: &mut Plate, s: &Scene, y: f32) {
    for hz in [100.0_f32, 1000.0, 10000.0] {
        let x = s.along((hz / 20.0).ln() / 1000.0_f32.ln());
        to.line(at(x, y), at(x, y + 6.0), 1.0, 0.5);
    }
}

/// 31 本の棒。3 分の 1 オクターブごと。上の短い線は、少し前のいちばん高い所
pub fn bars(to: &mut Plate, s: &Scene) {
    let n = 31;
    let wide = 328.0 * s.broad / n as f32;
    for i in 0..n {
        let x = s.along((i as f32 + 0.5) / n as f32);
        let k = i as f32 / (n - 1) as f32 * 24.0 + 0.5;
        let y = |v: f32| mix(FOOT, TOP, v);
        let now = s.field.at(k, 0.0);
        let half = wide * 0.36;
        to.face(&[at(x - half, y(now) - 1.0), at(x + half, y(now) - 1.0), at(x + half, FOOT), at(x - half, FOOT)], 1.0);
        // 直前の 1.2 秒の、いちばん高い所
        let most = (0..24).map(|j| s.field.at(k, j as f32 * 0.05) - (j as f32 * 0.05 - 0.6).max(0.0) * 0.5).fold(0.0, f32::max);
        if most > 0.01 {
            to.face(&[at(x - half, y(most) - 6.0), at(x + half, y(most) - 6.0), at(x + half, y(most) - 3.6), at(x - half, y(most) - 3.6)], 1.0);
        }
    }
}

/// 上下に伸びる細い棒。まんなかの線から、同じだけ開く
pub fn mirror(to: &mut Plate, s: &Scene) {
    let n = (76.0 * s.broad) as usize;
    lines(to, n, 1, |l, t| {
        let x = (l + 0.5) / n as f32;
        let high = 1.2 + 124.0 * s.field.at(x * 25.0, 0.0).powf(1.25);
        (at(s.along(x), MID.y + high * (t * 2.0 - 1.0)), 2.3, 1.0)
    });
}

/// 止まって見える波形。上がりながら 0 を通る所で、そろえて描く
pub fn wave(to: &mut Plate, s: &Scene) {
    let wave = s.field.wave();
    to.line(at(s.along(0.0), MID.y), at(s.along(1.0), MID.y), 0.6, 0.45);
    // 左右を別の線で。重なれば 1 本に見える
    for side in 0..2 {
        to.run(wave.iter().enumerate().map(|(i, v)| {
            let v = if side == 0 { v.0 } else { v.1 };
            (at(s.along(i as f32 / (WAVE - 1) as f32), MID.y - v.clamp(-1.0, 1.0) * 128.0), 1.9, 1.0)
        }));
    }
}

/// 流れる波形。右の端がいま
pub fn roll(to: &mut Plate, s: &Scene) {
    let n = (118.0 * s.broad) as usize;
    let every = 4.6 / n as f32;
    lines(to, n, 1, |l, t| {
        let ago = s.field.age(l, every);
        let (low, high) = s.field.peaks(ago);
        let x = 1.0 - ago / 4.6;
        let half = ((high - low) * 0.5).max(0.006) * 128.0;
        (at(s.along(x), MID.y - (high + low) * 64.0 + half * (t * 2.0 - 1.0)), 1.75, if x < 0.0 { 0.0 } else { 1.0 })
    });
}

/// 音の写真を、丸の大きさで。横が時間、縦が高さ
pub fn rain(to: &mut Plate, s: &Scene) {
    let (rows, columns) = (30, (42.0 * s.broad) as usize);
    let every = 4.4 / columns as f32;
    for i in 0..columns {
        let ago = s.field.age(i as f32, every);
        let x = 1.0 - ago / 4.4;
        for j in 0..rows {
            let k = j as f32 / (rows - 1) as f32;
            let r = 4.3 * s.field.at(k * 25.0, ago).powf(1.9) * smooth(-0.02, 0.05, x);
            if r > 0.2 {
                to.dot(at(s.along(x), mix(FOOT, TOP, k)), r, 1.0);
            }
        }
    }
}

/// 低い音・中・高い音の 3 本の川。太さが大きさ
pub fn rivers(to: &mut Plate, s: &Scene) {
    lines(to, 3, 90, |l, t| {
        let ago = (1.0 - t) * 4.4;
        let v = if l < 0.5 { s.high(ago) } else if l < 1.5 { s.middle(ago) } else { s.low(ago) };
        let thick = 0.8 + 66.0 * ((v - 0.1) / 0.9).max(0.0).powf(2.6);
        (at(s.along(t), 78.0 + 87.0 * l), thick, 1.0)
    });
}

/// 上がまんなかの音、下が広がりの音
pub fn sides(to: &mut Plate, s: &Scene) {
    let n = 190;
    to.line(at(s.along(0.0), MID.y), at(s.along(1.0), MID.y), 0.8, 1.0);
    lines(to, n, 1, |l, t| {
        let x = (l + 0.5) / n as f32;
        let (mid, side) = s.field.halves(x * (BANDS - 1) as f32);
        // 線の束が、上と下で別の長さに伸びる
        let y = if t < 0.5 { MID.y - 126.0 * mid } else { MID.y + 126.0 * side };
        (at(s.along(x), y), 1.0, 1.0)
    });
    marks(to, s, FOOT);
}

/// 高さごとの、左右のそろい具合。上がそろっている、下が打ち消し合う
pub fn phase(to: &mut Plate, s: &Scene) {
    for y in [TOP + 14.0, MID.y, FOOT - 14.0] {
        to.line(at(s.along(0.0), y), at(s.along(1.0), y), 0.6, 0.5);
    }
    let y = |v: f32| MID.y - v * (MID.y - TOP - 14.0);
    to.run((3..BANDS - 3).map(|i| {
        let loud = s.field.bands[i];
        (at(s.along(i as f32 / (BANDS - 1) as f32), y(s.field.alike[i])), 0.6 + 13.0 * loud.powf(1.5), 1.0)
    }));
    marks(to, s, FOOT);
}

/// 高さごとに、どの大きさにどれだけの時間いたか。長くいた所ほど太い
pub fn habits(to: &mut Plate, s: &Scene) {
    let n = 25;
    for i in 0..n {
        let k = i as f32 + 0.5;
        let mut seen = [0.0_f32; 40];
        for j in 0..72 {
            let v = s.field.at(k, j as f32 * 0.066);
            if v > 0.01 {
                let at = v * 38.0;
                let (a, t) = (at as usize, at.fract());
                seen[a] += 1.0 - t;
                seen[a + 1] += t;
            }
        }
        // 上から足していくと、「それより上にいた時間」になる
        let x = s.along((i as f32 + 0.5) / n as f32);
        let mut above = 0.0;
        let mut row: Vec<Knot> = seen.iter().enumerate().rev().map(|(j, v)| {
            above += v;
            (at(x, mix(FOOT, TOP, j as f32 / 39.0)), 12.0 * s.broad * above / 72.0, 1.0)
        }).collect();
        row.push((at(x, FOOT), 12.0 * s.broad * above / 72.0, 1.0));
        to.run(row);
        to.line(at(x, TOP), at(x, FOOT), 0.5, 0.35);
    }
}

/// 鳴った音の名前が流れる譜面。縦の線がいま
pub fn score(to: &mut Plate, s: &Scene) {
    lines(to, 48, 130, |l, t| {
        let ago = (1.0 - t) * 4.6;
        let loud = s.field.note(l as usize, ago);
        (at(s.along(t), FOOT - 2.0 - l * 5.35), 4.4 * smooth(0.12, 0.7, loud), 1.0)
    });
    // オクターブの区切り
    for octave in 0..=4 {
        let y = FOOT + 0.7 - octave as f32 * 64.2;
        to.line(at(s.along(0.0), y), at(s.along(1.0), y), 0.5, 0.4);
    }
}

/// 40 本の弦。鳴った高さの弦が震える
pub fn strings(to: &mut Plate, s: &Scene) {
    lines(to, 48, 56, |l, t| {
        let loud = s.field.note(l as usize, 0.0);
        let shape = (PI * t * (1.0 + l % 3.0)).sin() * (s.clock * TAU * (7.0 + l % 5.0) + l).sin();
        (at(s.along((l + 0.5) / 48.0) + 13.0 * loud * shape, mix(TOP, FOOT, t)), 0.45 + 1.9 * loud, 1.0)
    });
}

/// 空気の粒。波形の圧力で、横に寄ったり離れたりする
pub fn air(to: &mut Plate, s: &Scene) {
    let wave = s.field.wave();
    let columns = (46.0 * s.broad) as usize;
    let hash = |n: f32| ((n * 127.1 + 311.7).sin() * 43758.547).rem_euclid(1.0);
    dots(to, columns * 21, |i| {
        let (a, b) = (i % columns as f32, (i / columns as f32).floor());
        let x = (a + 0.5 + (hash(i) - 0.5) * 0.7) / columns as f32;
        let y = (b + 0.5 + (hash(i + 77.0) - 0.5) * 0.8) / 21.0;
        let v = wave[(x * (WAVE - 1) as f32).clamp(0.0, (WAVE - 1) as f32) as usize];
        (at(s.along(x + 0.06 / s.broad * (v.0 + v.1)), mix(TOP, FOOT, y)), 1.7, 1.0)
    });
}

/// 風見の野原。左から右へ、低い音から高い音
pub fn flow(to: &mut Plate, s: &Scene) {
    let columns = (26.0 * s.broad) as usize;
    let w = s.round(12.0);
    lines(to, columns * 20, 1, |l, t| {
        let (a, b) = (l % columns as f32, (l / columns as f32).floor());
        let u = (a + 0.5) / columns as f32;
        let p = at(s.along(u), mix(TOP, FOOT, (b + 0.5) / 20.0));
        let (x, y) = (p.x * 0.0105, p.y * 0.0105);
        let turn = ((x * 1.3 + w).sin() + (y * 1.5 - w).sin() + 0.7 * ((x + y) * 1.1).sin()) * 1.35;
        let loud = s.field.at(u * 25.0, b * 0.018);
        let long = (t - 0.5) * (4.0 + 15.0 * loud);
        (at(p.x + turn.cos() * long, p.y + turn.sin() * long), 0.5 + 2.2 * loud * loud, 1.0)
    });
}

/// 17 個の振り子。長さが少しずつ違うので、そろったり崩れたりする
pub fn swing(to: &mut Plate, s: &Scene) {
    let n = 17;
    for i in 0..n {
        let l = i as f32;
        let u = (l + 0.5) / n as f32;
        let turn = 0.62 * (s.round(12.0) * (9.0 + l)).sin();
        let long = 128.0 + l * 4.6;
        let foot = at(s.along(u), 44.0);
        let tip = at(foot.x + turn.sin() * long * 0.42, foot.y + turn.cos() * long);
        to.line(foot, tip, 0.7, 1.0);
        to.dot(tip, 4.0 + 8.0 * s.field.at(u * 25.0, 0.0), 1.0);
    }
}

/// 輪から外へ伸びる光の筋。下が低い音、上が高い音で、左右は同じ
pub fn corona(to: &mut Plate, s: &Scene) {
    lines(to, 120, 1, |l, t| {
        let k = (l / 60.0 - 1.0).abs();
        let high = s.field.at((1.0 - k) * 25.0, 0.0).powf(1.6);
        (round(TAU * l / 120.0, mix(58.0, 60.0 + 76.0 * high, t)), mix(1.2, 2.1, t), 1.0)
    });
    let r = 42.0 + 8.0 * s.low(0.0);
    lines(to, 1, 100, |_, t| (round(TAU * t, r), 0.8 + 5.0 * s.low(0.0), 1.0));
}

/// ひまわりの種の並び。まんなかから外へ、低い音から高い音
pub fn bloom(to: &mut Plate, s: &Scene) {
    dots(to, 440, |i| {
        let r = 6.2 * (i + 0.6).sqrt();
        let far = r / 131.0;
        let p = round(i * 2.399_963, r);
        (p, 0.7 + 5.2 * s.field.at(far * 25.0, far * 0.45).powf(1.3), 1.0)
    });
}

/// 重なる 2 つの輪の列。低い音でずれて、縞が走る
pub fn moire(to: &mut Plate, s: &Scene) {
    let off = 3.0 + 22.0 * s.field.part(super::field::Part::Low, 0.0).powi(2);
    lines(to, 46, 80, |l, t| {
        let way = l % 2.0 * 2.0 - 1.0;
        let r = ((l * 0.5).floor() + 1.0) * 5.4;
        let p = round(TAU * t, r);
        (at(p.x + way * off, p.y), 1.25, 1.0)
    });
}

/// 和音の形。5 度の順に並べた 12 の音を、強さで結ぶ
pub fn chord(to: &mut Plate, s: &Scene) {
    let loud = |n: usize| (0..4).map(|octave| s.field.note(n % 12 + 12 * octave, 0.0)).fold(0.0, f32::max);
    let place = |i: usize| round(TAU * i as f32 / 12.0, 34.0 + 96.0 * loud(i * 7).powf(0.6));
    for i in 0..12 {
        let v = loud(i * 7);
        to.run([(round(TAU * i as f32 / 12.0, 32.0), 1.0, 1.0), (place(i), 1.0 + 9.0 * v, 1.0)]);
    }
    to.run((0..=12).map(|i| (place(i % 12), 1.2, 1.0)));
    lines(to, 1, 90, |_, t| (round(TAU * t, 138.0), 0.6, 0.55));
}

/// 8 × 8 の明かり。左が低い音、上がいまの音
pub fn matrix(to: &mut Plate, s: &Scene) {
    dots(to, 64, |i| {
        let (x, y) = (i % 8.0, (i / 8.0).floor());
        let p = at(MID.x + (x - 3.5) * 33.0, MID.y + (y - 3.5) * 33.0);
        (p, 1.6 + 13.5 * s.field.at(1.0 + x * 3.3, y * 0.07).powf(1.6), 1.0)
    });
}

/// 遊星歯車の線。低い音で開く
pub fn drift(to: &mut Plate, s: &Scene) {
    let (w, open) = (s.round(24.0), 0.3 + 0.16 * s.low(0.0));
    lines(to, 1, 1000, |_, t| {
        let f = t * TAU * 8.0;
        let q = f * 5.0 / 8.0 * 3.0 + w;
        let p = at(MID.x + ((f + w).cos() * (1.0 - open) + q.cos() * open) * 136.0, MID.y + ((f + w).sin() * (1.0 - open) - q.sin() * open) * 134.0);
        (p, 0.75 + 2.2 * s.field.at(t * 25.0, 0.0), 1.0)
    });
}

/// 満ち欠けする月。明るい所の線の太さが、音の高さごとの大きさ
pub fn moon(to: &mut Plate, s: &Scene) {
    let (sun, cos) = s.round(8.0).sin_cos();
    let way = (sun, 0.45, 0.62 + 0.25 * cos);
    let long = (way.0 * way.0 + way.1 * way.1 + way.2 * way.2).sqrt();
    let r = 132.0;
    for i in 0..36 {
        let y = (i as f32 + 0.5) / 18.0 - 1.0;
        let half = (1.0 - y * y).sqrt();
        let loud = s.field.at((0.5 - 0.5 * y) * 25.0, 0.0);
        to.run((0..=72).map(|j| {
            let x = (j as f32 / 36.0 - 1.0) * half;
            let z = (1.0 - x * x - y * y).max(0.0).sqrt();
            let light = ((x * way.0 - y * way.1 + z * way.2) / long).clamp(0.0, 1.0);
            let ink = if s.dark { light } else { 1.0 - light };
            // 線は、玉の丸みに沿って下にふくらむ
            (at(MID.x + x * r, MID.y + y * r + z * 7.0), 0.3 + 6.6 * ink.powf(1.3) * (0.6 + 0.4 * loud), 1.0)
        }));
    }
}

/// 2 つの音が重なる水槽。山どうしは強め合い、山と谷は消し合う
pub fn beats(to: &mut Plate, s: &Scene) {
    let (a, b) = (at(MID.x - 62.0, FOOT + 4.0), at(MID.x + 62.0, FOOT + 4.0));
    let w = s.round(1.0);
    let columns = (42.0 * s.broad) as usize;
    dots(to, columns * 33, |i| {
        let (x, y) = (i % columns as f32, (i / columns as f32).floor());
        let p = at(s.along((x + 0.5) / columns as f32), TOP + 4.0 + y * 7.8);
        let one = |c: Point, loud: &dyn Fn(f32) -> f32| {
            let far = (p.x - c.x).hypot(p.y - c.y);
            (far * 0.26 - w).sin() / (1.0 + far * 0.012).sqrt() * loud(far * 0.0026)
        };
        let sum = one(a, &|ago| s.low(ago)) + one(b, &|ago| s.middle(ago));
        (p, 0.5 + 4.2 * (0.42 * sum + 0.18).max(0.0).powf(0.9), 1.0)
    });
}

/// 高さごとの大きさの、細い地図。同じ大きさの所を線で結ぶ
pub fn contours(to: &mut Plate, s: &Scene) {
    // 横が高さ、縦が時間の地形。となりの点との間で、線が通る所を結ぶ
    let (nx, ny) = (72, 40);
    let place = |x: f32, y: f32| at(s.along(x / (nx - 1) as f32), mix(FOOT, TOP, y / (ny - 1) as f32));
    let grid: Vec<f32> = (0..nx * ny).map(|k| {
        let (x, y) = ((k % nx) as f32 / (nx - 1) as f32, (k / nx) as f32 / (ny - 1) as f32);
        // まわりもなだらかに混ぜて、線をなめらかにする
        let ago = y * 2.4;
        let mean = |d: f32| s.field.at(x * 25.0, (ago + d).max(0.0));
        (mean(-0.08) + 2.0 * mean(0.0) + mean(0.08)) * 0.25
    }).collect();
    for level in 1..10 {
        let at_ = level as f32 * 0.1;
        let thick = if level % 3 == 0 { 1.9 } else { 0.75 };
        for y in 0..ny - 1 {
            for x in 0..nx - 1 {
                let v = [grid[y * nx + x], grid[y * nx + x + 1], grid[(y + 1) * nx + x + 1], grid[(y + 1) * nx + x]];
                let corner = [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)];
                let mut cuts: Vec<Point> = Vec::with_capacity(4);
                for i in 0..4 {
                    let j = (i + 1) % 4;
                    if (v[i] < at_) != (v[j] < at_) {
                        let t = (at_ - v[i]) / (v[j] - v[i]);
                        cuts.push(place(x as f32 + mix(corner[i].0, corner[j].0, t), y as f32 + mix(corner[i].1, corner[j].1, t)));
                    }
                }
                for pair in cuts.as_chunks::<2>().0 {
                    to.line(pair[0], pair[1], thick, 1.0);
                }
            }
        }
    }
}
