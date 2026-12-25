//! Powers of 2, and what can be made from powers of e.
//!
//! Splits e^x = 2^(k/128) * e^r. 2^(k/128) is in a table, and r is at most ±0.0027, so a short formula is enough

use super::Way;
use super::pair::{LN2, LN10, PER_LN2, Pair, fraction, near, sum, top};

/// A number that, once added, leaves the nearest whole number in the lowest digits (1.5 * 2^52)
pub(super) const SHIFT: f64 = 6_755_399_441_055_744.0;
const STEPS: f64 = 128.0;
/// Closer to 0 than this, x and the x^3 term are enough
pub(super) const NEAR: f64 = 1.0 / 1_048_576.0;
/// ln(2)/128 in two parts. The first has 35 digits, so multiplying it by k has no error
const STEP: [f64; 2] = [0.005415212347998022, 1.2655086083325438e-13];
/// log10(2)/128 in the same way
const STEP_TEN: [f64; 2] = [0.0023517968410260437, 9.880939360664394e-14];

/// 2^(i/128). hi has 26 digits
pub(super) static POWERS: [Pair; 128] = {
    let mut table = [Pair::exact(1.0); 128];
    let mut i = 1;
    while i < 128 {
        table[i] = series(LN2.slow_mul(Pair::exact(i as f64 / STEPS))).split();
        i += 1;
    }
    table
};

/// The f64 closest to 2^(i/128) and what is left over (as a ratio). The exponent part is already taken off, so that adding k gives 2^(k/128)
static ROUNDED: [(u64, f64); 128] = {
    let (mut table, mut i) = ([(0, 0.0); 128], 0);
    while i < 128 {
        let y = POWERS[i].wide();
        table[i] = (y.to_bits() - ((i as u64) << 45), ((POWERS[i].hi - y) + POWERS[i].lo) / y);
        i += 1;
    }
    table
};

/// e^x from the series. |x| < 0.7
const fn series(x: Pair) -> Pair {
    let mut total = Pair::exact(1.0);
    let mut n = 28;
    while n > 0 {
        total = Pair::exact(1.0).plus(total.slow_mul(x).slow_mul(fraction(1.0, n as f64)));
        n -= 1;
    }
    total
}

/// k and r of x + tail = k * ln(2)/128 + r
#[inline(always)]
fn reduce(x: f64, tail: f64) -> (i64, Pair) {
    let at = x * (STEPS * PER_LN2.hi) + SHIFT;
    let k = at - SHIFT;
    (i64::from(at.to_bits() as i32), sum(x - k * STEP[0], tail - k * STEP[1]))
}

/// e^r - 1 - r
#[inline(always)]
fn curve(r: f64) -> f64 {
    let r2 = r * r;
    r2 * ((0.5 + r * (1.0 / 6.0)) + r2 * ((1.0 / 24.0 + r * (1.0 / 120.0)) + r2 * (1.0 / 720.0)))
}

/// 2^e. e is -1022 to 1023
#[inline(always)]
fn two_to(e: i64) -> f64 {
    f64::from_bits(((1023 + e) as u64) << 52)
}

/// 2^(k/128) * e^r. The 2^e of the answer is returned separately
#[inline(always)]
fn power(k: i64, r: Pair) -> (Pair, i64) {
    let base = POWERS[(k & 127) as usize];
    let rest = r.hi + (r.lo + curve(r.hi));
    (Pair::new(base.hi, base.lo + (base.hi + base.lo) * rest), k >> 7)
}

/// e^(x + tail). ∞ when too large, 0 when too small
pub(super) fn exp(x: f64, tail: f64) -> Pair {
    if !(x.abs() < 746.0) {
        return Pair::exact(if x > 0.0 { f64::INFINITY } else if x < 0.0 { 0.0 } else { x });
    }
    let (k, r) = reduce(x, tail);
    let (y, e) = power(k, r);
    scaled(y, e)
}

/// Multiplies by 2^e. At the edge of the range, it first becomes a single number and is then multiplied in two steps
#[inline(always)]
fn scaled(y: Pair, e: i64) -> Pair {
    match e {
        -960..=1022 => y.times(two_to(e)),
        1023.. => Pair::exact(y.wide() * two_to(1023) * two_to((e - 1023).min(1023))),
        _ => Pair::exact(y.wide() * two_to((e + 1000).max(-1022)) * two_to(-1000)),
    }
}

/// 2^(k/128) * e^r as a single number. k is in the low digits of `at`
#[inline(always)]
fn quick_power(at: f64, r: f64) -> f64 {
    let k = at.to_bits();
    let (base, rest) = ROUNDED[(k & 127) as usize];
    let base = f64::from_bits(base.wrapping_add(k << 45));
    base + base * (rest + (r + curve(r)))
}
/// With an exponent larger or smaller than this, computing with a single number runs out of digits on the way
pub(super) const QUICK: f64 = 690.0;

