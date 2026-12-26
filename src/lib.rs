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

// A panic in the product could not be caught and would take the DAW down with it
#[cfg(panic = "abort")]
compile_error!("VOLUND does not work with panic = \"abort\" in Cargo.toml: remove it");

pub mod dsp;
mod effect;
mod formats;
mod job;
mod math;
mod memory;
mod params;
#[cfg(all(volund_kit, target_os = "linux"))]
#[path = "platform/linux.rs"]
mod platform;
#[cfg(all(volund_kit, windows))]
#[path = "platform/windows.rs"]
mod platform;
mod runtime;
#[cfg(test)]
mod tests;
/// Products use `draw`. The rest may still change
#[doc(hidden)]
pub mod view;
mod window;

#[doc(hidden)]
pub mod glue;

pub use effect::{Block, Context, Effect, GRID, MAX_CHANNELS, Note, Setup, Transport};
pub use job::{Job, Mix};
pub use memory::{Buffer, Number};
pub use params::{Button, Choice, Level, Range, Readout, Saved, Shown, Steps, Writable, gain};

/// Brings in what is made from `volund.toml`: the set of parameters (`Params`) and the types of the steps.
/// `volund forge` writes the source of it to `build/volund.rs`
#[macro_export]
macro_rules! params {
    () => {
        include!(concat!(env!("CARGO_MANIFEST_DIR"), "/build/volund.rs"));
    };
}

/// Shows the product to the host as a CLAP, VST3 and AU plugin. Write it once in a product
#[macro_export]
macro_rules! plugin {
    ($effect:ty) => {
        const _: () = {
            // apart from the one for AU, the names are set by CLAP and VST3
            #[unsafe(no_mangle)]
            #[allow(non_upper_case_globals)]
            pub static clap_entry: $crate::glue::ClapEntry = $crate::glue::clap_entry::<$effect>();

            #[unsafe(no_mangle)]
            pub extern "system" fn GetPluginFactory() -> *mut ::std::ffi::c_void {
                $crate::glue::vst3_factory::<$effect>()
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
            pub extern "C" fn volund_au_factory(_: *const ::std::ffi::c_void) -> *mut ::std::ffi::c_void {
                $crate::glue::au_factory::<$effect>()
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
    pub use crate::view::piece::{Change, Key, Knob, Phase, Piece, Sound, Touch};
    pub use crate::view::sheet::{ALARM, BOLD, FAINT, GROUND, HINT, INK, MARKS, NAME, PLAIN, SOFT, Sheet, Side, THIN, TITLE, UNIT, VALUE};
    pub use crate::view::{Area, Point, at};
}

/// What the code of a product brings in all at once
pub mod prelude {
    pub use crate::{Block, Buffer, Choice, Context, Effect, GRID, Job, Level, Note, Range, Setup, Transport, gain};
}
