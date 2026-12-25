//! Solids that move with the sound. They all turn when dragged, and go back when pressed twice

use super::form::{Eye, Scene, Spot, dots, lines, smooth};
use crate::view::line::at;
use crate::view::motion::mix;
use crate::view::plate::{Knot, Plate};
use std::f32::consts::{PI, TAU};

fn wave(x: f32) -> f32 {
    x.sin()
}
/// Goes back and forth, 1 to 0 to 1
fn bounce(x: f32) -> f32 {
    (x.rem_euclid(1.0) * 2.0 - 1.0).abs()
}
/// Takes away the lines of a face that points to the back
fn facing(n: Spot) -> f32 {
    smooth(0.06, -0.14, n.2)
}
/// A place on a level ring
fn ring(turn: f32, r: f32, y: f32) -> Spot {
    let (s, c) = turn.sin_cos();
    Spot(c * r, y, s * r)
}
fn knot(eye: &Eye, p: Spot, thick: impl Fn(f32) -> f32, shade: f32) -> Knot {
    let (p, near) = eye.see(p);
    (p, thick(near), shade)
}

/// Rows of hills. The front is now, the back is earlier sound
pub fn waterfall(to: &mut Plate, s: &Scene) {
    let (eye, broad) = (s.eye(0.0, 0.57, 120.0), 1.0 + (s.broad - 1.0) * 0.72);
    for i in 0..40 {
        let u = i as f32 / 39.0;
        let row: Vec<Knot> = (0..=120).map(|j| {
            let t = j as f32 / 120.0;
            let x = ((t - 0.1) / 0.8).clamp(0.0, 1.0);
            let h = s.band(x * 25.0, (1.0 - u) * 2.4).powf(1.7) * 1.05 * (PI * x).sin().max(0.0).powf(0.8);
            knot(&eye, Spot((t * 2.0 - 1.0) * broad, h - 0.36, 1.0 - 2.0 * u), |near| mix(0.4, 1.35, u * u) * near, 1.0)
        }).collect();
        to.hide_below(&row.iter().map(|k| k.0).collect::<Vec<_>>(), 80.0);
        to.run(row);
    }
}

/// Land that rises with the sound
pub fn terrain(to: &mut Plate, s: &Scene) {
    let (eye, broad) = (s.eye(0.0, 0.53, 124.0), 1.0 + (s.broad - 1.0) * 0.72);
    let (low, middle, w) = (s.low(0.0), s.middle(0.0), s.round(12.0));
    let hill = |x: f32, z: f32| {
        let bump = |a: f32, b: f32, k: f32| (-((x - a).powi(2) + (z - b).powi(2)) * k).exp();
        0.16 * wave(x * 2.3 + z * 1.4 + w) + 0.12 * wave(x * 3.9 - z * 3.1 - w * 2.0) + 0.07 * wave(z * 6.1 + x * 2.2 + w * 3.0)
            + 0.34 * bump(0.25 * broad, 0.1, 5.0) * (0.05 + 1.7 * middle) + 0.22 * bump(-0.5 * broad, -0.35, 9.0) * (0.1 + 1.6 * low)
            + 0.18 * bump(0.72 * broad, -0.4, 8.0) * (0.1 + 1.6 * s.high(0.0))
    };
    // The height is computed only once for each point. The direction of a face follows from the difference to the points to the right and in front
    let place = |i: usize, j: usize| ((j as f32 / 36.0 - 1.0) * broad, 1.0 - 2.0 * i as f32 / 45.0);
    let highs: Vec<[f32; 74]> = (0..47).map(|i| std::array::from_fn(|j| { let (x, z) = place(i, j); hill(x, z) })).collect();
    for i in 0..46 {
        let row: Vec<Knot> = (0..=72).map(|j| {
            let ((x, z), h) = (place(i, j), highs[i][j]);
            let n = eye.turn(Spot((h - highs[i][j + 1]) * 36.0 / broad, 1.0, (highs[i + 1][j] - h) * 22.5));
            knot(&eye, Spot(x, h - 0.1, z).times(0.94), |near| (0.3 + 2.5 * eye.lit(n).powf(1.7)) * near, 1.0)
        }).collect();
        to.hide_below(&row.iter().map(|k| k.0).collect::<Vec<_>>(), 70.0);
        to.run(row);
    }
}

