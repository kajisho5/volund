//! 検査のホスト：<プラグイン> <番号> [--rate 48000] [--mix 2] [--frame 1,2,3] [--limit -100] [--lang ja|en]
//!   --mix は Mix の、--frame は共通の枠の、つまみの番号。--limit は、ゆるめた基準。--songs は、前のバージョンの曲の記録があるフォルダ
//! 記録するとき：<プラグイン> record --songs <フォルダ> --out <書くフォルダ> [--new 0.2.0]
//! 画面を描くとき：<プラグイン> look --out <書くファイル> [--set 番号=値] [--zoom 2] [--dark]
//! 1 項目だけを検査し、結果を 1 行の JSON で出す。落ちた項目が分かるように、volund temper は項目ごとに別のプロセスで呼ぶ

pub mod bench;
mod buttons;
mod check;
mod clap;
mod library;
mod look;
mod plugin;
mod replay;
mod safety;
mod songs;
mod sound;
mod state;
mod vst3;
mod watch;
mod window;

use crate::text::{pick, say, speak_english};
use crate::value::table;
use bench::{Bench, Options};
use check::{Check, State, Verdict, failed, passed, stopped};
use plugin::{Done, Stop};
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Once;
use std::time::Duration;

const STUCK: f64 = 10.0; // 1 回の呼び出しが、これより長くかかったら打ち切る（秒）

/// 結果を出す。2 回目からは何もしない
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
        println!("{out}");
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
fn read(args: &[OsString]) -> Option<(OsString, &'static str, Check, Options)> {
    let mut options = Options { rate: 48000.0, mix: None, frame: Vec::new(), limit: None, songs: PathBuf::new(), out: PathBuf::new(), new: None, actions: Vec::new(), look: look::Wish::default() };
    let mut plain = Vec::new();
    let mut args = args.iter().cloned();
    while let Some(arg) = args.next() {
        let mut value = || args.next()?.into_string().ok();
        match arg.to_str() {
            Some("--rate") => options.rate = value()?.parse().ok()?,
            Some("--mix") => options.mix = Some(value()?.parse().ok()?),
            Some("--limit") => options.limit = Some(value()?.parse().ok()?),
            Some("--frame") => options.frame = value()?.split(',').map(|n| n.parse().ok()).collect::<Option<_>>()?,
            Some("--lang") => speak_english(value()? == "en"),
            Some("--songs") => options.songs = args.next()?.into(),
            Some("--out") => options.out = args.next()?.into(),
            Some("--new") => options.new = Some(value()?),
            Some("--actions") => options.actions = value()?.split(',').map(str::to_string).collect(),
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
    let mut items = [open, sound::ITEMS, replay::ITEMS, buttons::ITEMS, state::ITEMS, songs::ITEMS, safety::ITEMS, window::ITEMS, look::ITEMS].into_iter().flatten();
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

pub fn main(args: &[OsString]) -> ExitCode {
    #[cfg(windows)]
    {
        unsafe extern "system" {
            fn SetErrorMode(mode: u32) -> u32;
        }
        // SAFETY: 落ちたときや DLL が足りないときに、知らせの窓で止まらないようにするだけ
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
