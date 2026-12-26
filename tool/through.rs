//! volund listen without --file: sends sounds through the product and tells what became of them (docs/spec.md 16.1).
//! The product runs in a process of its own (tool/host/listen.rs)

use crate::cli::Args;
use crate::files::from;
use crate::listen::{self, Places, draw, folder, named, stem};
use crate::lock::Lock;
use crate::look::settings;
use crate::project::Project;
use crate::report::{Done, FAILED, Problem, Report, USAGE};
use crate::sound::{compare, hear};
use crate::suite::Part;
use crate::temper::{ask_host, built, drums, load};
use crate::text::{pick, say};
use crate::value::{Value, table};
use crate::wav;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use volund::glue::sheet::{FAINT, HINT, INK, MARKS, NAME, SOFT, Sheet, Side, UNIT};
use volund::glue::{Area, at, paint};

pub fn run(args: &Args, report: &mut Report) -> Done<()> {
    let package = load(args, report)?;
    let Part { project, lock, .. } = &package.parts[0];
    let mut shared = settings(args, project, lock, report)?;
    shared.extend(drums(project));
    let Some((_, file)) = built(&package, report)?.into_iter().next() else { return Ok(()) };
    report.skipped.clear(); // which formats are not there matters to the checks and not here
    if args.has("--input") {
        return song(args, project, lock, &file, shared, report);
    }
    let ask = |file: &Path, report: &mut Report| -> Done<Value> { answer([vec![file.into(), "listen".into()], shared.clone()].concat(), report) };
    // What is asked for wrongly is said before the time is spent
    let earlier = args.value("--compare").map(|word| args.root.join(PathBuf::from(word)));
    if let Some(earlier) = &earlier
        && (!earlier.exists() || !["clap", "vst3"].iter().any(|ending| earlier.extension().is_some_and(|x| x == *ending)))
    {
        let title = say!("比べる相手にできない：{0}", "cannot compare with {0}", from(&args.root, earlier));
        let fix = pick("変える前に、build/ の .clap を別の場所に写しておく", "before you change the sound, copy the .clap in build/ to another place");
        return report.stop(USAGE, Problem::new("usage", title).expected(pick("前に作った .clap か .vst3", "a .clap or .vst3 that was built earlier")).fix(fix));
    }
    let now = ask(&file, report)?;
    let before = earlier.as_ref().map(|earlier| ask(earlier, report)).transpose()?;

    let mut data = table([("settings", named_settings(&now, lock))]);
    let kept = |key: &str| !["code", "state", "settings", "curve"].contains(&key);
    let items = |said: &Value| if let Value::Table(table) = said { table.items.clone() } else { Vec::new() };
    items(&now).into_iter().filter(|item| kept(&item.key)).for_each(|item| data.set(&item.key, without_spectrum(&item.value)));
    let is_instrument = !now.at("notes").list().is_empty();
    report.summary = match () {
        () if project.silent => sent_in_short(&data),
        () if is_instrument => instrument_in_short(&data),
        () => effect_in_short(&data),
    };
    let mut text = match () {
        () if project.silent => sent_lines(&data),
        () if is_instrument => instrument_lines(&data),
        () => effect_lines(&data),
    };
    if let (Some(before), Some(earlier)) = (&before, &earlier) {
        let changes = changes(&now, before);
        report.summary = match &changes[..] {
            [] => pick("前と同じ", "the same as before").into(),
            [first, ..] => say!("前と違う所 {0}。一番大きいのは {1}", "{0} differences from before; the largest is {1}", changes.len(), first.text()),
        };
        text.push(String::new());
        text.push(say!("前（{0}）との違い、大きい順", "what is different from {0}, largest first", from(&args.root, earlier)));
        text.extend(changes.iter().take(20).map(|change| format!("  {}", change.text())));
        if changes.len() > 20 {
            text.push(say!("  ほか {}。全部は --json で出る", "  {} more; --json has all of them", changes.len() - 20));
        }
        data.set("compared_with", from(&args.root, earlier).into());
        data.set("differences", Value::List(changes.iter().map(Change::value).collect()));
    }
    report.text = text.join("\n");
    report.extra = items(&data).into_iter().filter_map(|item| Some((KEYS.into_iter().find(|key| *key == item.key)?, item.value))).collect();

    if project.silent {
        return Ok(()); // there is no sound to draw
    }
    let folder = folder(args);
    let spectrum = |said: &Value| -> Vec<f64> {
        let of = if is_instrument { said.at("notes").list().get(2).cloned().unwrap_or(Value::Null) } else { said.at("sine_1k_-18").clone() };
        of.at("spectrum").list().iter().filter_map(Value::number).collect()
    };
    let title = if is_instrument { pick("音程 A4（69）を弾いた音", "The note A4 (69)") } else { pick("1 kHz（−18 dBFS）を通した音", "1 kHz at −18 dBFS, after the product") };
    let old = before.as_ref().map(spectrum);
    draw(args, pick("高さの内訳", "spectrum"), &folder.join("spectrum.png"), spectrum_image(title, &spectrum(&now), old.as_deref()), report)?;
    if !is_instrument {
        let old = before.as_ref().map(|said| curve(said.at("curve")));
        draw(args, pick("周波数特性", "response"), &folder.join("response.png"), response_image(&curve(now.at("curve")), old.as_deref()), report)?;
    }
    Ok(())
}

