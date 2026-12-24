//! 使い方：volund-temper <プラグイン> <番号> [--rate 48000] [--mix 2] [--frame 1,2,3] [--limit -100] [--lang ja|en]
//!   --mix は Mix の、--frame は共通の枠の、つまみの番号。--limit は、ゆるめた基準
//! 1 項目だけを検査し、結果を 1 行の JSON で出す。落ちた項目が分かるように、道具（volund temper）は項目ごとに別のプロセスで呼ぶ

mod bench;
mod check;
mod clap;
mod library;
mod plugin;
mod replay;
mod safety;
mod sound;
mod state;
mod text;
mod vst3;
mod watch;

use bench::{Bench, Options};
use check::{Check, State, Verdict, failed, passed, stopped};
use plugin::{Done, Stop};
use std::ffi::OsString;
use std::path::Path;
use std::process::ExitCode;
use std::sync::Once;
use std::time::Duration;
use text::{pick, say};

const STUCK: f64 = 10.0; // 1 回の呼び出しが、これより長くかかったら打ち切る（秒）
const USAGE: &str = "volund-temper <plugin> <open|S01|...> [--rate 48000] [--mix 2] [--frame 1,2,3] [--limit -100] [--lang ja|en]";

fn quoted(text: &str) -> String {
    let mut out = String::from("\"");
    for c in text.chars() {
        match c {
            '"' | '\\' => out.extend(['\\', c]),
            ..' ' => out += &format!("\\u{:04x}", u32::from(c)),
            _ => out.push(c),
        }
    }
    out + "\""
}

/// 結果を出す。2 回目からは何もしない
fn print(code: &str, it: &Verdict) {
    static PRINTED: Once = Once::new();
    PRINTED.call_once(|| {
        let state = match it.state {
            State::Passed => "passed",
            State::Failed => "failed",
            State::Skipped => "skipped",
        };
        let texts = [("title", &it.title), ("found", &it.found), ("expected", &it.expected), ("why", &it.why), ("measured", &it.measured)];
        let texts = texts.iter().filter(|(_, text)| !text.is_empty()).map(|(name, text)| format!(",\"{name}\":{}", quoted(text)));
        println!("{{\"code\":{},\"state\":\"{state}\"{}}}", quoted(code), texts.collect::<String>());
    });
}

fn open(b: &Bench) -> Done<Verdict> {
    let channels = if b.channels == 2 { pick("ステレオ", "stereo") } else { pick("モノ", "mono") };
    Ok(passed(say!("つまみ {} 個、{}", "{} parameters, {}", b.params.len(), channels)))
}

/// 1 項目を検査して、結果を出してから、プラグインを閉じる。閉じるときに落ちても、結果は残る
fn examine(path: &Path, code: &str, check: Check, options: Options) -> Done<()> {
    let is_vst3 = path.extension().is_some_and(|x| x == "vst3");
    let module = if is_vst3 { vst3::open(path)? } else { clap::open(path)? };
    let bench = Bench::new(&*module, options)?;
    print(code, &check(&bench)?);
    Ok(())
}

/// 命令の並び。分からなければ None
fn read(args: impl Iterator<Item = OsString>) -> Option<(OsString, &'static str, Check, Options)> {
    let mut options = Options { rate: 48000.0, mix: None, frame: Vec::new(), limit: None };
    let mut plain = Vec::new();
    let mut args = args;
    while let Some(arg) = args.next() {
        let mut value = || args.next()?.into_string().ok();
        match arg.to_str() {
            Some("--rate") => options.rate = value()?.parse().ok()?,
            Some("--mix") => options.mix = Some(value()?.parse().ok()?),
            Some("--limit") => options.limit = Some(value()?.parse().ok()?),
            Some("--frame") => options.frame = value()?.split(',').map(|n| n.parse().ok()).collect::<Option<_>>()?,
            Some("--lang") => text::speak_english(value()? == "en"),
            _ => plain.push(arg),
        }
    }
    let [path, code] = <[OsString; 2]>::try_from(plain).ok()?;
    let open: check::Items = &[("open", open)];
    let mut items = [open, sound::ITEMS, replay::ITEMS, state::ITEMS, safety::ITEMS].into_iter().flatten();
    let (code, check) = items.find(|item| code == item.0)?;
    Some((path, code, *check, options))
}

/// 呼び出しが終わらなければ、結果を出して、後片付けなしで終わる
fn watch(code: &'static str) {
    unsafe extern "C" {
        fn _exit(code: i32) -> !;
    }
    std::thread::spawn(move || {
        while watch::stuck_seconds() < STUCK {
            std::thread::sleep(Duration::from_millis(100));
        }
        let found = say!("{STUCK} 秒たっても戻らない", "no return after {STUCK} seconds");
        print(code, &failed(say!("1 回の呼び出しが終わらない", "One call never returns"), found, say!("すぐに戻る", "a prompt return")));
        // SAFETY: 止まっているプラグインの後片付けは、呼べない
        unsafe { _exit(0) }
    });
}

fn main() -> ExitCode {
    #[cfg(windows)]
    {
        unsafe extern "system" {
            fn SetErrorMode(mode: u32) -> u32;
        }
        // SAFETY: 落ちたときや DLL が足りないときに、知らせの窓で止まらないようにするだけ
        unsafe { SetErrorMode(0x0001 | 0x0002) };
    }
    let Some((path, code, check, options)) = read(std::env::args_os().skip(1)) else {
        eprintln!("{USAGE}");
        return ExitCode::from(2);
    };
    watch(code);
    match examine(Path::new(&path), code, check, options) {
        Ok(()) => {}
        Err(Stop::Broken(why)) => print(code, &stopped(&why, "")),
        Err(Stop::Refused(why)) => print(code, &failed(say!("開けない", "The product cannot be opened"), why, say!("開いて、音を始められる", "a product that opens and starts"))),
    }
    ExitCode::SUCCESS
}
