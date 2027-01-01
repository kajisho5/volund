//! Copies the handovers between threads into a small model and tries every order the CPU allows.
//! A test that waits for an overtaking to happen by luck does not find the mistakes that never show on the CPU at hand (x86).
//!
//! The rules of the model: reads and writes within one thread change places unless a promise (Acquire, Release, a fence) keeps before and after apart.
//! Reads and writes of the same place do not change places. In `swap()` and `fetch_or()`, nobody else's write gets in between the read and the write.
//! What it does not see: reading a value you wrote yourself before others can. Reads in which a value decides the next place.
//! Whether the steps are the same as the real code is checked by running the real code and writing down its reads and writes (src/runtime/atom.rs)

use super::Late;
use super::au::mac;
use super::notes::Chimes;
use super::played::with_keys;
use super::press::{Louder, SHORT};
use crate::formats::au::{Turned, rehearse};
use crate::runtime::atom::watched::{Act, seen};
use crate::runtime::core::make;
use crate::runtime::desk::{Next, Worker};
use crate::runtime::instance::{ASK_REPORT, Instance, Product};
use crate::runtime::keys::Message;
use crate::runtime::reels::Pipe;
use crate::runtime::room::Room;
use crate::runtime::struck::Struck;
use crate::runtime::wire::Ring;
use std::collections::HashSet;
use std::sync::atomic::Ordering;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Chip {
    X86, // all that happens is that a write arrives later than a read that comes after it
    Arm,
}

/// The promises that keep before and after apart
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Stop {
    Relaxed,
    Acquire,
    Release,
    Both,
}
use Stop::{Acquire, Both, Relaxed, Release};

/// The value to write
#[derive(Clone, Copy, Debug)]
pub(super) enum What {
    Is(u8),
    Or(u8),
    And(u8),
    Add(u8),
}
use What::{Add, And, Is, Or};

type Place = usize;
type Kept = usize; // the number under which a value that was read is kept

#[derive(Clone, Copy, Debug)]
pub(super) enum Do {
    Read(Place, Kept, Stop),
    Write(Place, u8, Stop),
    Swap(Place, What, Kept, Stop),
    Fence(Stop),
}

/// With `Some((number, value))`, it is done only if the kept value was that one
pub(super) type Step = (Option<(Kept, u8)>, Do);

/// One move in the model. A `Swap` becomes two, the read and the write
#[derive(Clone, Copy, Debug)]
pub(super) struct Move {
    when: Option<(Kept, u8)>,
    pub reads: Option<(Place, Kept)>,
    pub writes: Option<(Place, What)>,
    fence: bool,
    stop: Stop,
    pub pair: bool, // one half of a Swap
}

pub(super) fn moves(steps: &[Step]) -> Vec<Move> {
    let one = |when, reads, writes, fence, stop, pair| Move { when, reads, writes, fence, stop, pair };
    let split = |&(when, what): &Step| match what {
        Do::Read(place, kept, stop) => vec![one(when, Some((place, kept)), None, false, stop, false)],
        Do::Write(place, x, stop) => vec![one(when, None, Some((place, Is(x))), false, stop, false)],
        Do::Swap(place, x, kept, stop) => vec![one(when, Some((place, kept)), None, false, stop, true), one(when, None, Some((place, x)), false, stop, true)],
        Do::Fence(stop) => vec![one(when, None, None, true, stop, false)],
    };
    steps.iter().flat_map(split).collect()
}

/// Does `a` always come before `b`, which is written after it?
fn is_kept(chip: Chip, a: &Move, b: &Move) -> bool {
    let place = |m: &Move| m.reads.map(|r| r.0).or(m.writes.map(|w| w.0));
    let same = place(a).is_some() && place(a) == place(b);
    // A write decided by a value that was read does not arrive before the read. A read may be done ahead
    let waits = b.writes.is_some() && a.reads.is_some_and(|(_, kept)| b.when.is_some_and(|(on, _)| on == kept));
    let gets = |stop| matches!(stop, Acquire | Both);
    let gives = |stop| matches!(stop, Release | Both);
    let chip = match chip {
        // Only a write is overtaken, by a later read of another place. A Swap is not overtaken
        Chip::X86 => !(a.writes.is_some() && !a.pair && b.reads.is_some() && !b.pair),
        Chip::Arm => {
            (a.reads.is_some() && gets(a.stop) && !a.fence)
                || (b.writes.is_some() && gives(b.stop) && !b.fence)
                || (a.fence && (gets(a.stop) || (gives(a.stop) && b.writes.is_some())))
                || (b.fence && (gives(b.stop) || (gets(b.stop) && a.reads.is_some())))
        }
    };
    same || waits || chip
}

#[derive(Clone, PartialEq, Eq, Hash)]
struct Now {
    memory: Vec<u8>,
    kept: Vec<u8>,
    done: Vec<u32>,             // the moves already done, per thread
    held: Vec<Option<usize>>, // the thread that is between the read and the write of a Swap on that place
    way: Way,
}

/// Makes every ending there can be, and returns one for which `good(values of the places, kept values)` does not hold
fn wrong(chip: Chip, memory: &[u8], threads: &[&[Step]], good: impl Fn(&[u8], &[u8]) -> bool) -> Option<(Vec<u8>, Vec<u8>)> {
    let (mut bad, mut ends) = (None, 0);
    search(chip, memory, threads, true, &mut |end| {
        ends += 1;
        if bad.is_none() && !good(&end.memory, &end.kept) {
            bad = Some((end.memory.clone(), end.kept.clone()));
        }
    });
    assert!(ends > 0, "the way it is written, the end cannot be reached");
    bad
}

/// In the order of arrival: (thread, which of its moves, the values of the places after it arrived)
pub(super) type Way = Vec<(usize, usize, Vec<u8>)>;

