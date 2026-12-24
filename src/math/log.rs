//! 対数と、べき乗。
//!
//! x = 2^k * z と分け、表の「z の逆数に近い、桁の少ない数」を z に掛けると、1 + r（r は ±0.008 まで）になる。
//! ln(x) = k * ln(2) - ln(表の数) + ln(1 + r)

use super::Way;
use super::exp::{QUICK, SHIFT, exp_of_product, quick_exp_of, quick_exp2, quick_exp10};
use super::pair::{LN2, LN10, PER_LN2, PER_LN10, Pair, fraction, near, sum};

/// ln(2) を 2 つに分けたもの。1 つ目は 2^-42 の倍数
const LN2_PARTS: [f64; 2] = [0.6931471805598903, 5.497923018708371e-14];

pub(super) struct Step {
    pub(super) inverse: f64, // z の逆数に近い数。8 桁（2 進）なので、z * inverse - 1 は 1 つの f64 に入りきる
    pub(super) hi: f64,      // -ln(inverse) のうち、2^-42 の倍数の分
    pub(super) lo: f64,      // その残り
}

/// z の表。1 をまたぐ所では、ちょうど 1 を掛ける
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
/// z は 0.70703125 から、その 2 倍まで。1 は、表の 75 番目から
const LOWEST: u64 = 0x3FE6_A000_0000_0000;
const ONE: usize = 75;

/// 2^-42 の倍数の分と、その残り。倍数の分どうしは、足しても誤差が出ない
const fn in_steps(y: Pair) -> [f64; 2] {
    let hi = ((y.hi * 4_398_046_511_104.0) as i64) as f64 / 4_398_046_511_104.0; // 2^42
    [hi, (y.hi - hi) + y.lo]
}

/// ln(v) を、足し算の列から。v は 0.7 から 1.42 まで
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

/// x = 2^k * z の k と、表の何行目かと、z。x は、正の、ふつうの数
#[inline(always)]
pub(super) fn take_apart(x: f64) -> (f64, usize, f64) {
    let over = x.to_bits().wrapping_sub(LOWEST);
    let k = over as i64 >> 52;
    let z = f64::from_bits(x.to_bits().wrapping_sub((k as u64) << 52));
    (f64::from_bits(SHIFT.to_bits().wrapping_add(k as u64)) - SHIFT, (over >> 45) as usize & 127, z)
}

/// (ln(1 + r) - r) / r^2 の、r のべきごとの係数。誤差がいちばん小さくなるように、少しずらした（2^-67.8）
const CURVE: [f64; 7] = [-0.5, 0.33333333333333387, -0.24999999999906272, 0.1999999999000205, -0.16666672338624172, 0.14286315649941786, -0.12402410925246794];

/// ln(x)。x は正の有限の数
#[inline(always)]
fn ln_parts<W: Way>(x: f64) -> Pair {
    const LIFT: f64 = 18_014_398_509_481_984.0; // 2^54。小さすぎる数を、ふつうの数にする
    let ((k, i, z), lifted) = if x < f64::MIN_POSITIVE { (take_apart(x * LIFT), 54.0) } else { (take_apart(x), 0.0) };
    let (k, step) = (k - lifted, &STEPS[i]);
    let r = -W::less(1.0, z, step.inverse);
    // 大きい順に、k * ln(2) + 表、r、-r^2/2。ここまでは誤差なしで足す
    let first = near(k * LN2_PARTS[0] + step.hi, r);
    let square = W::product(-0.5 * r, r);
    let second = near(first.hi, square.hi);
    let [_, c3, c4, c5, c6, c7, c8] = CURVE;
    let r2 = r * r;
    let curve = r * r2 * ((c3 + r * c4) + r2 * ((c5 + r * c6) + r2 * (c7 + r * c8)));
    near(second.hi, curve + (first.lo + second.lo + (square.lo + step.lo + k * LN2_PARTS[1])))
}
/// 2 つに分けた数の ln。x.hi は 1 でない
#[inline(always)]
fn ln_of_pair<W: Way>(x: Pair) -> Pair {
    let y = ln_parts::<W>(x.hi);
    near(y.hi, y.lo + x.lo / x.hi)
}

/// 対数が、ふつうの数にならないとき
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

/// 対数の底ごとに違うもの
struct Base {
    per: Pair,              // 1/ln(底)
    two: [f64; 2],          // その底での 2 の対数。1 つ目は 2^-42 の倍数
    steps: [[f64; 2]; 128], // その底での、STEPS の行ごとの対数。分け方も同じ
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

/// 対数を、1 つの数で。x は、正の、ふつうの数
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
/// 正の、ふつうの数か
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

/// ln(1 + x)。x が 0 に近くても、桁を失わない
pub(super) fn ln_1p<W: Way>(x: f64) -> Pair {
    if x.abs() < 1.0 / 65_536.0 {
        return Pair::new(x, x * x * (x * (1.0 / 3.0 - x * 0.25) - 0.5));
    }
    let one = sum(1.0, x);
    if x > -1.0 && x < f64::INFINITY { ln_of_pair::<W>(one) } else { ln_of_special(one.hi) }
}

/// x^2 がこれより大きいと、1 を足しても引いても、答えに出ない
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

/// x^y を、1 つの数で
#[inline(always)]
pub(super) fn quick_pow<W: Way>(x: f64, y: f64) -> f64 {
    if x == 10.0 {
        return quick_exp10::<W>(y); // dB をゲインに直すときに必ず使う
    }
    // pow が特別に扱うものは、pow に任せる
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
    // コンパイラは、2^y を exp2(y) に、x^0.5 を √x に置き換えることがある。置き換えても、しなくても、同じ答えにする
    if x == 2.0 {
        return Pair::exact(quick_exp2(y));
    } else if x == 10.0 {
        return exp_of_product::<W>(y, LN10);
    }
    if y == 0.5 && x != f64::NEG_INFINITY {
        return Pair::exact(x.sqrt() + 0.0);
    }
    let is_whole = y.abs() >= 9_007_199_254_740_992.0 || y as i64 as f64 == y; // 2^53 から上は、どれも整数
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
