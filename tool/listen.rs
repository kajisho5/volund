//! volund listen: with --file it measures a finished sound and tells what was found, with its places; otherwise it sends sounds through the product (tool/through.rs).
//! It does not judge (docs/spec.md 16.1)

use crate::cli::{Args, Opt};
use crate::files::{self, from};
use crate::report::{Done, Problem, Report, USAGE};
use crate::sound::{Difference, Ear, Heard, Side, compare, fine, hear};
use crate::text::{count, pick, say};
use crate::value::{Value, table};
use crate::wav::{self, Wave};
use crate::{png, through};
use std::ffi::OsStr;
use std::fs;
use std::path::{Path, PathBuf};

const MOST: usize = 100; // how many of each kind are listed

pub fn options() -> Vec<Opt> {
    vec![
        Opt::value("--set", "drive=12", pick("つまみの値。並べて書ける", "parameter values; more than one is fine")).many().not_with("--file"),
        Opt::value("--input", "a.wav", pick("この音を製品に通し、出た音を測る", "send this sound through the product and measure what comes out")).not_with("--file"),
        Opt::value("--file", "a.wav", pick("製品でなく、このファイルを測る", "measure this file and not the product")),
        Opt::value("--compare", "OLD", pick("これとの違い。前のプラグイン（.clap か .vst3）か、--file なら WAV", "how it differs from this: an earlier plug-in (.clap or .vst3), or a WAV with --file")).not_with("--input"),
        Opt::value("--out", "DIR", pick("絵と音を置くフォルダ。書かなければ build/listen", "folder for the images and the sound; build/listen if left out")),
    ]
}

/// dBFS of a size from 0 to 1. null for silence
pub fn db(size: f64) -> Value {
    level(20.0 * size.log10())
}
pub fn level(db: f64) -> Value {
    if db.is_finite() { round(db, 2) } else { Value::Null }
}
pub fn round(x: f64, digits: i32) -> Value {
    let scale = 10.0_f64.powi(digits);
    Value::Number((x * scale).round() / scale + 0.0) // never −0
}

pub fn load(args: &Args, name: &str, report: &mut Report) -> Done<(Wave, String)> {
    let word = args.value(name).unwrap_or_default();
    let path = args.root.join(PathBuf::from(word));
    let shown = from(&args.root, &path);
    let read = fs::read(&path).map_err(|e| e.to_string()).and_then(|data| wav::read(&data));
    match read {
        Ok(wave) => Ok((wave, shown)),
        Err(why) => {
            let title = say!("測れない：{shown}", "cannot measure {shown}");
            let expected = pick("1 か 2 チャンネルの WAV（16・24・32 ビット、32・64 ビットの浮動小数点）", "WAV with 1 or 2 channels: 16, 24 or 32 bits, 32 or 64 bits floating point");
            report.stop(USAGE, Problem::new("usage", title).expected(expected).why(why))
        }
    }
}

pub fn run(args: &Args, report: &mut Report) -> Done<()> {
    if !args.has("--file") {
        return through::run(args, report);
    }
    let (wave, name) = load(args, "--file", report)?;
    let other = if args.has("--compare") { Some(load(args, "--compare", report)?) } else { None };
    if let Some((other, second)) = &other
        && (other.rate, other.sound.len()) != (wave.rate, wave.sound.len())
    {
        let shape = |wave: &Wave| say!("{} Hz、{} チャンネル", "{} Hz, {} channel(s)", wave.rate, wave.sound.len());
        let title = say!("{name} と {second} は、比べられない", "{name} and {second} cannot be compared");
        return report.stop(USAGE, Problem::new("usage", title).found(shape(other)).expected(shape(&wave)));
    }

    let heard = hear(&wave);
    let place = Places { rate: f64::from(wave.rate) };
    let mut text = lines(&wave, &name, &heard, &place);
    report.extra = data(&wave, &name, &heard, &place);
    report.summary = [Some(found(&heard)), cut_off(&wave, &name)].into_iter().flatten().collect::<Vec<_>>().join(pick("。", ". "));
    if let Some((other, second)) = &other {
        let difference = compare(&wave, other);
        let said = [Some(told(&difference, second, &place, false)), cut_off(other, second)].into_iter().flatten().collect::<Vec<_>>().join(pick("。", ". "));
        report.summary = say!("{0}。{said}", "{0}. {said}", report.summary);
        text.push(named(pick("違い", "difference"), &said));
        let mut data = difference_data(&difference, second, &place);
        written(other).into_iter().for_each(|(key, value)| data.set(key, value));
        report.extra.push(("difference", data));
    }
    report.text = text.join("\n");

    let image = folder(args).join(format!("{}.png", stem(args, "--file")));
    draw(args, pick("絵", "image"), &image, picture(&wave, &heard), report)
}