/// Of the paths that lead to `wanted`, the one with the fewest overtakings and changes of thread. Used for the figure
pub(super) fn way(chip: Chip, memory: &[u8], threads: &[&[Step]], wanted: impl Fn(&[u8], &[u8]) -> bool) -> Way {
    let mut best: Option<([usize; 2], Way)> = None;
    search(chip, memory, threads, false, &mut |end| {
        let late = (0..end.way.len()).flat_map(|k| end.way[k + 1..].iter().map(move |b| (k, b))).filter(|(k, b)| end.way[*k].0 == b.0 && end.way[*k].1 > b.1).count();
        let turns = end.way.windows(2).filter(|pair| pair[0].0 != pair[1].0).count();
        if wanted(&end.memory, &end.kept) && best.as_ref().is_none_or(|old| [late, turns] < old.0) {
            best = Some(([late, turns], end.way.clone()));
        }
    });
    best.expect("no path ends this way").1
}

/// Calls `ended` each time the end is reached. With `once`, paths that pass through the same point are merged into one
fn search(chip: Chip, memory: &[u8], threads: &[&[Step]], once: bool, ended: &mut dyn FnMut(&Now)) {
    let threads: Vec<Vec<Move>> = threads.iter().map(|steps| moves(steps)).collect();
    let before: Vec<Vec<u32>> = threads.iter().map(|t| (0..t.len()).map(|b| (0..b).filter(|&a| is_kept(chip, &t[a], &t[b])).map(|a| 1 << a).sum()).collect()).collect();
    let kept = 1 + threads.iter().flatten().filter_map(|m| m.reads.map(|r| r.1)).max().unwrap_or(0);
    let first = Now { memory: memory.into(), kept: vec![0; kept], done: vec![0; threads.len()], held: vec![None; memory.len()], way: Vec::new() };
    let (mut seen, mut left) = (HashSet::from([first.clone()]), vec![first]);
    while let Some(now) = left.pop() {
        let mut is_end = true;
        for (t, moves) in threads.iter().enumerate() {
            for (i, m) in moves.iter().enumerate() {
                if now.done[t] >> i & 1 != 0 {
                    continue;
                }
                is_end = false;
                let blocked = |place: Place| now.held[place].is_some_and(|who| who != t);
                if before[t][i] & !now.done[t] != 0 || m.writes.is_some_and(|(place, _)| blocked(place)) || (m.pair && m.reads.is_some_and(|(place, _)| blocked(place))) {
                    continue;
                }
                let mut next = now.clone();
                next.done[t] |= 1 << i;
                let on = m.when.is_none_or(|(kept, x)| now.kept[kept] == x);
                match (m.reads, m.writes) {
                    // A read that turns out not to be done may have been done ahead as well. Even if its value is kept, nobody looks at it
                    (Some((place, kept)), _) if on || !m.pair => {
                        next.kept[kept] = if on || before_is_open(moves, i, now.done[t]) { now.memory[place] } else { 0 };
                        if m.pair {
                            next.held[place] = Some(t);
                        }
                    }
                    (_, Some((place, what))) if on => {
                        let x = now.memory[place];
                        next.memory[place] = match what {
                            Is(x) => x,
                            Or(bits) => x | bits,
                            And(bits) => x & bits,
                            Add(n) => x.wrapping_add(n),
                        };
                        if m.pair {
                            next.held[place] = None;
                        }
                    }
                    _ => {}
                }
                if once {
                    if seen.insert(next.clone()) {
                        left.push(next);
                    }
                } else {
                    next.way.push((t, i, next.memory.clone()));
                    left.push(next);
                }
            }
        }
        if is_end {
            ended(&now);
        }
    }
}

/// The read that decides whether it is done is not finished yet (this is reading ahead)
fn before_is_open(moves: &[Move], i: usize, done: u32) -> bool {
    let Some((on, _)) = moves[i].when else { return false };
    moves[..i].iter().enumerate().any(|(j, m)| m.reads.is_some_and(|(_, kept)| kept == on) && done >> j & 1 == 0)
}

/// A wrong form: (where the mistake is, the steps of each thread, the CPUs on which it breaks)
type Slip<'a> = (&'a str, &'a [&'a [Step]], &'a [Chip]);

/// The right form holds on both CPUs. A wrong form breaks on the CPUs it lists (if it does not break, the model is not seeing it)
fn check(name: &str, memory: &[u8], right: &[&[Step]], slips: &[Slip], good: impl Fn(&[u8], &[u8]) -> bool) {
    for chip in [Chip::X86, Chip::Arm] {
        assert_eq!(wrong(chip, memory, right, &good), None, "{name}: {chip:?}");
        for (slip, threads, fails) in slips {
            assert_eq!(wrong(chip, memory, threads, &good).is_some(), fails.contains(&chip), "{name} ({slip}): {chip:?}");
        }
    }
}

/// Runs the real code once and checks that its reads and writes are the same as the steps. `spots` has the real place for each place number in the steps.
/// Places that are not in it (those no other thread touches, and those of another handover) are not compared
fn same(name: &str, steps: &[Step], spots: &[usize], run: impl FnOnce()) {
    type Line = (Act, Option<Place>, Ordering);
    let order = |stop| match stop {
        Relaxed => Ordering::Relaxed,
        Acquire => Ordering::Acquire,
        Release => Ordering::Release,
        Both => Ordering::AcqRel,
    };
    let line = |step: &Step| match step.1 {
        Do::Read(place, _, stop) => (Act::Read, Some(place), order(stop)),
        Do::Write(place, _, stop) => (Act::Write, Some(place), order(stop)),
        Do::Swap(place, _, _, stop) => (Act::Swap, Some(place), order(stop)),
        Do::Fence(stop) => (Act::Fence, None, order(stop)),
    };
    let written: Vec<Line> = steps.iter().map(line).filter(|line| line.1.is_none_or(|place| place < spots.len())).collect();
    let place = |at: usize| spots.iter().position(|&spot| spot == at);
    let done: Vec<Line> = seen(run).into_iter().map(|(act, at, order)| (act, place(at), order)).filter(|line| line.0 == Act::Fence || line.1.is_some()).collect();
    assert_eq!(done, written, "{name}: the real code (left) and the steps (right) differ");
}