/// Everything that can be in the answer, in the order in which it is there
const KEYS: [&str; 17] = [
    "settings", "rate", "level", "sides", "sine_1k_-18", "sine_1k_-6", "response_db", "alias_db", "intermod_db", "latency_samples", "pulse", "swing", "notes", "sent", "noise_dbfs", "compared_with", "differences",
];

fn answer(words: Vec<OsString>, report: &mut Report) -> Done<Value> {
    let said = ask_host(words);
    if said.at("state").text() == Some("passed") {
        return Ok(said);
    }
    let text = |key: &str| said.at(key).text().unwrap_or_default().to_string();
    report.stop(FAILED, Problem::new("listen", text("title")).found(text("found")).expected(text("expected")))
}

/// The host only knows the numbers of the knobs, so they are turned into ids
fn named_settings(said: &Value, lock: &Lock) -> Value {
    let mut out = table([]);
    for one in said.at("settings").list() {
        let number = one.at("param").whole();
        if let Some((id, _)) = lock.numbers.iter().find(|(_, n)| Some(**n) == number) {
            out.set(id, one.at("text").clone());
        }
    }
    out
}
/// It is there for the image, and too long to read
fn without_spectrum(value: &Value) -> Value {
    match value {
        Value::Table(all) => {
            let mut out = table([]);
            all.items.iter().filter(|item| item.key != "spectrum").for_each(|item| out.set(&item.key, without_spectrum(&item.value)));
            out
        }
        Value::List(all) => Value::List(all.iter().map(without_spectrum).collect()),
        value => value.clone(),
    }
}

