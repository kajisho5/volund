//! S24: the outputs after the main one and the side-chains after the first one (docs/spec.md 5.8). Hosts switch each of them on and off as they like

use super::bench::{Bench, Setting, Sound, play};
use super::check::{Items, Verdict, dbfs, difference, failed, first_change, gap_text, identical_text, is_quiet, not_finite, passed, quiet_text, skipped, stopped};
use super::plugin::{CHANNELS, Done, Key, Plugin, Stop};
use crate::text::{pick, say};

pub const ITEMS: Items = &[("S24", ports)];

const KEYS: std::ops::Range<u8> = 24..97;
const HEARD: f32 = 1e-3; // −60 dBFS. Anything louder on an output is a sound that somebody would miss
const GONE: f32 = 1e-6; // −120 dBFS

fn ports(b: &Bench) -> Done<Verdict> {
    if b.more_outs + b.more_sides == 0 {
        return Ok(skipped(say!("[[output]] も [[sidechain]] もない", "There is no [[output]] and no [[sidechain]]")));
    }
    for s in b.settings(2) {
        for channels in (1..=CHANNELS).rev() {
            if let Some(verdict) = outputs(b, &s, channels)? {
                return Ok(verdict);
            }
            if let Some(verdict) = sides(b, &s, channels)? {
                return Ok(verdict);
            }
        }
    }
    if let Some(verdict) = lost(b)? {
        return Ok(verdict);
    }
    Ok(passed(say!("出力 {}、サイドチェーン {}", "{} outputs, {} side-chains", b.more_outs, b.more_sides)))
}

/// One that is ready to play with that many channels, and with these outputs and side-chains after the first ones switched on. None if it does not accept the channels
fn ready<'a>(b: &Bench<'a>, s: &Setting, channels: usize, [outs, side]: [u32; 2]) -> Done<Option<Box<dyn Plugin + 'a>>> {
    let mut p = b.create()?;
    p.plug(outs, side);
    let lanes = if b.side_channels > 0 { channels } else { 0 };
    if !p.layout(channels, lanes, lanes > 0)? {
        return Ok(None);
    }
    p.set(&s.values);
    b.start(&mut *p, b.rate(), 512, false)?;
    Ok(Some(p))
}
/// Plays, and looks whether all of it is finite
fn listen(b: &Bench, p: &mut dyn Plugin, channels: usize, side: Sound, place: &str) -> Done<Result<Sound, Verdict>> {
    let mut take = b.take(Sound::noise(channels, b.samples(0.3), 1));
    if b.more_outs > 0 {
        let step = take.input.frames() / (KEYS.len() + 1);
        take.keys = KEYS.enumerate().flat_map(|(i, key)| [Key::press(i * step, key, 0.8), Key::release((i + 1) * step, key)]).collect(); // every drum, whatever its key is
        take.keys.sort_by_key(|key| (key.time, key.force > 0.0));
    }
    take.side = side;
    match play(p, &take) {
        Ok(y) if y.top().is_finite() => Ok(Ok(y)),
        Ok(_) => Ok(Err(not_finite(place))),
        Err(Stop::Broken(why)) => Ok(Err(stopped(&why, place))),
        Err(other) => Err(other),
    }
}
fn name_of(channels: usize) -> &'static str {
    if channels == 2 { pick("ステレオ", "stereo") } else { pick("モノ", "mono") }
}

/// Switches the outputs off one at a time. What the others play must not change
fn outputs(b: &Bench, s: &Setting, channels: usize) -> Done<Option<Verdict>> {
    if b.more_outs == 0 {
        return Ok(None);
    }
    let all = b.all_outs();
    let Some(mut p) = ready(b, s, channels, [all, 0])? else { return Ok(None) };
    let place = say!("全部の出力、{}、{}", "all outputs, {}, {}", name_of(channels), s.name);
    let whole = match listen(b, &mut *p, channels, Sound::default(), &place)? {
        Ok(y) => y,
        Err(verdict) => return Ok(Some(verdict)),
    };
    for off in 0..b.more_outs {
        let Some(mut p) = ready(b, s, channels, [all & !(1 << off), 0])? else { return Ok(None) };
        let place = say!("追加の出力 {} を切る、{}、{}", "further output {} switched off, {}, {}", off + 1, name_of(channels), s.name);
        let y = match listen(b, &mut *p, channels, Sound::default(), &place)? {
            Ok(y) => y,
            Err(verdict) => return Ok(Some(verdict)),
        };
        // the main output may take over the sound of the one that is off
        let others = |y: &Sound| Sound { channels: y.channels.chunks(channels).enumerate().filter(|(i, _)| *i > 0 && *i != off + 1).flat_map(|(_, x)| x.to_vec()).collect() };
        if let Some(gap) = first_change(b, &others(&whole), &others(&y)) {
            let title = say!("ある出力を切ると、ほかの出力の音が変わる", "Switching one output off changes the sound of another one");
            return Ok(Some(failed(title, gap_text(b, gap, &place), identical_text(b))));
        }
    }
    Ok(None)
}