/// A ball that swells
pub fn sphere(to: &mut Plate, s: &Scene) {
    let w = s.round(12.0);
    let eye = s.eye(w, 0.55, 126.0);
    let (r, wild) = (0.89 + 0.06 * s.low(0.0), 0.05 + 0.09 * s.middle(0.0));
    lines(to, 48, 84, |l, t| {
        let (high, turn) = (PI * (l + 0.5) / 48.0, TAU * t);
        let n = ring(turn, high.sin(), high.cos());
        let r = r + wild * wave(high * 3.0 + w * 2.0) * wave(turn * 4.0 + w + 0.5 * PI) * high.sin();
        let shown = eye.turn(n);
        (eye.flat(shown.times(r)).0, 3.5 * eye.lit(shown).powf(1.7) * facing(shown), 1.0)
    });
}

/// A ring that is thicker for each band
pub fn torus(to: &mut Plate, s: &Scene) {
    let eye = s.eye(0.0, 0.85, 121.0);
    lines(to, 84, 44, |l, t| {
        let (round, turn) = (TAU * l / 84.0, TAU * t);
        let r = 0.29 + 0.13 * s.band(bounce(round / TAU + s.round(12.0) / TAU) * 24.0, 0.0);
        let n = ring(round, turn.cos(), turn.sin());
        let shown = eye.turn(n);
        let p = eye.flat(eye.turn(ring(round, 0.72, 0.0).plus(n.times(r)))).0;
        (p, (0.72 + turn.cos() * r) * 4.2 * eye.lit(shown).powf(1.5) * smooth(0.04, -0.12, shown.2), 1.0)
    });
}

/// Sound spreads in a room, bouncing off the walls
pub fn room(to: &mut Plate, s: &Scene) {
    let eye = s.eye(0.5, 0.37, 110.0);
    let walls = Spot(1.0, 0.62, 0.8);
    edges(to, &eye, walls, 0.6);
    let from = Spot(-0.45, -0.1, 0.1);
    lines(to, 13, 130, |l, t| {
        let y = 1.0 - 2.0 * (l + 0.5) / 13.0;
        let way = ring(l * 2.399_96, (1.0 - y * y).sqrt(), y);
        let p = from.plus(way.times(t * 4.4));
        let fold = |p: f32, wall: f32| (1.0 - ((p / wall + 1.0).rem_euclid(4.0) - 2.0).abs()) * wall;
        let p = Spot(fold(p.0, walls.0), fold(p.1, walls.1), fold(p.2, walls.2));
        knot(&eye, p, |near| (0.45 + 3.2 * s.middle(t * 1.2).powi(2)) * (-1.6 * t).exp() * near, 1.0)
    });
    to.dot(eye.see(from).0, 5.0 + 5.0 * s.middle(0.0), 1.0);
}
/// The 12 edges of a box
fn edges(to: &mut Plate, eye: &Eye, size: Spot, thick: f32) {
    for i in 0..12_u8 {
        let sign = |bit: u8| f32::from(i >> bit & 1) * 2.0 - 1.0;
        let end = |v: f32| {
            let p = match i / 4 {
                0 => Spot(v, sign(0), sign(1)),
                1 => Spot(sign(0), v, sign(1)),
                _ => Spot(sign(0), sign(1), v),
            };
            knot(eye, Spot(p.0 * size.0, p.1 * size.1, p.2 * size.2), |near| thick * near * near, 1.0)
        };
        to.run([end(-1.0), end(1.0)]);
    }
}

