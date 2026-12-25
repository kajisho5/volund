//! The f32 functions. All return the f32 closest to the mathematical answer.
//!
//! First it computes with a short formula in f64. If every value within its error (2^-40.4 times the answer) gives the same f32, that is the answer.
//! When this does not decide it (about once in 40,000), and where the short formula cannot be used, it uses the exact formula

use super::pair::{HALF_PI, LN2, PER_LN2, PER_LN10, PI, Pair, sum};
use super::{Way, atan, exp, fuse_single, log, other, trig};
use exp::SHIFT;

/// Whether every value within the error gives the same f32. The low 29 digits of the f64 must be far from the middle between two f32
#[inline(always)]
fn is_sure(y: f64) -> bool {
    const WIDTH: u32 = 6144;
    (y.to_bits() as u32).wrapping_sub(0x1000_0000 - WIDTH) & 0x1FFF_FFFF >= 2 * WIDTH
}

/// Computes it again with the exact formula. Closer to 0 than `near`, x itself is the answer (from the second term on, nothing reaches the digits of f32)
#[cold]
#[inline(never)]
fn again(full: fn(f64) -> Pair, near: f64, x: f64) -> f32 {
    if x.abs() < near { x as f32 } else { full(x).narrow() }
}
const NEAR: f32 = 1.0 / 4096.0;

/// low <= |x| < high
#[inline(always)]
fn is_between(x: f32, low: f32, high: f32) -> bool {
    (x.to_bits() & 0x7FFF_FFFF).wrapping_sub(low.to_bits()) < high.to_bits() - low.to_bits()
}

macro_rules! singles {
    ($($name:ident($($x:ident),*) $(if $range:expr)?, $short:expr, else $again:expr;)*) => {
        $(#[inline(always)]
        pub(super) fn $name<W: Way>($($x: f32),*) -> f32 {
            let in_range = true $(&& $range)?;
            $(let $x = f64::from($x);)*
            if in_range {
                let y: f64 = $short;
                if is_sure(y) {
                    return y as f32;
                }
            }
            $again
        })*
    };
}
singles! {
    sin(x) if is_between(x, NEAR, FAR), { let (i, r) = turn::<W>(x); sin_from::<W>(i, r) }, else again(trig::sin, NEAR.into(), x);
    cos(x) if x.abs() < FAR, { let (i, r) = turn::<W>(x); sin_from::<W>(i + 64, r) }, else again(trig::cos, 0.0, x);
    tan(x) if is_between(x, NEAR, FAR), { let (i, r) = turn::<W>(x); sin_from::<W>(i, r) / sin_from::<W>(i + 64, r) }, else again(trig::tan::<W>, NEAR.into(), x);

    asin(x) if is_between(x, NEAR, 1.0), asin_of::<W>(x.abs()).copysign(x), else again(atan::asin::<W>, NEAR.into(), x);
    acos(x) if x.abs() < 1.0, { let is_left = usize::from(x < 0.0); [0.0, PI.hi][is_left] + SIGNS[is_left] * acos_of::<W>(x.abs()) }, else again(atan::acos::<W>, 0.0, x);
    atan(x) if is_between(x, NEAR, f32::INFINITY), direction::<W>(x.abs(), 1.0).copysign(x), else again(atan::atan::<W>, NEAR.into(), x);
    atan2(y, x) if is_between(x, f32::MIN_POSITIVE, f32::INFINITY) && is_between(y, f32::MIN_POSITIVE, f32::INFINITY),
        direction::<W>(y.abs(), x).copysign(y), else atan2_again::<W>(y, x);

    exp(x) if x.abs() < 87.0, power::<W>(x * (STEPS * PER_LN2.hi)), else again(exp_full, 0.0, x);
    exp2(x) if x.abs() < 126.0, power::<W>(x * STEPS), else again(exp::exp2, 0.0, x);
    exp_m1(x) if x.abs() < 87.0, power_less::<W>(x).copysign(x), else again(exp::exp_m1, 0.0, x);
    sinh(x) if is_between(x, NEAR, 87.0), { let less = power_less::<W>(x.abs()); (0.5 * (less + less / (less + 1.0))).copysign(x) }, else again(exp::sinh::<W>, NEAR.into(), x);
    cosh(x) if x.abs() < 87.0, { let up = power::<W>(x.abs() * (STEPS * PER_LN2.hi)); 0.5 * (up + 1.0 / up) }, else again(exp::cosh::<W>, 0.0, x);
    tanh(x) if is_between(x, NEAR, 10.0), { let less = power_less::<W>(2.0 * x.abs()); (less / (less + 2.0)).copysign(x) }, else tanh_again::<W>(x);

    asinh(x) if is_between(x, NEAR, f32::INFINITY), { let a = x.abs(); let a2 = a * a; ln_one_and::<W>(a + a2 / (1.0 + (a2 + 1.0).sqrt())).copysign(x) }, else again(log::asinh::<W>, NEAR.into(), x);
    acosh(x) if (1.0..f32::INFINITY).contains(&x), { let u = x - 1.0; ln_one_and::<W>(u + (u * (u + 2.0)).sqrt()) }, else again(log::acosh::<W>, 0.0, x);
    atanh(x) if is_between(x, NEAR, 1.0), { let a = x.abs(); (0.5 * ln_one_and::<W>(2.0 * a / (1.0 - a))).copysign(x) }, else again(log::atanh::<W>, NEAR.into(), x);

    ln(x) if x > 0.0 && x < f32::INFINITY, ln_of::<W, false>(x), else again(log::ln::<W>, 0.0, x);
    log2(x) if x > 0.0 && x < f32::INFINITY, ln_of::<W, false>(x) * PER_LN2.hi, else again(log::log2::<W>, 0.0, x);
    log10(x) if x > 0.0 && x < f32::INFINITY, ln_of::<W, false>(x) * PER_LN10.hi, else again(log::log10::<W>, 0.0, x);
    ln_1p(x) if x > -1.0 && is_between(x, TINY, f32::INFINITY), ln_of::<W, false>(1.0 + x), else again(log::ln_1p::<W>, TINY.into(), x);
    pow(x, y) if x > 0.0 && x < f32::INFINITY && y.abs() < 1e9, {
        // 10^x is always used to turn dB into a gain
        let z = if x == 10.0 { y * (STEPS * PER_LN2.hi / PER_LN10.hi) } else { y * (STEPS * PER_LN2.hi) * ln_of::<W, true>(x) };
        if z.abs() < 126.0 * STEPS { power::<W>(z) } else { MIDDLE }
    }, else pow_again::<W>(x, y);
    cbrt(x) if is_between(x, f32::MIN_POSITIVE, f32::INFINITY), power::<W>(ln_of::<W, false>(x.abs()) * (STEPS * PER_LN2.hi / 3.0)).copysign(x), else again(log::cbrt::<W>, 0.0, x);
    hypot(x, y), { let total = W::add(x, x, y * y); if total < f64::INFINITY { total.sqrt() } else { MIDDLE } }, else other::hypot::<W>(x, y).narrow(); // squaring an f32 has no error
}
/// A number that is_sure always refuses
const MIDDLE: f64 = f64::from_bits(1.0_f64.to_bits() | 0x1000_0000);
/// Adding an x closer to 0 than this to 1 loses digits even in f64 (2^-29). ln(1 + x) is then already the same as x
const TINY: f32 = 1.0 / 536_870_912.0;
const SIGNS: [f64; 4] = [1.0, -1.0, -1.0, 1.0];

