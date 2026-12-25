//! Counts whether the audio thread allocates or frees memory

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

thread_local! {
    static WATCHING: Cell<bool> = const { Cell::new(false) };
    static CALLS: Cell<usize> = const { Cell::new(0) };
}

struct Counting;

fn count() {
    // close to the end of a thread, it may no longer be readable
    let _ = WATCHING.try_with(|on| {
        if on.get() {
            let _ = CALLS.try_with(|calls| calls.set(calls.get() + 1));
        }
    });
}

// SAFETY: all of them hand over to the standard one as it is
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        count();
        // SAFETY: as the caller promised. The same for the 3 below
        unsafe { System.alloc(layout) }
    }
    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        count();
        // SAFETY: the same
        unsafe { System.alloc_zeroed(layout) }
    }
    unsafe fn realloc(&self, at: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        count();
        // SAFETY: the same
        unsafe { System.realloc(at, layout, size) }
    }
    unsafe fn dealloc(&self, at: *mut u8, layout: Layout) {
        count();
        // SAFETY: the same
        unsafe { System.dealloc(at, layout) };
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

/// While this is there, the allocations and frees of this thread are counted
pub(super) struct NoMemory(());

impl NoMemory {
    pub(super) fn new() -> Self {
        WATCHING.set(true);
        stop(false);
        NoMemory(())
    }
}
impl Drop for NoMemory {
    fn drop(&mut self) {
        stop(true);
        WATCHING.set(false);
    }
}

// ---- Tells the test that counts instructions (cost.rs) where sound processing starts and ends ----

thread_local! {
    static SKIP: Cell<Option<usize>> = const { Cell::new(None) }; // how many more times to pass without telling
}
/// On this thread, stops at every start and end after the first `skip` times
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
pub(super) fn stops(skip: usize) {
    SKIP.set(Some(skip));
}
fn stop(ends: bool) {
    match SKIP.get() {
        None => {}
        Some(0) => {
            #[cfg(target_os = "linux")]
            {
                unsafe extern "C" {
                    fn raise(signal: i32) -> i32;
                }
                // SAFETY: the parent that is counting lets it go on right away
                unsafe { raise(19) }; // SIGSTOP
            }
        }
        Some(left) => SKIP.set(Some(left - usize::from(ends))),
    }
}

/// The number counted on this thread
pub(super) fn calls() -> usize {
    CALLS.get()
}
