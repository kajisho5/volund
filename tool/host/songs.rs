//! Opens the songs saved with released versions in the current one and plays them (S14 and P04). Also records them (volund temper --record)

use super::bench::{Bench, Curve, Knot, Random, Sound, decibels, play};
use super::check::{Items, Verdict, failed, passed, quiet_text, skipped};
use super::plugin::{Done, Plugin};
use crate::files;
use crate::songs::{self, Move, PARTS, Print, Record, Song};
use crate::text::{pick, say};

pub const ITEMS: Items = &[("S14", same_sound), ("P04", old_states), ("record", record)];

/// The songs to record: the name, and the rate to play it at
const SONGS: [(&str, u32); 4] = [("default", 48000), ("random-1", 44100), ("random-2", 96000), (MOVING, 48000)];
const MOVING: &str = "moving"; // a song in which the knobs move
const MOVES: usize = 12;
const HALF: f64 = 1.0; // the length of half a song (in seconds). The first half is noise, the second is silence

/// Opens a song and plays it. None if the saved data cannot be read
fn sing(b: &Bench, song: &Song) -> Done<Option<Sound>> {
    // Songs of earlier versions know nothing of an output or a side-chain that was added later
    let mut b = b.at(f64::from(song.rate));
    b.folded = true;
    let mut p = b.create()?;
    if !p.load(&song.state, 4096) {
        return Ok(None);
    }
    b.start(&mut *p, b.rate(), 512, false)?;
    let late = p.latency(); // plays longer by the amount the host lines up, and cuts off the start
    let mut input = b.noise(HALF, 1);
    input.add(&Sound::silence(b.channels, b.samples(HALF) + late));
    let mut take = b.take(input);
    if !song.sidechain {
        take.side = Sound::default(); // nothing was connected in earlier songs to an input that was added later
    }
    take.side.channels.truncate(b.side_channels);
    take.keys.retain(|key| key.finger.is_none()); // a record stays good when a product starts to receive the movements of the fingers
    take.curves = curves(&b, &*p, &song.moves);
    let mut sound = play(&mut *p, &take)?;
    sound.channels.iter_mut().for_each(|x| drop(x.drain(..late)));
    Ok(Some(sound))
}

pub fn curves(b: &Bench, p: &dyn Plugin, moves: &[Move]) -> Vec<Curve> {
    let mut curves: Vec<Curve> = Vec::new();
    for one in moves {
        let Some(param) = b.params.iter().position(|param| param.id == one.n) else { continue }; // a knob that no longer exists
        let last = b.params[param].steps.saturating_sub(1).max(1) as f64; // steps can be added later
        let place = curves.iter().position(|curve| curve.param == param).unwrap_or(curves.len());
        if place == curves.len() {
            curves.push(Curve::new(param, [(0, p.value(param))]));
        }
        let knots = &mut curves[place].knots;
        let before = knots[knots.len() - 1].value;
        knots.extend([Knot { time: one.time - 1, value: before }, Knot { time: one.time, value: one.value / last }]);
    }
    curves
}

/// The difference from the recorded sound
struct Gap {
    level: f64,         // the average difference in the part that differs most. 0 if not even one bit differs
    from: Option<f64>, // if it goes over the limit, where that starts (in seconds)
}
fn compare(b: &Bench, old: &Print, new: &Print) -> Gap {
    let gaps = if old == new { Vec::new() } else { old.gaps(new) };
    let limit = 10_f64.powf(b.limit(-120.0) / 20.0);
    let from = gaps.iter().position(|gap| gap.is_nan() || *gap >= limit);
    let level = gaps.iter().fold(0.0, |top: f64, gap| if gap.is_nan() { f64::INFINITY } else { top.max(*gap).max(1e-8) }); // the fingerprint can only tell down to −160 dBFS
    Gap { level, from: from.map(|part| 2.0 * HALF * part as f64 / PARTS as f64) }
}
/// A size as an estimate, such as −43 dBFS
fn about(level: f64) -> String {
    if level.is_finite() { format!("{:.0} dBFS", decibels(level)) } else { say!("有限でない値", "a value that is not finite") }
}
fn told(version: &str, song: &Song, gap: &Gap) -> Option<String> {
    let (name, level, from) = (&song.name, about(gap.level), gap.from?);
    Some(say!("{version} の {name}：差 およそ {level}、{from:.2} 秒から", "{version} {name}: difference about {level}, from {from:.2} s"))
}

fn nothing_yet() -> Verdict {
    let reason = pick("まだ記録がない。公開するときに、volund temper --record で残す", "nothing is recorded yet; run volund temper --record when you release");
    skipped(reason)
}
fn cannot_load(found: &str) -> Verdict {
    let title = say!("前のバージョンで保存した曲を開けない", "A song saved by a previous version does not open");
    failed(title, found, say!("全部開ける", "every song opens"))
}

// ---- S14 the sound of songs from earlier versions ---------------------------