/// A WAV through the product. What comes out is written next to the images, and measured like any finished sound
fn song(args: &Args, project: &Project, lock: &Lock, file: &Path, shared: Vec<OsString>, report: &mut Report) -> Done<()> {
    let (wave, name) = listen::load(args, "--input", report)?;
    if project.instrument || project.silent {
        let title = pick("音の入力がない製品には、音を通せない", "no sound can be sent through a product without an audio input");
        return report.stop(USAGE, Problem::new("usage", title).fix(pick("--input を外すと、音符を弾いて測る", "without --input, it plays notes and measures them")));
    }
    let folder = folder(args);
    let to = folder.join(format!("{}.wav", stem(args, "--input")));
    let source = args.root.join(PathBuf::from(args.value("--input").unwrap_or_default()));
    if to == source {
        let title = pick("元のファイルに上書きになる", "this would write over the file itself");
        return report.stop(USAGE, Problem::new("usage", title).fix(pick("--out で、別のフォルダにする", "give another folder with --out")));
    }
    let words: Vec<OsString> = vec![file.into(), "through".into(), "--rate".into(), wave.rate.to_string().into(), "--songs".into(), source.into(), "--out".into(), to.clone().into()];
    let said = answer([words, shared].concat(), report)?;
    let shown = from(&args.root, &to);
    let out = match std::fs::read(&to).map_err(|e| e.to_string()).and_then(|data| wav::read(&data)) {
        Ok(out) => out,
        Err(why) => return report.stop(FAILED, Problem::new("listen", say!("出た音を読めない：{shown}", "cannot read what came out: {shown}")).why(why)),
    };
    let place = Places { rate: f64::from(out.rate) };
    let heard = hear(&out);
    // As many channels as came out, for comparing
    let mut before = wave;
    let last = before.sound.last().cloned().unwrap_or_default();
    before.sound.resize(out.sound.len(), last);
    before.sound.iter_mut().for_each(|x| x.resize(out.len(), 0.0));
    let difference = compare(&before, &out);

    let mut text = listen::lines(&out, &shown, &heard, &place);
    let said_of_it = listen::told(&difference, &shown, &place, true);
    text.push(named(pick("元との違い", "from before"), &said_of_it));
    report.summary = say!("{0}。{said_of_it}", "{0}. {said_of_it}", listen::found(&heard));
    report.text = text.join("\n");
    report.extra = vec![("settings", named_settings(&said, lock)), ("input", name.into()), ("latency_samples", said.at("latency_samples").clone())];
    report.extra.extend(listen::data(&out, &shown, &heard, &place));
    report.extra.push(("difference", listen::difference_data(&difference, &shown, &place)));
    report.files.push((pick("出た音", "sound").into(), shown));
    draw(args, pick("絵", "image"), &to.with_extension("png"), listen::picture(&out, &heard), report)
}

// ---- In words ----

