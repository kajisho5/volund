//! Inverse trigonometric functions.
//!
//! Picks the point c nearest to x, at steps of 1/64, and computes a series in the offset d from it. The coefficients of the series are in a table for each point.
//! Outside the table, atan(x) = π/2 - atan(1/x) and asin(x) = π/2 - 2 asin(√((1 - x)/2)) move it inside

use super::Way;
use super::exp::SHIFT;
use super::pair::{HALF_PI, PI, Pair, fraction, near};

/// f(c + d) = rise + slope * d + more[0] * d^2 + more[1] * d^3 …
pub(super) struct Row {
    pub(super) rise: Pair,
    slope: Pair,
    more: [f64; 9],
}
const EMPTY: Row = Row { rise: Pair::exact(0.0), slope: Pair::exact(0.0), more: [0.0; 9] };

/// atan, from 0 to 1
pub(super) static ATAN: [Row; 65] = {
    let mut table = [EMPTY; 65];
    let mut i = 0;
    while i < 65 {
        let c = i as f64 / 64.0;
        let slope = fraction(4096.0, (4096 + i * i) as f64);
        table[i].slope = slope;
        if i > 0 {
            // The difference from the angle before. It is at most 1/64, so the series ends quickly
            let t = fraction(64.0, (64 * 64 + i * (i - 1)) as f64);
            let t2 = t.slow_mul(t).negative();
            let (mut total, mut n) = (Pair::exact(0.0), 19);
            while n > 0 {
                total = total.slow_mul(t2).plus(fraction(1.0, n as f64));
                n -= 2;
            }
            table[i].rise = table[i - 1].rise.plus(total.slow_mul(t));
        }
        // In the series of the slope 1/(1 + x^2), the two terms before decide the next one
        let (mut before, mut now, mut n) = (0.0, slope.hi, 0);
        while n < 9 {
            (before, now) = (now, -(2.0 * c * now + before) * slope.hi);
            table[i].more[n] = now / (n + 2) as f64;
            n += 1;
        }
        i += 1;
    }
    table
};

/// asin, from 0 to 0.5
static ASIN: [Row; 33] = {
    let mut table = [EMPTY; 33];
    let mut i = 0;
    while i < 33 {
        let c = i as f64 / 64.0;
        // The series from 0. The next term is c^2 (2n + 1)^2 / ((2n + 2) (2n + 3)) times the one before; for the slope, c^2 (2n + 1) / (2n + 2) times
        let (mut rise, mut slope, mut n) = (Pair::exact(1.0), Pair::exact(1.0), 55);
        while n > 0 {
            n -= 1;
            let (odd, even) = ((2 * n + 1) as f64, (2 * n + 2) as f64);
            slope = Pair::exact(1.0).plus(slope.slow_mul(fraction(c * c * odd, even)));
            rise = Pair::exact(1.0).plus(rise.slow_mul(fraction(c * c * odd * odd, even * (even + 1.0))));
        }
        table[i].rise = rise.slow_mul(Pair::exact(c));
        table[i].slope = slope;
        // In the series of the slope 1/√(1 - x^2) too, the two terms before decide the next one
        let (mut before, mut now, mut n) = (0.0, slope.hi, 0);
        while n < 9 {
            (before, now) = (now, (c * (2 * n + 1) as f64 * now + n as f64 * before) / ((1.0 - c * c) * (n + 1) as f64));
            table[i].more[n] = now / (n + 2) as f64;
            n += 1;
        }
        i += 1;
    }
    table
};

/// start + factor * f(x). factor is ±1 or ±2. lo of the answer can be larger than the last digit of hi
#[inline(always)]
fn read<W: Way>(table: &[Row], x: Pair, start: Pair, factor: f64) -> Pair {
    let at = x.hi * 64.0 + SHIFT;
    let d = x.hi - (at - SHIFT) * (1.0 / 64.0); // no error
    let Row { rise, slope, more: [a, b, c, e, f, g, h, i, j] } = &table[(at.to_bits() as usize & 127).min(table.len() - 1)];
    let main = W::product(slope.hi, d);
    let (d2, d4) = (d * d, d * d * (d * d));
    let curve = d2 * (((a + d * b) + d2 * (c + d * e)) + d4 * (((f + d * g) + d2 * (h + d * i)) + d4 * j));
    // From the largest down: start, the value at the point, the part of the slope from there. Up to here they are added without error
    let first = near(start.hi, factor * rise.hi);
    let second = near(first.hi, factor * main.hi);
    let small = curve + (rise.lo + (main.lo + (slope.lo * d + slope.hi * x.lo)));
    Pair::new(second.hi, factor * small + (second.lo + (first.lo + start.lo)))
}