fn exp_full(x: f64) -> Pair {
    exp::exp(x, 0.0)
}
/// A little wider than the error of the exact formula (about 2^-60)
const NOISE: f64 = 1.0 / 288_230_376_151_711_744.0;

/// From 10 up, the difference from 1 does not reach the digits of f32
#[cold]
#[inline(never)]
fn tanh_again<W: Way>(x: f64) -> f32 {
    if x.abs() >= 10.0 { 1.0_f32.copysign(x as f32) } else { again(exp::tanh::<W>, NEAR.into(), x) }
}
#[cold]
#[inline(never)]
fn atan2_again<W: Way>(y: f64, x: f64) -> f32 {
    atan::atan2::<W>(y, x).narrow()
}
#[cold]
#[inline(never)]
fn pow_again<W: Way>(x: f64, y: f64) -> f32 {
    let full = log::pow::<W>(x, y);
    // The answer can be exactly in the middle of two f32, as with (1 + 2^-12)^2. The error of the exact formula must not push it to either side
    let y = full.wide();
    let (near, rest) = (y as f32, full.hi - y + full.lo);
    let other = 2.0 * y - f64::from(near); // if it is in the middle, the f32 on the other side
    if f64::from(other as f32) == other && rest.abs() < y.abs() * NOISE { near } else { full.narrow() }
}

/// sin and cos. The same answers as when computed one by one. On MSVC the compiler does not join them
#[cfg(not(target_env = "msvc"))]
#[inline(always)]
pub(super) fn sin_cos<W: Way>(x: f32) -> [f32; 2] {
    if is_between(x, NEAR, FAR) {
        let (i, r) = turn::<W>(f64::from(x));
        let (sin, cos) = (sin_from::<W>(i, r), sin_from::<W>(i + 64, r));
        if is_sure(sin) && is_sure(cos) {
            return [sin as f32, cos as f32];
        }
    }
    [again(trig::sin, NEAR.into(), x.into()), again(trig::cos, 0.0, x.into())]
}

