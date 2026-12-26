//! The DSP parts for programs that are not VOLUND products: what `volund.h` declares (docs/spec.md, chapter 24).
//!
//! It is compiled for `volund library`, and for a product whose sound is in another language. In a product the functions cannot be seen from
//! outside, and those that its core does not call are left out when linking.
//! The header (tool/library.h) is written from the tables here, and src/tests/library.rs stops when the two differ

#![allow(non_camel_case_types, reason = "the names are those in the header")]

mod held;
mod level;
mod measure;
mod motion;
mod room;
mod shape;
mod tone;
mod voice;

use crate::foreign::{WiredSetup, WiredTransport};
use std::ffi::{c_char, c_void};

pub type volund_setup = WiredSetup;
pub type volund_transport = WiredTransport;

/// Gives a function its name in C, for the core of this product only
#[cfg(volund_parts)]
macro_rules! inside {
    ($name:ident) => {
        #[cfg(target_arch = "x86_64")]
        crate::math::names::named!(stringify!($name), "jmp {}", sym $name);
        #[cfg(target_arch = "aarch64")]
        crate::math::names::named!(stringify!($name), "b {}", sym $name);
    };
}
#[cfg(not(volund_parts))]
macro_rules! inside {
    ($name:ident) => {};
}
pub(crate) use inside;

/// Shows functions to C, and keeps what they look like for the header
macro_rules! shown {
    (
        $(#![doc = $title:literal])*
        parts { $(#[doc = $say:literal] type $part:ident = $rust:ty;)* }
        $($(#[doc = $doc:literal])* fn $name:ident($($arg:ident: $type:ty),* $(,)?) $(-> $out:ty)? { $($body:tt)* })*
    ) => {
        $(#[doc = $say] pub type $part = $rust;)*
        $(
            $(#[doc = $doc])*
            #[cfg_attr(volund_library, unsafe(no_mangle))]
            pub unsafe extern "C" fn $name($($arg: $type),*) $(-> $out)? {
                // SAFETY: what the header asks for: every pointer to a part is NULL or a living one that nobody else uses now, and every other
                // pointer is NULL or has room for as many numbers as the header says
                #[allow(unused_unsafe)]
                unsafe { $($body)* }
            }
            $crate::library::inside!($name);
        )*
        /// Calls every function with nothing: NULL and small numbers
        #[cfg(test)]
        fn call_with_nothing() {
            $(
                // SAFETY: the header allows NULL everywhere
                let _ = unsafe { $name($(<$type as super::Nothing>::NOTHING),*) };
            )*
        }
        #[cfg(test)]
        pub(super) const SHOWN: super::Shown = super::Shown {
            call_with_nothing,
            title: &[$($title),*],
            parts: &[$((stringify!($part), $say)),*],
            functions: &[$(super::Function {
                name: stringify!($name),
                doc: &[$($doc),*],
                args: &[$((stringify!($arg), stringify!($type))),*],
                out: concat!("", $(stringify!($out))?),
            }),*],
        };
    };
}
use shown;

/// `volund_follow()` of build/core.h, which is not in volund.h: only a core has a context
///
/// # Safety
/// `part` is as everywhere here, and `cx` is what the core was given
#[cfg(any(test, volund_parts))]
pub unsafe extern "C" fn volund_follow(part: *mut c_void, cx: *const crate::foreign::WiredContext) {
    // SAFETY: the promise of this function
    unsafe {
        let cx = crate::foreign::inside(cx);
        held::begin(part, cx.grid(), *cx.transport());
    }
}
inside!(volund_follow);

/// One chapter of the header
#[cfg(test)]
pub(crate) struct Shown {
    pub call_with_nothing: fn(),
    pub title: &'static [&'static str],
    pub parts: &'static [(&'static str, &'static str)],
    pub functions: &'static [Function],
}
#[cfg(test)]
pub(crate) struct Function {
    pub name: &'static str,
    pub doc: &'static [&'static str],
    pub args: &'static [(&'static str, &'static str)],
    pub out: &'static str,
}
#[cfg(test)]
trait Nothing {
    const NOTHING: Self;
}
#[cfg(test)]
impl<T> Nothing for *const T {
    const NOTHING: Self = std::ptr::null();
}
#[cfg(test)]
impl<T> Nothing for *mut T {
    const NOTHING: Self = std::ptr::null_mut();
}
#[cfg(test)]
macro_rules! nothing {
    ($($type:ty = $nothing:expr;)*) => { $(impl Nothing for $type { const NOTHING: Self = $nothing; })* };
}
#[cfg(test)]
nothing! {
    f32 = 1.0;
    f64 = 1.0;
    u32 = 3;
    i64 = 7;
    volund_curve = None;
}
/// Asks for more memory than there can be
#[cfg(test)]
pub(crate) fn is_null_without_memory() -> bool {
    let build = |s: &crate::Setup| {
        s.buffer::<f32>(usize::MAX / 8);
        crate::dsp::Filter::default()
    };
    // SAFETY: a real setup
    unsafe { held::Held::make(&volund_setup { rate: 48000.0, channels: 2, offline: false, live: false }, (), None, build) }.is_null()
}
#[cfg(test)]
pub(crate) const ALL: [&Shown; 8] = [&every::SHOWN, &tone::SHOWN, &shape::SHOWN, &level::SHOWN, &room::SHOWN, &motion::SHOWN, &measure::SHOWN, &voice::SHOWN];
#[cfg(test)]
pub(crate) use {every::*, level::*, measure::*, motion::*, room::*, shape::*, tone::*, voice::*};

mod every {
    use super::*;

    const VERSION: &str = concat!(env!("CARGO_PKG_VERSION"), "\0");

    shown! {
        #![doc = " For every part"]

        parts {}

        /// Gives the memory back. The part is gone after this. NULL does nothing
        fn volund_free(part: *mut c_void) {
            held::free(part)
        }
        /// Forgets the sound, but not the settings. What comes after it is bit-identical to a new part with the same settings
        fn volund_reset(part: *mut c_void) {
            held::reset(part)
        }
        /// Where in the song the next sample is, counted in samples. It moves on by itself, so call it only when playback starts or jumps.
        /// Parts that move with the song (it says so where they are) then sound the same at the same place, however often you play it
        fn volund_at(part: *mut c_void, sample: i64) {
            held::at(part, sample)
        }
        /// The tempo, and the beat of the next sample. Only volund_lfo_beats() needs it. Call it again when the tempo changes or playback jumps
        fn volund_play(part: *mut c_void, song: *const volund_transport) {
            held::play(part, song)
        }
        /// How many samples late the sound comes out
        fn volund_latency(part: *const c_void) -> u32 {
            held::ask(part).latency as u32
        }
        /// Seconds until the sound has fallen by 80 dB after the input stops, with the settings of now. Infinite if it never does
        fn volund_tail(part: *const c_void) -> f64 {
            held::ask(part).tail
        }
        /// Seconds back to the oldest sound that still has a part in the sound of now
        fn volund_memory(part: *const c_void) -> f64 {
            held::ask(part).memory
        }
        /// The version of the library, the same as VOLUND_VERSION if the header belongs to it
        fn volund_version() -> *const c_char {
            VERSION.as_ptr().cast()
        }
    }
}