/// More or less than before, with one digit and never −0
fn signed(db: f64) -> String {
    format!("{:+.1}", (db * 10.0).round() / 10.0 + 0.0).replace('-', "−")
}
fn decibels(value: &Value) -> String {
    value.number().map_or("−∞ dB".into(), |db| format!("{} dB", signed(db)))
}
fn level(value: &Value) -> String {
    value.number().map_or("−∞".into(), |db| format!("{db:.1}").replace('-', "−"))
}
fn milliseconds(value: &Value) -> String {
    value.number().map_or(pick("分からない", "unclear").into(), |ms| if ms < 10.0 { format!("{ms:.2} ms") } else { format!("{ms:.0} ms") })
}
fn rounded(db: f64) -> String {
    format!("{db:.0} dB").replace('-', "−")
}
/// The harmonic that is strongest, if there is one
fn strongest(harmonics: &Value) -> Option<(String, f64)> {
    let Value::Table(all) = harmonics else { return None };
    all.items.iter().filter_map(|item| Some((item.key.clone(), item.value.number()?))).max_by(|a, b| a.1.total_cmp(&b.1))
}
fn distortion(tone: &Value) -> String {
    let percent = tone.at("thd_percent").number().unwrap_or(0.0);
    match strongest(tone.at("harmonics_db")) {
        Some((which, db)) => say!("歪み {percent:.3} %（一番強いのは {which} 倍音、{0}）", "distortion {percent:.3} % (the strongest is harmonic {which}, {0})", rounded(db)),
        None => pick("歪みなし", "no distortion").into(),
    }
}
fn gain(tone: &Value) -> Value {
    match (tone.at("out_dbfs").number(), tone.at("in_dbfs").number()) {
        (Some(out), Some(sent)) => Value::Number(out - sent),
        _ => Value::Null,
    }
}
fn effect_in_short(data: &Value) -> String {
    let tone = data.at("sine_1k_-18");
    let alias = data.at("alias_db").number().map_or(String::new(), |db| say!("。折り返し {0}", "; aliasing at {0}", rounded(db)));
    say!("1 kHz で {0}、{1}{alias}", "{0} at 1 kHz, {1}{alias}", decibels(&gain(tone)), distortion(tone))
}
fn instrument_in_short(data: &Value) -> String {
    let cents = data.at("notes").list().iter().filter_map(|note| note.at("cents").number()).fold(0.0_f64, |most, cents| most.max(cents.abs()));
    let silent = data.at("notes").list().iter().filter(|note| note.at("hz").number().is_none()).count();
    let lufs = level(data.at("level").at("out_lufs"));
    let less = if silent > 0 { say!("。高さの分からない音 {silent}", "; {silent} notes without a clear pitch") } else { String::new() };
    say!("音程のずれは {cents:.1} セントまで、{lufs} LUFS{less}", "in tune within {cents:.1} cents, {lufs} LUFS{less}")
}
fn sent_in_short(data: &Value) -> String {
    let all = data.at("sent").list();
    if all.is_empty() {
        return pick("和音を 2 秒押さえても、音符が 1 つも出ない", "no notes come out while a chord is held for 2 seconds").into();
    }
    let keys: std::collections::BTreeSet<_> = all.iter().filter_map(|note| note.at("key").whole()).collect();
    say!("和音を 2 秒押さえると、音符が {0} 個（高さは {1} 通り）", "{0} notes on {1} different keys while a chord is held for 2 seconds", all.len(), keys.len())
}
fn sent_lines(data: &Value) -> Vec<String> {
    let one = |note: &Value| {
        let long = note.at("long_ms").number().map_or(pick("鳴ったまま", "never released").into(), |ms| say!("{ms:.1} ms 鳴る", "{ms:.1} ms long"));
        named(&format!("{:.1} ms", note.at("at_ms").number().unwrap_or(0.0)), &say!("鍵 {0}、強さ {1}、{long}", "key {0}, force {1}, {long}", note.at("key"), note.at("force")))
    };
    data.at("sent").list().iter().map(one).collect()
}
fn effect_lines(data: &Value) -> Vec<String> {
    let mut out = Vec::new();
    let mut line = |name: &str, text: String| out.push(named(name, &text));
    let size = data.at("level");
    line(pick("大きさ", "level"), say!("{0} LUFS を入れて {1} LUFS、頂点 {2} dBTP", "{0} LUFS in, {1} LUFS out, peak {2} dBTP", level(size.at("in_lufs")), level(size.at("out_lufs")), level(size.at("true_peak_dbtp"))));
    for (name, key) in [("1 kHz −18", "sine_1k_-18"), ("1 kHz −6", "sine_1k_-6")] {
        line(name, format!("{}{}{}", decibels(&gain(data.at(key))), pick("、", ", "), distortion(data.at(key))));
    }
    let curve = curve(data.at("response_db"));
    let some: Vec<String> = [31, 63, 125, 250, 500, 1000, 2000, 4000, 8000, 16000].iter().filter_map(|hz| {
        let near = curve.iter().min_by_key(|one| (one.0 as i64 - hz).abs())?;
        Some(format!("{} {}", if near.0 < 1000.0 { near.0.to_string() } else { format!("{}k", near.0 / 1000.0) }, near.1.map_or("−∞".into(), signed)))
    }).collect();
    line(pick("周波数", "response"), format!("{} dB", some.join(", ")));
    let high = |key: &str| data.at(key).number().map_or(pick("なし", "none").into(), rounded);
    line(pick("折り返し", "aliasing"), say!("{0}、高い 2 音の混ざり {1}", "{0}, two high tones mixing {1}", high("alias_db"), high("intermod_db")));
    let pulse = data.at("pulse");
    let whole = |key: &str| pulse.at(key).whole().map_or(pick("なし", "none").into(), |n| n.to_string());
    line(pick("パルス", "pulse"), say!("遅延 {0} サンプル（製品の報告 {1}）、60 dB 下がるまで {2}", "arrives after {0} samples (the product reports {1}), 60 dB down after {2}", whole("largest_sample"), data.at("latency_samples").whole().unwrap_or(0), milliseconds(pulse.at("falls_60_db_ms"))));
    let swing = data.at("swing");
    if swing.at("attack_ms").number().is_some() || swing.at("release_ms").number().is_some() {
        line(pick("動き", "movement"), say!("小さい音に {0}、大きい音に {1}。下がるまで {2}、戻るまで {3}", "{0} for quiet sound, {1} for loud; attack {2}, release {3}", decibels(swing.at("quiet_db")), decibels(swing.at("loud_db")), milliseconds(swing.at("attack_ms")), milliseconds(swing.at("release_ms"))));
    }
    line(pick("無音のとき", "silence"), format!("{} dBFS", level(data.at("noise_dbfs"))));
    out
}
fn instrument_lines(data: &Value) -> Vec<String> {
    let note = |note: &Value| {
        let name = say!("鍵 {}", "key {}", note.at("key").whole().unwrap_or(0));
        let pitch = note.at("hz").number().map_or(pick("高さなし", "no clear pitch").into(), |hz| say!("{hz:.1} Hz（{0} セント）", "{hz:.1} Hz ({0} cents)", signed(note.at("cents").number().unwrap_or(0.0))));
        let text = say!("{pitch}、{0} dBFS、鳴り始め {1}、離してから {2}", "{pitch}, {0} dBFS, attack {1}, release {2}", level(note.at("out_dbfs")), milliseconds(note.at("attack_ms")), milliseconds(note.at("release_ms")));
        named(&name, &text)
    };
    let mut out: Vec<String> = data.at("notes").list().iter().map(note).collect();
    let size = data.at("level");
    out.push(named(pick("大きさ", "level"), &say!("和音の続きで {0} LUFS、頂点 {1} dBTP", "{0} LUFS with chords, peak {1} dBTP", level(size.at("out_lufs")), level(size.at("true_peak_dbtp")))));
    out.push(named(pick("無音のとき", "silence"), &format!("{} dBFS", level(data.at("noise_dbfs")))));
    out
}

