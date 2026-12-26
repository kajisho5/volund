//! Sends sounds through the product (volund listen). What is measured is in tool/probe.rs; here it only gets the product to play

use super::bench::{Bench, Sound, Values, play};
use super::check::{Items, State, Verdict, failed, passed};
use super::plugin::{Done, Key, Letter, Plugin};
use crate::probe::{self, Note, Probe, Way};
use crate::sound::loudness;
use crate::text::say;
use crate::value::{Value, table};
use crate::wav::{self, Wave};
use crate::{files, listen};
use std::fs;

pub const ITEMS: Items = &[("listen", measure), ("through", through)];

/// The values of all the knobs: those that were asked for, and otherwise the default. Err says which one cannot be read
pub fn wished(b: &Bench, p: &dyn Plugin) -> Result<Values, Box<Verdict>> {
    let mut values: Values = b.params.iter().map(|param| param.initial).collect();
    for (number, text) in &b.options.look.values {
        let i = b.params.iter().position(|param| param.id == *number);
        let Some((i, value)) = i.and_then(|i| Some((i, p.parse(i, text)?))) else {
            let name = i.map_or(number.to_string(), |i| b.params[i].name.clone());
            return Err(Box::new(failed(say!("{name} の値として読めない", "Not a value of {name}"), text, say!("画面に出る形の値", "a value as the window shows it"))));
        };
        values[i] = value;
    }
    Ok(values)
}

/// A new one each time, so that nothing is left of the sound before
fn send(b: &Bench, values: &Values, sound: Vec<Vec<f32>>, keys: Vec<Key>) -> Done<Vec<Vec<f32>>> {
    let mut p = b.ready_for(values, 4096, true)?;
    let mut take = b.take(Sound { channels: sound });
    (take.side, take.keys) = (Sound::default(), keys); // no side-chain, and only the notes that were asked for
    Ok(play(&mut *p, &take)?.channels)
}

/// The settings as the window shows them, with the number of each knob. Then the latency, and how many seconds the sound goes on
fn about(b: &Bench, values: &Values) -> Done<(Value, usize, f64)> {
    let p = b.ready_for(values, 4096, true)?;
    let shown = b.params.iter().enumerate().filter(|(_, param)| !param.read_only);
    let settings = shown.map(|(i, param)| table([("param", (param.id as usize).into()), ("text", p.text(i, values[i]).into())]));
    Ok((Value::List(settings.collect()), p.latency(), (f64::from(p.tail()) / b.rate()).min(20.0)))
}

fn measure(b: &Bench) -> Done<Verdict> {
    let b = &b.joined(); // so that nothing of the sound is missed
    let values = match wished(b, &*b.create()?) {
        Ok(values) => values,
        Err(wrong) => return Ok(*wrong),
    };
    let (settings, late, tail) = about(b, &values)?;
    let mut more = vec![("settings", settings), ("rate", (b.rate() as usize).into())];
    let rate = b.rate() as u32;
    if b.silent {
        more.extend(sent(b, &values)?);
    } else if b.inputs == 0 {
        more.extend(instrument(b, &values, rate, late, tail)?);
    } else {
        let probe = Way { rate, channels: b.channels, late, tail, send: &mut |sound| send(b, &values, sound, Vec::new()) }.probe()?;
        more.extend(effect(&probe, rate, late));
    }
    Ok(Verdict { more, ..passed("") })
}

/// dB with 2 digits. null for nothing at all
fn db(size: f64) -> Value {
    listen::db(size)
}
fn some(size: Option<f64>) -> Value {
    size.map_or(Value::Null, db)
}
fn ms(seconds: Option<f64>) -> Value {
    seconds.map_or(Value::Null, |seconds| listen::round(seconds * 1000.0, 3))
}
fn harmonics(shares: &[f64]) -> Value {
    let mut all = table([]);
    shares.iter().enumerate().for_each(|(i, share)| all.set(&(i + 2).to_string(), db(*share)));
    all
}

