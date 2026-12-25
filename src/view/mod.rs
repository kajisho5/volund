//! 画面（docs/spec.md 11 章）。絵を持たず、式と数字だけで描く

pub mod beat;
pub(crate) mod canvas;
pub mod dial;
pub(crate) mod font;
pub mod gait;
pub mod button;
pub mod gauge;
pub(crate) mod hand;
pub mod kit;
pub mod latch;
pub(crate) mod line;
pub mod look;
pub mod motion;
pub(crate) mod parts;
pub mod piece;
pub mod plate;
pub(crate) mod screen;
pub mod sheet;

pub use font::Type;
pub use line::{Area, Point, at};
