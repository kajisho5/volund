//! macOS から借りる関数。AU のホストなら必ず読み込んでいるので、AU として呼ばれたときに、その場で探す。
//! つなぐときには要らないので、CLAP と VST3 のホストでは、何も余計に読み込まれない

use super::abi::{Answer, Buffers, Event, Time};
use std::ffi::{c_char, c_void};

/// CoreFoundation の物を指す
pub(crate) type Ref = *const c_void;

pub(crate) const UTF8: u32 = 0x0800_0100;
pub(crate) const INT_32: isize = 3; // CFNumber の、32 ビットの整数

/// 名前で探す関数と、場所だけを使うもの（`static`）
macro_rules! borrowed {
    ($all:ident: $(fn $name:ident($($arg:ty),*) $(-> $r:ty)?;)* $(static $place:ident;)*) => {
        #[allow(non_snake_case)] // 名前は、macOS のものと同じ
        #[derive(Clone, Copy)]
        pub(crate) struct $all {
            $(pub $name: unsafe extern "C" fn($($arg),*) $(-> $r)?,)*
            $(pub $place: *const ::std::ffi::c_void,)*
        }

        impl $all {
            /// `find` は、名前から場所を探す。1 つでも見つからなければ None
            ///
            /// # Safety
            /// `find` が返すものは、null か、その名前の、macOS の関数や値の場所であること
            pub(crate) unsafe fn new(find: impl Fn(&::std::ffi::CStr) -> *mut ::std::ffi::c_void) -> Option<Self> {
                let find = |name: &str| {
                    let at = find(::std::ffi::CStr::from_bytes_with_nul(name.as_bytes()).ok()?);
                    (!at.is_null()).then_some(at)
                };
                Some($all {
                    // SAFETY: 呼ぶ側の約束どおり、その名前の関数。形は、macOS の決まりのとおりに書いてある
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
// SAFETY: 中にあるのは、いつまでもある関数と値の場所だけ
unsafe impl Send for Mac {}
// SAFETY: 同じ
unsafe impl Sync for Mac {}

impl Mac {
    /// この Mac のもの。見つからないものがあれば None
    #[cfg(target_os = "macos")]
    pub(crate) fn here() -> Option<&'static Self> {
        unsafe extern "C" {
            fn dlopen(path: *const c_char, mode: i32) -> *mut c_void;
            fn dlsym(library: *mut c_void, name: *const c_char) -> *mut c_void;
        }
        const LAZY: i32 = 1;
        const ANYWHERE: *mut c_void = std::ptr::without_provenance_mut(usize::MAX - 1); // 読み込み済みのもの全部から探す（−2）
        static HERE: std::sync::OnceLock<Option<Mac>> = std::sync::OnceLock::new();
        HERE.get_or_init(|| {
            // SAFETY: どちらも、終わりに 0 のある文字を渡す。ホストが読み込み済みのものを、もう一度開くだけ
            unsafe {
                // CoreFoundation と libdispatch も、AudioToolbox が使っているので、ここから見つかる
                let library = dlopen(c"/System/Library/Frameworks/AudioToolbox.framework/AudioToolbox".as_ptr(), LAZY);
                Mac::new(|name| match dlsym(if library.is_null() { ANYWHERE } else { library }, name.as_ptr()) {
                    at if at.is_null() => dlsym(ANYWHERE, name.as_ptr()),
                    at => at,
                })
            }
        })
        .as_ref()
    }

    // ---- CoreFoundation の物を作る。どれも、受け取ったほうが放す ----

    pub(crate) fn text(&self, text: &str) -> Ref {
        // SAFETY: 渡すものは、呼び終わるまで生きている。この impl の中は、どれも同じ
        unsafe { (self.CFStringCreateWithBytes)(std::ptr::null(), text.as_ptr(), text.len() as isize, UTF8, 0) }
    }
    pub(crate) fn number(&self, x: u32) -> Ref {
        // SAFETY: 同じ
        unsafe { (self.CFNumberCreate)(std::ptr::null(), INT_32, (&raw const x).cast()) }
    }
    pub(crate) fn data(&self, x: &[u8]) -> Ref {
        // SAFETY: 同じ
        unsafe { (self.CFDataCreate)(std::ptr::null(), x.as_ptr(), x.len() as isize) }
    }
    /// 並びの中のものは、こちらで放す
    pub(crate) fn list(&self, list: &[Ref]) -> Ref {
        // SAFETY: 同じ
        let made = unsafe { (self.CFArrayCreate)(std::ptr::null(), list.as_ptr(), list.len() as isize, self.kCFTypeArrayCallBacks) };
        self.release(list);
        made
    }
    /// 名前と中身の表。中身は、こちらで放す
    pub(crate) fn table<const N: usize>(&self, rows: [(&str, Ref); N]) -> Ref {
        let (keys, values) = (rows.map(|row| self.text(row.0)), rows.map(|row| row.1));
        // SAFETY: 同じ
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
            // SAFETY: 自分で作ったもの
            unsafe { (self.CFRelease)(*one) };
        }
    }

    // ---- 読む ----

    /// # Safety
    /// `thing` は、null か、CoreFoundation の物であること。この impl の中は、どれも同じ
    unsafe fn is(&self, thing: Ref, kind: unsafe extern "C" fn() -> usize) -> bool {
        // SAFETY: 呼ぶ側の約束どおり
        !thing.is_null() && unsafe { (self.CFGetTypeID)(thing) == kind() }
    }
    pub(crate) unsafe fn text_of(&self, thing: Ref) -> Option<String> {
        // SAFETY: 呼ぶ側の約束どおり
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
        // SAFETY: 呼ぶ側の約束どおり。x には、32 ビット書ける
        unsafe { (self.is(thing, self.CFNumberGetTypeID) && (self.CFNumberGetValue)(thing, INT_32, (&raw mut x).cast()) != 0).then_some(x) }
    }
    pub(crate) unsafe fn data_of(&self, thing: Ref) -> Option<Vec<u8>> {
        // SAFETY: 呼ぶ側の約束どおり
        unsafe {
            let is_data = self.is(thing, self.CFDataGetTypeID);
            is_data.then(|| super::list((self.CFDataGetBytePtr)(thing), (self.CFDataGetLength)(thing).max(0) as usize).to_vec())
        }
    }
    /// 表から引く。表でないか、なければ null。返したものは、表が生きている間だけ使える
    pub(crate) unsafe fn find(&self, table: Ref, key: &str) -> Ref {
        // SAFETY: 呼ぶ側の約束どおり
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