// ---- Compared with an earlier build ----

pub struct Change {
    pub what: String,
    pub before: Value,
    pub now: Value,
    pub size: f64, // in dB. For what is not in dB, that of how many times larger one is
}
impl Change {
    fn text(&self) -> String {
        format!("{}: {} → {}", self.what, self.before, self.now)
    }
    fn value(&self) -> Value {
        table([("what", self.what.as_str().into()), ("before", self.before.clone()), ("now", self.now.clone())])
    }
}
/// What is not the same number in the two answers, largest first
pub fn changes(now: &Value, before: &Value) -> Vec<Change> {
    fn walk(what: &str, before: &Value, now: &Value, out: &mut Vec<Change>) {
        match (before, now) {
            (Value::Table(a), Value::Table(b)) => {
                let keys = b.items.iter().chain(a.items.iter().filter(|item| b.items.iter().all(|other| other.key != item.key))).map(|item| &item.key);
                for key in keys.filter(|key| !["spectrum", "curve", "settings"].contains(&key.as_str())) {
                    let name = if what.is_empty() { key.clone() } else { format!("{what}.{key}") };
                    walk(&name, before.at(key), now.at(key), out);
                }
            }
            (Value::List(a), Value::List(b)) => {
                (0..a.len().max(b.len())).for_each(|i| walk(&format!("{what}[{i}]"), a.get(i).unwrap_or(&Value::Null), b.get(i).unwrap_or(&Value::Null), out));
            }
            _ if before.to_string() == now.to_string() => {}
            _ => {
                let is_level = ["db", "dbfs", "lufs", "dbtp"].iter().any(|unit| what.rsplit(['.', '_']).any(|word| word == *unit));
                let size = match (before.number(), now.number()) {
                    (Some(a), Some(b)) if is_level => (a - b).abs(),
                    (Some(a), Some(b)) if a * b > 0.0 => 20.0 * (a / b).log10().abs(),
                    _ => f64::INFINITY, // there was nothing before, or there is nothing now
                };
                out.push(Change { what: what.into(), before: before.clone(), now: now.clone(), size });
            }
        }
    }
    let mut out = Vec::new();
    walk("", before, now, &mut out);
    out.sort_by(|a, b| b.size.total_cmp(&a.size));
    out
}

// ---- The images ----

const WIDE: f32 = 760.0;
const HIGH: f32 = 360.0;
const INSIDE: Area = Area { x0: 56.0, y0: 48.0, x1: WIDE - 24.0, y1: HIGH - 34.0 };