/// A helix of pitch. It goes around once in 12 semitones, so notes with the same name line up
pub fn helix(to: &mut Plate, s: &Scene) {
    let (eye, w) = (s.eye(s.round(24.0), 0.3, 136.0), 47.0);
    let place = |n: f32| ring(n / 12.0 * TAU, 0.62, n / w * 1.7 - 0.86);
    lines(to, 12, 1, |l, t| {
        let p = ring(l / 12.0 * TAU, 0.62, t * 1.7 - 0.86);
        knot(&eye, p, |near| 0.5 * near, 0.32)
    });
    lines(to, 1, 420, |_, t| {
        let n = t * w;
        let loud = s.field.note(n as usize, 0.0) * (1.0 - n.fract()) + s.field.note(n as usize + 1, 0.0) * n.fract();
        knot(&eye, place(n), |near| (1.0 + 3.0 * (near - 0.8)) * near + 4.5 * loud.powf(1.5) * near * near, 1.0)
    });
    dots(to, 48, |n| knot(&eye, place(n), |near| (2.2 + 9.0 * s.field.note(n as usize, 0.0).powf(1.2)) * near * near, 1.0));
}

/// Rings of sound fly from the back to the front
pub fn tunnel(to: &mut Plate, s: &Scene) {
    let eye = s.eye(0.0, 0.0, 1.0);
    // The far end bends in the direction it is dragged
    let bend = eye.turn(Spot(0.0, 0.0, 1.0));
    lines(to, 30, 84, |l, t| {
        let deep = (l / 30.0 + s.clock).fract();
        let (near, turn) = (1.0 / (1.0 + deep * 7.5), TAU * t);
        let mid = at(180.0 + bend.0 * 150.0 * (1.0 - near), 165.0 - bend.1 * 120.0 * (1.0 - near));
        let thick = 14.0 * near * near * (0.05 + 0.85 * s.low(deep * 2.0).powf(1.6)) + 0.12;
        (at(mid.x + turn.cos() * 140.0 * near, mid.y + turn.sin() * 140.0 * near), thick, 1.0)
    });
}

/// Balls in a lattice. From the middle outward, low to high
pub fn lattice(to: &mut Plate, s: &Scene) {
    let eye = s.eye(s.round(12.0), 0.55, 122.0);
    dots(to, 216, |i| {
        let p = Spot(i % 6.0, (i / 6.0).floor() % 6.0, (i / 36.0).floor()).times(0.4).plus(Spot(-1.0, -1.0, -1.0));
        let far = p.long();
        knot(&eye, p.times(0.66), |near| (1.1 + 6.6 * s.band(far * 14.0, far * 0.16).powf(2.6)) * near.powi(3), 1.0)
    });
}

/// The last 4 seconds become a band that closes into a ring, and turn
pub fn carousel(to: &mut Plate, s: &Scene) {
    let eye = s.eye(0.0, 0.37, 122.0);
    lines(to, 130, 1, |l, t| {
        let ago = s.field.age(129.0 - l, 4.0 / 130.0);
        let high = 0.05 + 0.72 * s.peak(ago);
        let turn = ago / 4.0 * TAU;
        knot(&eye, Spot(-turn.sin() * 0.98, (t * 2.0 - 1.0) * high, -turn.cos() * 0.98), |near| 0.45 + 3.1 * ((near - 0.8).max(0.0) / 0.5).powi(2), 1.0)
    });
}

/// 3 springs. Low, middle and high travel from the middle outward
pub fn spring(to: &mut Plate, s: &Scene) {
    let (eye, broad) = (s.eye(0.0, 0.0, 118.0), 1.0 + (s.broad - 1.0) * 0.85);
    let w = s.round(1.0);
    lines(to, 3, 680, |l, t| {
        let (turn, ago) = (t * TAU * 32.0, (t - 0.5).abs() * 0.9);
        let m = if l < 0.5 { s.high(ago) } else if l < 1.5 { s.middle(ago) } else { s.low(ago) };
        let p = Spot((t * 2.0 - 1.0) * 1.1 * broad + 0.055 * m * wave(t * 52.0 - w * 2.0), 0.55 - 0.55 * l + 0.03 * m * wave(t * 31.0 + w * 3.0), 0.0);
        let p = p.plus(Spot(0.0, turn.cos(), turn.sin()).times(0.1 + 0.12 * m));
        knot(&eye, p, |_| 0.75 + 2.1 * (0.5 - 0.5 * turn.sin()).powf(1.6), 1.0)
    });
}