/// x * y + z, rounded once
#[inline(always)]
pub(super) fn mul_add<W: Way>(x: f32, y: f32, z: f32) -> f32 {
    if W::HAS_INSTRUCTION { fuse_single(x, y, z) } else { sum(f64::from(x) * f64::from(y), f64::from(z)).narrow() } // in f64, the multiplication has no error
}

// ---- Powers of 2: splits the power z/128 into 2^(k/128) for the nearest whole number k (a table) and the rest r (±0.5) ----

const STEPS: f64 = 128.0;
const L: f64 = LN2.hi / STEPS;

/// 2^(i/128) with the exponent part already taken off. Adding the part of k gives 2^(k/128)
static POWERS: [u64; 128] = {
    let (mut table, mut i) = ([0; 128], 0);
    while i < 128 {
        table[i] = exp::POWERS[i].wide().to_bits() - ((i as u64) << 45);
        i += 1;
    }
    table
};

/// 2^(k/128), and r
#[inline(always)]
fn split(z: f64) -> (f64, f64) {
    let at = z + SHIFT;
    let k = at.to_bits();
    (f64::from_bits(POWERS[(k & 127) as usize].wrapping_add(k << 45)), z - (at - SHIFT))
}
/// 2^(z/128)
#[inline(always)]
fn power<W: Way>(z: f64) -> f64 {
    let (base, r) = split(z);
    // e^t = 1 + t + t^2/2 + t^3/6 … (t is ±0.0027). The coefficients are shifted a little so that the error of the missing terms is smallest (error 2^-41.2)
    let curve = W::add(r, W::add(r, L * L * L * 0.16666672775943436, L * L * 0.500000253036288), L);
    W::add(base * r, curve, base)
}
/// e^x - 1. One more term, for when x is close to 0 (error 2^-43.6)
#[inline(always)]
fn power_less<W: Way>(x: f64) -> f64 {
    let (base, r) = split(x * (STEPS * PER_LN2.hi));
    let end = W::add(r, L * L * L * L * 0.04166668107405064, L * L * L * 0.16666671727757099);
    let curve = W::add(r, W::add(r, end, L * L * 0.499999999999969), L);
    W::add(base * r, curve, base - 1.0)
}

// ---- Logarithms: split as in log.rs, with fewer terms -----------------------------------

static LN: [[f64; 2]; 128] = {
    let (mut table, mut i) = ([[0.0; 2]; 128], 0);
    while i < 128 {
        table[i] = [log::STEPS[i].inverse, log::STEPS[i].hi + log::STEPS[i].lo];
        i += 1;
    }
    table
};

/// ln(x). One more term when it is used for a power. The coefficients were chosen so that the error is smallest (2^-42.4 and 2^-51.0)
#[inline(always)]
fn ln_of<W: Way, const LONG: bool>(x: f64) -> f64 {
    let (k, i, z) = log::take_apart(x);
    let [inverse, ln] = LN[i];
    let r = W::add(z, inverse, -1.0);
    let r2 = r * r;
    let curve = if LONG {
        let end = W::add(r2, -0.16572438786560512, W::add(r, 0.20000655104509596, -0.25000003674911225));
        W::add(r2, end, W::add(r, 0.3333333332593099, -0.49999999999974115))
    } else {
        W::add(r2, W::add(r, 0.1991509756615993, -0.25000696733450123), W::add(r, 0.3333333555779342, -0.499999999938845))
    };
    W::add(k, LN2.hi, ln) + W::add(r2, curve, r)
}

/// ln(1 + u). u >= 0. When u is small, the digits lost by adding it to 1 show in the answer, so they are added afterwards
#[inline(always)]
fn ln_one_and<W: Way>(u: f64) -> f64 {
    let one = 1.0 + u;
    ln_of::<W, false>(one) + if one < 2.0 { u - (one - 1.0) } else { 0.0 }
}

// ---- Trigonometric functions: split as in trig.rs, with fewer terms --------------------------------

/// |x| above this, the short formula does not have enough digits
const FAR: f32 = 60_000.0;

/// sin(π/128 * i). cos is 64 further on
static CIRCLE: [f64; 320] = {
    let (mut table, mut i) = ([0.0; 320], 0);
    while i < 320 {
        table[i] = trig::CIRCLE[i].wide();
        i += 1;
    }
    table
};

