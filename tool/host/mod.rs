//! The host for the checks: <plug-in> <code> [--rate 48000] [--mix 2] [--frame 1,2,3] [--limit -100] [--lang ja|en]
//! --mix is the number of the Mix knob, --frame those of the knobs of the common frame. --limit is the relaxed limit. --songs is the folder with the records of songs from earlier versions
//! To record: <plug-in> record --songs <folder> --out <folder to write to> [--new 0.2.0]
//! To draw the window: <plug-in> look --out <file to write to> [--set number=value] [--zoom 2] [--dark]
//! To send test sounds through it: <plug-in> listen [--set number=value]. To send a WAV: <plug-in> through --songs <file> --out <file to write to> [--set number=value]
//! To play a kept render: <plug-in> repeat --songs <folder> --out <file to write to>. To make one: <plug-in> keep … [--set number=value]
//! Checks just one item and gives the result as one line of JSON. volund temper calls it in a separate process for each item, so that it is clear which item crashed

pub mod bench;
mod buttons;
mod check;
mod clap;
mod fingers;
mod history;
pub mod letters;
mod library;
mod listen;
mod look;
pub mod plugin;
mod ports;
mod repeat;
mod replay;
mod safety;
mod songs;
mod sound;
#[cfg(test)]
pub use sound::{Answer, Doubt};
mod state;
mod vst3;
mod watch;
mod window;

use crate::text::{pick, say, speak_english};
use crate::value::table;
use bench::{Bench, Options, Which};
use check::{Check, State, Verdict, failed, passed, stopped};
use plugin::{Done, Stop};
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Once;
use std::time::Duration;

const STUCK: f64 = 10.0; // if one call takes longer than this, it is cut off (in seconds)

/// Prints the result. Does nothing from the second time on
fn print(code: &str, it: &Verdict) {
    static PRINTED: Once = Once::new();
    PRINTED.call_once(|| {
        let state = match it.state {
            State::Passed => "passed",
            State::Failed => "failed",
            State::Skipped => "skipped",
        };
        let mut out = table([("code", code.into()), ("state", state.into())]);
        let texts = [("title", &it.title), ("found", &it.found), ("expected", &it.expected), ("why", &it.why), ("measured", &it.measured)];
        for (name, text) in texts.into_iter().filter(|(_, text)| !text.is_empty()) {
            out.set(name, text.as_str().into());
        }
        it.more.iter().for_each(|(name, value)| out.set(name, value.clone()));
        println!("{}", out.line());
    });
}

fn open(b: &Bench) -> Done<Verdict> {
    let channels = if b.channels == 2 { pick("ステレオ", "stereo") } else { pick("モノ", "mono") };
    Ok(passed(say!("つまみ {} 個、{}", "{} parameters, {}", b.params.len(), channels)))
}

/// The checks that compare sound. On silence they would pass without having looked at anything
const SOUND: [&str; 18] = ["S01", "S02", "S03", "S04", "S05", "S06", "S08", "S09", "S10", "S12", "S13", "S14", "S15", "S17", "S18", "S20", "S23", "S24"];

/// Checks one item, prints the result, and then closes the plug-in. Even if closing crashes, the result stays
fn examine(path: &Path, code: &str, check: Check, options: Options) -> Done<()> {
    let is_vst3 = path.extension().is_some_and(|x| x == "vst3");
    let module = if is_vst3 { vst3::open(path, &options.which)? } else { clap::open(path, &options.which)? };
    let mut bench = Bench::new(&*module, options)?;
    bench.patient = !matches!(code, "S07" | "S11" | "R01");
    bench.empty = code == "look";
    bench.folded = matches!(code, "listen" | "through" | "keep" | "repeat"); // these write one sound, as a host with one output plays it
    let verdict = if bench.silent && SOUND.contains(&code) {
        check::skipped(say!("この製品は音を出さない。音符は S21 が見る", "This product makes no sound. S21 looks at its notes"))
    } else {
        check(&bench)?
    };
    print(code, &verdict);
    Ok(())
}

