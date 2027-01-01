//! The pedals in a product that asks for them (docs/spec.md 5.6): what it is told and when, and that it always knows which ones are down

use super::*;
use crate::effect::{Cut, Pedal, PedalKind};
use std::cell::RefCell;
use PedalKind::{Soft, Sostenuto, Sustain};

/// An instrument that takes care of the pedals itself
pub(in crate::tests) static PIANO: PluginInfo = PluginInfo { pedals: true, ..SYNTH };
static PIANO_AND_INPUT: PluginInfo = PluginInfo { pedals: true, ..BOTH };

#[derive(Clone, Copy, Debug, PartialEq)]
pub(in crate::tests) enum Told {
    On(u8, u8), // the channel, the key
    Off(u8, u8),
    Foot(u8, PedalKind, u8),
    Cut(Option<u8>, Option<u8>),
}
#[derive(Default)]
struct Log {
    at: usize,
    told: Vec<(usize, Told)>,
    held: i32,
    depths: [u8; 3], // on the first channel
    spoil: bool,     // the next value it gives is broken
}
thread_local! { static LOG: RefCell<Log> = RefCell::default() }

/// Writes down what it is told, at which sample. `FOREVER` never rests
#[derive(Default)]
pub(in crate::tests) struct Scribe<const FOREVER: bool>;
impl<const FOREVER: bool> Scribe<FOREVER> {
    fn told(told: Told) {
        LOG.with_borrow_mut(|log| log.told.push((log.at, told)));
    }
}
impl<const FOREVER: bool> Effect for Scribe<FOREVER> {
    type Params = Params;
    fn reset(&mut self) {
        LOG.with_borrow_mut(|log| (log.held, log.depths) = (0, [0; 3]));
    }
    fn note(&mut self, _: &Params, _: &Context, note: &Note) {
        Self::told(if note.on { Told::On(note.channel, note.key) } else { Told::Off(note.channel, note.key) });
        LOG.with_borrow_mut(|log| log.held += if note.on { 1 } else { -1 });
    }
    fn pedal(&mut self, _: &Params, _: &Context, pedal: &Pedal) {
        let depth = (pedal.depth * 127.0).round() as u8;
        assert_eq!(pedal.depth >= 0.5, depth >= 64);
        Self::told(Told::Foot(pedal.channel, pedal.kind, depth));
        if pedal.channel == 0 {
            LOG.with_borrow_mut(|log| log.depths[pedal.kind as usize] = depth);
        }
    }
    fn cut(&mut self, _: &Params, _: &Context, cut: &Cut) {
        Self::told(Told::Cut(cut.channel, cut.key));
    }
    fn process(&mut self, _: &Params, b: &mut Block) {
        let y = if LOG.with_borrow_mut(|log| std::mem::take(&mut log.spoil)) { f32::NAN } else { 0.0 };
        (0..b.frames()).for_each(|i| b.put(i, [y; 2]));
        LOG.with_borrow_mut(|log| log.at += b.frames());
    }
    fn tail(&self, _: &Params) -> f64 {
        if FOREVER { f64::INFINITY } else { 0.001 }
    }
}
/// Forgets what was written down
pub(in crate::tests) fn wipe() {
    LOG.with_borrow_mut(|log| {
        log.told.clear();
        log.told.reserve(1 << 12);
        log.at = 0;
    });
}
pub(in crate::tests) fn told() -> Vec<(usize, Told)> {
    LOG.with_borrow_mut(|log| std::mem::take(&mut log.told))
}
fn heard(info: &'static PluginInfo, messages: &[(usize, Message)], length: usize) -> Vec<(usize, Told)> {
    let mut deck = Deck::with::<Scribe<true>>(info);
    wipe();
    deck.play(1024, messages, length);
    told()
}
const fn foot(channel: u8, kind: PedalKind, to: u8) -> Message {
    Message::Pedal { channel, kind, to }
}
const fn on_at(channel: u8, key: u8) -> Message {
    Message::On { channel, key, force: 1.0, id: -1 }
}
const fn off_at(channel: u8, key: u8) -> Message {
    Message::Off { channel: Some(channel), key: Some(key), force: 0.0 }
}

/// The finger and the foot, each at its own sample. Without `audio.pedals` nothing is different from before
#[test]
fn feet_finger_and_pedal_arrive_apart() {
    let song = [(0, on(60)), (37, foot(0, Sustain, 64)), (83, foot(0, Sustain, 127)), (105, off(60)), (207, foot(0, Sustain, 0))];
    for length in [1, 7, 32, 100, 1024] {
        let depth = |at, to| (at, Told::Foot(0, Sustain, to));
        assert_eq!(heard(&PIANO, &song, length), [(0, Told::On(0, 60)), depth(37, 64), depth(83, 127), (105, Told::Off(0, 60)), depth(207, 0)], "{length}");
        assert_eq!(heard(&SYNTH, &song, length), [(0, Told::On(0, 60)), (207, Told::Off(0, 60))], "{length}");
    }
}

