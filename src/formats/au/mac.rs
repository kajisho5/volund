//! The functions borrowed from macOS. An AU host always has them loaded, so they are looked up on the spot when called as an AU.
//! They are not needed for linking, so nothing extra is loaded in CLAP and VST3 hosts

use super::abi::{Answer, Buffers, Event, Time};
use std::ffi::{c_char, c_void};

/// Points to a CoreFoundation object
pub(crate) type Ref = *const c_void;

pub(crate) const UTF8: u32 = 0x0800_0100;
pub(crate) const INT_32: isize = 3; // a 32-bit integer of CFNumber

/// Functions that are looked up by name, and those of which only the place is used (`static`)
macro_rules! borrowed {
    ($all:ident: $(fn $name:ident($($arg:ty),*) $(-> $r:ty)?;)* $(static $place:ident;)*) => {
        #[allow(non_snake_case)] // the names are the same as in macOS
        #[derive(Clone, Copy)]
        pub(crate) struct $all {
            $(pub $name: unsafe extern "C" fn($($arg),*) $(-> $r)?,)*
            $(pub $place: *const ::std::ffi::c_void,)*
        }

        impl $all {
            /// `find` looks up the place from a name. None if even one is not found
            ///
            /// # Safety
            /// What `find` returns is null, or the place of the macOS function or value of that name
            pub(crate) unsafe fn new(find: impl Fn(&::std::ffi::CStr) -> *mut ::std::ffi::c_void) -> Option<Self> {
                let find = |name: &str| {
                    let at = find(::std::ffi::CStr::from_bytes_with_nul(name.as_bytes()).ok()?);
                    (!at.is_null()).then_some(at)
                };
                Some($all {
                    // SAFETY: as the caller promised, it is the function of that name. Its form is written as macOS prescribes
                    $($name: unsafe { std::mem::transmute::<*mut ::std::ffi::c_void, unsafe extern "C" fn($($arg),*) $(-> $r)?>(find(concat!(stringify!($name), "\0"))?) },)*
                    $($place: find(concat!(stringify!($place), "\0"))?.cast_const(),)*
                })
            }
        }
    };
}

#[cfg(target_os = "macos")]
pub(crate) use borrowed;

borrowed! {
    Mac:
    // CoreFoundation
    fn CFRelease(Ref);
    fn CFGetTypeID(Ref) -> usize;
    fn CFStringGetTypeID() -> usize;
    fn CFDataGetTypeID() -> usize;
    fn CFNumberGetTypeID() -> usize;
    fn CFDictionaryGetTypeID() -> usize;
    fn CFStringCreateWithBytes(Ref, *const u8, isize, u32, u8) -> Ref;
    fn CFStringGetLength(Ref) -> isize;
    fn CFStringGetMaximumSizeForEncoding(isize, u32) -> isize;
    fn CFStringGetCString(Ref, *mut c_char, isize, u32) -> u8;
    fn CFDataCreate(Ref, *const u8, isize) -> Ref;
    fn CFDataGetBytePtr(Ref) -> *const u8;
    fn CFDataGetLength(Ref) -> isize;
    fn CFNumberCreate(Ref, isize, *const c_void) -> Ref;
    fn CFNumberGetValue(Ref, isize, *mut c_void) -> u8;
    fn CFArrayCreate(Ref, *const Ref, isize, *const c_void) -> Ref;
    fn CFDictionaryCreate(Ref, *const Ref, *const Ref, isize, *const c_void, *const c_void) -> Ref;
    fn CFDictionaryGetValue(Ref, Ref) -> Ref;
    // AudioToolbox
    fn AudioUnitRender(*mut c_void, *mut u32, *const Time, u32, u32, *mut Buffers) -> Answer;
    fn AudioUnitGetProperty(*mut c_void, u32, u32, u32, *mut c_void, *mut u32) -> Answer;
    fn AUEventListenerNotify(*mut c_void, *mut c_void, *const Event) -> Answer;
    // libdispatch
    fn dispatch_source_create(*const c_void, usize, usize, *const c_void) -> *mut c_void;
    fn dispatch_source_set_event_handler_f(*mut c_void, unsafe extern "C" fn(*mut c_void));
    fn dispatch_source_merge_data(*mut c_void, usize);
    fn dispatch_source_cancel(*mut c_void);
    fn dispatch_set_context(*mut c_void, *mut c_void);
    fn dispatch_set_finalizer_f(*mut c_void, unsafe extern "C" fn(*mut c_void));
    fn dispatch_resume(*mut c_void);
    fn dispatch_release(*mut c_void);

    static kCFTypeArrayCallBacks;
    static kCFTypeDictionaryKeyCallBacks;
    static kCFTypeDictionaryValueCallBacks;
    static _dispatch_main_q;
    static _dispatch_source_type_data_add;
}
// SAFETY: it holds only the places of functions and values that never go away
unsafe impl Send for Mac {}
// SAFETY: the same
unsafe impl Sync for Mac {}

