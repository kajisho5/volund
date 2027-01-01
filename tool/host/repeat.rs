//! Plays one kept render (docs/spec.md 16.3). `keep` makes the state from the settings that were asked for, `repeat` loads the one in the folder

use super::bench::{Bench, Random, Sound, Take, play_in};
use super::check::{Items, State, Verdict, failed, passed};
use super::listen::wished;
use super::plugin::{Done, Key, Plugin, Transport};
use super::songs::curves;
use crate::files;
use crate::repeat::Render;
use crate::songs::{encode, made_by};
use crate::text::say;
use crate::wav::{self, Wave};
use std::fs;
use std::rc::Rc;

pub const ITEMS: Items = &[("keep", |b| render(b, true)), ("repeat", |b| render(b, false))];

fn no(title: String, found: impl ToString, expected: impl ToString) -> Done<Verdict> {
    Ok(failed(title, found.to_string(), expected.to_string()))
}

/// What goes in, with as many channels as the product has
fn sound(b: &Bench, name: Option<&String>, channels: usize, total: Option<usize>) -> Result<Sound, String> {
    let Some(name) = name else { return Ok(Sound::default()) };
    let wave = fs::read(b.options.songs.join(name)).map_err(|e| e.to_string()).and_then(|data| wav::read(&data)).map_err(|why| format!("{name}: {why}"))?;
    if f64::from(wave.rate) != b.rate() {
        return Err(say!("{name} は {} Hz", "{name} has {} Hz", wave.rate));
    }
    if wave.sound.len() > channels {
        return Err(say!("{name} は {} チャンネルで、製品は {channels}", "{name} has {} channels, and the product {channels}", wave.sound.len()));
    }
    let mut all = wave.sound;
    all.resize(channels, all[0].clone()); // 1 channel becomes 2 that are the same
    if let Some(total) = total {
        all.iter_mut().for_each(|x| x.resize(total, 0.0));
    }
    Ok(Sound { channels: all })
}

