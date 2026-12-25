//! 製品とホストの間の仕組み（docs/spec.md 5〜9 章）。ホストの形式によらない

pub(crate) mod atom;
pub(crate) mod board;
pub(crate) mod core;
pub(crate) mod denormals;
pub(crate) mod engine;
pub(crate) mod frame;
pub(crate) mod hint;
pub(crate) mod inspect;
pub(crate) mod instance;
pub(crate) mod keys;
pub(crate) mod knobs;
pub(crate) mod print;
pub(crate) mod reels;
pub(crate) mod replay;
pub(crate) mod rest;
pub(crate) mod room;
pub(crate) mod samples;
pub(crate) mod state;
pub(crate) mod taste;
pub(crate) mod text;
pub(crate) mod thread;
pub(crate) mod values;
pub(crate) mod wire;