/// Where the images go
pub fn folder(args: &Args) -> PathBuf {
    args.value("--out").map_or(args.root.join("build/listen"), |folder| args.root.join(PathBuf::from(folder)))
}
/// The name of a file without its ending
pub fn stem(args: &Args, name: &str) -> String {
    PathBuf::from(args.value(name).unwrap_or(OsStr::new("a"))).file_stem().map_or_else(|| "sound".into(), |stem| stem.to_string_lossy().into_owned())
}
pub fn draw(args: &Args, what: &str, image: &Path, (width, pixels): (usize, Vec<u32>), report: &mut Report) -> Done<()> {
    if let Err(files::Trouble { file, why }) = files::put(image, &png::write(width, &pixels), false) {
        let title = say!("絵を書けない：{0}", "cannot write the image {0}", file.display());
        return report.stop(USAGE, Problem::new("usage", title).why(why.to_string()));
    }
    report.files.push((what.into(), from(&args.root, image)));
    Ok(())
}

// ---- As data ----

pub struct Places {
    pub rate: f64,
}
impl Places {
    fn seconds(&self, at: usize) -> Value {
        round(at as f64 / self.rate, 6)
    }
    fn ms(&self, long: usize) -> Value {
        round(long as f64 * 1000.0 / self.rate, 3)
    }
    /// The place, and what more there is to say about it
    fn one<const N: usize>(&self, at: usize, side: Option<Side>, more: [(&str, Value); N]) -> Value {
        let mut one = table([("at_sample", at.into()), ("at_s", self.seconds(at))]);
        if let Some(side) = side {
            one.set("channel", side.name().into());
        }
        more.into_iter().for_each(|(key, value)| one.set(key, value));
        one
    }
}
pub fn alike(alike: Option<f64>, digits: i32) -> Value {
    alike.map_or(Value::Null, |alike| round(alike, digits))
}
fn listed<T>(all: &[T], one: impl Fn(&T) -> Value) -> Value {
    table([("count", all.len().into()), ("list", Value::List(all.iter().take(MOST).map(one).collect()))])
}

