//! S16 to S18: the replay memory (docs/spec.md 8.3). Passes the same flow through one instance that always uses the replay memory and one that only computes, and compares them

use super::bench::{Bench, Setting, Sound, Take, play, play_in};
use super::check::{
    Gap, Items, Verdict, dbfs, difference_in, failed, first_change, gap_text, identical_text, is_quiet, moving, passed, quiet_text, skipped,
};
use super::plugin::{Done, Plugin};
use crate::text::say;
use volund::glue::abi::Inspector;

enum Test {
    Change,
    Seek,
    Replay,
}

pub const ITEMS: Items = &[("S16", |b| ours(b, Test::Change)), ("S17", |b| ours(b, Test::Seek)), ("S18", |b| ours(b, Test::Replay))];

const LEAD: f64 = 0.5; // when starting from the middle, how many seconds from the start
const PROMISE: f64 = 0.02; // the promised time from a change to the new sound (in seconds)
const LONGEST: f64 = 30.0; // a product whose memory() is longer than this does not use the replay memory

fn ours(b: &Bench, test: Test) -> Done<Verdict> {
    if b.create()?.face().inspector.is_none() {
        return Ok(skipped(say!("VOLUND で作った製品ではない", "Not made with VOLUND")));
    }
    // Engine::new rules out replay for either note port. Even written() plays
    // a test signal. S17 computes both passes and does not need replay.
    if matches!(test, Test::Change | Test::Replay) && (b.notes || b.sends) {
        return Ok(unused());
    }
    if let Some(i) = b.written()?.iter().position(|mine| *mine) {
        let reason = say!("{} を製品が自分で動かすので、記憶を使わない", "The product moves {} by itself, so the replay memory is not used", b.params[i].name);
        return Ok(skipped(reason));
    }
    match test {
        Test::Change => changed_during_replay(b),
        Test::Seek => started_in_the_middle(b),
        Test::Replay => replayed(b),
    }
}

/// The interface for the checks. `ours()` has made sure that it is there
pub fn inspector(p: &dyn Plugin) -> &Inspector {
    // SAFETY: the interface exists until the plug-in is gone
    unsafe { p.face().inspector.expect("a product made with VOLUND").as_ref() }
}
fn memory_of(p: &dyn Plugin) -> f64 {
    let it = inspector(p);
    // SAFETY: this is passed, as the interface asks
    unsafe { (it.memory)(it.this) }
}
fn spared_by(p: &dyn Plugin) -> i64 {
    let it = inspector(p);
    // SAFETY: the same
    unsafe { (it.spared)(it.this) }
}
fn made<'a>(b: &Bench<'a>, values: &[f64], pace: i32) -> Done<Box<dyn Plugin + 'a>> {
    let mut p = b.create()?;
    let it = inspector(&*p);
    // SAFETY: the same
    unsafe { (it.force)(it.this, pace) };
    p.set(values);
    b.start(&mut *p, b.rate(), 4096, false)?;
    Ok(p)
}

/// Only the sound of the product is remembered, and the common frame is computed every time. If Output and the like made the sound louder, the difference that is allowed would grow with it,
/// and with Bypass on, the remembered sound would break off there. So the frame stays at its initial values, and the sound of the product is compared
fn is_outside(b: &Bench, param: usize) -> bool {
    b.framed[param] || b.params[param].bypass
}
fn settings_of(b: &Bench, count: u64) -> Vec<Setting> {
    let mut all = b.settings(count);
    for s in &mut all {
        s.values.iter_mut().enumerate().filter(|(i, _)| is_outside(b, *i)).for_each(|(i, x)| *x = b.params[i].initial);
    }
    all
}
fn flow(b: &Bench, seconds: f64, s: &Setting, moves: bool) -> Done<Take> {
    let mut take = moving(b, b.noise(seconds, 1), s, moves)?;
    take.curves.retain(|curve| !is_outside(b, curve.param));
    Ok(take)
}
/// With `moves`, moves all the knobs of the product and puts them back to their first values at the end. The movement is the same when it is played from the start again
fn song(b: &Bench, seconds: f64, s: &Setting, moves: bool) -> Done<Take> {
    let mut take = flow(b, seconds, s, moves)?;
    let end = take.input.frames();
    for (param, value) in take.curves.iter().map(|curve| (curve.param, curve.knots[0].value)).collect::<Vec<_>>() {
        take.hold(param, value, end - 66..end, value); // CLAP delivers a value every 32 samples, so it is held for longer than that
    }
    Ok(take)
}

/// The longest time, in seconds, that sound goes on influencing the present sound. In some products the knobs change it, so it is asked while they move
fn reach(b: &Bench, s: &Setting, moves: bool) -> Done<f64> {
    let mut p = made(b, &s.values, 0)?;
    let take = flow(b, 1.0, s, moves)?;
    let mut longest = memory_of(&*p);
    for at in (0..take.input.frames()).step_by(2048) {
        play(&mut *p, &take.part(at..at + 2048))?;
        longest = longest.max(memory_of(&*p));
    }
    Ok(longest + b.seconds(p.latency()))
}
/// A pace at which catching up takes 12 cells (8 milliseconds at 48 kHz)
fn pace_for(b: &Bench, seconds: f64) -> i32 {
    (seconds * b.rate() / 32.0 / 12.0) as i32 + 4
}