/// Takes the further side-chains off. Some hosts pass nothing then, and some keep passing silence
fn sides(b: &Bench, s: &Setting, channels: usize) -> Done<Option<Verdict>> {
    if b.more_sides == 0 {
        return Ok(None);
    }
    let frames = b.samples(0.3);
    let noise = Sound::noise(channels * (1 + b.more_sides), frames, 2);
    for off in 0..b.more_sides {
        // nothing is connected to this one and those after it
        let mut nothing = noise.clone();
        nothing.channels.truncate(channels * (1 + off));
        let mut silent = nothing.clone();
        silent.channels.extend(Sound::silence(channels * (b.more_sides - off), frames).channels);
        let place = say!("追加のサイドチェーン {} から先に何もつながない、{}、{}", "nothing on further side-chain {} and those after it, {}, {}", off + 1, name_of(channels), s.name);
        let mut heard = Vec::new();
        for (side, on) in [(nothing, (1 << off) - 1), (silent, b.all_sides()), (noise.clone(), b.all_sides())] {
            let Some(mut p) = ready(b, s, channels, [0, on])? else { return Ok(None) };
            match listen(b, &mut *p, channels, side, &place)? {
                Ok(y) => heard.push(y),
                Err(verdict) => return Ok(Some(verdict)),
            }
        }
        let gap = difference(&heard[0], &heard[1]);
        if !is_quiet(b, gap) {
            let title = say!("サイドチェーンに何もつないでいないとき、ホストによって音が変わる", "With nothing on the side-chain, the sound depends on the host");
            return Ok(Some(failed(title, gap_text(b, gap, &place), quiet_text(b))));
        }
    }
    Ok(None)
}

/// Plays every key alone, from silence, with the outputs on and with all of them off. Many hosts open only the main output, and a sound that is on no output is lost there
fn lost(b: &Bench) -> Done<Option<Verdict>> {
    if b.more_outs == 0 {
        return Ok(None);
    }
    let s = &b.settings(0)[0];
    let mut take = b.take(b.silence(0.15));
    let mut runs: Vec<Vec<Sound>> = Vec::new();
    for outs in [b.all_outs(), 0] {
        let mut p = b.create()?;
        p.plug(outs, 0);
        p.set(&s.values);
        b.start(&mut *p, b.rate(), 512, false)?;
        let mut all = Vec::new();
        for key in KEYS {
            take.keys = vec![Key::press(0, key, 0.8), Key::release(b.samples(0.1), key)];
            p.reset();
            all.push(play(&mut *p, &take)?);
        }
        runs.push(all);
    }
    for (key, (on, off)) in KEYS.zip(runs[0].iter().zip(&runs[1])) {
        let outs = on.channels.chunks(b.channels).skip(1).map(|x| Sound { channels: x.to_vec() }.top());
        let loudest = outs.enumerate().fold((0.0, 0), |most, (n, top)| if top > most.0 { (top, n) } else { most });
        if loudest.0 > HEARD && off.top() < GONE {
            let title = say!("出力を切ると、音がどこからも出ない", "With an output switched off, its sound is heard nowhere");
            let level = dbfs(loudest.0.into());
            let found = say!("鍵 {key} の音（{level}）は追加の出力 {} だけに出て、切ると無音になる", "key {key} ({level}) is only on further output {}, and silent when that one is off", loudest.1 + 1);
            return Ok(Some(failed(title, found, say!("切った出力の音は、本線に出る", "the sound of an output that is off is on the main one"))));
        }
    }
    Ok(None)
}
