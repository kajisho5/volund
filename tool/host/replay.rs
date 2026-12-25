//! S16〜S18：記憶（docs/spec.md 8.3）。同じ流れを、記憶を必ず使う 1 個と、計算だけの 1 個に通して比べる

use super::bench::{Bench, Setting, Sound, Take, play, play_in};
use super::check::{
    Check, Gap, Items, Verdict, dbfs, difference_in, failed, first_change, gap_text, identical_text, is_quiet, moving, passed, quiet_text, skipped,
};
use super::plugin::{Done, Plugin};
use crate::text::say;
use volund::glue::abi::Inspector;

pub const ITEMS: Items = &[("S16", |b| ours(b, changed_during_replay)), ("S17", |b| ours(b, started_in_the_middle)), ("S18", |b| ours(b, replayed))];

const LEAD: f64 = 0.5; // 途中から始めるとき、頭から何秒の所か
const PROMISE: f64 = 0.02; // 変わってから、新しい音になるまでの約束（秒）
const LONGEST: f64 = 30.0; // memory() がこれより長い製品は、記憶を使わない

fn ours(b: &Bench, check: Check) -> Done<Verdict> {
    if b.create()?.face().inspector.is_none() {
        return Ok(skipped(say!("VOLUND で作った製品ではない", "Not made with VOLUND")));
    }
    if let Some(i) = b.written()?.iter().position(|mine| *mine) {
        let reason = say!("{} を製品が自分で動かすので、記憶を使わない", "The product moves {} by itself, so the replay memory is not used", b.params[i].name);
        return Ok(skipped(reason));
    }
    check(b)
}

/// 検査の口。`ours()` で、あることを確かめてある
pub fn inspector(p: &dyn Plugin) -> &Inspector {
    // SAFETY: 口は、プラグインが消えるまである
    unsafe { p.face().inspector.expect("VOLUND で作った製品").as_ref() }
}
fn memory_of(p: &dyn Plugin) -> f64 {
    let it = inspector(p);
    // SAFETY: 口の決まりどおり、this を渡す
    unsafe { (it.memory)(it.this) }
}
fn spared_by(p: &dyn Plugin) -> i64 {
    let it = inspector(p);
    // SAFETY: 同じ
    unsafe { (it.spared)(it.this) }
}
fn made<'a>(b: &Bench<'a>, values: &[f64], pace: i32) -> Done<Box<dyn Plugin + 'a>> {
    let mut p = b.create()?;
    let it = inspector(&*p);
    // SAFETY: 同じ
    unsafe { (it.force)(it.this, pace) };
    p.set(values);
    b.start(&mut *p, b.rate(), 4096, false)?;
    Ok(p)
}

/// 覚えるのは製品の音だけで、共通の枠は毎回計算する。Output などで音を大きくすると、許した差まで大きくなり、
/// Bypass を入れると、覚えた音がそこで途切れる。だから、枠は初めの値のままにして、製品の音を比べる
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
/// `moves` なら、製品のつまみを全部動かし、終わりで始めの値に戻す。続けて頭から流しても、同じ動きになる
fn song(b: &Bench, seconds: f64, s: &Setting, moves: bool) -> Done<Take> {
    let mut take = flow(b, seconds, s, moves)?;
    let end = take.input.frames();
    for (param, value) in take.curves.iter().map(|curve| (curve.param, curve.knots[0].value)).collect::<Vec<_>>() {
        take.hold(param, value, end - 66..end, value); // CLAP では 32 サンプルごとに値を届けるので、それより長く留める
    }
    Ok(take)
}

/// 今の音に影響する音の、いちばん長い秒数。つまみで変わる製品もあるので、動かしながら聞く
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
/// 追いつくのに、格子 12 個ぶん（48 kHz で 8 ミリ秒）かかる速さ
fn pace_for(b: &Bench, seconds: f64) -> i32 {
    (seconds * b.rate() / 32.0 / 12.0) as i32 + 4
}

/// 覚えた音に移るのは、残る長さの 2 倍より先まで続いていると分かったとき。それより長い曲にする
fn enough(seconds: f64) -> f64 {
    2.0 * seconds + 1.5
}
/// 移り終わっている所。続きを探すのは 1 格子に 32 個ずつなので、残る長さが長いと、時間がかかる
fn settled(seconds: f64) -> f64 {
    LEAD + seconds / 10.0
}

fn unused() -> Verdict {
    skipped(say!("この製品は、記憶を使わない", "This product does not use the replay memory"))
}

// ---- S16 記憶から返している途中で変える --------------------------------------

/// 何かを変えた所
struct Change {
    at: usize,
    name: String,
}
/// 全体での、いちばん大きな差と、そのとき変えてあったもの。変えてから約束の時間までは、前の音が鳴っていてよい
fn beyond(b: &Bench, x: &Sound, y: &Sound, changes: &[Change]) -> (Gap, String) {
    let nothing = Change { at: 0, name: say!("何も変えていない所", "with nothing changed") };
    let starts = std::iter::once((0, &nothing)).chain(changes.iter().map(|change| (change.at + b.samples(PROMISE), change)));
    let ends = changes.iter().map(|change| change.at).chain([x.frames()]);
    let gaps = starts.zip(ends).map(|((start, change), end)| (difference_in(x, y, start..end), &change.name));
    let (gap, name) = gaps.reduce(|worst, next| if next.0.level > worst.0.level { next } else { worst }).expect("1 つはある");
    (gap, name.clone())
}

fn changed_during_replay(b: &Bench) -> Done<Verdict> {
    // 動かしてみるつまみ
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

// ---- S17 途中から再生する ---------------------------------------------------

fn started_in_the_middle(b: &Bench) -> Done<Verdict> {
    let (mut top, mut longest) = (0.0_f64, None::<f64>);
    for s in settings_of(b, 3) {
        let seconds = reach(b, &s, false)?;
        if seconds > LONGEST {
            continue;
        }
        longest = Some(longest.map_or(seconds, |longest| longest.max(seconds)));
        let middle = b.samples(LEAD) / 32 * 32;
        // 楽器では、途中より前に押した鍵は、途中から再生すると鳴らない。それが離れるまで待つ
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

// ---- S18 記憶から返した音 ---------------------------------------------------

/// つまみが動くと、覚えている長さが曲の途中で伸びる製品か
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
        // 覚えた音の終わりの手前では、早めに計算へ移る。2 回目に通る所より、少し先まで覚えさせておく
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
            // 曲の途中で memory() が伸びると、そこは覚えられない。2 回目は、手前の音から計算し直した所になる
            let again = n > 0 && lengthens(b, s, &whole)?;
            if !again || !is_quiet(b, gap) {
                let limit = if again { quiet_text(b) } else { identical_text(b) };
                return Ok(failed(title, gap_text(b, gap, &say!("{name}、{}", "{name}, {}", s.name)), limit));
            }
            top = top.max(gap.level);
        }
        let (y, want) = (play_in(&mut *p, &rest, &[480])?, play_in(&mut *plain, &rest, &[480])?); // 終わりから、途中へ飛ぶ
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