const fn read(place: Place, kept: Kept, stop: Stop) -> Step {
    (None, Do::Read(place, kept, stop))
}
const fn write(place: Place, x: u8, stop: Stop) -> Step {
    (None, Do::Write(place, x, stop))
}
const fn swap(place: Place, what: What, kept: Kept, stop: Stop) -> Step {
    (None, Do::Swap(place, what, kept, stop))
}
const fn fence(stop: Stop) -> Step {
    (None, Do::Fence(stop))
}
/// Only if the kept value was that one
const fn when(kept: Kept, x: u8, step: Step) -> Step {
    (Some((kept, x)), step.1)
}

const BOTH: &[Chip] = &[Chip::X86, Chip::Arm];
const ARM: &[Chip] = &[Chip::Arm];

/// Checks the model itself with forms whose answer is known
#[test]
fn order_model_gives_the_known_answers() {
    let ends = |chip, threads: &[&[Step]], bad: [u8; 2]| wrong(chip, &[0, 0], threads, |_, kept| kept[..2] != bad).is_some();
    // Write the contents, then give notice: can the notice alone be seen first?
    let tell = |give, get| [vec![write(0, 1, Relaxed), write(1, 1, give)], vec![read(1, 0, get), read(0, 1, Relaxed)]];
    let two = |[a, b]: &[Vec<Step>; 2], chip, bad| ends(chip, &[a, b], bad);
    assert!(two(&tell(Relaxed, Acquire), Chip::Arm, [1, 0]) && two(&tell(Release, Relaxed), Chip::Arm, [1, 0]));
    assert!(!two(&tell(Release, Acquire), Chip::Arm, [1, 0]) && !two(&tell(Relaxed, Relaxed), Chip::X86, [1, 0]));
    // Write your own, then read the other's: do both read the value from before?
    let cross = |stop| [vec![write(0, 1, stop), read(1, 0, Acquire)], vec![write(1, 1, stop), read(0, 1, Acquire)]];
    assert!(two(&cross(Release), Chip::X86, [0, 0]) && two(&cross(Release), Chip::Arm, [0, 0]));
    // Read, then write: do both read the value that the other writes later?
    let later = |stop| [vec![read(0, 0, Relaxed), write(1, 1, stop)], vec![read(1, 1, Relaxed), write(0, 1, stop)]];
    assert!(two(&later(Relaxed), Chip::Arm, [1, 1]) && !two(&later(Release), Chip::Arm, [1, 1]) && !two(&later(Relaxed), Chip::X86, [1, 1]));
    // Even if two add at the same time, not one is lost
    let add: &[Step] = &[swap(0, Add(1), 0, Relaxed)];
    for chip in [Chip::X86, Chip::Arm] {
        assert_eq!(wrong(chip, &[0], &[add, &[swap(0, Add(1), 1, Relaxed)]], |memory, _| memory[0] == 2), None);
    }
}

// ---- Handovers. The steps are written line by line in the same order as the real code ----

/// `Turned` in au.rs. Places: the marks (0), the notice that there is a mark (1), the value (2)
pub(super) const TURN: &[Step] = &[write(2, 7, Relaxed), swap(0, Or(1), 0, Release), swap(1, Is(1), 1, Release)];
pub(super) const TAKE: &[Step] = &[read(1, 2, Relaxed), when(2, 1, swap(1, Is(0), 3, Acquire)), when(2, 1, swap(0, Is(0), 4, Acquire)), when(4, 3, read(2, 5, Relaxed))];
/// The way it was written before
pub(super) const OLD_TURN: &[Step] = &[write(2, 7, Relaxed), swap(0, Or(1), 0, Release), write(1, 1, Release)];
pub(super) const OLD_TAKE: &[Step] = &[read(1, 2, Relaxed), when(2, 1, write(1, 0, Relaxed)), when(2, 1, swap(0, Is(0), 4, Acquire)), when(4, 3, read(2, 5, Relaxed))];
/// Just when the mark of another knob, turned earlier (the 2 in the marks), is being taken
pub(super) const TURNED: [u8; 3] = [2, 1, 0];

/// The notice must not disappear alone while a mark is left. Once the mark is taken, the new value is visible
#[test]
fn order_mark_of_a_turned_knob_is_not_left_behind() {
    check("turned knob", &TURNED, &[TURN, TAKE], &[("clears the notice first with a plain write", &[OLD_TURN, OLD_TAKE], ARM)], |memory, kept| {
        (memory[0] & 1 == 0 || memory[1] == 1) && (kept[4] != 3 || kept[5] == 7)
    });
    let turned = Turned::new(2);
    let (it, mut stage) = Instance::new(Product::of::<Late>());
    same("turn", TURN, &turned.spots(), || turned.set(0, 0.5));
    same("take", TAKE, &turned.spots(), || turned.take(&mut stage, &it, &mut Vec::new()));
}

