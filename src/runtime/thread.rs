//! The number of the present thread. The standard `std::thread::current()` allocates memory on a thread where it is called for the first time,
//! and the file of the plugin then cannot be closed until that thread ends, so it is not used

#[cfg(unix)]
pub(crate) fn id() -> usize {
    unsafe extern "C" {
        fn pthread_self() -> usize; // an integer on Linux, a pointer on macOS. Both have this size
    }
    // SAFETY: it may be called at any time, from any thread
    unsafe { pthread_self() }
}

#[cfg(windows)]
pub(crate) fn id() -> usize {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetCurrentThreadId() -> u32;
    }
    // SAFETY: it may be called at any time, from any thread
    unsafe { GetCurrentThreadId() as usize }
}