fn render(b: &Bench, is_new: bool) -> Done<Verdict> {
    let it = match Render::read(&b.options.songs) {
        Ok(it) => it,
        Err((_, why)) => return no(say!("記録を読めない", "The render cannot be read"), why, "repeat.toml"),
    };
    if b.silent {
        return no(say!("この製品は音を出さない", "This product makes no sound"), "-", say!("音の出る製品", "a product with sound"));
    }
    // The state to start from, and which product this is
    let mut first = b.create()?;
    if is_new {
        match wished(b, &*first) {
            Ok(values) => first.set(&values),
            Err(wrong) => return Ok(*wrong),
        }
    }
    let Some(own) = first.save() else { return no(say!("保存できない", "The state cannot be saved"), "-", say!("保存できる", "a saved state")) };
    let Some((id, version)) = made_by(&own) else {
        return no(say!("どの製品か確かめられない", "Nobody can say which product this is"), say!("VOLUND で作った製品ではない", "not made with VOLUND"), &it.id);
    };
    let state = if is_new { own } else { it.state.clone() };
    if !is_new && (id != it.id || made_by(&state).is_none_or(|(id, _)| id != it.id)) {
        let found = made_by(&state).map_or("?".into(), |(id, _)| id);
        return no(say!("違う製品", "This is another product"), say!("プラグインは {id}、状態は {found}", "the plug-in is {id}, the state is of {found}"), &it.id);
    }

    let not_loaded = || no(say!("状態を読めない", "The state cannot be loaded"), say!("製品が断った", "the product refused it"), say!("読める", "a state that loads"));

    // What goes in
    let wants = |is_there: bool, has: bool, what: String| (is_there != has).then(|| no(what, has, is_there));
    if let Some(no) = wants(b.inputs > 0, it.input.is_some(), say!("入力の音があるかどうかが、製品に合わない", "Whether there is a sound to go in does not fit the product")) {
        return no;
    }
    if it.side.is_some() && b.side_channels == 0 {
        return no(say!("この製品に、サイドチェインはない", "This product has no side-chain"), "side", "-");
    }
    if !it.notes.is_empty() && !b.notes {
        return no(say!("この製品は、音符を受け取らない", "This product takes no notes"), "notes", "-");
    }
    if let Some(one) = it.moves.iter().find(|one| !b.params.iter().any(|param| param.id == one.n && !param.read_only)) {
        return no(say!("動かすつまみが、製品にない", "A knob that moves is not in the product"), one.n, say!("volund.lock にある番号", "a number in volund.lock"));
    }
    let tail = if let Some(tail) = it.tail { tail } else {
        let mut p = b.create()?;
        if !p.load(&state, 4096) {
            return not_loaded();
        }
        b.start(&mut *p, b.rate(), 4096, true)?;
        (p.tail() as usize).min(b.samples(20.0)).max(p.latency())
    };
    let take = (|| {
        let mut input = sound(b, it.input.as_ref(), b.channels, None)?;
        let length = if it.input.is_some() { input.frames() } else { it.length };
        let total = length + tail;
        if total == 0 || it.lead >= total {
            return Err(say!("鳴らす長さがない（長さ {length}、後ろ {tail}、始め {}）", "nothing to play (length {length}, tail {tail}, lead {})", it.lead));
        }
        if it.input.is_some() { input.channels.iter_mut().for_each(|x| x.resize(total, 0.0)) } else { input = Sound::silence(b.channels, total) }
        let last = it.moves.iter().map(|one| one.time).chain(it.notes.iter().map(|one| one.time)).max().unwrap_or(0);
        if last >= total {
            return Err(say!("終わり（{total}）よりあとの操作がある：{last}", "something happens at {last}, after the end ({total})"));
        }
        let keys = it.notes.iter().map(|one| Key { time: one.time, key: one.key, force: one.force, finger: None }).collect();
        let (rate, tempo, [numerator, denominator]) = (b.rate(), it.tempo, it.meter);
        let transport = move |sample: i64| {
            let (beat, long) = (sample as f64 / rate * tempo / 60.0, f64::from(numerator) * 4.0 / f64::from(denominator));
            Transport { playing: true, sample, tempo, beat, bar: (beat / long).floor() * long, numerator, denominator }
        };
        Ok(Take { side: sound(b, it.side.as_ref(), b.side_channels, Some(total))?, input, keys, curves: Vec::new(), exact: true, from: it.from, transport: Rc::new(transport) })
    })();
    let mut take = match take {
        Ok(take) => take,
        Err(why) => return no(say!("この記録では鳴らせない", "It cannot be played like this"), why, "repeat.toml"),
    };

    // A new one that has never played
    let longest = it.blocks.iter().copied().max().unwrap_or(512);
    let mut p = b.create()?;
    compute_all(&*p);
    if !p.load(&state, 4096) {
        return not_loaded();
    }
    b.start(&mut *p, b.rate(), longest, true)?;
    take.curves = curves(b, &*p, &it.moves);
    let out = play_in(&mut *p, &take, &it.blocks)?;
    // The same one again, after it has sounded with other settings. Knobs that ask for a restart stay, so that the product has to clean up by itself
    p.stop();
    let mut others = b.random(&mut Random::new(103));
    others.iter_mut().enumerate().filter(|(i, _)| b.restarts[*i]).for_each(|(i, x)| *x = p.value(i));
    p.set(&others);
    b.start(&mut *p, b.rate(), longest, true)?;
    play_in(&mut *p, &b.take(b.noise(0.5, 103)), &[512])?;
    // It is not stopped for this, as when someone goes back to the saved song. What sounds on is for reset() to clear
    if !p.load(&state, 4096) {
        return not_loaded();
    }
    if p.take_restart() {
        p.stop();
        b.start(&mut *p, b.rate(), longest, true)?;
    }
    p.reset();
    take.curves = curves(b, &*p, &it.moves);
    let again = play_in(&mut *p, &take, &it.blocks)?;
    let bits = |sound: &Sound| sound.channels.iter().map(|x| x[it.lead..].iter().map(|x| x.to_bits()).collect::<Vec<_>>()).collect::<Vec<_>>();
    let reloaded = if bits(&out) == bits(&again) { "same" } else { "different" };

    let is_silent = out.channels.iter().all(|x| x[it.lead..].iter().all(|x| *x == 0.0)); // what is before is not compared;
    if let Err(trouble) = files::put(&b.options.out, &wav::write(&Wave::new(it.rate, out.channels)), false) {
        return no(say!("音を書けない", "The sound cannot be written"), format!("{}: {}", trouble.file.display(), trouble.why), "WAV");
    }
    let more = vec![("id", id.as_str().into()), ("version", version.as_str().into()), ("saved", encode(&state).as_str().into()), ("reloaded", reloaded.into()), ("silent", is_silent.into()), ("tail", tail.into())];
    Ok(Verdict { more, state: State::Passed, ..passed("") })
}

/// Everything is computed, and nothing comes from the replay memory (8.3)
fn compute_all(p: &dyn Plugin) {
    if let Some(it) = p.face().inspector {
        // SAFETY: the interface exists until the plug-in is gone, and is given what it asks for
        unsafe { (it.as_ref().force)(it.as_ref().this, 0) };
    }
}
