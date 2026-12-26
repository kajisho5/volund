//! Windows: the start and the end of a DLL. Usually the parts of Visual C++ take care of this.
//! The names are used only inside this library and cannot be seen from outside

use std::arch::global_asm;
use std::ffi::c_void;
use std::hint::black_box;
use std::mem::transmute;
use std::ptr::null_mut;
use std::sync::atomic::{AtomicPtr, AtomicUsize, Ordering};

// The instruction that goes on at another place
#[cfg(target_arch = "x86_64")]
macro_rules! jump { () => { "jmp" }; }
#[cfg(target_arch = "aarch64")]
macro_rules! jump { () => { "b" }; }

// ---- When the file is loaded and unloaded ----

/// The address of a function without arguments. Empty if there is none
type Call = Option<unsafe extern "C" fn()>;

const MOST: usize = 32; // how many atexit can always remember, as set by the C standard
static AT_END: [AtomicPtr<c_void>; MOST] = [const { AtomicPtr::new(null_mut()) }; MOST];
static COUNT: AtomicUsize = AtomicUsize::new(0);

/// atexit. Remembers what to call when the DLL is unloaded. With this, the standard library takes back what it asked of the OS for cleaning up threads
extern "C" fn at_end(call: unsafe extern "C" fn()) -> i32 {
    let Some(place) = AT_END.get(COUNT.fetch_add(1, Ordering::Relaxed)) else { return 1 };
    place.store(call as *mut c_void, Ordering::Release);
    0
}

/// Calls what is to be called at the start
fn begin() {
    unsafe extern "C" {
        static volund_starts: Call;
        static volund_starts_end: Call;
    }
    let (mut next, end) = (black_box(&raw const volund_starts), black_box(&raw const volund_starts_end));
    while next < end {
        // SAFETY: between the two marks there are only addresses of functions to call at the start of the file. The gaps are 0
        if let Some(call) = unsafe { *next } {
            // SAFETY: whoever put it there made it to be called once, at the start
            unsafe { call() };
        }
        next = next.wrapping_add(1);
    }
}
/// Calls what atexit remembered, the last one first
///
/// # Safety
/// No other thread is in the code of this file any more
unsafe fn finish() {
    for place in AT_END.iter().rev() {
        // SAFETY: a function that at_end put in, or empty
        let call: Call = unsafe { transmute(place.swap(null_mut(), Ordering::Acquire)) };
        if let Some(call) = call {
            // SAFETY: as the caller promised
            unsafe { call() };
        }
    }
}

/// Windows calls it when the DLL is loaded and unloaded, and when a thread starts and ends
///
/// # Safety
/// Only Windows calls it
unsafe extern "system" fn load(_dll: *mut c_void, reason: u32, is_exiting: *mut c_void) -> i32 {
    const UNLOAD: u32 = 0;
    const LOAD: u32 = 1;
    if reason == LOAD {
        begin();
    }
    // When the whole DAW is ending, nothing is cleaned up. The other threads have been stopped halfway
    if reason == UNLOAD && is_exiting.is_null() {
        // SAFETY: the DLL is being unloaded, so no other thread is in here any more
        unsafe { finish() };
    }
    1
}

/// Where Windows starts a program that runs the product without a host
///
/// # Safety
/// Only Windows calls it, once
#[cfg(volund_app)]
unsafe extern "system" fn start() -> ! {
    unsafe extern "C" {
        fn main(count: i32, words: *const *const u8) -> i32; // made by rustc. The standard library asks Windows for the command line by itself
    }
    unsafe extern "system" {
        fn ExitProcess(code: u32) -> !;
    }
    begin();
    // SAFETY: called once, after everything that belongs before it. When it has returned, only threads of Windows are left
    unsafe {
        let code = main(0, null_mut::<*const u8>());
        finish();
        ExitProcess(code as u32)
    }
}
#[cfg(volund_app)]
global_asm!(".globl mainCRTStartup", "mainCRTStartup:", concat!(jump!(), " {start}"), start = sym start);

// ---- What the linker and the compiler look up by name ----

// Within the same section, things are ordered by the letters after the "$". What other parts put there goes between the marks of start and end
global_asm!(
    ".globl _DllMainCRTStartup", "_DllMainCRTStartup:", concat!(jump!(), " {load}"),
    ".globl atexit", "atexit:", concat!(jump!(), " {at_end}"),
    // The functions to call at the start of the DLL
    ".section .CRT$XCA,\"dr\"", ".globl volund_starts", ".p2align 3", "volund_starts: .quad 0",
    ".section .CRT$XCZ,\"dr\"", ".globl volund_starts_end", ".p2align 3", "volund_starts_end: .quad 0",
    // The functions Windows calls when a thread starts and ends. The end is told with 0
    ".section .CRT$XLA,\"dr\"", ".p2align 3", "volund_calls: .quad 0",
    ".section .CRT$XLZ,\"dr\"", ".p2align 3", ".quad 0",
    // The initial values of the variables that each thread has
    ".section .tls,\"dw\"", ".p2align 3", "volund_tls: .quad 0",
    ".section .tls$ZZZ,\"dw\"", ".p2align 3", "volund_tls_end: .quad 0",
    // The number for using them. Windows writes it when loading
    ".data", ".globl _tls_index", ".p2align 3", "_tls_index: .quad 0",
    // The table that tells Windows the 3 places above
    ".section .rdata,\"dr\"", ".globl _tls_used", ".p2align 3",
    "_tls_used: .quad volund_tls, volund_tls_end, _tls_index, volund_calls + 8, 0",
    // The mark that says floating point is used
    ".globl _fltused", "_fltused: .long 0x9875",
    // Where it points when a panic borrows the form of a C++ exception. The contents are not used
    ".globl \"??_7type_info@@6B@\"", ".p2align 3", "\"??_7type_info@@6B@\": .quad 0",
    ".text",
    load = sym load,
    at_end = sym at_end,
);

// Called at the head of a function that takes more than 4 KB on the stack. Touches it page by page so that Windows extends the stack.
// The size to take is in rax. The registers that were used are put back
#[cfg(target_arch = "x86_64")]
global_asm!(
    ".globl __chkstk", "__chkstk:",
    "push rcx", "push rax",
    "lea rcx, [rsp + 24]", // the end of the caller's stack
    "2:", "cmp rax, 0x1000", "jb 3f",
    "sub rcx, 0x1000", "test [rcx], rcx", "sub rax, 0x1000", "jmp 2b",
    "3:", "sub rcx, rax", "test [rcx], rcx",
    "pop rax", "pop rcx", "ret",
);
// The size is in x15, counted in units of 16 bytes. By convention, x16 and x17 may be overwritten
#[cfg(target_arch = "aarch64")]
global_asm!(
    ".globl __chkstk", "__chkstk:",
    "lsl x16, x15, #4", "mov x17, sp",
    "2:", "sub x17, x17, #0x1000", "subs x16, x16, #0x1000", "ldr xzr, [x17]", "b.gt 2b",
    "ret",
);