/// Only for the image, like `curve`: the volund command takes both out of what it answers
fn drawn(spectrum: &[f64]) -> Value {
    Value::List(spectrum.iter().map(|db| listen::round(*db, 1)).collect())
}

fn effect(probe: &Probe, rate: u32, late: usize) -> Vec<(&'static str, Value)> {
    let tone = |i: usize| {
        let tone = &probe.tones[i];
        table([
            ("in_dbfs", tone.sent.into()), ("out_dbfs", listen::level(tone.out)), ("thd_percent", listen::round(tone.thd * 100.0, 4)),
            ("harmonics_db", harmonics(&tone.harmonics)), ("rest_db", db(tone.rest)), ("spectrum", drawn(&tone.spectrum)),
        ])
    };
    let response = |all: bool| {
        let mut out = table([]);
        probe.response.iter().filter(|(hz, _)| all || probe::STEPS.contains(hz)).for_each(|(hz, gain)| out.set(&hz.to_string(), db(*gain)));
        out
    };
    let (pulse, swing) = (&probe.pulse, &probe.swing);
    let whole = |samples: Option<usize>| samples.map_or(Value::Null, Value::from);
    let arrival = |(at, size): &(usize, f64)| table([("samples", (*at).into()), ("ms", listen::round(*at as f64 * 1000.0 / f64::from(rate), 3)), ("db", db(*size))]);
    vec![
        ("level", table([("in_lufs", listen::level(probe.level[0])), ("out_lufs", listen::level(probe.level[1])), ("true_peak_dbtp", db(probe.true_peak))])),
        ("sides", table([("in_alike", listen::alike(probe.alike[0], 4)), ("out_alike", listen::alike(probe.alike[1], 4))])),
        ("sine_1k_-18", tone(0)),
        ("sine_1k_-6", tone(1)),
        ("response_db", response(false)),
        ("curve", response(true)),
        ("alias_db", some(probe.alias)),
        ("intermod_db", some(probe.intermod)),
        ("latency_samples", late.into()),
        ("pulse", table([
            ("first_sample", whole(pulse.first)), ("largest_sample", whole(pulse.largest)), ("falls_60_db_ms", ms(pulse.falls)),
            ("arrivals", Value::List(pulse.arrivals.iter().map(arrival).collect())),
        ])),
        ("swing", table([("quiet_db", listen::level(swing.quiet)), ("loud_db", listen::level(swing.loud)), ("attack_ms", ms(swing.attack)), ("release_ms", ms(swing.release))])),
        ("noise_dbfs", db(probe.noise)),
    ]
}

/// A product that makes no sound: the notes it sends while a chord is held for 2 seconds, at tempo 120 from the start of the song
fn sent(b: &Bench, values: &Values) -> Done<Vec<(&'static str, Value)>> {
    let mut p = b.ready_for(values, 4096, true)?;
    let mut take = b.take(b.silence(2.5));
    let chord = [60, 64, 67];
    take.keys = chord.map(|key| Key::press(0, key, 0.8)).into_iter().chain(chord.map(|key| Key::release(b.samples(2.0), key))).collect();
    play(&mut *p, &take)?;
    let all = p.take_sent();
    let at = |time: usize| listen::round(b.seconds(time) * 1000.0, 3);
    let one = |(i, note): (usize, &Letter)| {
        let up = all[i..].iter().find(|x| x.force.is_none() && (x.channel, x.key) == (note.channel, note.key));
        Some(table([
            ("at_ms", at(note.time)), ("key", (note.key as usize).into()), ("channel", (note.channel as usize).into()), ("force", listen::round(note.force?.into(), 3)),
            ("long_ms", up.map_or(Value::Null, |up| at(up.time - note.time))),
        ]))
    };
    Ok(vec![("sent", Value::List(all.iter().enumerate().filter_map(one).collect()))])
}

