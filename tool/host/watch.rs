//! Watches while the plug-in is being called: for memory allocated inside the functions of the audio thread, and for calls that never end

use std::cell::Cell;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicI64, AtomicU64, Ordering::Relaxed};
use std::time::Instant;

thread_local! {
    static AUDIO: Cell<bool> = const { Cell::new(false) };
}
static BEGAN: AtomicI64 = AtomicI64::new(0); // 0 when no call is running
static TAKEN: AtomicU64 = AtomicU64::new(0);
static FREED: AtomicU64 = AtomicU64::new(0);
static LIVE: AtomicI64 = AtomicI64::new(0);

/// The nanoseconds since the start, plus 1
fn now() -> i64 {
    static START: OnceLock<Instant> = OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_nanos() as i64 + 1
}

/// Kept only while one function of the plug-in is being called
pub struct Call(());
impl Call {
    pub fn new() -> Self {
        BEGAN.store(now(), Relaxed);
        Call(())
    }
    /// A function that is called on the audio thread
    pub fn audio() -> Self {
        let call = Self::new();
        AUDIO.set(true);
        call
    }
}
impl Drop for Call {
    fn drop(&mut self) {
        AUDIO.set(false);
        BEGAN.store(0, Relaxed);
    }
}

/// The seconds since the current call began. Can be asked from any thread
pub fn stuck_seconds() -> f64 {
    match BEGAN.load(Relaxed) {
        0 => 0.0,
        began => (now() - began) as f64 * 1e-9,
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Heap {
    pub taken: u64, // how many times memory was allocated during Call::audio()
    pub freed: u64,
    pub live: i64, // the number of bytes in use now (wherever they were allocated)
}
pub fn heap() -> Heap {
    Heap { taken: TAKEN.load(Relaxed), freed: FREED.load(Relaxed), live: LIVE.load(Relaxed) }
}

/// How much CPU this thread has used. The unit differs between systems, so it is only used for ratios
#[cfg(unix)]
pub fn thread_time() -> u64 {
    #[repr(C)]
    struct Time {
        seconds: i64,
        nanoseconds: i64,
    }
    unsafe extern "C" {
        fn clock_gettime(clock: i32, to: *mut Time) -> i32;
    }
    const THREAD: i32 = if cfg!(target_os = "macos") { 16 } else { 3 }; // CLOCK_THREAD_CPUTIME_ID
    let mut time = Time { seconds: 0, nanoseconds: 0 };
    // SAFETY: the same layout as timespec on a 64-bit system
    unsafe { clock_gettime(THREAD, &mut time) };
    time.seconds as u64 * 1_000_000_000 + time.nanoseconds as u64
}
#[cfg(windows)]
pub fn thread_time() -> u64 {
    unsafe extern "system" {
        fn GetCurrentThread() -> *mut std::ffi::c_void;
        fn QueryThreadCycleTime(thread: *mut std::ffi::c_void, to: *mut u64) -> i32;
    }
    let mut time = 0;
    // SAFETY: the place to write to exists until the call is over
    unsafe { QueryThreadCycleTime(GetCurrentThread(), &mut time) };
    time
}

#[cfg(all(target_os = "linux", target_env = "gnu"))]
pub use counted::is_watched as heap_is_watched;
/// On this system they cannot be counted yet
#[cfg(not(all(target_os = "linux", target_env = "gnu")))]
pub fn heap_is_watched() -> bool {
    false
}

/// When the executable has functions with the same names, plug-ins loaded later and the parts of the system use these too
#[cfg(all(target_os = "linux", target_env = "gnu"))]
mod counted {
    use super::{AUDIO, FREED, LIVE, Relaxed, TAKEN};
    use std::ffi::{CStr, c_char, c_int, c_void};

    const INVALID: c_int = 22; // EINVAL
    const NO_MEMORY: c_int = 12; // ENOMEM

    unsafe extern "C" {
        fn __libc_malloc(n: usize) -> *mut c_void;
        fn __libc_calloc(n: usize, size: usize) -> *mut c_void;
        fn __libc_realloc(old: *mut c_void, n: usize) -> *mut c_void;
        fn __libc_memalign(align: usize, n: usize) -> *mut c_void;
        fn __libc_free(p: *mut c_void);
        fn malloc_usable_size(p: *mut c_void) -> usize;
        fn dlsym(library: *mut c_void, name: *const c_char) -> *mut c_void;
    }

    /// Does the plug-in use the malloc below too?
    pub fn is_watched() -> bool {
        const NAME: &CStr = c"malloc";
        // SAFETY: null is the rule for "search all of them, in the order they were loaded"
        unsafe { dlsym(std::ptr::null_mut(), NAME.as_ptr()) }.addr() == malloc as *const () as usize
    }

    /// # Safety
    /// `p` is null, or was allocated just now
    unsafe fn took(p: *mut c_void) -> *mut c_void {
        if !p.is_null() {
            // SAFETY: as the caller promised
            LIVE.fetch_add(unsafe { malloc_usable_size(p) } as i64, Relaxed);
            if AUDIO.get() {
                TAKEN.fetch_add(1, Relaxed);
            }
        }
        p
    }
    /// # Safety
    /// `p` is null, or has not been given back yet
    unsafe fn gives(p: *mut c_void) {
        if !p.is_null() {
            // SAFETY: as the caller promised
            LIVE.fetch_sub(unsafe { malloc_usable_size(p) } as i64, Relaxed);
            if AUDIO.get() {
                FREED.fetch_add(1, Relaxed);
            }
        }
    }

    // SAFETY (all below): the same names, the same types and the same promises as the standard functions of C. Inside, they only count and then call those of glibc
    #[unsafe(no_mangle)]
    unsafe extern "C" fn malloc(n: usize) -> *mut c_void {
        // SAFETY: as written above
        unsafe { took(__libc_malloc(n)) }
    }
    #[unsafe(no_mangle)]
    unsafe extern "C" fn calloc(n: usize, size: usize) -> *mut c_void {
        // SAFETY: as written above
        unsafe { took(__libc_calloc(n, size)) }
    }
    #[unsafe(no_mangle)]
    unsafe extern "C" fn memalign(align: usize, n: usize) -> *mut c_void {
        // SAFETY: as written above
        unsafe { took(__libc_memalign(align, n)) }
    }
    #[unsafe(no_mangle)]
    unsafe extern "C" fn aligned_alloc(align: usize, n: usize) -> *mut c_void {
        // SAFETY: as written above
        unsafe { memalign(align, n) }
    }
    #[unsafe(no_mangle)]
    unsafe extern "C" fn posix_memalign(out: *mut *mut c_void, align: usize, n: usize) -> c_int {
        if !align.is_power_of_two() || !align.is_multiple_of(size_of::<*mut c_void>()) {
            return INVALID;
        }
        // SAFETY: as written above
        unsafe {
            let p = memalign(align, n);
            if p.is_null() {
                return NO_MEMORY;
            }
            out.write(p);
        }
        0
    }
    #[unsafe(no_mangle)]
    unsafe extern "C" fn realloc(old: *mut c_void, n: usize) -> *mut c_void {
        // SAFETY: as written above
        unsafe {
            gives(old);
            took(__libc_realloc(old, n))
        }
    }
    #[unsafe(no_mangle)]
    unsafe extern "C" fn free(p: *mut c_void) {
        // SAFETY: as written above
        unsafe {
            gives(p);
            __libc_free(p);
        }
    }
}