/// One song with all that a foot can do, as bytes. Every format has to tell the same
pub(in crate::tests) const BYTES: &[(usize, [u8; 3])] = &[
    (3, [0xb0, 64, 96]), (3, [0x90, 60, 127]), (40, [0x91, 60, 127]), (50, [0xb0, 66, 127]), (70, [0x90, 64, 127]), (90, [0xb1, 67, 80]), (101, [0x80, 60, 0]), (130, [0xb0, 64, 63]),
    (140, [0xb0, 64, 64]), (150, [0xb0, 64, 127]), (151, [0xb0, 64, 0]), (160, [0xb0, 66, 0]), (200, [0xb0, 120, 0]), (230, [0xb1, 121, 0]), (260, [0xb1, 123, 0]), (300, [0xb2, 120, 0]),
];
pub(in crate::tests) const WHOLE: &[(usize, Told)] = &[
    (3, Told::Foot(0, Sustain, 96)), (3, Told::On(0, 60)), (40, Told::On(1, 60)), (50, Told::Foot(0, Sostenuto, 127)), (70, Told::On(0, 64)), (90, Told::Foot(1, Soft, 80)), (101, Told::Off(0, 60)),
    (130, Told::Foot(0, Sustain, 63)), (140, Told::Foot(0, Sustain, 64)), (150, Told::Foot(0, Sustain, 127)), (151, Told::Foot(0, Sustain, 0)), (160, Told::Foot(0, Sostenuto, 0)),
    // The sound of one channel is cut: the key that is down is released, and then it is told, also where no key is down. The other channel goes on
    (200, Told::Off(0, 64)), (200, Told::Cut(Some(0), None)),
    // Resetting the controllers and releasing all keys are something else
    (230, Told::Foot(1, Soft, 0)), (260, Told::Off(1, 60)), (300, Told::Cut(Some(2), None)),
];

#[test]
fn feet_every_message_keeps_its_meaning() {
    let song: Vec<_> = BYTES.iter().map(|(time, data)| (*time, Message::from_midi(*data).unwrap())).collect();
    for length in [1, 32, 100, 1024] {
        assert_eq!(heard(&PIANO, &song, length), WHOLE, "{length}");
    }
    for (_, data) in BYTES.iter().filter(|(_, data)| matches!(data[1], 64 | 66 | 67) && data[0] >> 4 == 11) {
        assert_eq!(Message::from_midi(*data).unwrap().to_midi(), Some(*data));
    }
    // One key alone, or everything. What is the same as before is not told again
    let song = [
        (1, on_at(3, 50)), (2, on_at(4, 50)), (3, Message::Cut { channel: Some(4), key: Some(50) }), (4, Message::Cut { channel: None, key: None }), (5, foot(9, Soft, 1)), (6, foot(9, Soft, 1)),
        (7, Message::Calm { channel: 8 }), (8, off_at(3, 50)),
    ];
    let whole = [
        (1, Told::On(3, 50)), (2, Told::On(4, 50)), (3, Told::Off(4, 50)), (3, Told::Cut(Some(4), Some(50))), (4, Told::Off(3, 50)), (4, Told::Cut(None, None)), (5, Told::Foot(9, Soft, 1)),
    ];
    assert_eq!(heard(&PIANO, &song, 1024), whole);
    let cut = Cut { channel: Some(4), key: None };
    assert!(cut.hits(4, 0) && !cut.hits(3, 0) && Cut { key: Some(5), ..cut }.hits(4, 5) && !Cut { key: Some(5), ..cut }.hits(4, 6));
}

#[test]
fn feet_arrive_through_clap() {
    let makers: Vec<_> = BYTES.iter().map(|(time, data)| (*time, move |at| Slot::midi(at, *data))).collect();
    let events: Vec<(usize, &dyn Fn(usize) -> Slot)> = makers.iter().map(|(time, make)| (*time, make as _)).collect();
    for length in [64, 511] {
        let mut rig = Rig::new(product_of::<Scribe<true>>(&PIANO), &[], 48000.0, 2);
        wipe();
        play_clap(&mut rig, 1024, &events, length);
        assert_eq!(told(), WHOLE, "{length}");
    }
}

