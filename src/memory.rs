//! Buffers for the audio state

use std::alloc::{Layout, alloc_zeroed, dealloc};
use std::ops::{Deref, DerefMut};
use std::ptr::NonNull;

/// The unit in which the CPU fetches memory
pub(crate) const CACHE_LINE: usize = 64;

/// There is not enough memory. During `prepare()`, the host is told that it cannot start
#[derive(Debug)]
pub(crate) struct NoMemory;

/// The numbers that can go into a [`Buffer`]
///
/// # Safety
/// Only for types that can read all bits 0 as a correct value
#[diagnostic::on_unimplemented(message = "`{Self}` cannot go into a `buffer`", label = "only numbers and arrays of numbers can")]
pub unsafe trait Number: Copy + Send + Sync + 'static {}

macro_rules! numbers {
    ($($t:ty)*) => { $(
        // SAFETY: all bits 0 is the number 0
        unsafe impl Number for $t {}
    )* };
}
numbers!(f32 f64 i8 i16 i32 i64 u8 u16 u32 u64 usize isize);
// SAFETY: the type of the elements may be all 0
unsafe impl<T: Number, const N: usize> Number for [T; N] {}

/// A row of numbers of fixed length that starts at 0. Used as a slice.
/// For a large one, the OS assigns no memory until it is touched. Made with [`Setup::buffer`](crate::Setup::buffer)
pub struct Buffer<T: Number> {
    at: NonNull<T>, // the start, aligned to CACHE_LINE
    len: usize,
    block: Option<(NonNull<u8>, Layout)>, // the place the OS gave. None if the length is 0
}

impl<T: Number> Buffer<T> {
    pub(crate) fn new(len: usize) -> Result<Self, NoMemory> {
        const { assert!(align_of::<T>() <= CACHE_LINE) };
        let bytes = len.checked_mul(size_of::<T>()).ok_or(NoMemory)?;
        if bytes == 0 {
            return Ok(Buffer { at: NonNull::dangling(), len, block: None });
        }
        // Asked for an alignment above 16, the standard allocator writes 0 everywhere (and so uses all the memory). Ask for a little more and move the start instead
        let layout = bytes.checked_add(CACHE_LINE).and_then(|all| Layout::from_size_align(all, 16).ok()).ok_or(NoMemory)?;
        // SAFETY: the size is not 0
        let raw = NonNull::new(unsafe { alloc_zeroed(layout) }).ok_or(NoMemory)?;
        let shift = raw.as_ptr().align_offset(CACHE_LINE);
        assert!(shift < CACHE_LINE);
        // SAFETY: the start moves only within the CACHE_LINE extra bytes, so `bytes` bytes remain after it
        let at = unsafe { raw.add(shift) }.cast::<T>();
        Ok(Buffer { at, len, block: Some((raw, layout)) })
    }
}

impl<T: Number> Default for Buffer<T> {
    /// Length 0
    fn default() -> Self {
        Buffer { at: NonNull::dangling(), len: 0, block: None }
    }
}

impl<T: Number> Drop for Buffer<T> {
    fn drop(&mut self) {
        if let Some((raw, layout)) = self.block {
            // SAFETY: a place that new() got with the same size
            unsafe { dealloc(raw.as_ptr(), layout) }
        }
    }
}

impl<T: Number> Deref for Buffer<T> {
    type Target = [T];
    #[inline]
    fn deref(&self) -> &[T] {
        // SAFETY: only this Buffer has the len elements from `at`, and they are all 0 or correct values
        unsafe { std::slice::from_raw_parts(self.at.as_ptr(), self.len) }
    }
}

impl<T: Number> DerefMut for Buffer<T> {
    #[inline]
    fn deref_mut(&mut self) -> &mut [T] {
        // SAFETY: the same as deref(). With &mut self, nobody else can see it
        unsafe { std::slice::from_raw_parts_mut(self.at.as_ptr(), self.len) }
    }
}

// SAFETY: the place is its own, and the numbers in it may go to another thread
unsafe impl<T: Number> Send for Buffer<T> {}
// SAFETY: through & it can only be read
unsafe impl<T: Number> Sync for Buffer<T> {}