/// It moves to the remembered sound once it knows that this goes on for more than 2 times as long as sound remains. The song is made longer than that
fn enough(seconds: f64) -> f64 {
    2.0 * seconds + 1.5
}
/// Where the move is over. The search for what follows goes 32 cells at a time in each cell, so it takes time when sound remains for long
fn settled(seconds: f64) -> f64 {
    LEAD + seconds / 10.0
}

fn unused() -> Verdict {
    skipped(say!("この製品は、記憶を使わない", "This product does not use the replay memory"))
}

// ---- S16 changing something during replay -----------------------------------

/// A place where something was changed
struct Change {
    at: usize,
    name: String,
}
/// The largest difference in the whole, and what had been changed at that time. From a change until the promised time, the earlier sound may still be heard
fn beyond(b: &Bench, x: &Sound, y: &Sound, changes: &[Change]) -> (Gap, String) {
    let nothing = Change { at: 0, name: say!("何も変えていない所", "with nothing changed") };
    let starts = std::iter::once((0, &nothing)).chain(changes.iter().map(|change| (change.at + b.samples(PROMISE), change)));
    let ends = changes.iter().map(|change| change.at).chain([x.frames()]);
    let gaps = starts.zip(ends).map(|((start, change), end)| (difference_in(x, y, start..end), &change.name));
    let (gap, name) = gaps.reduce(|worst, next| if next.0.level > worst.0.level { next } else { worst }).expect("there is at least 1");
    (gap, name.clone())
}

fn changed_during_replay(b: &Bench) -> Done<Verdict> {
    // the knobs to try moving
    let knobs: Vec<usize> = (0..b.params.len()).filter(|i| b.params[*i].automate && !b.params[*i].read_only && !b.framed[*i] && !b.restarts[*i]).collect();
    let (mut top, mut used) = (0.0_f64, false);
    for (n, s) in settings_of(b, 2).iter().enumerate() {
        let seconds = reach(b, s, n > 0)?;
        if seconds > LONGEST {
            continue;
        }
        let (knob1, gap) = (b.samples(settled(seconds)) + 5, b.samples(seconds + 0.4));
        let knob2 = knob1 + b.samples(0.3);
        let input1 = knob2 + gap;
        let input2 = input1 + b.samples(0.2) + 3;
        let take = song(b, b.seconds(input2 + gap), s, n > 0)?;
        let mut changed = take.clone();
        let mut changes = Vec::new();
        if !knobs.is_empty() {
            let knob = knobs[n % knobs.len()];
            let (now, name) = (s.values[knob], &b.params[knob].name);
            changed.hold(knob, now, knob1..knob2, if now < 0.5 { 1.0 } else { 0.0 });
            changes.push(Change { at: knob1, name: say!("{name} を動かしたあと", "after moving {name}") });
            changes.push(Change { at: knob2, name: say!("{name} を戻したあと", "after moving {name} back") });
        }
        for x in changed.input.channels.iter_mut().chain(&mut changed.side.channels) {
            x[input1..input2].iter_mut().for_each(|x| *x *= -0.5);
        }
        changes.push(Change { at: input1, name: say!("入力を変えたあと", "after the input changed") });
        changes.push(Change { at: input2, name: say!("入力を戻したあと", "after the input changed back") });

        let mut p = made(b, &s.values, pace_for(b, seconds))?;
        play_in(&mut *p, &take, &[480])?;
        p.reset();
        let (y, want) = (play_in(&mut *p, &changed, &[480])?, play_in(&mut *made(b, &s.values, 0)?, &changed, &[480])?);
        used |= spared_by(&*p) > 0;
        let (worst, after) = beyond(b, &y, &want, &changes);
        top = top.max(worst.level);
        if !is_quiet(b, worst) {
            let title = say!("記憶から返している途中で変えると、違う音になる", "A change during replay gives a different sound");
            return Ok(failed(title, gap_text(b, worst, &say!("{after}、{}", "{after}, {}", s.name)), quiet_text(b)));
        }
    }
    Ok(if used { passed(dbfs(top)) } else { unused() })
}

// ---- S17 playing from the middle --------------------------------------------

