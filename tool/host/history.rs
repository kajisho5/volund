//! S23: how far before a place a host has to start to get the same sound there (docs/spec.md 8.4). Plays from the start of a song and from the middle, and compares every sample

use super::bench::{Bench, Sound, Take, play_in};
use super::check::{Items, Verdict, failed, passed, skipped};
use super::plugin::{Done, Plugin};
use super::replay::inspector;
use super::songs::curves;
use crate::songs::Move;
use crate::text::say;
use volund::glue::abi::History;

pub const ITEMS: Items = &[("S23", history)];

const LONGEST: f64 = 30.0; // seconds
const CELL: usize = 32; // a host starts at the start of a cell
const AFTER: f64 = 0.3; // how long the sound has to stay the same

fn told(it: &History, moving: bool) -> Option<usize> {
    // SAFETY: the interface exists until the plug-in is gone, the sound is started, and nothing plays now
    usize::try_from(unsafe { (it.frames)(it.this, moving.into()) }).ok()
}

fn history(b: &Bench) -> Done<Verdict> {
    if b.create()?.face().history.is_none() {
        return Ok(skipped(say!("VOLUND で作った製品ではない", "Not made with VOLUND")));
    }
    if let Some(i) = b.written()?.iter().position(|mine| *mine) {
        let name = &b.params[i].name;
        return Ok(skipped(say!("{name} を製品が自分で動かすので、途中の値が分からない", "The product moves {name} by itself, so its value in the middle is not known")));
    }
    let (mut top, mut unheard) = (None, None);
    for (seed, s) in (1..).zip(b.settings(4)) {
        for is_moving in [false, true] {
            let back = told(known(&*ready(b, &s.values)?), is_moving);
            let Some(back) = back else { continue };
            if back > b.samples(LONGEST) {
                unheard = Some(back);
                continue;
            }
            let start = b.samples(0.1) / CELL * CELL;
            let whole = song(b, start + back + b.samples(AFTER), seed);
            let moves = if is_moving { moves(b, whole.input.frames(), seed) } else { Vec::new() };
            let from_the_start = enter(b, &whole, &s.values, &moves, 0, &[480])?;
            for (start, blocks) in [(start, &[480][..]), (start - CELL, &[1]), (start - 2 * CELL, &[4096, 33, 7])] {
                let late = enter(b, &whole, &s.values, &moves, start, blocks)?;
                let place = |(x, y): (&Vec<f32>, &Vec<f32>)| (back..y.len()).find(|&i| x[start + i] != y[i] || y[i].is_nan());
                if let Some(at) = from_the_start.channels.iter().zip(&late.channels).filter_map(place).min() {
                    let title = say!("history() だけ前から始めても、同じ音にならない", "Starting history() samples earlier does not give the same sound");
                    let found = say!("{} サンプル前から始めても、{at} サンプル後の音が違う、{}", "started {} samples before, and the sound {at} samples after the start still differs, {}", back, s.name);
                    return Ok(failed(title, found, say!("{back} サンプルのあとは、1 ビットも違わない", "the same to the last bit after {back} samples")));
                }
            }
            if !is_moving {
                top = top.max(Some(back));
            }
        }
    }
    match (top, unheard) {
        (None, None) => Ok(skipped(say!("製品が、音をどこまで覚えているかを約束していない（history()）", "The product does not promise how far back it looks (history())"))),
        (_, Some(back)) => Ok(skipped(say!("history() が {LONGEST:.0} 秒より長い（{back} サンプル）", "history() is longer than {LONGEST:.0} seconds ({back} samples)"))),
        (Some(top), None) => Ok(passed(say!("{top} サンプル", "{top} samples"))),
    }
}

fn known(p: &dyn Plugin) -> &History {
    // SAFETY: the interface exists until the plug-in is gone. history() has made sure that it is there
    unsafe { p.face().history.expect("a product made with VOLUND").as_ref() }
}
/// Started, and it computes everything
fn ready<'a>(b: &Bench<'a>, values: &[f64]) -> Done<Box<dyn Plugin + 'a>> {
    let mut p = b.create()?;
    let it = inspector(&*p);
    // SAFETY: the same
    unsafe { (it.force)(it.this, 0) };
    p.set(values);
    b.start(&mut *p, b.rate(), 4096, false)?;
    Ok(p)
}

/// Loud and quiet in turns, so that something loud lies just before most places, and silence in between
fn song(b: &Bench, frames: usize, seed: u64) -> Take {
    let mut take = b.take_from(Sound::noise(b.channels, frames, seed), 0);
    let part = b.samples(0.05);
    for x in take.input.channels.iter_mut().chain(&mut take.side.channels) {
        x.iter_mut().enumerate().for_each(|(i, x)| *x *= [2.0, 0.001, 0.5, 0.0][i / part % 4]);
    }
    take
}
/// Every knob jumps a few times. None that asks for a restart or cannot be automated: nobody turns it while it plays
fn moves(b: &Bench, frames: usize, seed: u64) -> Vec<Move> {
    let mut dice = super::bench::Random::new(seed + 200);
    let mut all = Vec::new();
    for (i, param) in b.params.iter().enumerate().filter(|(i, param)| !b.restarts[*i] && param.automate && !param.read_only) {
        for _ in 0..4 {
            let time = 1 + (dice.unit() * (frames - 2) as f64) as usize;
            let values = b.random(&mut dice);
            let value = if param.bypass { dice.unit().round() } else { values[i] * param.steps.saturating_sub(1).max(1) as f64 };
            all.push(Move { time, n: param.id, value });
        }
    }
    all.sort_by_key(|one| one.time);
    all.dedup_by_key(|one| (one.time, one.n));
    all
}
/// Starts a new one at a place in the song, with the knobs where the song has them there
fn enter(b: &Bench, whole: &Take, values: &[f64], moves: &[Move], start: usize, blocks: &[usize]) -> Done<Sound> {
    let mut values = values.to_vec();
    for one in moves.iter().filter(|one| one.time <= start) {
        let i = b.params.iter().position(|param| param.id == one.n).expect("from the same list");
        values[i] = one.value / b.params[i].steps.saturating_sub(1).max(1) as f64;
    }
    let later: Vec<Move> = moves.iter().filter(|one| one.time > start).map(|one| Move { time: one.time - start, ..*one }).collect();
    let mut p = ready(b, &values)?;
    let curves = curves(b, &*p, &later);
    let take = Take { curves, exact: true, ..whole.part(start..whole.input.frames()) };
    play_in(&mut *p, &take, blocks)
}
