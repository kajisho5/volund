//! 4 numbers computed at once. Every CPU that VOLUND runs on can do this, so nothing has to be chosen while running.
//! Additions, subtractions and multiplications are rounded one by one, so the answers are the same as when they are computed one after another

use std::ops::{Add, Mul, Sub};

pub(super) type Four = [f32; 4];

#[cfg(target_arch = "x86_64")]
mod cpu {
    use std::arch::x86_64::*;
    pub type Raw = __m128;
    #[inline(always)]
    pub fn load(a: &super::Four) -> Raw {
        // SAFETY: reads the 4 numbers of the array. The place may have any alignment
        unsafe { _mm_loadu_ps(a.as_ptr()) }
    }
    #[inline(always)]
    pub fn store(a: Raw, to: &mut super::Four) {
        // SAFETY: writes the 4 numbers of the array. The place may have any alignment
        unsafe { _mm_storeu_ps(to.as_mut_ptr(), a) }
    }
    #[inline(always)]
    pub fn all(a: f32) -> Raw {
        // SAFETY: every x86-64 CPU has SSE
        unsafe { _mm_set1_ps(a) }
    }
    #[inline(always)]
    pub fn add(a: Raw, b: Raw) -> Raw {
        // SAFETY: every x86-64 CPU has SSE
        unsafe { _mm_add_ps(a, b) }
    }
    #[inline(always)]
    pub fn sub(a: Raw, b: Raw) -> Raw {
        // SAFETY: every x86-64 CPU has SSE
        unsafe { _mm_sub_ps(a, b) }
    }
    #[inline(always)]
    pub fn mul(a: Raw, b: Raw) -> Raw {
        // SAFETY: every x86-64 CPU has SSE
        unsafe { _mm_mul_ps(a, b) }
    }
    #[inline(always)]
    pub fn flip([a, b, c, d]: [Raw; 4]) -> [Raw; 4] {
        // SAFETY: every x86-64 CPU has SSE
        unsafe {
            let (x, y) = (_mm_unpacklo_ps(a, b), _mm_unpacklo_ps(c, d));
            let (z, w) = (_mm_unpackhi_ps(a, b), _mm_unpackhi_ps(c, d));
            [_mm_movelh_ps(x, y), _mm_movehl_ps(y, x), _mm_movelh_ps(z, w), _mm_movehl_ps(w, z)]
        }
    }
}

#[cfg(target_arch = "aarch64")]
mod cpu {
    use std::arch::aarch64::*;
    pub type Raw = float32x4_t;
    #[inline(always)]
    pub fn load(a: &super::Four) -> Raw {
        // SAFETY: reads the 4 numbers of the array
        unsafe { vld1q_f32(a.as_ptr()) }
    }
    #[inline(always)]
    pub fn store(a: Raw, to: &mut super::Four) {
        // SAFETY: writes the 4 numbers of the array
        unsafe { vst1q_f32(to.as_mut_ptr(), a) }
    }
    #[inline(always)]
    pub fn all(a: f32) -> Raw {
        // SAFETY: every ARM64 CPU has NEON
        unsafe { vdupq_n_f32(a) }
    }
    #[inline(always)]
    pub fn add(a: Raw, b: Raw) -> Raw {
        // SAFETY: every ARM64 CPU has NEON
        unsafe { vaddq_f32(a, b) }
    }
    #[inline(always)]
    pub fn sub(a: Raw, b: Raw) -> Raw {
        // SAFETY: every ARM64 CPU has NEON
        unsafe { vsubq_f32(a, b) }
    }
    #[inline(always)]
    pub fn mul(a: Raw, b: Raw) -> Raw {
        // SAFETY: every ARM64 CPU has NEON
        unsafe { vmulq_f32(a, b) }
    }
    #[inline(always)]
    pub fn flip([a, b, c, d]: [Raw; 4]) -> [Raw; 4] {
        // SAFETY: every ARM64 CPU has NEON
        unsafe {
            let (x, y) = (vzip1q_f32(a, c), vzip1q_f32(b, d));
            let (z, w) = (vzip2q_f32(a, c), vzip2q_f32(b, d));
            [vzip1q_f32(x, y), vzip2q_f32(x, y), vzip1q_f32(z, w), vzip2q_f32(z, w)]
        }
    }
}

#[cfg(not(any(target_arch = "x86_64", target_arch = "aarch64")))]
mod cpu {
    use super::Four;
    use std::array::from_fn;
    pub type Raw = Four;
    pub fn load(a: &Four) -> Raw {
        *a
    }
    pub fn store(a: Raw, to: &mut Four) {
        *to = a;
    }
    pub fn all(a: f32) -> Raw {
        [a; 4]
    }
    pub fn add(a: Raw, b: Raw) -> Raw {
        from_fn(|i| a[i] + b[i])
    }
    pub fn sub(a: Raw, b: Raw) -> Raw {
        from_fn(|i| a[i] - b[i])
    }
    pub fn mul(a: Raw, b: Raw) -> Raw {
        from_fn(|i| a[i] * b[i])
    }
    pub fn flip(a: [Raw; 4]) -> [Raw; 4] {
        from_fn(|i| from_fn(|j| a[j][i]))
    }
}

/// 4 numbers inside the CPU
#[derive(Clone, Copy)]
pub(super) struct V(cpu::Raw);
impl V {
    #[inline(always)]
    pub(super) fn of(a: &Four) -> V {
        V(cpu::load(a))
    }
    /// The same number 4 times
    #[inline(always)]
    pub(super) fn all(a: f32) -> V {
        V(cpu::all(a))
    }
    #[inline(always)]
    pub(super) fn to(self, to: &mut Four) {
        cpu::store(self.0, to);
    }
}
impl Add for V {
    type Output = V;
    #[inline(always)]
    fn add(self, b: V) -> V {
        V(cpu::add(self.0, b.0))
    }
}
impl Sub for V {
    type Output = V;
    #[inline(always)]
    fn sub(self, b: V) -> V {
        V(cpu::sub(self.0, b.0))
    }
}
impl Mul for V {
    type Output = V;
    #[inline(always)]
    fn mul(self, b: V) -> V {
        V(cpu::mul(self.0, b.0))
    }
}
/// Turns rows into columns
#[inline(always)]
pub(super) fn flip(a: [V; 4]) -> [V; 4] {
    cpu::flip(a.map(|a| a.0)).map(V)
}