/// A city of pillars. Depth is pitch, across is time
pub fn blocks(to: &mut Plate, s: &Scene) {
    let eye = s.eye(0.76, 0.6, 108.0);
    let shades = if to.dark { [1.0, 0.16, 0.5] } else { [0.12, 1.0, 0.55] };
    // Draw in order, starting with the pillars at the back
    let mut all: Vec<(f32, f32, f32)> = (0..81).map(|i| ((i % 9) as f32, (i / 9) as f32)).map(|(x, z)| {
        (x, z, eye.turn(Spot(x - 4.0, 0.0, z - 4.0)).2)
    }).collect();
    all.sort_by(|a, b| b.2.total_cmp(&a.2));
    for (x, z, _) in all {
        let high = 0.04 + 0.95 * s.band((8.0 - z) * 3.0, (8.0 - x) * 0.09).powf(2.6);
        let mid = Spot((x - 4.0) * 0.2, -0.42, (z - 4.0) * 0.2);
        solid(to, &eye, mid, Spot(0.09, high, 0.09), shades);
    }
}
/// A box. Paints only the faces that can be seen. `shades` are the shades of the top, of the left and right, and of the front and back
fn solid(to: &mut Plate, eye: &Eye, foot: Spot, size: Spot, shades: [f32; 3]) {
    let corner = |x: f32, y: f32, z: f32| foot.plus(Spot(x * size.0, y * size.1, z * size.2));
    let mut face = |n: Spot, points: [Spot; 4], shade: f32| {
        let mid = eye.turn(points[0].plus(points[2]).times(0.5));
        if eye.turn(n).dot(mid.plus(Spot(0.0, 0.0, 4.2))) < 0.0 {
            to.face(&points.map(|p| eye.see(p).0), shade);
        }
    };
    for sign in [-1.0, 1.0] {
        face(Spot(sign, 0.0, 0.0), [corner(sign, 0.0, -1.0), corner(sign, 0.0, 1.0), corner(sign, 1.0, 1.0), corner(sign, 1.0, -1.0)], shades[1]);
        face(Spot(0.0, 0.0, sign), [corner(-1.0, 0.0, sign), corner(1.0, 0.0, sign), corner(1.0, 1.0, sign), corner(-1.0, 1.0, sign)], shades[2]);
    }
    face(Spot(0.0, 1.0, 0.0), [corner(-1.0, 1.0, -1.0), corner(1.0, 1.0, -1.0), corner(1.0, 1.0, 1.0), corner(-1.0, 1.0, 1.0)], shades[0]);
    face(Spot(0.0, -1.0, 0.0), [corner(-1.0, 0.0, -1.0), corner(1.0, 0.0, -1.0), corner(1.0, 0.0, 1.0), corner(-1.0, 0.0, 1.0)], shades[0]);
}

/// A twisted band. The louder, the wider
pub fn ribbon(to: &mut Plate, s: &Scene) {
    let w = s.round(12.0);
    let eye = s.eye(w, 0.75, 130.0);
    let wide = 0.34 + 0.62 * s.low(0.0);
    lines(to, 24, 150, |l, t| {
        let (turn, across) = (TAU * t, (l / 23.0 - 0.5) * wide);
        let twist = turn * 1.5 + w;
        let way = ring(turn, twist.cos(), twist.sin());
        let n = eye.turn(way.cross(Spot(-turn.sin(), 0.0, turn.cos())));
        let n = if n.2 > 0.0 { n.times(-1.0) } else { n };
        knot(&eye, ring(turn, 0.74, 0.0).plus(way.times(across)), |near| (0.25 + 2.5 * eye.lit(n).powf(1.5)) * near, 1.0)
    });
}

/// A speaker at work. On low notes, its middle moves back and forth
pub fn speaker(to: &mut Plate, s: &Scene) {
    let low = s.low(0.0);
    let eye = s.eye(0.0, 0.92, 122.0 * (1.0 + 0.13 * low));
    let push = 0.42 * low - 0.16;
    let cone = |r: f32| {
        if r > 0.86 {
            let x = (r - 0.93) / 0.07;
            0.1 * (1.0 - x * x).max(0.0).sqrt() + 0.02 + push * smooth(1.0, 0.86, r)
        } else if r > 0.3 {
            -0.42 + 0.44 * ((r - 0.3) / 0.56).powf(0.85) + push
        } else {
            let x = r / 0.3;
            -0.42 + 0.19 * (1.0 - x * x).max(0.0).sqrt() + push
        }
    };
    lines(to, 42, 96, |l, t| {
        let (r, turn) = (1.0 - (l + 0.3) / 42.0, TAU * t);
        let rise = (cone(r + 0.01) - cone(r)) / 0.01;
        let n = eye.turn(ring(turn, -rise, 1.0).unit());
        let thick = (2.7 + 0.9 * low) * eye.lit(n).powf(1.9) * smooth(0.1, -0.05, n.2) + 0.15;
        (eye.see(ring(turn, r, cone(r))).0, thick, 1.0)
    });
}

