//! What a finger does to a single note (docs/spec.md 5.6): the tables, whom a message reaches, and the same sound whichever way it arrives

use super::*;
use crate::dsp::{Voice, Voices};
use crate::effect::Touch;
use crate::formats::clap::abi;
use crate::runtime::touch::{Act, Hands, Life, Reach, Role, Touches, Turn, next, reach};
use std::collections::BTreeMap;

/// An instrument in which every note has a pitch, a pressure and a slide of its own
pub(in crate::tests) static BOWED: PluginInfo = PluginInfo { mpe: true, ..SYNTH };

/// A single wave. The pressure makes it louder, and the slide moves it up or down
#[derive(Default)]
struct Bow {
    rate: f32,
    turn: f32,
    size: f32,
    is_held: bool,
    now: Option<Touch>,
}
impl Voice for Bow {
    fn prepare(&mut self, s: &Setup) {
        self.rate = s.rate as f32;
    }
    fn start(&mut self, note: &Note) {
        (self.turn, self.size, self.is_held) = (0.0, 0.1 * note.force, true);
    }
    fn touch(&mut self, touch: &Touch) {
        self.now = Some(*touch);
    }
    fn release(&mut self) {
        self.is_held = false;
    }
    fn next(&mut self) -> [f32; 2] {
        let touch = self.now.unwrap(); // it comes right after start()
        let hz = 440.0 * 2.0_f32.powf((f32::from(touch.key) - 69.0 + touch.bend) / 12.0);
        self.turn = (self.turn + hz / self.rate).fract();
        if !self.is_held {
            self.size *= 0.999;
        }
        [(self.turn - 0.5) * self.size * (1.0 + touch.press) + touch.slide * self.size * 0.1; 2]
    }
    fn done(&self) -> bool {
        self.size < 1e-6
    }
}
#[derive(Default)]
pub(in crate::tests) struct Bows(Voices<Bow, 16>);
impl Effect for Bows {
    type Params = Params;
    fn prepare(&mut self, _: &Params, s: &Setup) {
        self.0.prepare(s);
    }
    fn reset(&mut self) {
        self.0.reset();
    }
    fn note(&mut self, _: &Params, _: &Context, note: &Note) {
        self.0.play(note);
    }
    fn touch(&mut self, _: &Params, _: &Context, touch: &Touch) {
        self.0.touch(touch);
    }
    fn process(&mut self, _: &Params, b: &mut Block) {
        for i in 0..b.frames() {
            b.put(i, self.0.next());
        }
    }
    fn tail(&self, _: &Params) -> f64 {
        f64::INFINITY
    }
}

// ---- One piece, and the ways it can be written down ----

#[derive(Clone, Copy)]
enum Step {
    On(u8, u8), // the channel (from 0), the key
    Off(u8, u8),
    To(u8, Axis, f32),
}
use Axis::{Bend, Press, Slide};
use Step::{Off, On, To};

/// Every channel is one finger. Only values that every format can express exactly
const PIECE: &[(usize, Step)] = &[
    (5, On(1, 60)), (5, On(2, 64)), (700, To(1, Bend, 15.0)), (900, To(2, Press, 1.0)), (1200, To(1, Slide, 1.0)), (1500, Off(1, 60)), (1600, To(1, Bend, -15.0)),
    (2000, To(2, Slide, -1.0)), (2100, To(2, Bend, 15.0)), (2150, To(2, Bend, 0.0)), (2500, Off(2, 64)), (2505, On(1, 67)), (3000, To(1, Slide, 0.0)), (4000, Off(1, 67)),
];
const LENGTH: usize = 9000;

