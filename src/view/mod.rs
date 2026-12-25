//! 画面（docs/spec.md 11 章）。絵を持たず、式と数字だけで描く

pub(crate) mod canvas;
pub(crate) mod font;
pub mod gait;
pub mod kit;
pub(crate) mod line;
pub mod motion;
pub(crate) mod parts;
pub mod piece;
pub(crate) mod screen;
pub mod sheet;

pub use font::Type;
pub use line::{Area, Point, at};