/// The groove of a record. The outside is now, the inside is earlier sound
pub fn groove(to: &mut Plate, s: &Scene) {
    let eye = s.eye(-s.round(2.0), 1.12, 138.0);
    lines(to, 1, 1700, |_, t| {
        let turn = t * TAU * 18.0;
        let p = eye.turn(ring(turn, mix(1.0, 0.15, t), 0.0));
        // The groove shines only in the direction where the light hits it
        let shine = 0.4 + 0.6 * (p.1.atan2(p.0) + 0.5).cos().abs();
        (eye.flat(p).0, (0.3 + 2.9 * s.peak(t * 4.8).powf(1.5)) * shine, 1.0)
    });
    to.dot(eye.see(Spot(0.0, 0.0, 0.0)).0, 5.0, 1.0);
}

/// Spikes that grow with the sound. Low notes halfway between top and bottom, high notes at the tips
pub fn spikes(to: &mut Plate, s: &Scene) {
    let eye = s.eye(s.round(12.0), 0.45, 140.0);
    lines(to, 420, 1, |l, t| {
        let y = 1.0 - 2.0 * (l + 0.5) / 420.0;
        let n = eye.turn(ring(l * 2.399_963, (1.0 - y * y).sqrt(), y));
        let high = s.band(y.abs() * 25.0, 0.0).powf(1.5);
        let hidden = n.2 > 0.0 && n.0.hypot(n.1) < 0.97 && t < 0.5;
        let thick = if hidden { 0.0 } else { mix(2.1, 0.35, t) * mix(1.0, 0.3, smooth(-0.6, 0.5, n.2)) };
        (eye.flat(n.times(0.44 + 0.62 * high * t)).0, thick, 1.0)
    });
}

/// A dot that flies inside a box. Its size is the sound, and the line is where it passed
pub fn orbit(to: &mut Plate, s: &Scene) {
    let eye = s.eye(s.round(12.0), 0.5, 136.0);
    edges(to, &eye, Spot(0.62, 0.62, 0.62), 0.7);
    let place = |t: f32| Spot(wave(t * TAU / 4.0), wave(t * TAU / 3.0 + 1.0), wave(t * TAU / 6.0 + 0.5 * PI)).times(0.62);
    lines(to, 1, 260, |_, t| knot(&eye, place(s.clock - t * 3.0), |near| (1.2 + 5.6 * s.all(t * 3.0)) * (1.0 - t).powf(1.6) * near * near, 1.0));
    let now = place(s.clock);
    for foot in [Spot(now.0, -0.62, now.2), Spot(0.62, now.1, now.2), Spot(now.0, now.1, 0.62)] {
        to.run([knot(&eye, now, |_| 0.5, 0.6), knot(&eye, foot, |_| 0.5, 0.6)]);
    }
    let (p, near) = eye.see(now);
    to.dot(p, (7.0 + 5.0 * s.low(0.0)) * near * near, 1.0);
}

/// Waves on water. They spread each time a low note falls
pub fn ripple(to: &mut Plate, s: &Scene) {
    let (eye, w) = (s.eye(0.0, 0.75, 138.0), s.round(1.0));
    let pond = |r: f32| 0.3 * (s.low(r * 0.42) - 0.1) * (r * 13.0 - w).cos() * (1.0 - r * r * 0.85);
    lines(to, 36, 96, |l, t| {
        let (r, turn) = (1.0 - (l + 0.4) / 36.0, TAU * t);
        let high = pond(r);
        let n = eye.turn(ring(turn, -(pond(r + 0.02) - high) / 0.02, 1.0).unit());
        (eye.see(ring(turn, r * 1.02, high)).0, 0.3 + 3.0 * eye.lit(n).powf(2.2), 1.0)
    });
}

