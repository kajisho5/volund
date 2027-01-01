//! The screen (docs/spec.md, chapter 11). Holds no pictures and draws with formulas and numbers alone.
//! For the web, only what `surface` needs is built (chapter 26)
#![cfg_attr(target_family = "wasm", allow(dead_code))]

#[cfg(not(target_family = "wasm"))]
pub(crate) mod bar;
#[cfg(not(target_family = "wasm"))]
pub mod beat;
pub(crate) mod canvas;
#[cfg(not(target_family = "wasm"))]
pub mod dial;
pub(crate) mod font;
#[cfg(not(target_family = "wasm"))]
pub(crate) mod foot;
#[cfg(not(target_family = "wasm"))]
pub mod gait;
#[cfg(not(target_family = "wasm"))]
pub mod button;
#[cfg(not(target_family = "wasm"))]
pub mod gauge;
#[cfg(not(target_family = "wasm"))]
pub(crate) mod hand;
#[cfg(not(target_family = "wasm"))]
pub mod kit;
#[cfg(not(target_family = "wasm"))]
pub mod latch;
pub(crate) mod line;
#[cfg(not(target_family = "wasm"))]
pub mod look;
pub mod motion;
#[cfg(not(target_family = "wasm"))]
pub(crate) mod own;
pub(crate) mod outside;
#[cfg(not(target_family = "wasm"))]
pub(crate) mod parts;
pub mod piece;
pub mod plate;
#[cfg(not(target_family = "wasm"))]
pub(crate) mod screen;
pub mod sheet;

pub use font::Type;
pub use line::{Area, Point, at};
