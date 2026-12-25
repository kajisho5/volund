//! Logarithms and powers.
//!
//! Splits x = 2^k * z. Multiplying z by the "number with few digits close to the inverse of z" from the table gives 1 + r (r is at most ±0.008).
//! ln(x) = k * ln(2) - ln(number in the table) + ln(1 + r)

use super::Way;
use super::exp::{QUICK, SHIFT, exp_of_product, quick_exp_of, quick_exp2, quick_exp10};
use super::pair::{LN2, LN10, PER_LN2, PER_LN10, Pair, fraction, near, sum};

/// ln(2) in two parts. The first is a multiple of 2^-42
const LN2_PARTS: [f64; 2] = [0.6931471805598903, 5.497923018708371e-14];

pub(super) struct Step {
    pub(super) inverse: f64, // a number close to the inverse of z. It has 8 (binary) digits, so z * inverse - 1 fits in one f64
    pub(super) hi: f64,      // the part of -ln(inverse) that is a multiple of 2^-42
    pub(super) lo: f64,      // the rest of it
}

/// The table of z. Around 1, it multiplies by exactly 1
pub(super) static STEPS: [Step; 128] = {
    let mut table = [const { Step { inverse: 1.0, hi: 0.0, lo: 0.0 } }; 128];
    let mut i = 0;
    while i < 128 {
        if i == ONE - 1 || i == ONE {
            i += 1;
            continue;
        }
        let start = f64::from_bits(LOWEST + ((i as u64) << 45));
        let (middle, parts) = if i < ONE { (start + 1.0 / 512.0, 128.0) } else { (start + 1.0 / 256.0, 256.0) };
        let inverse = ((parts / middle + 0.5) as i64) as f64 / parts;
        let [hi, lo] = in_steps(series(inverse).negative());
        table[i] = Step { inverse, hi, lo };
        i += 1;
    }
    table
};
/// z runs from 0.70703125 to twice that. 1 is at number 75 of the table
const LOWEST: u64 = 0x3FE6_A000_0000_0000;
const ONE: usize = 75;

/// The part that is a multiple of 2^-42, and the rest. Adding the multiples has no error
const fn in_steps(y: Pair) -> [f64; 2] {
    let hi = ((y.hi * 4_398_046_511_104.0) as i64) as f64 / 4_398_046_511_104.0; // 2^42
    [hi, (y.hi - hi) + y.lo]
}

/// ln(v) from the series. v is 0.7 to 1.42
const fn series(v: f64) -> Pair {
    let t = fraction(v - 1.0, v + 1.0);
    let t2 = t.slow_mul(t);
    let (mut total, mut n) = (Pair::exact(0.0), 45);
    while n > 0 {
        total = total.slow_mul(t2).plus(fraction(2.0, n as f64));
        n -= 2;
    }
    total.slow_mul(t)
}

/// k of x = 2^k * z, the row of the table, and z. x is a positive normal number
#[inline(always)]
pub(super) fn take_apart(x: f64) -> (f64, usize, f64) {
    let over = x.to_bits().wrapping_sub(LOWEST);
    let k = over as i64 >> 52;
    let z = f64::from_bits(x.to_bits().wrapping_sub((k as u64) << 52));
    (f64::from_bits(SHIFT.to_bits().wrapping_add(k as u64)) - SHIFT, (over >> 45) as usize & 127, z)
}

/// The coefficients of (ln(1 + r) - r) / r^2 for each power of r. Shifted a little so that the error is smallest (2^-67.8)
const CURVE: [f64; 7] = [-0.5, 0.33333333333333387, -0.24999999999906272, 0.1999999999000205, -0.16666672338624172, 0.14286315649941786, -0.12402410925246794];

/// ln(x). x is a positive finite number
#[inline(always)]
fn ln_parts<W: Way>(x: f64) -> Pair {
    const LIFT: f64 = 18_014_398_509_481_984.0; // 2^54. Turns a number that is too small into a normal one
    let ((k, i, z), lifted) = if x < f64::MIN_POSITIVE { (take_apart(x * LIFT), 54.0) } else { (take_apart(x), 0.0) };
    let (k, step) = (k - lifted, &STEPS[i]);
    let r = -W::less(1.0, z, step.inverse);
    // From the largest down: k * ln(2) + table, r, -r^2/2. Up to here they are added without error
    let first = near(k * LN2_PARTS[0] + step.hi, r);
    let square = W::product(-0.5 * r, r);
    let second = near(first.hi, square.hi);
    let [_, c3, c4, c5, c6, c7, c8] = CURVE;
    let r2 = r * r;
    let curve = r * r2 * ((c3 + r * c4) + r2 * ((c5 + r * c6) + r2 * (c7 + r * c8)));
    near(second.hi, curve + (first.lo + second.lo + (square.lo + step.lo + k * LN2_PARTS[1])))
}
/// The ln of a number in two parts. x.hi is not 1
#[inline(always)]
fn ln_of_pair<W: Way>(x: Pair) -> Pair {
    let y = ln_parts::<W>(x.hi);
    near(y.hi, y.lo + x.lo / x.hi)
}

