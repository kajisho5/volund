//! What works between products and hosts (docs/spec.md, chapters 5–9). It does not depend on the format of the host

pub(crate) mod atom;
pub(crate) mod board;
#[cfg(any(test, target_os = "macos", volund_app))]
pub(crate) mod borrowed;
pub(crate) mod core;
pub(crate) mod denormals;
pub(crate) mod desk;
pub(crate) mod engine;
pub(crate) mod feet;
pub(crate) mod files;
pub(crate) mod fingers;
pub(crate) mod frame;
pub(crate) mod hash;
pub(crate) mod hint;
pub(crate) mod inspect;
pub(crate) mod instance;
pub(crate) mod keys;
pub(crate) mod knobs;
pub(crate) mod ports;
pub(crate) mod print;
pub(crate) mod reels;
pub(crate) mod replay;
pub(crate) mod rest;
pub(crate) mod room;
pub(crate) mod samples;
pub(crate) mod sending;
pub mod sounds;
pub(crate) mod state;
#[cfg(any(test, target_os = "macos", volund_app))]
pub(crate) mod struck;
pub(crate) mod taste;
pub(crate) mod text;
pub(crate) mod thread;
pub(crate) mod touch;
pub(crate) mod values;
pub(crate) mod vault;
pub(crate) mod wire;