/// With the note named by its number, as in CLAP and VST3. A new note begins where its finger already is
pub(in crate::tests) fn named() -> Vec<(usize, Message)> {
    let (mut now, mut ids, mut out) = ([[0.0; 3]; 16], [0; 16], Vec::new());
    for (i, (time, step)) in PIECE.iter().enumerate() {
        let to = |channel: usize, axis, to| Message::Move { channel: None, key: None, id: Some(channel as i32), axis, to };
        match *step {
            On(channel, key) => {
                ids[channel as usize] = 100 + i;
                out.push((*time, Message::On { channel, key, force: 1.0, id: 100 + i as i32 }));
                let values = [Bend, Press, Slide].into_iter().zip(now[channel as usize]).filter(|x| x.1 != 0.0);
                out.extend(values.map(|(axis, x)| (*time, to(ids[channel as usize], axis, x))));
            }
            Off(channel, key) => out.push((*time, Message::Off { channel: Some(channel), key: Some(key), force: 0.0 })),
            To(channel, axis, x) => {
                now[channel as usize][axis as usize] = x;
                out.push((*time, to(ids[channel as usize], axis, x)));
            }
        }
    }
    out
}
/// The bytes of an MPE instrument. It says first how many fingers there are, and how far they bend
pub(in crate::tests) fn bytes() -> Vec<(usize, [u8; 3])> {
    let mut out = vec![(0, [0xb0, 101, 0]), (0, [0xb0, 100, 6]), (0, [0xb0, 6, 15]), (1, [0xb1, 101, 0]), (1, [0xb1, 100, 0]), (1, [0xb1, 6, 15])];
    out.extend(PIECE.iter().map(|(time, step)| {
        let data = match *step {
            On(channel, key) => [0x90 | channel, key, 127],
            Off(channel, key) => [0x80 | channel, key, 0],
            To(channel, Bend, x) => [[0xe0 | channel, 0, 0], [0xe0 | channel, 0, 64], [0xe0 | channel, 127, 127]][(x / 15.0) as usize + usize::from(x >= 0.0)],
            To(channel, Press, x) => [0xd0 | channel, (x * 127.0) as u8, 0],
            To(channel, Slide, x) => [0xb0 | channel, 74, [0, 64, 127][(x + 1.0) as usize]],
        };
        (*time, data)
    }));
    out
}
fn parsed() -> Vec<(usize, Message)> {
    bytes().into_iter().map(|(time, data)| (time, Message::from_midi(data).unwrap())).collect()
}
/// The sound played without going through a format
pub(in crate::tests) fn plain() -> Vec<f32> {
    Deck::with::<Bows>(&BOWED).play(LENGTH, &named(), LENGTH)
}

#[test]
fn finger_the_same_piece_both_ways() {
    let whole = plain();
    assert!(whole.iter().any(|x| x.abs() > 0.1));
    assert_eq!(first_difference(&Deck::with::<Bows>(&BOWED).play(LENGTH, &parsed(), LENGTH), &whole), None);
    // Without the movements it is a different sound
    let still: Vec<_> = named().into_iter().filter(|x| !matches!(x.1, Message::Move { .. })).collect();
    assert_eq!(first_difference(&Deck::with::<Bows>(&BOWED).play(LENGTH, &still, LENGTH), &whole), Some(704), "from the first grid cell after sample 700");
}

/// Not a single bit differs when the block length does
#[test]
fn finger_the_block_length_changes_nothing() {
    let whole = plain();
    for length in [1, 7, 32, 480, 511] {
        for notes in [named(), parsed()] {
            assert_eq!(first_difference(&Deck::with::<Bows>(&BOWED).play(LENGTH, &notes, length), &whole), None, "{length}");
        }
    }
}

/// A key that is bent by 12 semitones when it begins sounds exactly like the key 12 higher
#[test]
fn finger_is_there_when_the_note_begins() {
    let on = |channel, key| Message::On { channel, key, force: 1.0, id: -1 };
    let play = |notes: &[Message]| Deck::with::<Bows>(&BOWED).play(2000, &notes.iter().map(|m| (40, *m)).collect::<Vec<_>>(), 2000);
    let zone = [Message::Set { channel: 0, control: 101, to: 0 }, Message::Set { channel: 0, control: 100, to: 6 }, Message::Set { channel: 0, control: 6, to: 4 }];
    let bend = |channel| Message::Bend { channel, to: 0.25 };
    let named = Message::Move { channel: Some(1), key: Some(60), id: None, axis: Bend, to: 12.0 };
    // The key is in the wave too, so compare it with one that was moved
    let high = play(&[on(1, 60), named]);
    assert!(high[40] != 0.0);
    assert_eq!(first_difference(&play(&[zone[0], zone[1], zone[2], bend(1), on(1, 60)]), &high), None, "before the note");
    assert_eq!(first_difference(&play(&[zone[0], zone[1], zone[2], on(1, 60), bend(1)]), &high), None, "after it, on the same sample");
    let count = |y: &[f32]| y.windows(2).filter(|x| x[1] < x[0]).count();
    let (low, octave) = (count(&play(&[on(1, 60)])), count(&high));
    assert!(octave == 2 * low || octave == 2 * low + 1, "{low} {octave}");
}