/// The point on the circle closest to x, and the offset from it
#[inline(always)]
fn turn<W: Way>(x: f64) -> (usize, f64) {
    let at = W::add(x, trig::PER_STEP, SHIFT);
    let n = at - SHIFT;
    // When x is right next to a point on the circle, very little is left. The second one uses all the digits of an f64
    const REST: f64 = trig::STEP_PARTS[1] + trig::STEP_PARTS[2];
    (at.to_bits() as usize & 255, W::add(n, -REST, W::add(n, -trig::STEP_PARTS[0], x)))
}
#[inline(always)]
fn sin_from<W: Way>(i: usize, r: f64) -> f64 {
    let (sin, cos, r2) = (CIRCLE[i & 255], CIRCLE[(i & 255) + 64], r * r);
    let up = W::add(r2 * r, W::add(r2, 1.0 / 120.0, -1.0 / 6.0), r); // sin(r)
    let drop = r2 * W::add(r2, 1.0 / 24.0, -0.5); // cos(r) - 1
    W::add(cos, up, W::add(sin, drop, sin))
}

// ---- Inverse trigonometric functions: for each point c, at steps of 1/32, a formula of degree 7 in the difference d from it ------------------

type Row = [f64; 8];

#[inline(always)]
fn read<W: Way>(table: &[Row; 33], x: f64) -> f64 {
    let at = x * 32.0 + SHIFT;
    let d = W::add(at - SHIFT, -1.0 / 32.0, x);
    let [a0, a1, a2, a3, a4, a5, a6, a7] = table[(at.to_bits() as usize & 63).min(32)];
    let d2 = d * d;
    let low = W::add(d2, W::add(d, a3, a2), W::add(d, a1, a0));
    let high = W::add(d2, W::add(d, a7, a6), W::add(d, a5, a4));
    W::add(d2 * d2, high, low)
}

static ATAN: [Row; 33] = {
    let (mut table, mut i) = ([[0.0; 8]; 33], 0);
    while i < 33 {
        // In the series of the slope 1/(1 + x^2), the two terms before decide the next one
        let c = i as f64 / 32.0;
        let (mut before, mut now, mut n) = (0.0, 1.0 / (1.0 + c * c), 1);
        table[i][0] = atan::ATAN[2 * i].rise.wide();
        while n < 8 {
            table[i][n] = now / n as f64;
            (before, now) = (now, -(2.0 * c * now + before) / (1.0 + c * c));
            n += 1;
        }
        i += 1;
    }
    table
};
/// The direction from the origin to (x, y). y > 0
#[inline(always)]
fn direction<W: Way>(y: f64, x: f64) -> f64 {
    let a = x.abs();
    let place = usize::from(y > a) | usize::from(x < 0.0) << 1; // 1: steep, 2: left
    let small = read::<W>(&ATAN, y.min(a) / y.max(a));
    [0.0, HALF_PI.hi, PI.hi, HALF_PI.hi][place] + SIGNS[place] * small
}

/// acos(x) / √(1 - x). Divided like this, it is a gentle curve all the way to x = 1
static ACOS: [Row; 33] = {
    let (mut table, mut i) = ([[0.0; 8]; 33], 0);
    while i < 33 {
        // Expands acos(x) / √(1 - x) = √2 Σ t_n w^n (w = (1 - x)/2, t_n = (2n)! / (4^n n!^2 (2n + 1))) again at x = c + d
        let w = (1.0 - i as f64 / 32.0) / 2.0;
        let (mut m, mut outside) = (0, std::f64::consts::SQRT_2);
        while m < 8 {
            let (mut n, mut central, mut choose, mut total) = (0, 1.0, 0.0, 0.0);
            let mut w_power = 1.0;
            while n < 70 {
                if n == m {
                    choose = 1.0;
                } else if n > m {
                    choose *= n as f64 / (n - m) as f64;
                    w_power *= w;
                }
                if n >= m {
                    total += central / (2 * n + 1) as f64 * choose * w_power;
                }
                central *= (2 * n + 1) as f64 / (2 * n + 2) as f64;
                n += 1;
            }
            table[i][m] = total * outside;
            outside *= -0.5;
            m += 1;
        }
        i += 1;
    }
    table
};
/// asin(x). 0 <= x < 1. Close to 0, subtracting from acos loses digits, so it uses the series
#[inline(always)]
fn asin_of<W: Way>(x: f64) -> f64 {
    if x < 1.0 / 32.0 {
        let x2 = x * x;
        W::add(x2 * x, W::add(x2, W::add(x2, 5.0 / 112.0, 3.0 / 40.0), 1.0 / 6.0), x)
    } else {
        HALF_PI.hi - acos_of::<W>(x)
    }
}
/// acos(x). 0 <= x < 1
#[inline(always)]
fn acos_of<W: Way>(x: f64) -> f64 {
    (1.0 - x).sqrt() * read::<W>(&ACOS, x)
}