/// `plan()` in au.rs while another thread is in the room of the list, where an older change (1) of the same knob waits.
/// Places: is anyone in the room (0), the mark of the knob (1), the last change that did not get into the list (2). When the sound has taken the new value, it knows that the older one is out of date
#[test]
fn order_older_change_in_the_list_does_not_come_after_a_newer_value() {
    let plan = |mark| [swap(0, Is(1), 0, Acquire), when(0, 1, write(2, 2, Relaxed)), when(0, 1, swap(1, Or(1), 1, mark))];
    let gets_in = [when(0, 0, write(0, 0, Release))];
    let take = |mark| [swap(1, Is(0), 2, mark), swap(0, Is(1), 3, Acquire), when(3, 0, write(0, 0, Release)), when(3, 0, read(2, 4, Relaxed))];
    let daw = |mark| [&plan(mark)[..], &gets_in].concat();
    let silent = [&plan(Release)[..1], &plan(Release)[2..], &gets_in].concat();
    let other: &[Step] = &[write(0, 0, Release)];
    let slips: &[Slip] = &[
        ("does not say that the older one is out of date", &[&silent, other, &take(Acquire)], BOTH),
        ("no promise on the writing side", &[&daw(Relaxed), other, &take(Acquire)], ARM), ("no promise on the reading side", &[&daw(Release), other, &take(Relaxed)], ARM),
    ];
    check("older change", &[1, 0, 1], &[&daw(Release), other, &take(Acquire)], slips, |_, kept| !(kept[2] == 1 && kept[3] == 0) || kept[4] == 2);
    let (it, mut stage) = Instance::new(Product::of::<Late>());
    let turned = Turned::new(it.info().params.len());
    turned.jump(0, 10.0, 0.0);
    let other = turned.hold();
    same("plan", &plan(Release), &turned.list_spots(), || turned.jump(0, 20.0, 1.0));
    drop(other);
    same("take", &take(Acquire), &turned.list_spots(), || turned.take(&mut stage, &it, &mut Vec::with_capacity(8)));
}

/// What can happen to one knob in AU, in every order. While another thread is in the room of the list, neither a change with a set time nor the
/// audio thread gets in. Whatever happens, the value the host gave last is the one that stays
#[test]
fn order_last_value_of_a_turned_knob_stays() {
    #[derive(Clone, Copy, Debug, PartialEq)]
    enum Event {
        Set,   // at the start of the next block
        Jump,  // at a set time, later than all before it in the same block
        Other, // another thread enters the room, or leaves it
        Block,
    }
    const LONG: u32 = 7;
    const KNOB: usize = super::GAIN as usize - 1;
    let all = [Event::Set, Event::Jump, Event::Other, Event::Block];
    let (it, mut stage) = Instance::new(Product::of::<super::Gain>());
    let (mut bad, mut tried) = (Vec::new(), 0);
    for n in 0..4_usize.pow(LONG) {
        let events: Vec<_> = (0..LONG).map(|k| all[n / 4_usize.pow(k) % 4]).collect();
        // Within one block the host goes forward in time. Otherwise the later time wins, and that is right
        if events.split(|&e| e == Event::Block).any(|part| part.iter().skip_while(|&&e| e != Event::Jump).any(|&e| e == Event::Set)) {
            continue;
        }
        let (turned, mut other) = (Turned::new(it.info().params.len()), None);
        let (mut time, mut last) = (0.0, it.value(KNOB));
        for (k, event) in events.iter().enumerate() {
            let x = 0.1 * (k + 1) as f64;
            match event {
                Event::Set => (turned.set(KNOB, x), last = x).0,
                Event::Jump => {
                    time += 10.0;
                    turned.jump(KNOB, time, x);
                    last = x;
                }
                Event::Other if other.is_some() => other = None,
                Event::Other => other = Some(turned.hold()),
                Event::Block => {
                    turned.play(&mut stage, &it);
                    time = 0.0;
                }
            }
        }
        drop(other);
        turned.play(&mut stage, &it);
        turned.play(&mut stage, &it);
        tried += 1;
        if (it.value(KNOB) - last).abs() > 1e-9 {
            bad.push((events, it.value(KNOB), last));
        }
    }
    bad.sort_by_key(|(events, ..)| events.iter().filter(|&&e| e != Event::Block).count());
    assert!(tried > 5000, "{tried}");
    assert!(bad.is_empty(), "{} of {tried}, such as {:?}", bad.len(), &bad[..3.min(bad.len())]);
}

/// `Struck` in struck.rs. Places: the mark that some notes could not be taken (0), is anyone in the room (1), is the pressed note in the list (2, an ordinary variable).
/// After the press the list was full, and the release could not be taken. If the press waits for the next block, the mark must wait too, or the note rings on
#[test]
fn order_mark_of_a_lost_note_does_not_go_before_the_press() {
    let press = [swap(1, Is(1), 0, Acquire), when(0, 0, write(2, 1, Relaxed)), when(0, 0, write(1, 0, Release))];
    let lose = [swap(1, Is(1), 1, Acquire), when(1, 0, swap(0, Is(1), 2, Relaxed)), when(1, 0, write(1, 0, Release))];
    let shut = [swap(0, Is(1), 2, Relaxed)]; // someone stayed in the room so long that we could not enter
    let enter = swap(1, Is(1), 3, Acquire);
    let empty = [when(3, 0, read(2, 4, Relaxed)), when(3, 0, write(2, 0, Relaxed))];
    let find = [when(3, 0, read(0, 5, Relaxed)), when(5, 1, swap(0, Is(0), 6, Relaxed))];
    let leave = when(3, 0, write(1, 0, Release));
    let take = [&[enter][..], &empty, &find, &[leave]].concat();
    // the way it was written before: looks at the mark after leaving the room, and even when it could not enter
    let late = [&[enter][..], &empty, &[leave, read(0, 5, Relaxed), when(5, 1, swap(0, Is(0), 6, Relaxed))]].concat();
    let full = [&press[..], &lose].concat();
    let out = [&press[..], &shut].concat();
    // if it cannot enter to press or to release (the real code waits until it can), this story does not begin
    let good = |memory: &[u8], kept: &[u8]| kept[0] != 0 || kept[1] != 0 || memory[2] == 0 || memory[0] == 1;
    let slips: &[Slip] = &[("looks at the mark after leaving the room", &[&full, &late], BOTH)];
    check("a full list", &[0, 0, 0], &[&full, &take], slips, good);
    check("a shut room", &[0, 0, 0], &[&out, &take], &[("looks at the mark after leaving the room", &[&out, &late], BOTH)], good);

    let struck = Struck::new(true);
    let bend = || struck.push(0, Message::Bend { channel: 0, to: 0.0 });
    same("play", &press, &struck.spots(), bend);
    (1..Struck::list(true).capacity()).for_each(|_| bend());
    same("lose", &lose, &struck.spots(), bend);
    same("find", &take, &struck.spots(), || {
        let mut played = Struck::list(true);
        struck.take(&mut played);
        assert!(matches!(played[0].2, Message::Cut { channel: None, key: None }) && played.len() == 17);
    });
}

