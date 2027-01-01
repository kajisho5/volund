//! VOLUND: the foundation for audio plugins.
//!
//! Only what appears here is promised (chapter 6 of docs/spec.md). `glue` is the way in for the code made from
//! `volund.toml` and for the macros. Products do not use it.
//!
//! ```ignore
//! #![forbid(unsafe_code)]
//! use volund::prelude::*;
//!
//! volund::params!(); // makes Params, with the knobs in it, and the types of the steps from volund.toml
//!
//! #[derive(Default)]
//! struct PlainGain;
//!
//! impl Effect for PlainGain {
//!     type Params = Params;
//!
//!     fn process(&mut self, p: &Params, b: &mut Block) {
//!         for c in 0..b.channels() {
//!             let (x, y) = b.io(c);
//!             for i in 0..x.len() {
//!                 y[i] = x[i] * p.gain.gain(i);
//!             }
//!         }
//!     }
//! }
//!
//! volund::plugin!(PlainGain);
//! ```

#[cfg(all(target_family = "wasm", feature = "plugin"))]
compile_error!("for a browser, only the parts of the window can be built: write default-features = false for volund in Cargo.toml (docs/spec.md, chapter 26)");

// A panic in the product could not be caught and would take the DAW down with it
#[cfg(all(panic = "abort", feature = "plugin"))]
compile_error!("VOLUND does not work with panic = \"abort\" in Cargo.toml: remove it");

#[cfg(any(test, volund_app))]
mod app;
#[cfg(feature = "plugin")]
pub mod dsp;
#[cfg(feature = "plugin")]
mod effect;
#[cfg(feature = "plugin")]
mod foreign;
#[cfg(feature = "plugin")]
mod formats;
#[cfg(feature = "plugin")]
mod job;
#[cfg(any(test, volund_library, volund_parts))]
mod library;
#[cfg(feature = "plugin")]
mod math;
#[cfg(feature = "plugin")]
mod memory;
#[cfg(feature = "plugin")]
mod params;
#[cfg(all(volund_kit, target_os = "linux"))]
#[path = "platform/linux.rs"]
mod platform;
#[cfg(all(volund_kit, windows))]
#[path = "platform/windows.rs"]
mod platform;
#[cfg(feature = "plugin")]
mod runtime;
pub mod surface;
#[cfg(test)]
mod tests;
/// Products use `draw`, and programs `surface`. The rest may still change
#[doc(hidden)]
pub mod view;
#[cfg(feature = "plugin")]
mod wave;
#[cfg(feature = "plugin")]
mod window;

#[cfg(feature = "plugin")]
#[doc(hidden)]
pub mod glue;

#[cfg(feature = "plugin")]
pub use effect::{Block, Context, Cut, Effect, GRID, MAX_CHANNELS, Note, Pedal, PedalKind, Program, Setup, Touch, Transport};
#[cfg(feature = "plugin")]
pub use job::{Job, Mix};
#[cfg(feature = "plugin")]
pub use memory::{Buffer, Number};
#[cfg(feature = "plugin")]
pub use params::{Button, Choice, File, Level, Output, Range, Readout, Saved, Shown, Sidechain, Steps, Writable, gain};
#[cfg(feature = "plugin")]
pub use wave::Wave;

/// Brings in what is made from `volund.toml`: the set of parameters (`Params`) and the types of the steps.
/// `volund forge` writes the source of it to `build/volund.rs`
#[macro_export]
macro_rules! params {
    () => {
        include!(concat!(env!("CARGO_MANIFEST_DIR"), "/build/volund.rs"));
    };
}

/// The whole product, when its sound is written in another language (docs/spec.md 6.9). Takes the place of `params!()` and `plugin!()`.
/// The functions of that language come from `volund_core_entry()`, which it writes with `build/core.h`
#[macro_export]
macro_rules! core {
    () => {
        $crate::params!();
        $crate::plugin!($crate::glue::foreign::Foreign<Params>);
    };
}