/// A knot. The thickness is the level at each pitch
pub fn tie(to: &mut Plate, s: &Scene) {
    let eye = s.eye(0.3 * wave(s.round(12.0)), 0.0, 132.0);
    let place = |t: f32| {
        let f = TAU * t;
        eye.turn(Spot(f.sin() + 2.0 * (2.0 * f).sin(), f.cos() - 2.0 * (2.0 * f).cos(), -1.15 * (3.0 * f).sin()).times(1.0 / 2.95))
    };
    // In order, from the back. A line in front is drawn after clearing what is around it. The ground color is painted by a face of shade 0
    let thick = |t: f32, near: f32| (3.2 + 8.5 * s.band(bounce(t * 2.0 + s.clock / 12.0) * 24.0, 0.0)) * near * near;
    let mut parts: Vec<(f32, f32)> = (0..320).map(|i| i as f32 / 320.0).map(|t| (t, place(t).2)).collect();
    parts.sort_by(|a, b| b.1.total_cmp(&a.1));
    for (t, _) in parts {
        let (a, b) = (eye.flat(place(t - 0.0006)), eye.flat(place(t + 1.0 / 320.0 + 0.0006)));
        let (dx, dy) = (b.0.x - a.0.x, b.0.y - a.0.y);
        let long = dx.hypot(dy).max(1.0e-3);
        let half = thick(t, a.1) * 0.5;
        let side = |far: f32| at(-dy / long * far, dx / long * far);
        let around = |far: f32| {
            let d = side(far);
            [at(a.0.x + d.x, a.0.y + d.y), at(b.0.x + d.x, b.0.y + d.y), at(b.0.x - d.x, b.0.y - d.y), at(a.0.x - d.x, a.0.y - d.y)]
        };
        to.face(&around(half + 3.2), 0.0);
        to.run([(a.0, half * 2.0, 1.0), (b.0, thick(t + 1.0 / 320.0, b.1), 1.0)]);
    }
}

/// A lathe. The shape is how thick it is, with high notes at the top and low notes at the bottom
pub fn lathe(to: &mut Plate, s: &Scene) {
    let eye = s.eye(0.0, 0.43, 132.0);
    let shape = |y: f32| {
        let k = (0.5 + 0.5 * y) * 25.0;
        0.16 + 0.7 * (s.band(k - 0.8, 0.0) + s.band(k + 0.8, 0.0)) * 0.5 * (1.0 - y.powi(4)).max(0.0).powf(0.35)
    };
    lines(to, 60, 84, |l, t| {
        let (y, turn) = (1.0 - 2.0 * (l + 0.5) / 60.0, TAU * t);
        let r = shape(y);
        let rise = (shape(y + 0.03) - r) / 0.03;
        let (sin, cos) = turn.sin_cos();
        let n = eye.turn(Spot(cos, -rise, sin).unit());
        (eye.see(ring(turn, r, y * 0.96)).0, 2.35 * eye.lit(n).powf(1.5) * facing(n), 1.0)
    });
}

/// A round ceiling, and 6 sounds that go around it
pub fn dome(to: &mut Plate, s: &Scene) {
    let (eye, w) = (s.eye(s.round(12.0), 0.53, 128.0), s.round(12.0));
    let sky = |turn: f32, high: f32| ring(turn, high.cos(), high.sin() - 0.42);
    lines(to, 5, 90, |l, t| knot(&eye, sky(TAU * t, l / 4.0 * 1.45), |near| if l < 0.5 { 1.1 } else { 0.45 } * near * near, if l < 0.5 { 1.0 } else { 0.55 }));
    lines(to, 12, 30, |l, t| knot(&eye, sky(TAU * l / 12.0, t * PI * 0.5), |near| 0.45 * near * near, 0.55));
    for i in 0..6 {
        let n = i as f32;
        let turn = n * 1.05 + w * if i % 2 == 0 { 1.0 } else { -1.0 } * (1.0 + n % 3.0);
        let place = sky(turn, 0.25 + 0.95 * (n * 0.38).fract());
        let loud = s.band([2.0, 6.0, 10.0, 14.0, 18.0, 22.0][i], 0.0);
        to.run([knot(&eye, Spot(place.0, -0.42, place.2), |_| 0.8, 1.0), knot(&eye, place, |_| 0.8, 1.0)]);
        let (p, near) = eye.see(place);
        to.dot(p, (3.5 + 11.0 * loud * loud) * near * near, 1.0);
    }
}