/// `ask()` and `takes()` in instance.rs. Places: what happened (0), the request (1). Once the request is taken, what happened is visible too
#[test]
fn order_a_request_comes_with_its_reason() {
    let threads = |give, get| {
        let take = vec![read(1, 1, Relaxed), when(1, 2, swap(1, And(1), 2, get)), when(2, 2, swap(0, Is(0), 3, Relaxed))];
        [vec![write(0, 1, Relaxed), swap(1, Or(2), 0, give)], take]
    };
    let [ask, take] = threads(Release, Acquire);
    let [loose_ask, loose_take] = threads(Relaxed, Relaxed);
    let slips: &[Slip] = &[("no promises", &[&loose_ask, &loose_take], ARM), ("only on the asking side", &[&ask, &loose_take], ARM), ("only on the taking side", &[&loose_ask, &take], ARM)];
    check("request", &[0, 0], &[&ask, &take], slips, |_, kept| kept[2] & 2 == 0 || kept[3] == 1);
    let (it, mut stage) = Instance::new(Product::of::<Late>());
    let [spots, ..] = it.spots();
    same("ask", &ask, &spots, || it.fail(&mut stage));
    same("take", &take, &spots, || assert!(it.takes(ASK_REPORT) && it.report().is_some()));
}

/// `ring_if_asked()` and `serve()` in au.rs. Places: the requests (0), has it been rung already? (1). If it was not rung, the serving side finds the request
const RING: &[Step] = &[swap(0, Or(1), 0, Release), read(0, 1, Relaxed), when(1, 1, swap(1, Is(1), 2, Both))];
/// There are two kinds of request: starting over (none is waiting) and the report of a fault (the one asked for here)
const SERVE: &[Step] = &[swap(1, Is(0), 3, Both), read(0, 4, Relaxed), read(0, 5, Relaxed), when(5, 1, swap(0, And(0), 6, Acquire))];
#[test]
fn order_bell_never_misses_a_request() {
    let old: &[Step] = &[write(1, 0, Release), read(0, 4, Relaxed), read(0, 5, Relaxed), when(5, 1, swap(0, And(0), 6, Acquire))];
    // It has already been rung for an earlier request
    check("bell", &[0, 1], &[RING, SERVE], &[("clears with a plain write", &[RING, old], BOTH)], |memory, _| memory[0] == 0 || memory[1] == 1);
    rehearse(Product::of::<Late>(), mac(), |spots, ask, serve| {
        same("ring", RING, spots, ask);
        same("serve", SERVE, spots, serve);
    });
}

/// `Ring` in wire.rs. Places: begun (0), done (1), the place of one item (2). If the 2nd overwrites the 1st while it is read, it is always dropped
#[test]
fn order_ring_always_drops_what_got_mixed() {
    let put: &[Step] = &[read(1, 4, Relaxed), write(0, 2, Relaxed), fence(Release), write(2, 20, Relaxed), write(1, 2, Release)];
    let look: &[Step] = &[read(1, 0, Acquire), read(2, 1, Relaxed), fence(Acquire), read(0, 2, Relaxed)];
    let no_give: &[Step] = &[write(0, 2, Relaxed), write(2, 20, Relaxed), write(1, 2, Release)];
    let no_get: &[Step] = &[read(1, 0, Acquire), read(2, 1, Relaxed), read(0, 2, Relaxed)];
    let slips: &[Slip] = &[("no fence on the writing side", &[no_give, look], ARM), ("no fence on the reading side", &[put, no_get], ARM)];
    // If the 2nd is seen as not begun yet, what was read is just as the count done says
    check("ring", &[1, 1, 10], &[put, look], slips, |_, kept| kept[2] > kept[0] || kept[1] == 10 * kept[0]);
    let ring = Ring::new(1);
    same("write", put, &ring.spots(), || ring.write(1, |_| 5));
    let mut to = Vec::new();
    same("read", look, &ring.spots(), || ring.read(&mut 0, &mut to));
    assert_eq!(to, [5]);
}