/// A product that did not ask for it is not told, and there the pitch bend of every channel is for the whole product, as before
#[test]
fn finger_only_in_products_that_ask() {
    static PLAIN: PluginInfo = PluginInfo { mpe: false, ..BOWED };
    #[derive(Default)]
    struct Told(Vec<[f32; 4]>);
    impl Effect for Told {
        type Params = Params;
        fn prepare(&mut self, _: &Params, _: &Setup) {
            self.0 = Vec::with_capacity(4096);
        }
        fn note(&mut self, _: &Params, cx: &Context, note: &Note) {
            self.0.push([note.bend, note.press, note.slide, cx.bend()]);
        }
        fn touch(&mut self, _: &Params, _: &Context, _: &Touch) {
            self.0.push([9.0; 4]);
        }
        fn process(&mut self, _: &Params, b: &mut Block) {
            for i in 0..b.frames() {
                let x = if b.offset() + i == 0 && !self.0.is_empty() { self.0.remove(0) } else { [0.0; 4] };
                b.put(i, [x.iter().sum::<f32>() + b.bend(i) * 100.0; 2]);
            }
        }
        fn tail(&self, _: &Params) -> f64 {
            f64::INFINITY
        }
    }
    let mut song = parsed();
    song.retain(|x| x.0 < 900);
    let y = Deck::with::<Told>(&PLAIN).play(2000, &song, 2000);
    assert!(y[..700].iter().all(|x| *x == 0.0) && y[1999] == 200.0, "{}", y[1999]);
    let y = Deck::with::<Told>(&BOWED).play(2000, &song, 2000);
    assert!(y[704..960].contains(&36.0) && y[1999] == 0.0, "{}", y[1999]);
}

// ---- The tables ----

pub(in crate::tests) const AXES: [Axis; 3] = [Bend, Press, Slide];
pub(in crate::tests) const ROLES: [Role; 3] = [Role::Shared, Role::Finger, Role::Hand];
pub(in crate::tests) const TURNS: [Turn; 5] = [Turn::Press, Turn::Move, Turn::Lift, Turn::Leave, Turn::Forget];
pub(in crate::tests) const LIVES: [Life; 3] = [Life::Unknown, Life::Held, Life::Ringing];

/// Does every cell keep the promises? Finds mistakes made in writing the tables themselves
#[test]
fn finger_promises_of_the_tables() {
    for axis in AXES {
        for role in ROLES {
            assert_eq!(reach(axis, role, true), Reach::Named, "a name counts more than the channel");
            let to = reach(axis, role, false);
            assert_ne!(to, Reach::Named);
            assert_eq!(to == Reach::All, axis == Bend && role != Role::Finger, "only a pitch bend can be for the whole product");
            assert_eq!(to == Reach::Hand, axis != Bend && role == Role::Hand);
        }
    }
    for life in LIVES {
        for turn in TURNS {
            let (to, act) = next(life, turn);
            assert_eq!(act == Act::Begin, turn == Turn::Press);
            assert_eq!(act == Act::Glide, turn == Turn::Move && life != Life::Unknown);
            assert_eq!(to == Life::Held, turn == Turn::Press || life == Life::Held && matches!(turn, Turn::Move | Turn::Leave), "a held note is never let go of");
            assert!(turn != Turn::Forget || to == Life::Unknown);
            assert!(life != Life::Unknown || turn == Turn::Press || to == Life::Unknown, "only a press makes a note known");
            assert_eq!(life != Life::Unknown && to == Life::Unknown, life != Life::Unknown && turn == Turn::Forget || life == Life::Ringing && turn == Turn::Leave);
        }
    }
}