#[inline(always)]
fn with_sign(y: Pair, x: f64) -> Pair {
    if x.is_sign_negative() { y.negative() } else { y }
}

pub(super) fn atan<W: Way>(x: f64) -> Pair {
    let a = x.abs();
    let y = if a <= 1.0 {
        read::<W>(&ATAN, Pair::exact(a), Pair::exact(0.0), 1.0)
    } else if a < 1e100 {
        read::<W>(&ATAN, divide::<W>(1.0, a), HALF_PI, -1.0)
    } else {
        Pair::exact(if x.is_nan() { x } else { HALF_PI.hi })
    };
    with_sign(y, x)
}

/// over / under and what is left over
#[inline(always)]
fn divide<W: Way>(over: f64, under: f64) -> Pair {
    let inverse = 1.0 / under;
    let t = over * inverse;
    let back = W::product(t, under);
    Pair::new(t, ((over - back.hi) - back.lo) * inverse)
}

/// Where the angle starts and which way it goes, by number: 1 if steep (y > |x|), plus 2 if on the left (x < 0)
static TURNS: [(Pair, f64); 4] = [(Pair::exact(0.0), 1.0), (HALF_PI, -1.0), (PI, -1.0), (HALF_PI, 1.0)];

/// The direction from the origin to (x, y)
#[inline(always)]
pub(super) fn atan2<W: Way>(y: f64, x: f64) -> Pair {
    let (a, b) = (y.abs(), x.abs());
    // Numbers that do not leave the range during the multiplications
    let is_middle = |v: f64| v > 1e-120 && v < 1e120;
    if is_middle(a) && is_middle(b) {
        let (start, factor) = TURNS[usize::from(a > b) | usize::from(x < 0.0) << 1];
        return with_sign(read::<W>(&ATAN, divide::<W>(a.min(b), a.max(b)), start, factor), y);
    }
    atan2_of_special::<W>(y, x)
}
#[cold]
#[inline(never)]
fn atan2_of_special<W: Way>(y: f64, x: f64) -> Pair {
    if x.is_nan() || y.is_nan() {
        return Pair::exact(f64::NAN);
    }
    let (a, b) = (y.abs(), x.abs());
    let (least, most) = (a.min(b), a.max(b));
    // The angle from the axis
    let small = if least == f64::INFINITY {
        HALF_PI.times(0.5)
    } else if least < most * (1.0 / 1_099_511_627_776.0) || most == 0.0 {
        Pair::exact(if least == 0.0 { 0.0 } else { least / most }) // below 2^-40, the slope itself is the angle
    } else {
        let lift = f64::from_bits(if most > 1.0 { 1023 - 600 } else { 1023 + 600 } << 52);
        read::<W>(&ATAN, divide::<W>(least * lift, most * lift), Pair::exact(0.0), 1.0)
    };
    let (start, factor) = TURNS[usize::from(a > b) | usize::from(x.is_sign_negative()) << 1];
    with_sign(start.plus(small.times(factor)), y)
}

/// √((1 - x)/2), for 0.5 <= x <= 1
#[inline(always)]
fn half_way<W: Way>(x: f64) -> Pair {
    Pair::exact((1.0 - x) * 0.5).sqrt::<W>() // the subtraction has no error. NaN if x > 1
}
pub(super) fn asin<W: Way>(x: f64) -> Pair {
    let a = x.abs();
    let y = if a <= 0.5 { read::<W>(&ASIN, Pair::exact(a), Pair::exact(0.0), 1.0) } else { read::<W>(&ASIN, half_way::<W>(a), HALF_PI, -2.0) };
    with_sign(y, x)
}
pub(super) fn acos<W: Way>(x: f64) -> Pair {
    let a = x.abs();
    let is_left = usize::from(x < 0.0);
    if a <= 0.5 {
        read::<W>(&ASIN, Pair::exact(a), HALF_PI, [-1.0, 1.0][is_left])
    } else {
        read::<W>(&ASIN, half_way::<W>(a), [Pair::exact(0.0), PI][is_left], [2.0, -2.0][is_left])
    }
}