/// A vortex. The top is now, and it is drawn down
pub fn vortex(to: &mut Plate, s: &Scene) {
    let (eye, w) = (s.eye(0.0, 0.67, 134.0), s.round(12.0));
    lines(to, 44, 90, |l, t| {
        let (u, turn) = (l / 43.0, TAU * t);
        let k = u * 5.0 - w * 4.0;
        let r = (0.05 + 0.98 * (-2.9 * u).exp()) * (1.0 + 0.1 * wave(turn * 3.0 + u * 9.0 - w * 6.0) * u);
        let p = Spot(k.cos() * 0.1 * u, 0.62 - 1.45 * u, k.sin() * 0.1 * u).plus(ring(turn, r, 0.0));
        let thick = (0.3 + 3.2 * s.middle(u * 1.4).powi(2) * (1.0 - u).powf(0.6)) * (0.55 + 0.45 * wave(turn + u * 7.0 - w * 4.0));
        (eye.see(p).0, thick, 1.0)
    });
}

/// A double helix. The thickness of the rungs is the level at each pitch
pub fn strands(to: &mut Plate, s: &Scene) {
    let (eye, w) = (s.eye(s.round(6.0), 0.0, 132.0), 4.4);
    lines(to, 44, 1, |l, t| {
        let u = l / 43.0;
        let y = 1.0 - 2.0 * u;
        let loud = s.band((1.0 - u) * 25.0, 0.0).powf(1.3);
        knot(&eye, ring(y * w, (t * 2.0 - 1.0) * 0.52, y * 0.98), |near| (0.3 + 4.2 * loud) * near * near, 1.0)
    });
    lines(to, 2, 160, |l, t| {
        let y = 1.0 - 2.0 * t;
        knot(&eye, ring(y * w + PI * l, 0.52, y * 0.98), |near| 1.0 + 5.0 * ((near - 0.86).max(0.0) / 0.3).powf(1.5), 1.0)
    });
}

/// 3 turning hoops. From the outside: low, middle, high
pub fn gyro(to: &mut Plate, s: &Scene) {
    let (eye, w) = (s.eye(s.round(12.0), 0.3, 136.0), s.round(12.0));
    let spin = |p: Spot, side: f32, lift: f32| {
        let (a, b, c, d) = (side.sin(), side.cos(), lift.sin(), lift.cos());
        let p = Spot(b * p.0 + a * p.2, p.1, b * p.2 - a * p.0);
        Spot(p.0, d * p.1 + c * p.2, d * p.2 - c * p.1)
    };
    lines(to, 15, 120, |l, t| {
        let (hoop, turn) = ((l / 5.0).floor(), TAU * t);
        let loud = [s.low(0.0), s.middle(0.0), s.high(0.0)][hoop as usize];
        let r = 1.0 - 0.23 * hoop;
        let mut p = Spot(turn.cos() * r, turn.sin() * r, (l % 5.0 - 2.0) * (0.02 + 0.05 * loud));
        if hoop > 1.5 {
            p = spin(p, 1.2, w * 3.0);
        }
        if hoop > 0.5 {
            p = spin(p, w * 2.0 + 0.6, 1.57);
        }
        knot(&eye, p, |near| 0.35 + (1.4 + 2.0 * loud) * ((near - 0.82) / 0.45).clamp(0.0, 1.0).powf(1.6), 1.0)
    });
    to.dot(super::form::MID, 11.0 + 15.0 * s.low(0.0), 1.0);
}

