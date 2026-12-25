//! Looks at a row of sound all at once.
//! Laying all the bits without the sign over each other (OR) shows this: 0 is silence, and below LOUD all are below 2.0 (no NaN and no ∞)

use crate::effect::GRID;

const SIGN: u32 = 0x8000_0000;
pub(crate) const LOUD: u32 = 0x4000_0000; // the bits of a size of 2.0
const INFINITY: u32 = 0x7F80_0000; // from here up it is ∞ or NaN

/// Copies and looks. If the 32 values were carried around as an array, it would be taken apart into single reads and writes and get slow
///
/// # Safety
/// `to.len()` values from `from` can be read. They do not overlap `to`
#[inline(always)]
pub(crate) unsafe fn copy_bits(from: *const f32, to: &mut [f32]) -> u32 {
    let (from, bytes) = (from.cast::<u8>(), to.as_mut_ptr().cast::<u8>()); // copied as bytes, so that it can also be read from a place that is not aligned
    // SAFETY: as the caller promised. Nearly always the length is exactly GRID, so only for that case is the length fixed
    unsafe {
        if to.len() == GRID {
            from.copy_to_nonoverlapping(bytes, GRID * size_of::<f32>());
        } else {
            from.copy_to_nonoverlapping(bytes, size_of_val(to));
        }
    }
    bits_of(to)
}

/// Looks at one cell
///
/// # Safety
/// GRID values from `from` can be read
#[inline(always)]
pub(crate) unsafe fn read_bits(from: *const f32) -> u32 {
    // SAFETY: as the caller promised. It can also be read from a place that is not aligned
    bits_of(&unsafe { from.cast::<[f32; GRID]>().read_unaligned() })
}

#[inline(always)]
pub(crate) fn bits_of(x: &[f32]) -> u32 {
    // Laid over each other in 4 separate columns. With a single column, the compiler may not compute them together
    let (fours, rest) = x.as_chunks::<4>();
    let mut all = [0; 4];
    for four in fours {
        for (all, v) in all.iter_mut().zip(four) {
            *all |= v.to_bits();
        }
    }
    rest.iter().fold(all[0] | all[1] | all[2] | all[3], |all, v| all | v.to_bits()) & !SIGN
}

/// A check of the values one by one, used only when it was LOUD or more
#[cold]
#[inline(never)]
pub(crate) fn has_broken(x: &[f32]) -> bool {
    x.iter().any(|v| v.to_bits() & !SIGN >= INFINITY)
}

#[cold]
#[inline(never)]
pub(crate) fn remove_broken(x: &mut [f32]) {
    for v in x {
        if v.to_bits() & !SIGN >= INFINITY {
            *v = 0.0;
        }
    }
}

/// Makes it the average with `other`. For when the main input is mono and the side-chain is stereo
///
/// # Safety
/// `x.len()` values from `other` can be read
pub(crate) unsafe fn average(other: *const f32, x: &mut [f32]) -> u32 {
    let mut all = 0;
    for (i, v) in x.iter_mut().enumerate() {
        // SAFETY: i is below x.len()
        let o = unsafe { other.add(i).read_unaligned() };
        let bits = o.to_bits() & !SIGN;
        *v = 0.5 * (*v + if bits < INFINITY { o } else { 0.0 });
        all |= bits;
    }
    all
}
