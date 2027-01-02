//! The volund command

mod archive;
mod assets;
mod check;
mod cli;
mod code;
mod docs;
mod doctor;
mod engine;
mod explain;
mod files;
mod forge;
mod gather;
mod git;
mod hash;
mod header;
mod host;
mod install;
mod json;
mod kit;
mod library;
mod listen;
mod lock;
mod look;
mod names;
mod new;
mod object;
mod png;
mod presets;
mod probe;
mod process;
mod project;
mod repeat;
mod report;
mod rules;
mod songs;
mod sound;
mod source;
mod suite;
mod temper;
mod text;
mod through;
mod toml;
mod value;
mod wav;

#[cfg(test)]
mod tests;

use std::ffi::OsString;
use std::process::ExitCode;

const VERSION: &str = env!("CARGO_PKG_VERSION");
/// The first argument when it runs as the test host. temper starts it in a separate process for each item
const AS_HOST: &str = "@host";

fn main() -> ExitCode {
    let words: Vec<OsString> = std::env::args_os().skip(1).collect();
    match words.split_first() {
        Some((first, rest)) if first == AS_HOST => host::main(rest),
        _ => cli::main(&words),
    }
}