#[test]
fn finger_channels_of_each_hand() {
    let roles = |hands: Hands| (0..16).map(|c| match hands.role(c) { Role::Shared => '.', Role::Finger => 'f', Role::Hand => 'H' }).collect::<String>();
    let none = Hands::default();
    assert_eq!(roles(none), "................");
    assert_eq!(roles(none.set(0, 15)), "Hfffffffffffffff");
    assert_eq!(roles(none.set(15, 15)), "fffffffffffffffH");
    assert_eq!(roles(none.set(0, 4)), "Hffff...........");
    assert_eq!(roles(none.set(0, 7).set(15, 7)), "HffffffffffffffH");
    assert_eq!(roles(none.set(0, 10).set(15, 6)), "HffffffffffffffH");
    assert_eq!(none.set(0, 10).set(15, 6), Hands { low: 8, high: 6 }, "the one said last gets what it asks for");
    assert_eq!(none.set(15, 5).set(0, 14), Hands { low: 14, high: 0 });
    assert_eq!(none.set(0, 5).set(0, 0), none);
    assert_eq!(none.set(0, 127), Hands { low: 15, high: 0 });
    assert_eq!(none.set(3, 5), none, "only channels 1 and 16 can say it");
}

/// Thousands of messages in a random order. After each one, every note is where the simplest way of counting says
#[test]
fn finger_every_note_ends_up_where_it_should() {
    #[derive(Default)]
    struct Model {
        notes: BTreeMap<(u8, u8), (i32, [f32; 3], bool)>, // channel and key: the number, what was said to it, whether it is held
        channels: [[f32; 3]; 16],
        hands: Hands,
    }
    impl Model {
        fn goal(&self, channel: u8, own: [f32; 3]) -> [f32; 3] {
            let master = if channel <= self.hands.low { 0 } else { 15 };
            let more = if self.hands.role(channel) == Role::Finger { self.channels[master] } else { [0.0; 3] };
            let sum: [f32; 3] = std::array::from_fn(|i| own[i] + self.channels[usize::from(channel)][i] + more[i]);
            [sum[0].clamp(-120.0, 120.0), sum[1].clamp(0.0, 1.0), sum[2].clamp(-1.0, 1.0)]
        }
    }
    for seed in 0..40 {
        let (mut dice, mut touches, mut model) = (Dice(seed + 1), Touches::new(), Model::default());
        let mut told: BTreeMap<(u8, u8), [f32; 3]> = BTreeMap::new();
        for step in 0..600 {
            let (channel, key) = ([0, 1, 2, 9, 14, 15][dice.below(6)], 60 + dice.below(4) as u8);
            let (axis, x) = (AXES[dice.below(3)], dice.below(9) as f32 / 4.0 - 1.0);
            let mut is_for_all = None;
            match dice.below(12) {
                0..=3 => {
                    let is_new = !model.notes.contains_key(&(channel, key));
                    let on = is_new || dice.below(2) == 0;
                    let mut note = Note { program: Default::default(), key, on, force: 1.0, channel, bend: 0.0, press: 0.0, slide: 0.0 };
                    touches.tell(&note, step);
                    if on {
                        if model.hands.role(channel) == Role::Finger {
                            model.notes.retain(|at, x| at.0 != channel || x.2);
                        }
                        model.notes.insert((channel, key), (step, [0.0; 3], true));
                    } else if let Some(x) = model.notes.get_mut(&(channel, key)) {
                        x.2 = false;
                    }
                    touches.fill(&mut note);
                    if on {
                        told.insert((channel, key), [note.bend, note.press, note.slide]);
                    }
                }
                4 | 5 => {
                    // by its number, by its key, or all of them
                    let (id, all) = (model.notes.get(&(channel, key)).map(|x| x.0), dice.below(8) == 0);
                    let (channel_, key_, id_) = if all { (None, None, None) } else if dice.below(2) == 0 && id.is_some() { (None, None, id) } else { (Some(channel), Some(key), None) };
                    touches.take(Message::Move { channel: channel_, key: key_, id: id_, axis, to: x }, 48000.0);
                    for (_, (_, own, _)) in model.notes.iter_mut().filter(|(at, _)| all || **at == (channel, key)) {
                        own[axis as usize] = [x.clamp(-120.0, 120.0), x.clamp(0.0, 1.0), x][axis as usize];
                    }
                }
                6 | 7 if axis == Bend => {
                    is_for_all = Some(touches.take(Message::Bend { channel, to: x.min(1.0) }, 48000.0));
                    assert_eq!(is_for_all, Some(model.hands.role(channel) != Role::Finger));
                    if is_for_all == Some(false) {
                        model.channels[usize::from(channel)][0] = x.min(1.0) * 48.0;
                    }
                }
                6..=9 if axis != Bend => {
                    touches.take(Message::Lean { channel, axis, to: x }, 48000.0);
                    model.channels[usize::from(channel)][axis as usize] = if axis == Press { x.clamp(0.0, 1.0) } else { x.clamp(-1.0, 1.0) };
                }
                10 => {
                    touches.take(Message::Calm { channel }, 48000.0);
                    model.channels[usize::from(channel)] = [0.0; 3];
                    model.notes.iter_mut().filter(|(at, _)| at.0 == channel).for_each(|(_, x)| x.1 = [0.0; 3]);
                }
                11 if dice.below(6) == 0 => {
                    let (channel, count) = ([0, 15][dice.below(2)], dice.below(16) as u8);
                    for (control, to) in [(101, 0), (100, 6), (6, count)] {
                        touches.take(Message::Set { channel, control, to }, 48000.0);
                    }
                    model.hands = model.hands.set(channel, count);
                    model.channels = [[0.0; 3]; 16];
                    model.notes.values_mut().for_each(|x| x.1 = [0.0; 3]);
                }
                _ => {}
            }
            let _ = is_for_all;
            for _ in 0..8 {
                touches.step(|t| {
                    let last = told.insert((t.channel, t.key), [t.bend, t.press, t.slide]);
                    assert!(last.is_some(), "a note that never began");
                });
            }
            assert!(!touches.is_moving());
            for ((channel, key), (_, own, _)) in &model.notes {
                assert_eq!(told[&(*channel, *key)], model.goal(*channel, *own), "seed {seed}, step {step}, channel {channel}, key {key}, {:?}", model.hands);
            }
        }
    }
}