/// For programs too: the same to the last bit, or only within the limit
fn told_same(how: &str, measured: String) -> Verdict {
    Verdict { more: vec![("same", how.into())], ..passed(measured) }
}
fn same_sound(b: &Bench) -> Done<Verdict> {
    let first = || skipped(pick("前の曲を開けないので、鳴らしていない。先に P04 を直す", "the old songs do not open; fix P04 first"));
    let Ok(records) = songs::read(&b.options.songs) else { return Ok(first()) };
    let (mut count, mut top, mut bad) = (0, 0.0_f64, Vec::new());
    for record in &records {
        for song in &record.songs {
            let Some(sound) = sing(b, song)? else { return Ok(first()) };
            let gap = compare(b, &song.print, &Print::of(&sound.channels));
            count += 1;
            top = top.max(gap.level);
            bad.extend(told(&record.version, song, &gap).map(|text| (gap.level, text)));
        }
    }
    bad.sort_by(|a, b| b.0.total_cmp(&a.0)); // with the same size, the older one first
    let rest = bad.len().saturating_sub(1);
    let Some((_, worst)) = bad.into_iter().next() else {
        return Ok(match () {
            () if count == 0 => nothing_yet(),
            () if top == 0.0 => told_same("bits", say!("{count} 曲。1 ビットも違わない", "{count} songs, bit-identical")),
            () => told_same("limit", say!("{count} 曲。差 およそ {} まで", "{count} songs, differences up to about {}", about(top))),
        });
    };
    let more = if rest > 0 { say!("。ほか {rest} 曲", "; {rest} more songs") } else { String::new() };
    Ok(failed(say!("前のバージョンの曲と、音が違う", "A song from a previous version sounds different"), worst + &more, quiet_text(b)))
}

// ---- P04 what earlier versions saved ----------------------------------------

fn old_states(b: &Bench) -> Done<Verdict> {
    let records = match songs::read(&b.options.songs) {
        Ok(records) => records,
        Err(why) => {
            let title = say!("前のバージョンの記録を読めない", "The record of a previous version cannot be read");
            return Ok(failed(title, why, say!("volund temper --record が書いたままの形", "the file as volund temper --record wrote it")));
        }
    };
    let mut count = 0;
    for record in &records {
        for song in &record.songs {
            if !b.create()?.load(&song.state, 7) {
                return Ok(cannot_load(&say!("{} の {}", "{} {}", record.version, song.name)));
            }
            count += 1;
        }
    }
    Ok(if count == 0 { nothing_yet() } else { passed(say!("{count} 曲", "{count} songs")) })
}

// ---- Recording --------------------------------------------------------------

/// Writes to --out the records in which earlier songs whose sound changed have their new sound, and the record of the songs of the current version (--new).
/// measured is the list of the songs that changed
fn record(b: &Bench) -> Done<Verdict> {
    let read = || songs::read(&b.options.songs).ok();
    let Some(mut records) = read() else { return Ok(cannot_load(&b.options.songs.display().to_string())) };
    records.retain(|record| Some(&record.version) != b.options.new.as_ref());
    let mut changes = Vec::new();
    for record in &mut records {
        let version = &record.version;
        let before = changes.len();
        for song in &mut record.songs {
            let Some(sound) = sing(b, song)? else { return Ok(cannot_load(&say!("{version} の {}", "{version} {}", song.name))) };
            let print = Print::of(&sound.channels);
            if let Some(change) = told(version, song, &compare(b, &song.print, &print)) {
                changes.push(change);
                song.print = print;
            }
        }
        if changes.len() > before
            && let Some(verdict) = write(b, record)
        {
            return Ok(verdict);
        }
    }
    if let Some(version) = &b.options.new {
        let Some(songs) = compose(b)? else {
            return Ok(failed(say!("保存できない", "The state cannot be saved"), "-", say!("保存できる", "a saved state")));
        };
        if let Some(verdict) = write(b, &Record { version: version.clone(), songs }) {
            return Ok(verdict);
        }
    }
    Ok(passed(changes.join("\n")))
}

/// If it cannot be written, the result that says so
fn write(b: &Bench, record: &Record) -> Option<Verdict> {
    let path = b.options.out.join(format!("{}.toml", record.version));
    let trouble = files::put(&path, record.content().as_bytes(), false).err()?;
    let found = format!("{}: {}", trouble.file.display(), trouble.why);
    Some(failed(say!("記録を書けない", "The record cannot be written"), found, say!("書ける", "a written file")))
}

/// Makes the songs of the current version and plays them. None if it cannot save
fn compose(b: &Bench) -> Done<Option<Vec<Song>>> {
    let mut songs = Vec::new();
    for ((name, rate), setting) in SONGS.into_iter().zip(b.settings(SONGS.len() as u64 - 1)) {
        let mut p = b.create()?;
        p.set(&setting.values);
        let Some(state) = p.save() else { return Ok(None) };
        let moves = if name == MOVING { moves(b, (HALF * f64::from(rate)) as usize)? } else { Vec::new() };
        let mut song = Song { name: name.to_string(), rate, sidechain: b.side_channels > 0, state, moves, print: Print::of(&[]) };
        let Some(sound) = sing(b, &song)? else { return Ok(None) };
        song.print = Print::of(&sound.channels);
        songs.push(song);
    }
    Ok(Some(songs))
}

/// Moves knobs in jumps during the frames that have sound. Those the product sets by itself and those that ask for a restart are not moved
fn moves(b: &Bench, frames: usize) -> Done<Vec<Move>> {
    let written = b.written()?;
    let is_free = |i: &usize| {
        let param = &b.params[*i];
        param.automate && !param.read_only && !param.bypass && !b.restarts[*i] && !written[*i]
    };
    let free: Vec<usize> = (0..b.params.len()).filter(is_free).collect();
    let mut r = Random::new(14);
    let one = |k: usize| {
        let i = if free.len() < MOVES { k % free.len() } else { k * free.len() / MOVES }; // moves as many different knobs as possible
        let param = &b.params[free[i]];
        let value = if param.steps > 0 { r.below(param.steps) as f64 } else { (r.unit() * 1000.0).round() / 1000.0 };
        // the time at which a value is delivered depends on the format. Right after the start of a cell, it takes effect from the next cell in every format
        let grid = frames * (2 * k + 1) / (2 * MOVES + 1) / 32;
        Move { time: grid * 32 + 2, n: param.id, value }
    };
    Ok(if free.is_empty() { Vec::new() } else { (0..MOVES).map(one).collect() })
}