/// When the logarithm is not a normal number
#[cold]
fn ln_of_special(x: f64) -> Pair {
    Pair::exact(if x == 0.0 { f64::NEG_INFINITY } else if x > 0.0 { x } else { f64::NAN })
}

pub(super) fn ln<W: Way>(x: f64) -> Pair {
    if x > 0.0 && x < f64::INFINITY { ln_parts::<W>(x) } else { ln_of_special(x) }
}
pub(super) fn log2<W: Way>(x: f64) -> Pair {
    if x > 0.0 && x < f64::INFINITY { ln_parts::<W>(x).mul::<W>(PER_LN2) } else { ln_of_special(x) }
}
pub(super) fn log10<W: Way>(x: f64) -> Pair {
    if x > 0.0 && x < f64::INFINITY { ln_parts::<W>(x).mul::<W>(PER_LN10) } else { ln_of_special(x) }
}

/// What differs by the base of the logarithm
struct Base {
    per: Pair,              // 1/ln(base)
    two: [f64; 2],          // the logarithm of 2 in that base. The first is a multiple of 2^-42
    steps: [[f64; 2]; 128], // the logarithm of every row of STEPS in that base, split the same way
    curve: [f64; 7],
}
const fn base(per: Pair, two: [f64; 2]) -> Base {
    let mut base = Base { per, two, steps: [[0.0; 2]; 128], curve: CURVE };
    let mut i = 0;
    while i < 128 {
        base.steps[i] = in_steps(Pair::new(STEPS[i].hi, STEPS[i].lo).slow_mul(per));
        i += 1;
    }
    i = 0;
    while i < 7 {
        base.curve[i] *= per.hi;
        i += 1;
    }
    base
}
static E: Base = base(Pair::exact(1.0), LN2_PARTS);
static TWO: Base = base(PER_LN2, [1.0, 0.0]);
static TEN: Base = base(PER_LN10, [0.30102999566383914, 1.42050232272661e-13]);

/// The logarithm as a single number. x is a positive normal number
#[inline(always)]
fn quick<W: Way>(x: f64, base: &Base) -> f64 {
    let (k, i, z) = take_apart(x);
    let r = -W::less(1.0, z, STEPS[i].inverse);
    let main = W::product(r, base.per.hi);
    let first = near(k * base.two[0] + base.steps[i][0], main.hi);
    let [c2, c3, c4, c5, c6, c7, c8] = base.curve;
    let r2 = r * r;
    let curve = r2 * ((c2 + r * c3) + r2 * ((c4 + r * c5) + r2 * ((c6 + r * c7) + r2 * c8)));
    first.hi + (curve + (first.lo + (main.lo + r * base.per.lo) + (base.steps[i][1] + k * base.two[1])))
}
/// Whether it is a positive normal number
#[inline(always)]
fn is_usual(x: f64) -> bool {
    x.to_bits().wrapping_sub(f64::MIN_POSITIVE.to_bits()) < f64::INFINITY.to_bits() - f64::MIN_POSITIVE.to_bits()
}
#[inline(always)]
pub(super) fn quick_ln<W: Way>(x: f64) -> f64 {
    if is_usual(x) { quick::<W>(x, &E) } else { ln::<W>(x).wide() }
}
#[inline(always)]
pub(super) fn quick_log2<W: Way>(x: f64) -> f64 {
    if is_usual(x) { quick::<W>(x, &TWO) } else { log2::<W>(x).wide() }
}
#[inline(always)]
pub(super) fn quick_log10<W: Way>(x: f64) -> f64 {
    if is_usual(x) { quick::<W>(x, &TEN) } else { log10::<W>(x).wide() }
}

/// ln(1 + x). Loses no digits even when x is close to 0
pub(super) fn ln_1p<W: Way>(x: f64) -> Pair {
    if x.abs() < 1.0 / 65_536.0 {
        return Pair::new(x, x * x * (x * (1.0 / 3.0 - x * 0.25) - 0.5));
    }
    let one = sum(1.0, x);
    if x > -1.0 && x < f64::INFINITY { ln_of_pair::<W>(one) } else { ln_of_special(one.hi) }
}

/// When x^2 is larger than this, adding or subtracting 1 does not show in the answer
const FAR: f64 = 268_435_456.0;

