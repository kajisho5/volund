//! VOLUND — オーディオプラグインの土台。
//!
//! 約束するのは、ここに出ているものだけ（docs/spec.md 6 章）。`glue` は、`volund.toml` から作られるコードと
//! マクロのための入口で、製品からは使わない。
//!
//! ```ignore
//! #![forbid(unsafe_code)]
//! use volund::prelude::*;
//!
//! volund::params!(); // volund.toml から、つまみの入った Params と、段階の型ができる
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

// 製品の panic を受け止められず、DAW ごと落ちる
#[cfg(panic = "abort")]
compile_error!("Cargo.toml に panic = \"abort\" と書くと使えない。消す");

pub mod dsp;
mod effect;
mod formats;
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
/// 製品から使う形は、まだ決まっていない
#[doc(hidden)]
pub mod view;
mod window;

#[doc(hidden)]
pub mod glue;

pub use effect::{Block, Context, Effect, GRID, MAX_CHANNELS, Note, Setup, Transport};
pub use memory::{Buffer, Number};
pub use params::{Button, Choice, Level, Range, Readout, Shown, Steps, Writable, gain};

/// `volund.toml` から作られた、つまみの入れ物（`Params`）と、段階の型を取り込む。
/// もとは `volund forge` が `build/volund.rs` に書く
#[macro_export]
macro_rules! params {
    () => {
        include!(concat!(env!("CARGO_MANIFEST_DIR"), "/build/volund.rs"));
    };
}

/// 製品を、CLAP・VST3・AU のプラグインとしてホストに見せる。1 つの製品に 1 度だけ書く
#[macro_export]
macro_rules! plugin {
    ($effect:ty) => {
        const _: () = {
            // 名前は、AU のもののほかは、CLAP と VST3 の決まり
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

/// 製品のコードが、まとめて取り込むもの
pub mod prelude {
    pub use crate::{Block, Buffer, Choice, Context, Effect, GRID, Level, Note, Range, Setup, Transport, gain};
}