/// Shows the product to the host as a CLAP, VST3 and AU plugin. Write it once in a product
#[cfg(not(any(volund_app, volund_suite)))]
#[macro_export]
macro_rules! plugin {
    ($effect:ty) => {
        $crate::suite!($crate::glue::member::<$effect>());
    };
}
/// In a suite (docs/spec.md, chapter 13), the product is one in the list of the whole file
#[cfg(volund_suite)]
#[macro_export]
macro_rules! plugin {
    ($effect:ty) => {
        #[doc(hidden)]
        pub const VOLUND: $crate::glue::Member = $crate::glue::member::<$effect>();
    };
}

/// A program that runs the product without a host (docs/spec.md, chapter 25). The library of the product becomes the program
#[cfg(volund_app)]
#[macro_export]
macro_rules! plugin {
    ($effect:ty) => {
        #[doc(hidden)]
        pub fn main() -> ::std::process::ExitCode {
            $crate::glue::run::<$effect>()
        }
    };
}

/// Shows these products to the host, all from one file. `volund forge` writes it for a suite
#[doc(hidden)]
#[macro_export]
macro_rules! suite {
    ($($member:expr),+ $(,)?) => {
        const _: () = {
            struct All;
            impl $crate::glue::Members for All {
                const ALL: &'static [$crate::glue::Member] = &[$($member),+];
            }

            // apart from the one for AU, the names are set by CLAP and VST3
            #[unsafe(no_mangle)]
            #[allow(non_upper_case_globals)]
            pub static clap_entry: $crate::glue::ClapEntry = $crate::glue::clap_entry::<All>();

            #[unsafe(no_mangle)]
            pub extern "system" fn GetPluginFactory() -> *mut ::std::ffi::c_void {
                $crate::glue::vst3_factory::<All>()
            }
            #[cfg(target_os = "windows")]
            #[unsafe(no_mangle)]
            pub extern "system" fn InitDll() -> bool {
                true
            }
            #[cfg(target_os = "windows")]
            #[unsafe(no_mangle)]
            pub extern "system" fn ExitDll() -> bool {
                true
            }
            #[cfg(target_os = "macos")]
            #[unsafe(no_mangle)]
            pub unsafe extern "C" fn volund_au_factory(which: *const ::std::ffi::c_void) -> *mut ::std::ffi::c_void {
                // SAFETY: only macOS calls it, with the description of the one it wants
                unsafe { $crate::glue::au_factory::<All>(which) }
            }
            #[cfg(target_os = "macos")]
            #[unsafe(no_mangle)]
            pub extern "system" fn bundleEntry(_: *mut ::std::ffi::c_void) -> bool {
                true
            }
            #[cfg(target_os = "macos")]
            #[unsafe(no_mangle)]
            pub extern "system" fn bundleExit() -> bool {
                true
            }
            #[cfg(not(any(target_os = "windows", target_os = "macos")))]
            #[unsafe(no_mangle)]
            pub extern "system" fn ModuleEntry(_: *mut ::std::ffi::c_void) -> bool {
                true
            }
            #[cfg(not(any(target_os = "windows", target_os = "macos")))]
            #[unsafe(no_mangle)]
            pub extern "system" fn ModuleExit() -> bool {
                true
            }
        };
    };
}

/// What a part of your own for the window brings in all at once (`own` in a `[[place]]`, docs/window.md)
pub mod draw {
    pub use crate::view::motion::Spring;
    #[cfg(feature = "plugin")]
    pub use crate::view::own::Knob;
    pub use crate::view::piece::{Change, Key, Phase, Piece, Sound, Touch};
    pub use crate::view::sheet::{ALARM, BOLD, FAINT, GROUND, HINT, INK, MARKS, NAME, PLAIN, SOFT, Shade, Sheet, Side, THIN, TITLE, UNIT, VALUE, wide};
    pub use crate::view::{Area, Point, Type, at};
}

/// What the code of a product brings in all at once
#[cfg(feature = "plugin")]
pub mod prelude {
    pub use crate::{Block, Buffer, Choice, Context, Cut, Effect, GRID, Job, Level, Note, Pedal, PedalKind, Range, Setup, Touch, Transport, gain};
}