/// It moves without steps, for 5 ms, and arrives exactly
#[test]
fn finger_moves_smoothly() {
    let mut touches = Touches::new();
    let mut note = Note { program: Default::default(), key: 60, on: true, force: 1.0, channel: 3, bend: 0.0, press: 0.0, slide: 0.0 };
    touches.tell(&note, -1);
    touches.fill(&mut note);
    touches.take(Message::Lean { channel: 3, axis: Press, to: 1.0 }, 48000.0);
    let mut seen = Vec::new();
    for _ in 0..20 {
        touches.step(|t| seen.push(t.press));
    }
    assert_eq!(seen.len(), 8, "240 samples are 7.5 cells, and after that nothing is told: {seen:?}");
    assert!(seen.windows(2).all(|x| x[0] < x[1] && x[1] - x[0] < 0.14) && seen[7] == 1.0, "{seen:?}");
    // What cannot be a number is rest
    touches.take(Message::Move { channel: None, key: None, id: None, axis: Press, to: f32::NAN }, 48000.0);
    touches.take(Message::Lean { channel: 3, axis: Press, to: f32::NAN }, 48000.0);
    let mut last = 9.0;
    (0..20).for_each(|_| touches.step(|t| last = t.press));
    assert_eq!(last, 0.0);
}

/// With more notes than there are places, the one that was released first gives way, and then the oldest
#[test]
fn finger_too_many_notes() {
    let mut touches = Touches::new();
    let mut tell = |key, on| {
        let mut note = Note { program: Default::default(), key, on, force: 1.0, channel: 0, bend: 0.0, press: 0.0, slide: 0.0 };
        touches.tell(&note, key.into());
        touches.fill(&mut note);
    };
    (0..32).for_each(|key| tell(key, true));
    [20, 7].into_iter().for_each(|key| tell(key, false));
    [40, 41, 42].into_iter().for_each(|key| tell(key, true)); // in place of 7 and 20, which were released, and then of 0
    touches.take(Message::Move { channel: None, key: None, id: None, axis: Press, to: 1.0 }, 48000.0);
    let mut seen = Vec::new();
    touches.step(|t| seen.push(t.key));
    seen.sort_unstable();
    assert_eq!(seen, (1..32).filter(|key| ![7, 20].contains(key)).chain([40, 41, 42]).collect::<Vec<u8>>());
}

/// A note that still rings is not pulled along by the next one of the same finger. On an ordinary keyboard, where all keys share the channel, it is
#[test]
fn finger_leaves_a_ringing_note_alone() {
    for (count, moved) in [(15, false), (0, true)] {
        let mut touches = Touches::new();
        for (control, to) in [(101, 0), (100, 6), (6, count)] {
            touches.take(Message::Set { channel: 0, control, to }, 48000.0);
        }
        for (key, on) in [(60, true), (60, false), (64, true)] {
            let mut note = Note { program: Default::default(), key, on, force: 1.0, channel: 1, bend: 0.0, press: 0.0, slide: 0.0 };
            touches.tell(&note, -1);
            touches.fill(&mut note);
        }
        touches.take(Message::Lean { channel: 1, axis: Press, to: 1.0 }, 48000.0);
        let mut seen = Vec::new();
        touches.step(|t| seen.push(t.key));
        seen.sort_unstable();
        assert_eq!(seen, if moved { vec![60, 64] } else { vec![64] });
    }
}

