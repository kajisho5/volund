//! volund コマンド

mod check;
mod cli;
mod code;
mod docs;
mod explain;
mod files;
mod forge;
mod git;
mod hash;
mod host;
mod json;
mod kit;
mod lock;
mod look;
mod names;
mod new;
mod png;
mod process;
mod project;
mod report;
mod rules;
mod songs;
mod source;
mod temper;
mod text;
mod toml;
mod value;

#[cfg(test)]
mod tests;

use std::ffi::OsString;
use std::process::ExitCode;

const VERSION: &str = env!("CARGO_PKG_VERSION");
/// 検査のホストとして動かすときの、1 つ目の指定。temper が、項目ごとに別のプロセスで呼ぶ
const AS_HOST: &str = "@host";

fn main() -> ExitCode {
    let words: Vec<OsString> = std::env::args_os().skip(1).collect();
    match words.split_first() {
        Some((first, rest)) if first == AS_HOST => host::main(rest),
        _ => cli::main(&words),
    }
}