/// The words of the command. None if they are not understood
fn read(args: &[OsString]) -> Option<(OsString, &'static str, Check, Options)> {
    let mut options = Options { which: Which::default(), rate: 48000.0, mix: None, frame: Vec::new(), limit: None, songs: PathBuf::new(), out: PathBuf::new(), new: None, actions: Vec::new(), hidden: Vec::new(), saves: false, mpe: false, silent: false, look: look::Wish::default() };
    let mut plain = Vec::new();
    let mut args = args.iter().cloned();
    while let Some(arg) = args.next() {
        let mut value = || args.next()?.into_string().ok();
        match arg.to_str() {
            Some("--plugin") => {
                let text = value()?;
                let (id, class) = text.split_once(',')?;
                let class: Vec<u8> = (0..32).step_by(2).map(|i| u8::from_str_radix(class.get(i..i + 2)?, 16).ok()).collect::<Option<_>>()?;
                options.which = Which { id: id.to_string(), class: class.try_into().ok()? };
            }
            Some("--rate") => options.rate = value()?.parse().ok()?,
            Some("--mix") => options.mix = Some(value()?.parse().ok()?),
            Some("--limit") => options.limit = Some(value()?.parse().ok()?),
            Some("--frame") => options.frame = value()?.split(',').map(|n| n.parse().ok()).collect::<Option<_>>()?,
            Some("--lang") => speak_english(value()? == "en"),
            Some("--songs") => options.songs = args.next()?.into(),
            Some("--out") => options.out = args.next()?.into(),
            Some("--new") => options.new = Some(value()?),
            Some("--saves") => options.saves = true,
            Some("--mpe") => options.mpe = true,
            Some("--silent") => options.silent = true,
            Some("--actions") => options.actions = value()?.split(',').map(str::to_string).collect(),
            Some("--hidden") => options.hidden = value()?.split(',').map(|n| n.parse().ok()).collect::<Option<_>>()?,
            Some("--set") => {
                let text = value()?;
                let (number, text) = text.split_once('=')?;
                options.look.values.push((number.parse().ok()?, text.into()));
            }
            Some("--zoom") => options.look.zoom = value()?.parse().ok()?,
            Some("--dark") => options.look.dark = true,
            Some("--page") => options.look.page = value()?.parse().ok()?,
            _ => plain.push(arg),
        }
    }
    let [path, code] = <[OsString; 2]>::try_from(plain).ok()?;
    let open: check::Items = &[("open", open)];
    let mut items = [open, sound::ITEMS, replay::ITEMS, history::ITEMS, ports::ITEMS, buttons::ITEMS, fingers::ITEMS, letters::ITEMS, state::ITEMS, songs::ITEMS, safety::ITEMS, window::ITEMS, look::ITEMS, listen::ITEMS, repeat::ITEMS].into_iter().flatten();
    let (code, check) = items.find(|item| code == item.0)?;
    Some((path, code, *check, options))
}

/// If a call does not end, prints the result and exits without cleaning up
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
        // SAFETY: a plug-in that is stuck cannot be asked to clean up
        unsafe { _exit(0) }
    });
}

pub fn main(args: &[OsString]) -> ExitCode {
    #[cfg(windows)]
    {
        unsafe extern "system" {
            fn SetErrorMode(mode: u32) -> u32;
        }
        // SAFETY: only keeps a message window from stopping it after a crash or when a DLL is missing
        unsafe { SetErrorMode(0x0001 | 0x0002) };
    }
    let Some((path, code, check, options)) = read(args) else { return ExitCode::from(2) };
    watch(code);
    match examine(Path::new(&path), code, check, options) {
        Ok(()) => {}
        Err(Stop::Broken(why)) => print(code, &stopped(&why, "")),
        Err(Stop::Refused(why)) => print(code, &failed(say!("開けない", "The product cannot be opened"), why, say!("開いて、音を始められる", "a product that opens and starts"))),
    }
    ExitCode::SUCCESS
}