/// While a pedal holds notes, the product may sound without a key, so it does not rest. The soft pedal alone lets it rest, and is told again after that
#[test]
fn feet_no_rest_while_notes_are_held() {
    for (kind, rests) in [(Sustain, false), (Sostenuto, false), (Soft, true)] {
        let mut deck = Deck::with::<Scribe<false>>(&PIANO);
        wipe();
        deck.play(8192, &[(5, foot(0, kind, 1)), (9, on(60)), (20, off(60))], 512);
        assert_eq!(deck.engine.is_resting(), rests, "{kind:?}");
        told();
        deck.play(64, &[(40, on(62))], 64);
        let last: Vec<_> = told().into_iter().map(|x| x.1).collect();
        let again = [Told::Foot(0, kind, 1), Told::On(0, 62)];
        assert_eq!(last, again[usize::from(!rests)..], "{kind:?}");
        deck.play(8192, &[(5, off(62)), (6, foot(0, kind, 0))], 512);
        assert!(deck.engine.is_resting(), "{kind:?}");
    }
}

/// Runs every order of four events (20,736 of them) through the real code. Whenever it computes, the product knows how deep the pedals are and which key is down
#[test]
fn feet_product_always_knows_which_pedals_are_down() {
    #[derive(Clone, Copy, Debug, PartialEq)]
    enum Event {
        On,
        Off,
        Foot(PedalKind, u8),
        Calm,
        Cut,
        Stop,
        Bypass,
        Return,
        Spoil,
    }
    const EVENTS: [Event; 12] = [
        Event::On, Event::Off, Event::Foot(Sustain, 90), Event::Foot(Sustain, 127), Event::Foot(Sustain, 0), Event::Foot(Soft, 50), Event::Calm, Event::Cut, Event::Stop, Event::Bypass, Event::Return, Event::Spoil,
    ];
    const LONG: u32 = 4;
    fn every(info: &'static PluginInfo, x: f32) {
        let bypass = SYNTH.params.iter().position(|p| p.id == "volund.bypass").unwrap();
        let mut deck = Deck::with::<Scribe<false>>(info);
        let count = EVENTS.len();
        for order in 0..count.pow(LONG) {
            deck.engine.set(bypass, 0.0);
            deck.go(64, x);
            deck.engine.reset();
            let (mut held, mut depths, mut off) = (false, [0; 3], false);
            let events: Vec<_> = (0..LONG).map(|i| EVENTS[order / count.pow(i) % count]).collect();
            for (i, event) in events.iter().enumerate() {
                wipe();
                let mut wanted = Vec::new(); // without the pedals, which are told again when it wakes up
                match *event {
                    Event::On => {
                        deck.engine.note(on(60));
                        if !off {
                            wanted.extend(held.then_some(Told::Off(0, 60)));
                            wanted.push(Told::On(0, 60));
                            held = true;
                        }
                    }
                    Event::Off | Event::Cut => {
                        deck.engine.note(if *event == Event::Off { off_at(0, 60) } else { Message::Cut { channel: Some(0), key: None } });
                        wanted.extend(held.then_some(Told::Off(0, 60)));
                        wanted.extend((*event == Event::Cut && !off).then_some(Told::Cut(Some(0), None)));
                        held = false;
                    }
                    Event::Foot(kind, to) => {
                        deck.engine.note(foot(0, kind, to));
                        depths[kind as usize] = to;
                    }
                    Event::Calm => {
                        deck.engine.note(Message::Calm { channel: 0 });
                        depths = [0; 3];
                    }
                    Event::Stop => {
                        deck.engine.reset();
                        (held, depths) = (false, [0; 3]);
                    }
                    Event::Bypass => {
                        deck.engine.set(bypass, 1.0);
                        (held, off) = (false, true);
                    }
                    Event::Return => {
                        deck.engine.set(bypass, 0.0);
                        off = false;
                    }
                    Event::Spoil => LOG.with_borrow_mut(|log| log.spoil = true),
                }
                deck.go(if *event == Event::Bypass { 1024 } else { 32 }, x);
                if *event == Event::Spoil {
                    // The reset after it also forgets the key, and the key is not pressed again. Only the pedals are told again
                    LOG.with_borrow_mut(|log| (log.held, log.spoil) = (i32::from(held), false));
                }
                let what = || format!("{events:?}, number {}", i + 1);
                let told: Vec<_> = told().into_iter().map(|x| x.1).filter(|x| !matches!(x, Told::Foot(..))).collect();
                assert_eq!(told, wanted, "{}", what());
                if !off && !deck.engine.is_resting() {
                    LOG.with_borrow(|log| assert_eq!((log.held, log.depths), (i32::from(held), depths), "{}", what()));
                }
            }
        }
    }
    std::thread::scope(|s| {
        s.spawn(|| every(&PIANO, 0.0));
        s.spawn(|| every(&PIANO_AND_INPUT, 0.1));
    });
}