/// A box whose 6 faces each show the last second
pub fn cube(to: &mut Plate, s: &Scene) {
    let eye = s.eye(s.round(12.0), 0.55, 142.0);
    for side in 0..6_u8 {
        let sign = if side < 3 { 1.0 } else { -1.0 };
        let place = |v: f32, w: f32| match side % 3 {
            0 => Spot(sign, v, w),
            1 => Spot(w, sign, v),
            _ => Spot(w, v, sign),
        }.times(0.6);
        let mid = eye.turn(place(0.0, 0.0));
        if mid.dot(mid.plus(Spot(0.0, 0.0, 4.2))) >= 0.0 {
            continue; // it faces away
        }
        let light = 3.5 * (0.1 + 0.9 * eye.lit(mid).powf(1.1));
        lines(to, 24, 26, |j, t| {
            let loud = s.band(t * 25.0, (1.0 - j / 24.0) * 1.1);
            knot(&eye, place((j + 0.5) / 12.0 - 1.0, t * 2.0 - 1.0), |near| (light * (0.24 + 1.1 * loud.powf(1.7))).min(2.95) * near, 1.0)
        });
        to.run([(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0), (-1.0, -1.0)].map(|(v, w)| knot(&eye, place(v, w), |_| 1.1, 1.0)));
    }
}

/// A spiral shell. Low notes inside, high notes at the mouth
pub fn shell(to: &mut Plate, s: &Scene) {
    let eye = s.eye(0.0, 0.25, 162.0);
    let spin = s.round(12.0);
    let end = TAU * 2.55 + spin;
    lines(to, 96, 44, |l, t| {
        let (u, turn) = (l / 95.0, TAU * t);
        let f = TAU * 2.55 * u + spin;
        let grown = ((u - 1.0) * 2.95).exp();
        let way = Spot(f.cos(), f.sin(), 0.0);
        let n = way.times(turn.cos()).plus(Spot(0.0, 0.0, turn.sin()));
        let p = way.times(grown * 0.63).plus(n.times(grown * 0.335 * (0.9 + 0.22 * s.band(u * 25.0, 0.0)))).plus(Spot(end.cos(), end.sin(), 0.0).times(-0.17));
        let shown = eye.turn(n);
        (eye.see(p).0, (0.1 + 6.6 * grown * eye.lit(shown).powf(1.5)) * smooth(0.05, -0.12, shown.2), 1.0)
    });
}

/// A desk with 6 faders, more when it is wide, that move with the level at each pitch
pub fn faders(to: &mut Plate, s: &Scene) {
    let eye = s.eye(0.0, 0.62, 112.0);
    let n = (6.0 * s.broad).round().max(6.0);
    let broad = s.broad.max(1.0);
    let x = |i: f32| (i / (n - 1.0) * 2.0 - 1.0) * 0.9 * broad;
    lines(to, n as usize, 1, |l, t| knot(&eye, Spot(x(l), 0.0, 1.0 - 2.0 * t), |near| 0.9 * near, 1.0));
    for i in 0..n as usize {
        lines(to, 11, 1, |l, t| knot(&eye, Spot(x(i as f32) + mix(0.07, 0.13, t), 0.0, 1.0 - 0.2 * l), |near| 0.45 * near, 0.6));
    }
    let shades = if to.dark { [0.16, 0.55, 1.0] } else { [1.0, 0.55, 0.3] };
    // Drawn in order from the one farthest off to the side, none of them comes in front of its neighbour
    let mut order: Vec<usize> = (0..n as usize).collect();
    order.sort_by(|&a, &b| eye.turn(Spot(x(b as f32), 0.0, 0.0)).2.total_cmp(&eye.turn(Spot(x(a as f32), 0.0, 0.0)).2));
    for i in order {
        let loud = s.band((i as f32 + 0.5) / n * 25.0, 0.0);
        let z = 1.0 - 2.0 * (0.12 + 0.76 * (1.0 - loud));
        solid(to, &eye, Spot(x(i as f32), 0.0, -z), Spot(0.105, 0.15, 0.15), shades);
        let top = |x1: f32, z1: f32| eye.see(Spot(x(i as f32) + x1 * 0.105, 0.151, -z + z1 * 0.15)).0;
        to.face(&[top(-1.0, -0.16), top(1.0, -0.16), top(1.0, 0.16), top(-1.0, 0.16)], if to.dark { 1.0 } else { 0.0 });
    }
}
