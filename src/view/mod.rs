//! The screen (docs/spec.md, chapter 11). Holds no pictures and draws with formulas and numbers alone.
//! Without the feature `plugin`, only what `surface` needs is built (chapter 26)
#![cfg_attr(not(feature = "plugin"), allow(dead_code))]

#[cfg(feature = "plugin")]
pub(crate) mod bar;
#[cfg(feature = "plugin")]
pub mod beat;
pub(crate) mod canvas;
#[cfg(feature = "plugin")]
pub mod curve;
#[cfg(feature = "plugin")]
pub mod dial;
#[cfg(feature = "plugin")]
pub mod file;
pub(crate) mod font;
#[cfg(feature = "plugin")]
pub(crate) mod foot;
#[cfg(feature = "plugin")]
pub mod gait;
#[cfg(feature = "plugin")]
pub mod button;
#[cfg(feature = "plugin")]
pub mod gauge;
#[cfg(feature = "plugin")]
pub(crate) mod hand;
#[cfg(feature = "plugin")]
pub mod kit;
#[cfg(feature = "plugin")]
pub mod latch;
pub(crate) mod line;
#[cfg(feature = "plugin")]
pub mod look;
pub mod motion;
#[cfg(feature = "plugin")]
pub(crate) mod note;
#[cfg(feature = "plugin")]
pub(crate) mod own;
pub(crate) mod outside;
#[cfg(feature = "plugin")]
pub(crate) mod parts;
pub mod piece;
pub mod plate;
#[cfg(feature = "plugin")]
pub(crate) mod screen;
pub mod sheet;

pub use font::Type;
pub use line::{Area, Point, at};