impl Mac {
    /// The one of this Mac. None if something is not found
    #[cfg(target_os = "macos")]
    pub(crate) fn here() -> Option<&'static Self> {
        unsafe extern "C" {
            fn dlopen(path: *const c_char, mode: i32) -> *mut c_void;
            fn dlsym(library: *mut c_void, name: *const c_char) -> *mut c_void;
        }
        const LAZY: i32 = 1;
        const ANYWHERE: *mut c_void = std::ptr::without_provenance_mut(usize::MAX - 1); // looks through everything that is loaded (−2)
        static HERE: std::sync::OnceLock<Option<Mac>> = std::sync::OnceLock::new();
        HERE.get_or_init(|| {
            // SAFETY: both are given text that ends in 0. This only opens again what the host has already loaded
            unsafe {
                // CoreFoundation and libdispatch are found from here too, because AudioToolbox uses them
                let library = dlopen(c"/System/Library/Frameworks/AudioToolbox.framework/AudioToolbox".as_ptr(), LAZY);
                Mac::new(|name| match dlsym(if library.is_null() { ANYWHERE } else { library }, name.as_ptr()) {
                    at if at.is_null() => dlsym(ANYWHERE, name.as_ptr()),
                    at => at,
                })
            }
        })
        .as_ref()
    }

    // ---- Making CoreFoundation objects. The receiver releases every one of them ----

    pub(crate) fn text(&self, text: &str) -> Ref {
        // SAFETY: what is passed lives until the call ends. It is the same all through this impl
        unsafe { (self.CFStringCreateWithBytes)(std::ptr::null(), text.as_ptr(), text.len() as isize, UTF8, 0) }
    }
    pub(crate) fn number(&self, x: u32) -> Ref {
        // SAFETY: the same
        unsafe { (self.CFNumberCreate)(std::ptr::null(), INT_32, (&raw const x).cast()) }
    }
    pub(crate) fn data(&self, x: &[u8]) -> Ref {
        // SAFETY: the same
        unsafe { (self.CFDataCreate)(std::ptr::null(), x.as_ptr(), x.len() as isize) }
    }
    /// What is in the list is released here
    pub(crate) fn list(&self, list: &[Ref]) -> Ref {
        // SAFETY: the same
        let made = unsafe { (self.CFArrayCreate)(std::ptr::null(), list.as_ptr(), list.len() as isize, self.kCFTypeArrayCallBacks) };
        self.release(list);
        made
    }
    /// A dictionary of names and values. The values are released here
    pub(crate) fn table<const N: usize>(&self, rows: [(&str, Ref); N]) -> Ref {
        let (keys, values) = (rows.map(|row| self.text(row.0)), rows.map(|row| row.1));
        // SAFETY: the same
        let made = unsafe {
            let (key_calls, value_calls) = (self.kCFTypeDictionaryKeyCallBacks, self.kCFTypeDictionaryValueCallBacks);
            (self.CFDictionaryCreate)(std::ptr::null(), keys.as_ptr(), values.as_ptr(), N as isize, key_calls, value_calls)
        };
        self.release(&keys);
        self.release(&values);
        made
    }
    fn release(&self, list: &[Ref]) {
        for one in list.iter().filter(|one| !one.is_null()) {
            // SAFETY: made by ourselves
            unsafe { (self.CFRelease)(*one) };
        }
    }

    // ---- Reading ----

    /// # Safety
    /// `thing` is null or a CoreFoundation object. It is the same all through this impl
    unsafe fn is(&self, thing: Ref, kind: unsafe extern "C" fn() -> usize) -> bool {
        // SAFETY: as the caller promised
        !thing.is_null() && unsafe { (self.CFGetTypeID)(thing) == kind() }
    }
    pub(crate) unsafe fn text_of(&self, thing: Ref) -> Option<String> {
        // SAFETY: as the caller promised
        unsafe {
            if !self.is(thing, self.CFStringGetTypeID) {
                return None;
            }
            let most = (self.CFStringGetMaximumSizeForEncoding)((self.CFStringGetLength)(thing), UTF8);
            let mut bytes = vec![0_u8; usize::try_from(most).ok()?.checked_add(1)?];
            if (self.CFStringGetCString)(thing, bytes.as_mut_ptr().cast(), bytes.len() as isize, UTF8) == 0 {
                return None;
            }
            bytes.truncate(bytes.iter().position(|byte| *byte == 0)?);
            String::from_utf8(bytes).ok()
        }
    }
    pub(crate) unsafe fn number_of(&self, thing: Ref) -> Option<u32> {
        let mut x = 0_u32;
        // SAFETY: as the caller promised. 32 bits can be written to x
        unsafe { (self.is(thing, self.CFNumberGetTypeID) && (self.CFNumberGetValue)(thing, INT_32, (&raw mut x).cast()) != 0).then_some(x) }
    }
    pub(crate) unsafe fn data_of(&self, thing: Ref) -> Option<Vec<u8>> {
        // SAFETY: as the caller promised
        unsafe {
            let is_data = self.is(thing, self.CFDataGetTypeID);
            is_data.then(|| super::list((self.CFDataGetBytePtr)(thing), (self.CFDataGetLength)(thing).max(0) as usize).to_vec())
        }
    }
    /// Looks something up in a dictionary. null if it is not a dictionary or has no such thing. What is returned can be used only while the dictionary lives
    pub(crate) unsafe fn find(&self, table: Ref, key: &str) -> Ref {
        // SAFETY: as the caller promised
        unsafe {
            if !self.is(table, self.CFDictionaryGetTypeID) {
                return std::ptr::null();
            }
            let key = self.text(key);
            let found = (self.CFDictionaryGetValue)(table, key);
            self.release(&[key]);
            found
        }
    }
}