/// e^x as a single number
#[inline(always)]
pub(super) fn quick_exp(x: f64) -> f64 {
    if !(x.abs() < QUICK) {
        return exp(x, 0.0).wide();
    }
    let at = x * (STEPS * PER_LN2.hi) + SHIFT;
    let k = at - SHIFT;
    quick_power(at, (x - k * STEP[0]) - k * STEP[1])
}
/// e^x as a single number. |x| < QUICK
#[inline(always)]
pub(super) fn quick_exp_of(x: Pair) -> f64 {
    let at = x.hi * (STEPS * PER_LN2.hi) + SHIFT;
    let k = at - SHIFT;
    quick_power(at, (x.hi - k * STEP[0]) - (k * STEP[1] - x.lo))
}
/// 2^x as a single number
#[inline(always)]
pub(super) fn quick_exp2(x: f64) -> f64 {
    if !(x.abs() < QUICK / LN2.hi) {
        return exp2(x).wide();
    }
    let at = x * STEPS + SHIFT;
    quick_power(at, (x - (at - SHIFT) * (1.0 / STEPS)) * LN2.hi)
}

/// 10^x as a single number
#[inline(always)]
pub(super) fn quick_exp10<W: Way>(x: f64) -> f64 {
    if !(x.abs() < QUICK / LN10.hi) {
        return exp_of_product::<W>(x, LN10).wide();
    }
    let at = x * 425.20679614558236 + SHIFT;
    let k = at - SHIFT;
    quick_power(at, ((x - k * STEP_TEN[0]) - k * STEP_TEN[1]) * LN10.hi)
}

/// 2^x
pub(super) fn exp2(x: f64) -> Pair {
    if !(x.abs() < 1080.0) {
        return exp(x, 0.0); // ∞, 0, NaN
    }
    let at = x * STEPS + SHIFT;
    let r = x - (at - SHIFT) * (1.0 / STEPS); // no error
    let (y, e) = power(i64::from(at.to_bits() as i32), Pair::exact(r * LN2.hi));
    scaled(y, e)
}

/// e^x - 1. Loses no digits even when x is close to 0
pub(super) fn exp_m1(x: f64) -> Pair {
    if !(x.abs() < 709.0) {
        return if x < 0.0 { Pair::exact(-1.0) } else { exp(x, 0.0) };
    }
    let (k, r) = reduce(x, 0.0);
    let rest = r.lo + curve(r.hi);
    if k == 0 {
        return if x == 0.0 { Pair::exact(x) } else { near(r.hi, rest) };
    }
    let base = POWERS[(k & 127) as usize].times(two_to(k >> 7));
    let head = top(r.hi);
    let (less, main) = (sum(base.hi, -1.0), base.hi * head); // base.hi and head both have 26 digits, so no error
    let total = sum(less.hi, main);
    near(total.hi, total.lo + less.lo + (base.lo + base.lo * (r.hi + rest) + base.hi * ((r.hi - head) + rest)))
}

pub(super) fn sinh<W: Way>(x: f64) -> Pair {
    let a = x.abs();
    if a < NEAR {
        return Pair::new(x, x * x * x * (1.0 / 6.0));
    }
    let y = if a < 40.0 {
        let less = exp_m1(a); // e^a = 1 + less, so sinh(a) = (less + less / (1 + less)) / 2
        let one = sum(1.0, less.hi);
        less.plus(less.div::<W>(Pair::new(one.hi, one.lo + less.lo))).times(0.5)
    } else {
        half_exp(a)
    };
    if x.is_sign_negative() { y.negative() } else { y }
}

pub(super) fn cosh<W: Way>(x: f64) -> Pair {
    let a = x.abs();
    if !(a < 40.0) {
        return half_exp(a);
    }
    let up = exp(a, 0.0);
    let up = near(up.hi, up.lo);
    up.plus(Pair::exact(1.0).div::<W>(up)).times(0.5)
}

/// e^a / 2. Even when e^a is too large, half of it may still fit
fn half_exp(a: f64) -> Pair {
    if !(a < 720.0) {
        return exp(a, 0.0);
    }
    let (k, r) = reduce(a, 0.0);
    let (y, e) = power(k, r);
    scaled(y, e - 1)
}

pub(super) fn tanh<W: Way>(x: f64) -> Pair {
    let a = x.abs();
    if a < NEAR {
        return Pair::new(x, x * x * x * (-1.0 / 3.0));
    }
    let y = if a < 22.0 {
        let less = exp_m1(2.0 * a); // tanh(a) = less / (less + 2)
        let under = sum(2.0, less.hi);
        less.div::<W>(Pair::new(under.hi, under.lo + less.lo))
    } else {
        Pair::exact(if x.is_nan() { x } else { 1.0 })
    };
    if x.is_sign_negative() { y.negative() } else { y }
}

/// The exponential of x * y, including the error of the multiplication
#[inline(always)]
pub(super) fn exp_of_product<W: Way>(y: f64, ln: Pair) -> Pair {
    let whole = W::product(y, ln.hi);
    exp(whole.hi, whole.lo + y * ln.lo)
}