/// Hz, and dB. None where nothing comes out
fn curve(said: &Value) -> Vec<(f64, Option<f64>)> {
    let Value::Table(all) = said else { return Vec::new() };
    all.items.iter().filter_map(|item| Some((item.key.parse().ok()?, item.value.number()))).collect()
}
fn across(hz: f64) -> f32 {
    INSIDE.x0 + (INSIDE.x1 - INSIDE.x0) * ((hz / 20.0).ln() / 1000.0_f64.ln()) as f32
}
/// The title, the lines for the pitches and those for the levels
fn ground(to: &mut Sheet, title: &str, old: bool, rows: impl Iterator<Item = f64>, down: &dyn Fn(f64) -> f32) {
    to.text(title, at(INSIDE.x0, 26.0), NAME, INK, Side::Left);
    if old {
        to.text(pick("細い線は前のビルド", "the thin line is the earlier build"), at(INSIDE.x1, 26.0), UNIT, SOFT, Side::Right);
    }
    for (hz, name) in [(20.0, "20"), (50.0, "50"), (100.0, "100"), (200.0, "200"), (500.0, "500"), (1000.0, "1k"), (2000.0, "2k"), (5000.0, "5k"), (10000.0, "10k"), (20000.0, "20k")] {
        to.line(at(across(hz), INSIDE.y0), at(across(hz), INSIDE.y1), 1.0, HINT);
        to.text(name, at(across(hz), INSIDE.y1 + 18.0), MARKS, SOFT, Side::Middle);
    }
    for db in rows {
        to.line(at(INSIDE.x0, down(db)), at(INSIDE.x1, down(db)), 1.0, if db == 0.0 { FAINT } else { HINT });
        to.text(&format!("{db}").replace('-', "−"), at(INSIDE.x0 - 10.0, down(db) + 4.0), MARKS, SOFT, Side::Right);
    }
}
fn response_image(now: &[(f64, Option<f64>)], old: Option<&[(f64, Option<f64>)]>) -> (usize, Vec<u32>) {
    // From the highest down to 60 dB below it, but always with 0 in sight
    let all = || now.iter().chain(old.unwrap_or(&[])).filter_map(|one| one.1);
    let top = all().fold(0.0_f64, f64::max);
    let up = (((top + 3.0) / 6.0).ceil() * 6.0).max(6.0);
    let low = (((all().fold(0.0_f64, f64::min).max(top - 60.0) - 3.0) / 6.0).floor() * 6.0).min(-12.0);
    let step = if up - low > 36.0 { 12.0 } else { 6.0 };
    let down = move |db: f64| INSIDE.y0 + (INSIDE.y1 - INSIDE.y0) * ((up - db) / (up - low)) as f32;
    paint(WIDE, HIGH, 2.0, |to| {
        let first = (low / step).ceil() as i32;
        ground(to, pick("周波数特性（dB）", "Frequency response (dB)"), old.is_some(), (first..=(up / step).floor() as i32).map(|k| f64::from(k) * step), &down);
        let line = |all: &[(f64, Option<f64>)]| all.iter().map(|(hz, db)| at(across(*hz), down(db.unwrap_or(low).clamp(low, up)))).collect::<Vec<_>>();
        if let Some(old) = old {
            to.path(line(old), 1.2, FAINT);
        }
        to.path(line(now), 4.0, INK);
    })
}
fn spectrum_image(title: &str, now: &[f64], old: Option<&[f64]>) -> (usize, Vec<u32>) {
    const LOW: f64 = -140.0;
    let down = |db: f64| INSIDE.y0 + (INSIDE.y1 - INSIDE.y0) * (db.clamp(LOW, 0.0) / LOW) as f32;
    paint(WIDE, HIGH, 2.0, |to| {
        ground(to, &say!("{title}（dBFS）", "{title} (dBFS)"), old.is_some(), (0..=7).map(|k| 0.0 - f64::from(k) * 20.0), &down);
        let place = |i: usize, count: usize| INSIDE.x0 + (INSIDE.x1 - INSIDE.x0) * (i as f32 + 0.5) / count.max(1) as f32;
        let line = |all: &[f64]| all.iter().enumerate().map(|(i, db)| at(place(i, all.len()), down(*db))).collect::<Vec<_>>();
        if let Some(old) = old {
            to.path(line(old), 1.2, FAINT);
        }
        to.path(line(now), 2.0, INK);
    })
}