pub(super) fn asinh<W: Way>(x: f64) -> Pair {
    let (a, a2) = (x.abs(), x * x);
    let size = if a < 1.0 / 65_536.0 {
        Pair::new(a, a * a2 * (a2 * (3.0 / 40.0) - 1.0 / 6.0))
    } else if a < FAR {
        let root = W::product(a, a).plus(Pair::exact(1.0)).sqrt::<W>();
        ln_of_pair::<W>(root.plus(Pair::exact(a)))
    } else if a < f64::INFINITY {
        ln_parts::<W>(a).plus(LN2)
    } else {
        Pair::exact(a)
    };
    size.times(1.0_f64.copysign(x))
}
pub(super) fn acosh<W: Way>(x: f64) -> Pair {
    if x == 1.0 {
        Pair::exact(0.0)
    } else if x > 1.0 && x < FAR {
        let root = W::product(x, x).plus(Pair::exact(-1.0)).sqrt::<W>();
        ln_of_pair::<W>(root.plus(Pair::exact(x)))
    } else if (FAR..f64::INFINITY).contains(&x) {
        ln_parts::<W>(x).plus(LN2)
    } else {
        Pair::exact(if x == f64::INFINITY { x } else { f64::NAN })
    }
}
pub(super) fn atanh<W: Way>(x: f64) -> Pair {
    let (a, a2) = (x.abs(), x * x);
    let size = if a < 1.0 / 65_536.0 {
        Pair::new(a, a * a2 * (a2 * (1.0 / 5.0) + 1.0 / 3.0))
    } else if a < 1.0 {
        ln_of_pair::<W>(sum(1.0, a).div::<W>(sum(1.0, -a))).times(0.5)
    } else {
        Pair::exact(if a == 1.0 { f64::INFINITY } else { f64::NAN })
    };
    size.times(1.0_f64.copysign(x))
}

/// x^y as a single number
#[inline(always)]
pub(super) fn quick_pow<W: Way>(x: f64, y: f64) -> f64 {
    if x == 10.0 {
        return quick_exp10::<W>(y); // always used to turn dB into a gain
    }
    // What pow treats specially is left to pow
    if is_usual(x) && x != 1.0 && x != 2.0 && y != 0.5 {
        let ln = ln_parts::<W>(x);
        let whole = W::product(y, ln.hi);
        if whole.hi.abs() < QUICK {
            return quick_exp_of(Pair::new(whole.hi, whole.lo + y * ln.lo));
        }
    }
    pow::<W>(x, y).wide()
}
/// x^y
#[cold]
#[inline(never)]
pub(super) fn pow<W: Way>(x: f64, y: f64) -> Pair {
    if x == 1.0 || y == 0.0 {
        return Pair::exact(1.0);
    }
    // The compiler may replace 2^y by exp2(y) and x^0.5 by √x. Give the same answer whether it does or not
    if x == 2.0 {
        return Pair::exact(quick_exp2(y));
    } else if x == 10.0 {
        return exp_of_product::<W>(y, LN10);
    }
    if y == 0.5 && x != f64::NEG_INFINITY {
        return Pair::exact(x.sqrt() + 0.0);
    }
    let is_whole = y.abs() >= 9_007_199_254_740_992.0 || y as i64 as f64 == y; // from 2^53 up, all are whole numbers
    let is_odd = is_whole && y.abs() < 9_007_199_254_740_992.0 && y as i64 & 1 == 1;
    let a = x.abs();
    let sign = if x.is_sign_negative() && is_odd { -1.0 } else { 1.0 };
    if a == 0.0 || !(a < f64::INFINITY) || !(y.abs() < 1e19) {
        let size = if x.is_nan() || y.is_nan() {
            f64::NAN
        } else if a == 1.0 {
            1.0
        } else if (a > 1.0) == (y > 0.0) {
            f64::INFINITY
        } else {
            0.0
        };
        return Pair::exact(sign * size);
    }
    if x < 0.0 && !is_whole {
        return Pair::exact(f64::NAN);
    }
    exp_of_product::<W>(y, ln_parts::<W>(a)).times(sign)
}

const THIRD: Pair = fraction(1.0, 3.0);

#[inline(always)]
pub(super) fn quick_cbrt<W: Way>(x: f64) -> f64 {
    let a = x.abs();
    if is_usual(a) { quick_exp_of(ln_parts::<W>(a).mul::<W>(THIRD)).copysign(x) } else { cbrt::<W>(x).wide() }
}
pub(super) fn cbrt<W: Way>(x: f64) -> Pair {
    let a = x.abs();
    if a == 0.0 || !(a < f64::INFINITY) {
        return Pair::exact(x);
    }
    exp_of_product::<W>(1.0, ln_parts::<W>(a).mul::<W>(THIRD)).times(if x < 0.0 { -1.0 } else { 1.0 })
}