/// An instrument gets notes: 4 single ones, then a phrase for the level
fn instrument(b: &Bench, values: &Values, rate: u32, late: usize, tail: f64) -> Done<Vec<(&'static str, Value)>> {
    let mut notes = Vec::new();
    // a drum has no pitch it should have
    let (drums, played) = (b.options.drums, if b.options.drums { super::bench::DRUMS } else { [45, 57, 69, 81] });
    for key in played {
        let up = b.samples(1.0);
        let keys = vec![Key::press(0, key, 0.8), Key::release(up, key)];
        let mut sound = send(b, values, b.silence(1.0 + tail.clamp(0.5, 12.0)).channels, keys)?;
        sound.iter_mut().for_each(|x| drop(x.drain(..late.min(x.len()))));
        let wanted = 440.0 * 2.0_f64.powf((f64::from(key) - 69.0) / 12.0);
        let Note { hz, out, attack, release, harmonics: shares } = probe::note(&sound, rate, wanted, up);
        notes.push(table([
            ("key", usize::from(key).into()), ("wanted_hz", if drums { Value::Null } else { listen::round(wanted, 3) }), ("hz", hz.map_or(Value::Null, |hz| listen::round(hz, 3))),
            ("cents", hz.filter(|_| !drums).map_or(Value::Null, |hz| listen::round(1200.0 * (hz / wanted).log2(), 2))), ("out_dbfs", db(out)), ("attack_ms", ms(attack)), ("release_ms", ms(release)),
            ("harmonics_db", harmonics(&shares)), ("spectrum", drawn(&probe::spectrum(&sound, b.samples(0.2), rate))),
        ]));
    }
    let keys = super::bench::phrase(&b.noise(6.0, 1), b.rate(), b.options.mpe, drums);
    let sound = send(b, values, b.silence(6.0).channels, keys)?;
    let (lufs, _, true_peak) = loudness(&sound, rate);
    let alike = if let [left, right] = &sound[..] { crate::sound::likeness(left, right) } else { None };
    let silence = send(b, values, b.silence(1.0).channels, Vec::new())?;
    let noise = silence.iter().map(|x| crate::sound::rms(x)).fold(0.0, f64::max);
    Ok(vec![
        ("notes", Value::List(notes)),
        ("level", table([("out_lufs", listen::level(lufs)), ("true_peak_dbtp", db(true_peak))])),
        ("sides", table([("out_alike", listen::alike(alike, 4))])),
        ("latency_samples", late.into()),
        ("noise_dbfs", db(noise)),
    ])
}

/// Sends a file through and writes what comes out. The latency is taken off, and what still sounds after the end is there too
fn through(b: &Bench) -> Done<Verdict> {
    let b = &b.joined();
    let cannot = |why: String| Ok(failed(say!("ファイルを使えない", "The file cannot be used"), why, "WAV"));
    let wave = match fs::read(&b.options.songs).map_err(|e| e.to_string()).and_then(|data| wav::read(&data)) {
        Ok(wave) => wave,
        Err(why) => return cannot(why),
    };
    let values = match wished(b, &*b.create()?) {
        Ok(values) => values,
        Err(wrong) => return Ok(*wrong),
    };
    let (settings, late, tail) = about(b, &values)?;
    let count = wave.len();
    let last = wave.sound.last().cloned().unwrap_or_default();
    let mut sound = wave.sound;
    sound.resize(b.channels, last); // 1 channel becomes 2 that are the same
    let after = ((tail * b.rate()).round() as usize).max(late); // the tail that a host is told begins with the latency
    sound.iter_mut().for_each(|x| x.resize(count + after, 0.0));
    let mut out = send(b, &values, sound, Vec::new())?;
    out.iter_mut().for_each(|x| drop(x.drain(..late)));
    if let Err(trouble) = files::put(&b.options.out, &wav::write(&Wave::new(wave.rate, out)), false) {
        return cannot(format!("{}: {}", trouble.file.display(), trouble.why));
    }
    Ok(Verdict { more: vec![("settings", settings), ("latency_samples", late.into())], state: State::Passed, ..passed("") })
}