/// What the header promises, and what is left over
fn written(wave: &Wave) -> [(&'static str, Value); 2] {
    [("header_samples", wave.said.map_or(Value::Null, Value::from)), ("rest_bytes", wave.rest.into())]
}
pub fn data(wave: &Wave, name: &str, heard: &Heard, place: &Places) -> Vec<(&'static str, Value)> {
    let long = |at: usize, side: Option<Side>, long: usize| place.one(at, side, [("samples", long.into()), ("ms", place.ms(long))]);
    let mut clips = listed(&heard.clips, |clip| place.one(clip.at, Some(clip.side), [("samples", clip.long.into()), ("dbfs", db(clip.level))]));
    clips.set("over", heard.over.into());
    let sides = [("left_dbfs", 0), ("right_dbfs", 1)].map(|(key, c)| (key, heard.sides.get(c).map_or(Value::Null, |size| db(*size))));
    let mut sides = table(sides);
    sides.set("alike", alike(heard.alike, 4));
    let mut file = table([
        ("path", name.into()), ("format", wave.format.into()), ("rate", (wave.rate as usize).into()), ("channels", wave.sound.len().into()),
        ("samples", wave.len().into()), ("seconds", place.seconds(wave.len())),
    ]);
    written(wave).into_iter().for_each(|(key, value)| file.set(key, value));
    let octaves = heard.octaves.iter().map(|(hz, power)| table([("hz", if hz.fract() == 0.0 { (*hz as usize).into() } else { (*hz).into() }), ("dbfs", level(10.0 * power.log10()))]));
    vec![
        ("file", file),
        ("level", table([
            ("lufs", level(heard.lufs)), ("loudest_lufs", level(heard.loudest)), ("true_peak_dbtp", db(heard.true_peak)), ("peak_dbfs", db(heard.peak)),
            ("rms_dbfs", db(heard.rms)),
        ])),
        ("sides", sides),
        ("octaves_db", Value::List(octaves.collect())),
        ("steps", listed(&heard.steps, |step| place.one(step.at, Some(step.side), [("dbfs", db(step.size)), ("times", round(step.times, 1))]))),
        ("edges", table([("count", heard.edges.count.into()), ("every_samples", heard.edges.every.into()), ("every_ms", place.ms(heard.edges.every))])),
        ("gaps", listed(&heard.gaps, |gap| long(gap.at, Some(gap.side), gap.long))),
        ("silences", listed(&heard.silences, |silence| long(silence.0, Some(if wave.sound.len() == 1 { Side::Left } else { Side::Both }), silence.1))),
        ("clips", clips),
        ("dc", Value::List(heard.dc.iter().map(|dc| round(*dc, 6)).collect())),
        ("not_numbers", not_numbers(&heard.wrong, place)),
        ("print", heard.print.as_str().into()),
        ("parts", Value::List(heard.parts.iter().map(|(at, rms, peak)| place.one(*at, None, [("rms_dbfs", db(*rms)), ("peak_dbfs", db(*peak))])).collect())),
    ]
}
fn not_numbers(all: &[(usize, Side)], place: &Places) -> Value {
    listed(all, |(at, side)| place.one(*at, Some(*side), []))
}
pub fn difference_data(difference: &Difference, name: &str, place: &Places) -> Value {
    let mut out = table([("path", name.into()), ("same", difference.same.into()), ("samples", difference.long[1].into()), ("both_samples", difference.both.into())]);
    if let Some(shift) = difference.shift {
        out.set("shift_samples", Value::Whole(shift));
        out.set("shift_ms", round(shift as f64 * 1000.0 / place.rate, 3));
        for (key, ends) in [("missing_samples", difference.missing), ("extra_samples", difference.extra)] {
            out.set(key, table([("before", ends.before.into()), ("after", ends.after.into())]));
        }
    }
    out.set("inverted", difference.inverted.into());
    out.set("alike", alike(difference.alike, 6));
    out.set("largest_dbfs", db(difference.largest));
    if difference.largest > 0.0 {
        out.set("at_sample", difference.at.into());
        out.set("at_s", place.seconds(difference.at));
        out.set("channel", difference.side.name().into());
    }
    out.set("first_sample", difference.first.map_or(Value::Null, Value::from));
    out.set("rms_dbfs", db(difference.rms));
    out.set("louder_db", difference.louder.map_or(Value::Null, |louder| round(louder, 2)));
    out.set("not_numbers", not_numbers(&difference.wrong[1], place));
    out
}

// ---- For people ----

const DC: f64 = 0.003; // −50 dBFS. Less than this is not worth a word

pub fn found(heard: &Heard) -> String {
    let kinds = [
        (heard.steps.len(), pick("急な段差", "sudden steps")),
        (heard.gaps.len(), pick("音切れ", "gaps")),
        (heard.clips.len(), pick("振り切れ", "places cut flat")),
        (heard.wrong.len(), pick("数でない値", "values that are not numbers")),
        (heard.dc.iter().filter(|dc| dc.abs() >= DC).count(), pick("直流のあるチャンネル", "channels with DC")),
    ];
    let there: Vec<String> = kinds.iter().filter(|kind| kind.0 > 0).map(|(n, name)| say!("{name} {n}", "{name}: {n}")).collect();
    if there.is_empty() { pick("段差・音切れ・振り切れ・直流は、見つからなかった", "no sudden steps, gaps, clipping or DC").into() } else { there.join(pick("、", ", ")) }
}
/// If the file ends before its header says
fn cut_off(wave: &Wave, name: &str) -> Option<String> {
    let bytes = if wave.rest > 0 { say!("と、次の 1 つの {} バイト", ", and {} bytes of the next one", wave.rest) } else { String::new() };
    let there = many(wave.len());
    match wave.said {
        Some(said) if said > wave.len() => Some(say!("{name} は途中で切れている：見出しでは {0} サンプルで、あるのは {there} サンプル{bytes}", "{name} is cut off: {there} of the {0} samples that its header promises are there{bytes}", many(said))),
        _ if wave.rest > 0 => Some(say!("{name} の終わりの {0} バイトは、1 サンプルに足りない", "the last {0} bytes of {name} are not a whole sample", wave.rest)),
        _ => None,
    }
}
fn many(n: usize) -> String {
    count(n as f64)
}
/// How the second differs, for every case in the table of docs/spec.md 16.1
pub fn told(difference: &Difference, name: &str, place: &Places, is_filled: bool) -> String {
    let [first, second] = difference.long;
    if difference.both == 0 {
        return match (first, second) {
            (0, 0) => pick("比べられる所がない：どちらにもサンプルがない", "nothing to compare: neither file has a sample").into(),
            _ => say!("比べられる所がない：1 つ目は {0} サンプル、{name} は {1} サンプル", "nothing to compare: the first file has {0} samples, and {name} has {1}", many(first), many(second)),
        };
    }
    if difference.same {
        return say!("{name} は全部のサンプルが同じ", "{name} is the same in every sample");
    }
    let wrong = match [0, 1].map(|k| difference.wrong[k].len()) {
        [0, 0] => String::new(),
        [first, this] => say!("。数でない値は 0 として比べた（1 つ目に {first}、こちらに {this}）", "; values that are not numbers were taken as 0 ({first} in the first file, {this} in this one)"),
    };
    let Some(shift) = difference.shift else {
        let long = if first == second { String::new() } else { say!("。長さは {0} サンプルで、{1} ではない", ", with {0} samples and not {1}", many(second), many(first)) };
        return match (difference.alike, difference.silent) {
            (Some(alike), _) => say!("{name} は別の音（似かた {alike:.2}）{long}{wrong}", "{name} is a different sound (alike {alike:.2}){long}{wrong}"),
            (None, [true, true]) => say!("どちらも無音{long}{wrong}", "both files are silent{long}{wrong}"),
            (None, [true, false]) => say!("1 つ目は無音で、{name} には音がある{long}{wrong}", "the first file is silent, and {name} is not{long}{wrong}"),
            (None, [false, true]) => say!("{name} は無音で、1 つ目には音がある{long}{wrong}", "{name} is silent, and the first file is not{long}{wrong}"),
            (None, [false, false]) => say!("{name} は別の音{long}{wrong}", "{name} is a different sound{long}{wrong}"),
        };
    };
    let ms = shift.abs() as f64 * 1000.0 / place.rate;
    let late = match shift {
        0 => say!("{name} に、ずれはない", "{name} is not shifted"),
        1.. => say!("{name} は {shift} サンプル（{ms:.3} ms）遅い", "{name} is {shift} samples ({ms:.3} ms) later"),
        _ => say!("{name} は {} サンプル（{ms:.3} ms）早い", "{name} is {} samples ({ms:.3} ms) earlier", -shift),
    };
    let late = match (difference.inverted, shift) {
        (false, _) => late,
        (true, 0) => say!("{late}。波形の上下が逆（逆相）", "{late} but has its polarity inverted"),
        (true, _) => say!("{late}。波形の上下が逆（逆相）", "{late} and has its polarity inverted"),
    };
    // What one has before the other begins is the shift. What is left at the end is told apart
    let ms = |long: usize| long as f64 * 1000.0 / place.rate;
    let end = match (difference.missing.after, difference.extra.after) {
        (0, 0) => String::new(),
        _ if is_filled => String::new(),
        (0, more) => say!("。1 つ目が終わったあとも、{0} サンプル（{1:.3} ms）続く", "; after the end of the first file it goes on for {0} samples ({1:.3} ms)", many(more), ms(more)),
        (less, _) => say!("。1 つ目の最後の {0} サンプル（{1:.3} ms）は、ここにない", "; the last {0} samples ({1:.3} ms) of the first file are not in it", many(less), ms(less)),
    };
    if difference.largest == 0.0 {
        return match &end[..] {
            "" => say!("{late}。そのほかは同じ{wrong}", "{late}, and otherwise the same{wrong}"),
            _ => say!("{late}。重なる {0} サンプルは同じ{end}{wrong}", "{late}, and the {0} samples that both have are the same{end}{wrong}", many(difference.both)),
        };
    }
    let (size, at) = (20.0 * difference.largest.log10(), difference.at as f64 / place.rate);
    say!("{late}。一番大きな差は {at:.6} 秒で {size:.1} dBFS{end}{wrong}", "{late}; the largest difference is {size:.1} dBFS at {at:.6} s{end}{wrong}")
}

/// The name in a column of its own. A Japanese letter is as wide as two others
pub fn named(name: &str, text: &str) -> String {
    let wide: usize = name.chars().map(|letter| if letter.is_ascii() { 1 } else { 2 }).sum();
    format!("{name}{:1$} {text}", "", 12_usize.saturating_sub(wide))
}
pub fn lines(wave: &Wave, name: &str, heard: &Heard, place: &Places) -> Vec<String> {
    let number = |db: f64| if db.is_finite() { format!("{:.1}", (db * 10.0).round() / 10.0 + 0.0) } else { "−∞".into() };
    let size = |size: f64| number(20.0 * size.log10());
    let seconds = |at: usize| at as f64 / place.rate;
    let mut out = Vec::new();
    let mut line = |name: &str, text: String| out.push(named(name, &text));
    let long = seconds(wave.len());
    line(pick("ファイル", "file"), say!("{name}：{0}:{1:06.3}、{2} Hz、{3} チャンネル、{4}", "{name}: {0}:{1:06.3}, {2} Hz, {3} channel(s), {4}", (long / 60.0) as usize, long % 60.0, wave.rate, wave.sound.len(), wave.format));
    if let Some(cut) = cut_off(wave, name) {
        line("", cut);
    } else if wave.said.is_none() {
        line("", pick("見出しに長さが書かれていないので、ファイルの終わりまで読んだ", "the header does not say how long it is, so it was read to the end of the file").into());
    }
    let level = [number(heard.lufs), number(heard.loudest), size(heard.true_peak), size(heard.peak), size(heard.rms)];
    let [lufs, loudest, between, peak, mean] = level;
    line(pick("大きさ", "level"), say!("{lufs} LUFS（一番大きい 3 秒は {loudest}）、頂点 {between} dBTP・{peak} dBFS、平均 {mean} dBFS", "{lufs} LUFS (loudest 3 seconds {loudest}), peak {between} dBTP, {peak} dBFS, average {mean} dBFS"));
    if let [left, right] = heard.sides[..] {
        let alike = heard.alike.map_or(String::new(), |alike| say!("、そろい方 {alike:.2}", ", alike {alike:.2}"));
        line(pick("左右", "sides"), say!("左 {0} dBFS、右 {1} dBFS{alike}", "left {0} dBFS, right {1} dBFS{alike}", size(left), size(right)));
    }
    let octaves: Vec<String> = heard.octaves.iter().map(|(hz, power)| format!("{} {}", if *hz < 1000.0 { hz.to_string() } else { format!("{}k", hz / 1000.0) }, number(10.0 * power.log10()))).collect();
    line(pick("高さ", "pitch"), format!("{} dBFS", octaves.join(", ")));

    const SHOWN: usize = 8;
    let side = |side: Side| match (heard.sides.len(), side) {
        (1, _) | (_, Side::Both) => "",
        (_, Side::Left) => pick("、左だけ", ", left only"),
        (_, Side::Right) => pick("、右だけ", ", right only"),
    };
    let at = |at: usize| say!("{0:.6} 秒（サンプル {1}）", "{0:.6} s (sample {1})", seconds(at), count(at as f64));
    let mut list = |name: &str, all: Vec<String>| {
        let more = all.len().saturating_sub(SHOWN);
        for (i, one) in all.into_iter().take(SHOWN).enumerate() {
            line(if i == 0 { name } else { "" }, one);
        }
        if more > 0 {
            line("", say!("ほか {more}。100 までは --json で出る", "{more} more; --json has up to 100"));
        }
    };
    list(pick("急な段差", "steps"), heard.steps.iter().map(|step| say!("{0}：{1} dBFS、まわりの {2:.0} 倍{3}", "{0}: {1} dBFS, {2:.0} times what is around it{3}", at(step.at), size(step.size), step.times, side(step.side))).collect());
    if heard.edges.count > 0 {
        let (many, every) = (heard.edges.count, heard.edges.every);
        list(pick("くり返す角", "edges"), vec![say!("{many}、約 {every} サンプルごと（{0:.3} ms）", "{many}, about every {every} samples ({0:.3} ms)", every as f64 * 1000.0 / place.rate)]);
    }
    list(pick("音切れ", "gaps"), heard.gaps.iter().map(|gap| say!("{0}：{1:.3} ms{2}", "{0}: {1:.3} ms{2}", at(gap.at), seconds(gap.long) * 1000.0, side(gap.side))).collect());
    list(pick("無音", "silence"), heard.silences.iter().map(|silence| say!("{0}：{1:.3} 秒", "{0}: {1:.3} s", at(silence.0), seconds(silence.1))).collect());
    list(pick("振り切れ", "clipping"), heard.clips.iter().map(|clip| say!("{0}：{1} サンプル、{2} dBFS{3}", "{0}: {1} samples, {2} dBFS{3}", at(clip.at), clip.long, size(clip.level), side(clip.side))).collect());
    if heard.over > 0 {
        list("", vec![say!("0 dBFS を超えたサンプル {0}", "{0} samples beyond 0 dBFS", heard.over)]);
    }
    list(pick("数でない値", "not numbers"), heard.wrong.iter().map(|one| format!("{}{}", at(one.0), side(one.1))).collect());
    if heard.dc.iter().any(|dc| dc.abs() >= DC) {
        list(pick("直流", "DC"), vec![heard.dc.iter().map(|dc| format!("{dc:+.4}")).collect::<Vec<_>>().join(pick("（左）、", " (left), ")) + if heard.dc.len() == 2 { pick("（右）", " (right)") } else { "" }]);
    }
    out
}

// ---- The image ----

/// The whole file from left to right: the wave of each channel, then the strength of each pitch, and a red line at every fault
pub fn picture(wave: &Wave, heard: &Heard) -> (usize, Vec<u32>) {
    const WIDE: usize = 1600;
    const WAVE: usize = 180;
    const PITCH: usize = 360;
    const SPACE: usize = 12;
    const GROUND: u32 = 0x00ff_ffff;
    const ALARM: u32 = 0x00ed_3b17;
    // Between the ground and the ink
    let grey = |ink: f64| {
        let mixed = |ground: f64, dark: f64| (ground + (dark - ground) * ink.clamp(0.0, 1.0)).round() as u32;
        mixed(255.0, 17.0) << 16 | mixed(255.0, 19.0) << 8 | mixed(255.0, 23.0)
    };
    let count = wave.len().max(1);
    let high = (WAVE + SPACE) * wave.sound.len() + PITCH;
    let mut pixels = vec![GROUND; WIDE * high];
    let part = |x: usize| (x * count / WIDE).min(count)..((x + 1) * count / WIDE).max(x * count / WIDE + 1).min(count);
    for (c, sound) in wave.sound.iter().enumerate() {
        let top = c * (WAVE + SPACE);
        for x in 0..WIDE {
            let (low, up) = sound.get(part(x)).unwrap_or(&[]).iter().filter(|x| x.is_finite()).fold((0.0_f32, 0.0_f32), |(low, up), x| (low.min(*x), up.max(*x)));
            let row = |level: f32| ((1.0 - f64::from(level).clamp(-1.0, 1.0)) * 0.5 * (WAVE - 1) as f64).round() as usize;
            for y in row(up)..=row(low) {
                pixels[(top + y) * WIDE + x] = grey(1.0);
            }
        }
    }
    let top = (WAVE + SPACE) * wave.sound.len();
    let size = (fine(wave.rate) / 2).clamp(256, 16384); // half as long as for the numbers: when something happens has to be seen as well
    let mut ear = Ear::new(size);
    let (mut power, step) = (vec![0.0; size / 2], f64::from(wave.rate) / size as f64);
    let finite: Vec<Vec<f32>> = wave.sound.iter().map(|x| x.iter().map(|x| if x.is_finite() { *x } else { 0.0 }).collect()).collect();
    let edge = |y: f64| 20_000.0 * (0.001_f64).powf(y / PITCH as f64) / step; // from 20 kHz at the top to 20 Hz
    for x in 0..WIDE {
        let middle = (part(x).start + part(x).end) / 2;
        ear.hear(&finite, middle as isize - (size / 2) as isize, &mut power);
        for y in 0..PITCH {
            let (from, to) = (edge(y as f64 + 1.0).ceil() as usize, edge(y as f64).ceil() as usize);
            let level = |k: usize| 10.0 * power.get(k).copied().unwrap_or(0.0).max(1e-20).log10();
            let strongest = if from < to {
                (from..to).map(level).fold(-200.0, f64::max)
            } else {
                // Lower down, several rows share the space between two frequencies
                let place = edge(y as f64 + 0.5);
                level(place as usize) + (level(place as usize + 1) - level(place as usize)) * place.fract()
            };
            pixels[(top + y) * WIDE + x] = grey((strongest + 100.0) / 85.0);
        }
    }
    let places = heard.steps.iter().map(|step| step.at).chain(heard.gaps.iter().map(|gap| gap.at)).chain(heard.clips.iter().map(|clip| clip.at)).chain(heard.wrong.iter().map(|one| one.0));
    let mut marked = vec![false; WIDE];
    places.map(|at| at * WIDE / count).filter(|x| *x < WIDE).for_each(|x| marked[x] = true);
    // Where one follows on another, the line would hide the sound: there it is only in the space below each wave
    let is_marked = |x: Option<usize>| x.and_then(|x| marked.get(x)).is_some_and(|marked| *marked);
    for x in (0..WIDE).filter(|x| marked[*x]) {
        let is_inside = is_marked(x.checked_sub(1)) && is_marked(Some(x + 1));
        let is_space = |y: usize| y < top && y % (WAVE + SPACE) >= WAVE;
        (0..high).filter(|y| !is_inside || is_space(*y)).for_each(|y| pixels[y * WIDE + x] = ALARM);
    }
    (WIDE, pixels)
}