fn started_in_the_middle(b: &Bench) -> Done<Verdict> {
    let (mut top, mut longest) = (0.0_f64, None::<f64>);
    for s in settings_of(b, 3) {
        let seconds = reach(b, &s, false)?;
        if seconds > LONGEST {
            continue;
        }
        longest = Some(longest.map_or(seconds, |longest| longest.max(seconds)));
        let middle = b.samples(LEAD) / 32 * 32;
        // in an instrument, a key pressed before the middle does not sound when playing from the middle. This waits until it is released
        let settled = middle + b.samples(seconds + b.longest_note()) + 32;
        let take = b.take(b.noise(b.seconds(settled) + 0.5, 1));
        let whole = play(&mut *made(b, &s.values, 0)?, &take)?;
        let mut late = Sound::silence(b.channels, middle);
        late.add(&play(&mut *made(b, &s.values, 0)?, &take.part(middle..take.input.frames()))?);
        let gap = difference_in(&whole, &late, settled..whole.frames());
        top = top.max(gap.level);
        if !is_quiet(b, gap) {
            let title = say!("途中から再生すると、最初から再生した音と違う", "Playing from the middle differs from playing from the start");
            let place = say!("memory() と遅延の {seconds:.3} 秒を過ぎた所、{}", "past the {seconds:.3} s of memory() and latency, {}", s.name);
            return Ok(failed(title, gap_text(b, gap, &place), quiet_text(b)));
        }
    }
    Ok(match longest {
        Some(longest) => passed(say!("{longest:.3} 秒のあと、{}", "after {longest:.3} s: {}", dbfs(top))),
        None => skipped(say!("memory() が {LONGEST} 秒より長いので、比べられない", "memory() is longer than {LONGEST} s, so there is nothing to compare")),
    })
}

// ---- S18 the sound returned from the replay memory --------------------------

/// Is it a product whose remembered length grows in the middle of the song when the knobs move?
fn lengthens(b: &Bench, s: &Setting, take: &Take) -> Done<bool> {
    let mut p = made(b, &s.values, 0)?;
    let (step, all) = (b.samples(0.02).next_multiple_of(32), take.input.frames());
    let mut least = f64::INFINITY;
    for at in (0..all).step_by(step) {
        play(&mut *p, &take.part(at..(at + step).min(all)))?;
        let now = memory_of(&*p);
        if now > least * 1.01 {
            return Ok(true);
        }
        least = least.min(now);
    }
    Ok(false)
}

fn replayed(b: &Bench) -> Done<Verdict> {
    let (mut top, mut share) = (0.0_f64, 0.0_f64);
    for (n, s) in settings_of(b, 2).iter().enumerate() {
        let seconds = reach(b, s, n > 0)?;
        if seconds > LONGEST {
            continue;
        }
        let whole = song(b, enough(seconds), s, n > 0)?;
        let rest = whole.part(b.samples(LEAD) + 7..whole.input.frames());

        let (mut p, mut plain) = (made(b, &s.values, pace_for(b, seconds))?, made(b, &s.values, 0)?);
        let (first, want) = (play_in(&mut *p, &whole, &[480])?, play_in(&mut *plain, &whole, &[480])?);
        // before the end of the remembered sound, it moves to computing early. So it remembers a little past the place that the second pass goes through
        play_in(&mut *p, &b.take_from(b.noise(0.3, 2), whole.from + whole.input.frames() as i64), &[480])?;
        let before = spared_by(&*p);
        p.reset();
        plain.reset();
        let (second, want_again) = (play_in(&mut *p, &whole, &[480])?, play_in(&mut *plain, &whole, &[480])?);
        if spared_by(&*p) > 0 {
            share = share.max((spared_by(&*p) - before) as f64 * 32.0 / whole.input.frames() as f64);
        }
        let title = say!("記憶から返した音が、計算した音と違う", "Replayed sound differs from computed sound");
        let passes = [(&first, &want, say!("覚えながら", "while recording")), (&second, &want_again, say!("2 回目", "second time"))];
        for (n, (y, want, name)) in passes.into_iter().enumerate() {
            let Some(gap) = first_change(b, y, want) else { continue };
            // if memory() grows in the middle of the song, that place cannot be remembered. The second time, it is a place computed again from the sound before it
            let again = n > 0 && lengthens(b, s, &whole)?;
            if !again || !is_quiet(b, gap) {
                let limit = if again { quiet_text(b) } else { identical_text(b) };
                return Ok(failed(title, gap_text(b, gap, &say!("{name}、{}", "{name}, {}", s.name)), limit));
            }
            top = top.max(gap.level);
        }
        let (y, want) = (play_in(&mut *p, &rest, &[480])?, play_in(&mut *plain, &rest, &[480])?); // jumps from the end to the middle
        let gap = difference_in(&y, &want, b.samples(PROMISE)..y.frames());
        top = top.max(gap.level);
        if !is_quiet(b, gap) {
            return Ok(failed(title, gap_text(b, gap, &say!("途中へ飛んだあと、{}", "after a jump, {}", s.name)), quiet_text(b)));
        }
    }
    if share <= 0.0 {
        return Ok(unused());
    }
    let measured = say!(
        "2 回目は {:.0} % を計算せずに返した。計算し直した所の差 {}",
        "{:.0} % of the second pass was not computed; {} where it was computed again",
        share * 100.0,
        dbfs(top)
    );
    Ok(passed(measured))
}