/// When playback stops, the notes and the fingers are forgotten, but not which channel is what: the instrument says that only once
#[test]
fn finger_after_a_stop() {
    let mut deck = Deck::with::<Bows>(&BOWED);
    let start = parsed();
    let song = |notes: &[(usize, Message)]| notes.iter().filter(|x| x.0 >= 5).copied().collect::<Vec<_>>();
    deck.play(LENGTH, &start, 480);
    deck.engine.reset();
    deck.at = 0;
    assert_eq!(first_difference(&deck.play(LENGTH, &song(&start), 480), &Deck::with::<Bows>(&BOWED).play(LENGTH, &parsed(), 480)), None);
}

// ---- Through CLAP ----

fn bowed() -> Rig {
    Rig::new(product_of::<Bows>(&BOWED), &[], 48000.0, 2)
}

#[test]
fn finger_arrives_through_clap() {
    let whole = plain();
    let expression = |time, id, axis, to: f32| {
        let (what, value) = match axis {
            Bend => (abi::TUNING, to.into()),
            Press => (abi::PRESSURE, to.into()),
            Slide => (abi::BRIGHTNESS, f64::from(to) * 0.5 + 0.5),
        };
        Slot::of(abi::Expression { header: Slot::head::<abi::Expression>(time, abi::NOTE_EXPRESSION), what, note: id, port: 0, channel: -1, key: -1, value })
    };
    let numbered = |time, message| match message {
        Message::On { channel, key, force, id } => {
            Slot::of(abi::NoteEvent { header: Slot::head::<abi::NoteEvent>(time, abi::NOTE_ON), note: id, port: 0, channel: channel.into(), key: key.into(), velocity: force.into() })
        }
        Message::Off { channel, key, .. } => Slot::note(time, abi::NOTE_OFF, key.unwrap().into(), channel.unwrap().into(), 0.0),
        Message::Move { id, axis, to, .. } => expression(time, id.unwrap(), axis, to),
        _ => unreachable!(),
    };
    let song = named();
    let makers: Vec<_> = song.iter().map(|(time, message)| (*time, move |at| numbered(at, *message))).collect();
    let events: Vec<(usize, &dyn Fn(usize) -> Slot)> = makers.iter().map(|(time, make)| (*time, make as _)).collect();
    let song = bytes();
    let makers: Vec<_> = song.iter().map(|(time, data)| (*time, move |at| Slot::midi(at, *data))).collect();
    let raw: Vec<(usize, &dyn Fn(usize) -> Slot)> = makers.iter().map(|(time, make)| (*time, make as _)).collect();
    for length in [64, 511, 4096] {
        assert_eq!(first_difference(&play_clap(&mut bowed(), LENGTH, &events, length), &whole), None, "{length}");
        assert_eq!(first_difference(&play_clap(&mut bowed(), LENGTH, &raw, length), &whole), None, "MIDI, {length}");
    }
    // What does not exist does nothing
    let still = play_clap(&mut bowed(), 2000, &[(5, &|at| Slot::note(at, abi::NOTE_ON, 60, 0, 1.0))], 2000);
    for (what, channel, key) in [(0, -1, -1), (1, -1, -1), (99, -1, -1), (abi::TUNING, 16, -1), (abi::TUNING, -1, 128), (abi::TUNING, 3, -1), (abi::TUNING, -1, 61)] {
        let odd = |at| Slot::of(abi::Expression { header: Slot::head::<abi::Expression>(at, abi::NOTE_EXPRESSION), what, note: -1, port: 0, channel, key, value: 0.7 });
        let y = play_clap(&mut bowed(), 2000, &[(5, &|at| Slot::note(at, abi::NOTE_ON, 60, 0, 1.0)), (900, &odd)], 2000);
        assert_eq!(first_difference(&y, &still), None, "{what} {channel} {key}");
    }
}
