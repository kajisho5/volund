//! What is asked of the CPU for speed. Even if it does nothing, the results are the same

use crate::memory::CACHE_LINE;

/// Fetches what will be touched next while the present computing goes on, so as not to wait in line for memory that has not been touched for a while
#[inline]
pub(crate) fn fetch<T>(next: &[T]) {
    let at = next.as_ptr().cast::<i8>();
    for i in (0..size_of_val(next)).step_by(CACHE_LINE) {
        let at = at.wrapping_add(i);
        #[cfg(target_arch = "x86_64")]
        // SAFETY: only asks for a fetch; reads and writes nothing
        unsafe {
            std::arch::x86_64::_mm_prefetch::<{ std::arch::x86_64::_MM_HINT_T0 }>(at);
        }
        #[cfg(target_arch = "aarch64")]
        // SAFETY: only asks for a fetch; reads and writes nothing
        unsafe {
            std::arch::asm!("prfm pstl1keep, [{}]", in(reg) at, options(nostack, preserves_flags, readonly));
        }
    }
}
