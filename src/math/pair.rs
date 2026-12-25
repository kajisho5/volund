//! A number in the form of two f64 added together. `hi` is the closest value and `lo` is the rest; together they have about 107 (binary) digits.
//! The ones with `slow_` are for making the tables before linking

use super::Way;
use std::f64::consts;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Pair {
    pub(crate) hi: f64,
    pub(crate) lo: f64,
}

pub(super) const PI: Pair = Pair::new(consts::PI, 1.2246467991473532e-16);
pub(super) const HALF_PI: Pair = Pair::new(consts::FRAC_PI_2, 6.123233995736766e-17);
pub(super) const LN2: Pair = Pair::new(consts::LN_2, 2.3190468138462996e-17);
pub(super) const LN10: Pair = Pair::new(consts::LN_10, -2.1707562233822494e-16);
/// 1/ln(2) and 1/ln(10)
pub(super) const PER_LN2: Pair = Pair::new(consts::LOG2_E, 2.0355273740931033e-17);
pub(super) const PER_LN10: Pair = Pair::new(consts::LOG10_E, 1.098319650216765e-17);

/// a + b without error, when |a| >= |b| or a is 0
#[inline(always)]
pub(super) const fn near(a: f64, b: f64) -> Pair {
    let hi = a + b;
    Pair { hi, lo: b - (hi - a) }
}

/// a + b without error
#[inline(always)]
pub(super) const fn sum(a: f64, b: f64) -> Pair {
    let hi = a + b;
    let part = hi - a;
    Pair { hi, lo: (a - (hi - part)) + (b - part) }
}

/// Only the top 26 (binary) digits. Multiplying it by a number of 26 or 27 digits has no error
#[inline(always)]
pub(super) const fn top(x: f64) -> f64 {
    f64::from_bits(x.to_bits() & !0x7FF_FFFF)
}

/// a * b and what is left over. The way that does not use the multiply-and-add instruction
#[inline(always)]
pub(super) const fn product(a: f64, b: f64) -> Pair {
    const fn split(x: f64) -> (f64, f64) {
        let big = 134_217_729.0 * x; // 2^27 + 1
        let head = big - (big - x);
        (head, x - head)
    }
    let ((a1, a2), (b1, b2), hi) = (split(a), split(b), a * b);
    Pair { hi, lo: ((a1 * b1 - hi) + a1 * b2 + a2 * b1) + a2 * b2 }
}

impl Pair {
    pub(super) const fn new(hi: f64, lo: f64) -> Pair {
        Pair { hi, lo }
    }
    /// Exactly x
    #[inline(always)]
    pub(crate) const fn exact(x: f64) -> Pair {
        Pair { hi: x, lo: 0.0 }
    }

    /// The closest f64
    #[inline(always)]
    pub(crate) const fn wide(self) -> f64 {
        if self.lo == 0.0 { self.hi } else { self.hi + self.lo } // -0.0 stays -0.0
    }

    /// The closest f32. Rounding to f64 and then to f32 can go the wrong way the second time.
    /// If something is left over, setting the last digit to 1 makes it a single rounding
    pub(crate) fn narrow(self) -> f32 {
        if !self.hi.is_finite() {
            return self.hi as f32;
        }
        let Pair { hi, lo } = sum(self.hi, self.lo);
        let bits = hi.to_bits();
        if lo == 0.0 || bits & 1 == 1 {
            return self.wide() as f32;
        }
        f64::from_bits(if (hi > 0.0) == (lo > 0.0) { bits + 1 } else { bits - 1 }) as f32
    }

    #[inline(always)]
    pub(super) const fn negative(self) -> Pair {
        Pair { hi: -self.hi, lo: -self.lo }
    }
    /// Multiplies by 2^n or by a number with few digits
    #[inline(always)]
    pub(super) const fn times(self, x: f64) -> Pair {
        Pair { hi: self.hi * x, lo: self.lo * x }
    }

    pub(super) const fn plus(self, other: Pair) -> Pair {
        let (head, tail) = (sum(self.hi, other.hi), sum(self.lo, other.lo));
        let head = near(head.hi, head.lo + tail.hi);
        near(head.hi, head.lo + tail.lo)
    }

    #[inline(always)]
    pub(super) fn mul<W: Way>(self, other: Pair) -> Pair {
        let head = W::product(self.hi, other.hi);
        near(head.hi, head.lo + (self.hi * other.lo + self.lo * other.hi))
    }
    pub(super) const fn slow_mul(self, other: Pair) -> Pair {
        let head = product(self.hi, other.hi);
        near(head.hi, head.lo + (self.hi * other.lo + self.lo * other.hi))
    }

    #[inline(always)]
    pub(super) fn div<W: Way>(self, other: Pair) -> Pair {
        let first = self.hi / other.hi;
        let back = W::product(first, other.hi);
        near(first, (((self.hi - back.hi) - back.lo) + self.lo - first * other.lo) / other.hi)
    }
    /// Divides the remainder two more times to gain digits
    pub(super) const fn slow_div(self, other: Pair) -> Pair {
        let first = Pair::exact(self.hi / other.hi);
        let rest = self.plus(first.slow_mul(other).negative());
        let second = Pair::exact(rest.hi / other.hi);
        let rest = rest.plus(second.slow_mul(other).negative());
        first.plus(second).plus(Pair::exact(rest.hi / other.hi))
    }

    #[inline(always)]
    pub(super) fn sqrt<W: Way>(self) -> Pair {
        let first = self.hi.sqrt();
        if first == 0.0 {
            return Pair::exact(first);
        }
        let back = W::product(first, first);
        near(first, (((self.hi - back.hi) - back.lo) + self.lo) * 0.5 / first)
    }

    /// Splits it again so that hi has at most 26 digits
    pub(super) const fn split(self) -> Pair {
        let head = top(self.hi);
        Pair { hi: head, lo: (self.hi - head) + self.lo }
    }
}

/// For tables of 1/n and the like: the answer of dividing whole numbers
pub(super) const fn fraction(over: f64, under: f64) -> Pair {
    Pair::exact(over).slow_div(Pair::exact(under))
}