/// `Ring::read_pair()` in wire.rs. The first ring is written, then the second. The first is read by looking only at the count done in the second.
/// Places: the count begun in the first ring (0), the count done in the second ring (1), the place of one item in the first ring (2)
#[test]
fn order_second_ring_done_means_first_ring_written() {
    let put: &[Step] = &[write(0, 2, Relaxed), fence(Release), write(2, 20, Relaxed), read(1, 4, Relaxed), fence(Release), write(1, 2, Release)];
    let look: &[Step] = &[read(1, 0, Acquire), read(2, 1, Relaxed), fence(Acquire), read(0, 2, Relaxed), fence(Acquire)];
    let no_mark: &[Step] = &[write(0, 2, Relaxed), fence(Release), write(2, 20, Relaxed), read(1, 4, Relaxed), write(1, 2, Relaxed)];
    let no_wait: &[Step] = &[read(1, 0, Relaxed), read(2, 1, Relaxed), fence(Acquire), read(0, 2, Relaxed), fence(Acquire)];
    let slips: &[Slip] = &[("no promise on the writing side", &[no_mark, look], ARM), ("no promise on the reading side", &[put, no_wait], ARM)];
    check("two rings", &[1, 1, 10], &[put, look], slips, |_, kept| kept[2] > kept[0] || kept[1] == 10 * kept[0]);
    let (a, b) = (Ring::new(1), Ring::new(1));
    let spots = [a.spots()[0], b.spots()[1], a.spots()[2]];
    same("write", put, &spots, || {
        a.write(1, |_| 5);
        b.write(1, |_| 6);
    });
    let (mut x, mut y) = (Vec::new(), Vec::new());
    same("read", look, &spots, || Ring::read_pair([&a, &b], [&mut 0, &mut 0], [&mut x, &mut y]));
    assert_eq!((x, y), (vec![5], vec![6]));
}

/// `load()` and `begin()` in instance.rs. Places: twice the number of loads (0), two values (1 and 2). A mix of two settings is never used
#[test]
fn order_loaded_settings_are_never_mixed() {
    let load: &[Step] = &[swap(0, Add(1), 0, Relaxed), swap(1, Is(7), 1, Release), swap(2, Is(7), 2, Release), swap(0, Add(1), 3, Release)];
    let receive = &[read(0, 4, Acquire), read(1, 5, Acquire), read(2, 6, Acquire), fence(Acquire), read(0, 7, Relaxed)];
    let loose: &[Step] = &[swap(0, Add(1), 0, Relaxed), swap(1, Is(7), 1, Relaxed), swap(2, Is(7), 2, Relaxed), swap(0, Add(1), 3, Release)];
    let blind: &[Step] = &[read(0, 4, Acquire), read(1, 5, Relaxed), read(2, 6, Relaxed), read(0, 7, Relaxed)];
    let slips: &[Slip] = &[("no promise on the values", &[loose, receive], ARM), ("no fence before the check", &[load, blind], ARM)];
    check("loading", &[0, 3, 3], &[load, receive], slips, |_, kept| {
        let used = kept[4] == kept[7] && kept[4].is_multiple_of(2);
        !used || (kept[5] == kept[6] && (kept[5] == 7) == (kept[4] == 2))
    });
    let (it, mut stage) = Instance::new(Product::of::<Late>());
    let ([_, spots, ..], data) = (it.spots(), it.save());
    same("load", load, &spots, || assert!(it.load(&data)));
    same("take", receive, &spots, || stage.begin(&it, 32));
}

/// `load()` and `receive()` in instance.rs for a product with `[[saved]]`. Places: twice the number of loads (0), is anyone in the vault (1), the value of a knob (2),
/// the numbers in the vault (3; a plain variable, not compared). The knobs and the numbers of two projects are never mixed.
/// In the code the main thread waits until it can enter. Here the turns in which it finds somebody inside are left out
#[test]
fn order_saved_numbers_come_with_the_knobs_of_the_same_project() {
    let knob = swap(2, Is(7), 2, Release);
    let numbers = |leave| [swap(1, Is(1), 1, Acquire), when(1, 0, write(3, 7, Relaxed)), when(1, 0, write(1, 0, leave))];
    let load = |leave| [&[swap(0, Add(1), 0, Relaxed)][..], &numbers(leave), &[knob, swap(0, Add(1), 3, Release)]].concat();
    let late = [&[swap(0, Add(1), 0, Relaxed), knob, swap(0, Add(1), 3, Release)][..], &numbers(Release)].concat();
    let look = [read(2, 6, Acquire), fence(Acquire), read(0, 8, Relaxed)];
    let (enter, take, leave) = (swap(1, Is(1), 5, Acquire), when(5, 0, read(3, 7, Relaxed)), when(5, 0, write(1, 0, Release)));
    let receive = [&[read(0, 4, Acquire), enter][..], &look, &[take, leave]].concat();
    let hasty = [&[read(0, 4, Acquire)][..], &look, &[enter, take, leave]].concat(); // looks at the count before it goes in
    let slips: &[Slip] = &[
        ("no promise when leaving", &[&load(Relaxed), &receive], ARM), ("puts the numbers in after the count", &[&late, &receive], BOTH),
        ("looks at the count before going in", &[&load(Release), &hasty], BOTH),
    ];
    check("loading numbers", &[0, 0, 3, 3], &[&load(Release), &receive], slips, |_, kept| {
        let both_entered = kept[1] == 0 && kept[5] == 0;
        let used = kept[4] == kept[8] && kept[4].is_multiple_of(2);
        !both_entered || !used || ((kept[6] == 7) == (kept[4] == 2) && (kept[7] == 7) == (kept[4] == 2))
    });
    let (it, mut stage) = Instance::new(Product::of::<super::saved::Learns>());
    let ([_, loads, ..], data) = (it.spots(), it.save());
    let spots = [loads[0], it.vault_spot(), loads[1]];
    same("load numbers", &load(Release), &spots, || assert!(it.load(&data)));
    same("take numbers", &receive, &spots, || stage.begin(&it, 32));
}

/// `fill()` and `follow()` in instance.rs, for the numbers of a sound that was chosen. Places: is there something to look at (0), is anyone in the vault (1),
/// are there numbers of a sound in it (2), the numbers (3; 2 and 3 are plain variables, not compared). They are taken whole, or there is still something to look at.
/// As above, the turns in which the main thread finds somebody inside are left out
#[test]
fn order_nothing_is_left_behind_of_a_chosen_sound() {
    let numbers = [swap(1, Is(1), 0, Acquire), when(0, 0, write(3, 7, Relaxed)), when(0, 0, write(2, 1, Relaxed)), when(0, 0, write(1, 0, Release))];
    let fill = [&numbers[..], &[write(0, 1, Release)]].concat();
    let glance = [swap(1, Is(1), 7, Acquire), when(7, 0, write(1, 0, Release))]; // the window compares the numbers, or the host saves
    let (then, hasty) = ([&fill[..], &glance].concat(), [&[write(0, 1, Release)][..], &numbers].concat());
    let look = [
        read(0, 1, Relaxed), when(1, 1, swap(0, Is(0), 2, Acquire)), when(2, 1, swap(1, Is(1), 3, Acquire)), when(3, 0, read(2, 4, Relaxed)), when(4, 1, read(3, 5, Relaxed)),
        when(4, 1, write(2, 0, Relaxed)), when(3, 0, write(1, 0, Release)),
    ];
    let again = [&look[..], &[when(3, 1, swap(0, Is(1), 6, Relaxed))]].concat();
    let slips: &[Slip] = &[
        ("does not look again", &[&then, &look], BOTH), ("tells before the numbers are in", &[&hasty, &again], BOTH),
    ];
    check("chosen sound", &[1, 0, 0, 3], &[&then, &again], slips, |memory, kept| kept[0] != 0 || ((memory[2] == 0 || memory[0] == 1) && (kept[4] != 1 || kept[5] == 7)));
    let (it, mut stage) = Instance::new(Product::of::<super::saved::Learns>());
    let [_, _, hands, _] = it.spots();
    let spots = [hands[1], it.vault_spot()];
    it.sounds().fill = Some(vec![0.25; 5]);
    same("hand over", &fill, &spots, || it.fill());
    same("look", &look, &spots, || stage.begin(&it, 32));
}

/// `turn()` and `follow()` in instance.rs. Places: the state of each knob (0), one of them changed (1), the value (2). A 2 in the state marks a changed value
#[test]
fn order_nothing_is_left_behind_of_a_value_moved_in_the_window() {
    let turn = |mark| [swap(2, Is(7), 0, Relaxed), swap(0, Or(2), 1, mark), write(1, 1, mark)];
    let follow = |stop| {
        [read(1, 2, Relaxed), when(2, 1, swap(1, Is(0), 3, stop)), when(3, 1, read(0, 4, Relaxed)), when(4, 2, swap(0, And(1), 5, stop)), when(5, 2, read(2, 6, Relaxed))]
    };
    let slips: &[Slip] = &[("no promise on the writing side", &[&turn(Relaxed), &follow(Acquire)], ARM), ("no promise on the reading side", &[&turn(Release), &follow(Relaxed)], ARM)];
    check("value moved in the window", &[0, 1, 0], &[&turn(Release), &follow(Acquire)], slips, |memory, kept| {
        (memory[0] & 2 == 0 || memory[1] == 1) && (kept[5] != 2 || kept[6] == 7)
    });
    let (it, mut stage) = Instance::new(Product::of::<Late>());
    let [_, _, spots, _] = it.spots();
    same("move", &turn(Release), &spots, || it.turn(0, 0.5));
    same("take", &follow(Acquire), &spots, || stage.begin(&it, 32));
}

/// Places: 0 the count of presses, 1 the mark that the window did something, 2 the value of the knob, 3 the mark that the knob was moved
#[test]
fn order_presses_arrive_with_the_knobs_moved_before_them() {
    let turn = [swap(2, Is(7), 0, Relaxed), swap(3, Or(2), 1, Release), write(1, 1, Release)];
    let press = |mark| [swap(0, Add(1), 2, mark), write(1, 1, mark)];
    let count = |stop| [read(1, 3, Relaxed), when(3, 1, swap(1, Is(0), 4, Acquire)), when(4, 1, read(0, 5, stop))];
    let knobs = [when(4, 1, read(3, 6, Relaxed)), when(6, 2, swap(3, And(1), 7, Acquire)), when(7, 2, read(2, 8, Relaxed))];
    let window = |mark| [&turn[..], &press(mark)].concat();
    let sound = |stop| [&count(stop)[..], &knobs].concat();
    let late = [&count(Acquire)[..2], &knobs, &count(Acquire)[2..]].concat(); // looks at the knob first
    let slips: &[Slip] = &[
        ("no promise on the writing side", &[&window(Relaxed), &sound(Acquire)], ARM), ("no promise on the reading side", &[&window(Release), &sound(Relaxed)], ARM),
        ("looks at the knob first", &[&window(Release), &late], BOTH),
    ];
    check("pressed button", &[0, 1, 0, 0], &[&window(Release), &sound(Acquire)], slips, |memory, kept| {
        (memory[1] == 1 || kept[5] == 1) && (kept[5] != 1 || (kept[7] == 2 && kept[8] == 7))
    });
    let (it, mut stage) = Instance::new(Product { info: &SHORT, create: make::<Louder> });
    let [.., spots] = it.spots();
    let spots = [spots[0], spots[2]]; // the first button, and the mark
    same("press", &press(Release), &spots, || it.press(0));
    same("take", &count(Acquire), &spots, || stage.begin(&it, 32));
}

/// `Fingers` in fingers.rs. Places: how often the key went down or up (0), the mark that the window did something (1), the value of a knob (2).
/// A key that is pressed is heard, now or in the next block, and the knob moved before it has arrived by then
#[test]
fn order_a_key_arrives_with_the_knob_moved_before_it() {
    let play = |mark| [write(2, 7, Relaxed), read(0, 0, Relaxed), write(0, 1, mark), write(1, 1, mark)];
    let follow = |stop, count| [read(1, 1, Relaxed), when(1, 1, swap(1, Is(0), 2, stop)), when(2, 1, read(0, 3, count)), when(2, 1, read(2, 4, Relaxed))];
    let slips: &[Slip] = &[
        ("no promise on the writing side", &[&play(Relaxed), &follow(Acquire, Acquire)], ARM),
        ("no promise on the reading side", &[&play(Release), &follow(Relaxed, Relaxed)], ARM),
    ];
    check("played key", &[0, 0, 0], &[&play(Release), &follow(Acquire, Acquire)], slips, |memory, kept| {
        (memory[1] == 1 || kept[3] == 1) && (kept[3] != 1 || kept[4] == 7)
    });
    let (it, mut stage) = Instance::new(Product { info: with_keys(), create: make::<Chimes> });
    let spots = it.finger_spots(0);
    same("play", &play(Release), &spots, || it.finger(0, Some(1.0)));
    same("take", &follow(Acquire, Acquire), &spots, || stage.begin(&it, 32));
}

/// `Room` in room.rs. Places: is someone in? (0), the contents (1; a plain variable, not compared). Never two at once, and each sees what the last one wrote
#[test]
fn order_room_lets_one_in_who_sees_what_the_last_one_left() {
    let visit = |kept: Kept, give| {
        [swap(0, Is(1), kept, Acquire), when(kept, 0, read(1, kept + 1, Relaxed)), when(kept, 0, write(1, 10 + kept as u8, Relaxed)), when(kept, 0, write(0, 0, give))]
    };
    let slips: &[Slip] = &[("no promise when leaving", &[&visit(0, Relaxed), &visit(2, Relaxed)], ARM)];
    check("room", &[0, 0], &[&visit(0, Release), &visit(2, Release)], slips, |_, kept| {
        !(kept[0] == 0 && kept[2] == 0) || (kept[1] == 0 && kept[3] == 10) || (kept[1] == 12 && kept[3] == 0)
    });
    let room = Room::new(0);
    same("enter and leave", &visit(0, Release), &room.spots(), || *room.try_enter().unwrap() += 1);
}

/// `Pipe` in reels.rs. Places: the count given (0), the place to keep (1), the count taken (2). Once it is known to be given, its contents are visible
#[test]
fn order_what_was_given_has_its_contents_visible() {
    let push = |give| [read(0, 3, Acquire), read(2, 4, Acquire), read(0, 5, Relaxed), write(1, 9, give), write(0, 1, give)];
    let pop: &[Step] = &[read(2, 0, Relaxed), read(0, 1, Acquire), when(1, 1, swap(1, Is(0), 2, Acquire)), when(1, 1, write(2, 1, Release))];
    check("handover", &[0, 0, 0], &[&push(Release), pop], &[("no promise on the count given", &[&push(Relaxed), pop], ARM)], |_, kept| kept[1] == 0 || kept[2] == 9);
    let pipe = Pipe::<u8, 2>::new();
    same("give", &push(Release), &pipe.spots(), || assert!(pipe.push(Box::new(5)).is_ok()));
    same("take", pop, &pipe.spots(), || assert_eq!(pipe.pop().as_deref(), Some(&5)));
}

/// `Desk` in desk.rs. Places: whose turn it is (0: the audio thread's, 1: the worker's), the question (1), the answer (2). Both are ordinary variables.
/// The worker sees the whole question, and once it is the turn of the audio thread again, the whole answer is there
#[test]
fn order_desk_is_touched_by_one_side_at_a_time() {
    let give = |stop| [read(0, 0, Acquire), write(1, 5, Relaxed), write(0, 1, stop)];
    let take = |stop| [read(0, 3, stop), when(3, 0, read(2, 4, Relaxed))];
    let work = |get, back| [read(0, 1, get), when(1, 1, read(1, 2, Relaxed)), when(1, 1, write(2, 7, Relaxed)), when(1, 1, write(0, 0, back))];
    let audio = |g, t| [&give(g)[..], &take(t)[..]].concat();
    let slips: &[Slip] = &[
        ("no promise when the question is given", &[&audio(Relaxed, Acquire), &work(Acquire, Release)], ARM),
        ("no promise when the question is taken", &[&audio(Release, Acquire), &work(Relaxed, Release)], ARM),
        ("no promise when the answer is given", &[&audio(Release, Acquire), &work(Acquire, Relaxed)], ARM),
        ("no promise when the answer is taken", &[&audio(Release, Relaxed), &work(Acquire, Release)], ARM),
    ];
    let whole = |_: &[u8], kept: &[u8]| (kept[1] == 0 || kept[2] == 5) && (kept[3] == 1 || kept[4] == 7);
    check("desk", &[0, 0, 0], &[&audio(Release, Acquire), &work(Acquire, Release)], slips, whole);
    let mut worker = Worker::<u8, u8>::alone();
    let spots = worker.spots();
    same("give", &give(Release), &spots, || assert!(worker.give(&mut Some(5), &mut None)));
    same("work", &work(Acquire, Release), &spots, || assert_eq!(worker.serve(|question| question + 2), Next::Look));
    same("take", &take(Acquire), &spots, || assert_eq!(worker.take().as_deref(), Some(&7)));
    assert_eq!(worker.serve(|_| panic!("there is no question")), Next::Rest);
    // a question and the end come so close together that the worker wakes only once
    worker.give(&mut Some(6), &mut None);
    worker.close();
    assert_eq!(worker.serve(|_| panic!("nobody waits for this answer")), Next::Leave);
}
