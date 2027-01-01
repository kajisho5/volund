//! How a note reaches the product (docs/spec.md 5.6): the time, the release, the pedal, resting, the block length

use super::*;
use crate::effect::Note;
use crate::runtime::core::make;
use crate::runtime::engine::{Engine, Io, Place};
use crate::runtime::keys::{Event, Key, Keys, Message, Now, Tell, next};
use crate::runtime::touch::Axis;

pub(super) mod fingers;
pub(super) mod sending;

/// The frame of an instrument has only Bypass and Output
const fn synth_params() -> [ParamInfo; 6] {
    let [bypass, _, output, _, _, gain, level, mode, size] = params();
    [bypass, output, gain, level, mode, size]
}
pub(super) static SYNTH: PluginInfo = PluginInfo { notes: true, instrument: true, params: &const { synth_params() }, ..info(false) };
/// An effect that receives both sound and notes
static BOTH: PluginInfo = PluginInfo { notes: true, params: &const { synth_params() }, ..info(false) };

/// Adds a wave of a different pitch for each key held. When released, it dies away in 10 ms
#[derive(Default)]
pub(super) struct Chimes {
    rate: f32,
    voices: Vec<(u8, bool, f32, f32)>, // key, held, position, size
}
impl Effect for Chimes {
    type Params = Params;
    fn prepare(&mut self, _: &Params, s: &Setup) {
        self.rate = s.rate as f32;
        self.voices = Vec::with_capacity(4096);
    }
    fn reset(&mut self) {
        self.voices.clear();
    }
    fn note(&mut self, _: &Params, _: &Context, note: &Note) {
        if note.on {
            self.voices.push((note.key, true, 0.0, 0.1 * note.force));
        } else {
            self.voices.iter_mut().filter(|v| v.0 == note.key).for_each(|v| v.1 = false);
        }
    }
    fn process(&mut self, _: &Params, b: &mut Block) {
        for i in 0..b.frames() {
            let mut sum = 0.0;
            for (key, held, turn, size) in &mut self.voices {
                let hz = 440.0 * 2.0_f32.powf((f32::from(*key) - 69.0 + b.bend(i)) / 12.0);
                *turn = (*turn + hz / self.rate).fract();
                sum += (*turn - 0.5) * *size * (1.0 + b.wheel(i));
                if !*held {
                    *size *= 0.99;
                }
            }
            self.voices.retain(|v| v.3 > 1e-6);
            b.put(i, [sum; 2]);
        }
    }
    fn tail(&self, _: &Params) -> f64 {
        0.02
    }
    fn memory(&self, _: &Params) -> f64 {
        0.05
    }
}

const fn on(key: u8) -> Message {
    Message::On { channel: 0, key, force: 1.0, id: -1 }
}
const fn off(key: u8) -> Message {
    Message::Off { channel: Some(0), key: Some(key), force: 0.5 }
}

/// Only values that every format can express exactly
pub(super) const SONG: &[(usize, Message)] = &[
    (5, on(60)), (5, on(64)), (700, Message::Bend { channel: 0, to: -0.5 }), (803, off(60)), (1500, Message::Wheel { channel: 0, to: 1.0 }), (1601, Message::Pedal { channel: 0, down: true }),
    (1700, off(64)), (1800, on(67)), (2400, off(67)), (3001, Message::Pedal { channel: 0, down: false }), (3100, Message::Bend { channel: 0, to: 0.0 }),
    (30011, on(72)), (30640, off(72)), (60000, on(48)), (60000, off(48)), (60000, on(50)),
];
/// The sound played without going through a format
pub(super) fn plain_song() -> Vec<f32> {
    Deck::new().play(64000, SONG, 64000)
}
/// The same at another rate
pub(super) fn plain_song_at(rate: f64) -> Vec<f32> {
    Deck::at::<Chimes>(&SYNTH, rate).play(64000, SONG, 64000)
}

struct Deck {
    engine: Engine,
    at: usize,
}
impl Deck {
    fn new() -> Self {
        Self::with::<Chimes>(&SYNTH)
    }
    fn with<E: Effect>(info: &'static PluginInfo) -> Self {
        Self::at::<E>(info, 48000.0)
    }
    fn at<E: Effect>(info: &'static PluginInfo, rate: f64) -> Self {
        let mut engine = Engine::new(info, make::<E>());
        engine.prepare(rate, 2, false, &SYNTH.params.iter().map(|p| p.default_host()).collect::<Vec<_>>()).unwrap();
        Deck { engine, at: 0 }
    }
    /// Moves on by `frames` without looking at the sound that comes out. `x` is the level of the sound that keeps going in
    fn go(&mut self, frames: usize, x: f32) {
        let (mut out, input) = ([[0.0_f32; 1024]; 2], [[x; 1024]; 2]);
        let to = out.each_mut().map(|x| x.as_mut_ptr());
        let from = input.each_ref().map(|x| x.as_ptr());
        // SAFETY: up to 1024 samples, and it does not move until this function ends
        let io = unsafe { Io::new(if x == 0.0 { &[] } else { &from }, &[], &to) };
        self.engine.begin_block(frames);
        self.run(&io, 0, frames);
    }
    /// Moves on by `frames`. `notes` has the time from the start and the message. Blocks are `length` long
    fn play(&mut self, frames: usize, notes: &[(usize, Message)], length: usize) -> Vec<f32> {
        let mut out = [vec![9.0; frames], vec![9.0; frames]];
        let to = out.each_mut().map(|x| x.as_mut_ptr());
        // SAFETY: both have the same length and do not move until this function ends
        let io = unsafe { Io::new(&[], &[], &to) };
        let _watching = NoMemory::new();
        let mut from = 0;
        while from < frames {
            let end = (from + length).min(frames);
            self.engine.place(&Place { transport: Transport { playing: true, tempo: 120.0, ..Transport::default() }, sample: Some((self.at + from) as i64), has_bar: false });
            self.engine.begin_block(end - from);
            let mut at = from;
            for (time, message) in notes.iter().filter(|(time, _)| (from..end).contains(time)) {
                at = self.run(&io, at, *time);
                self.engine.note(*message);
            }
            from = self.run(&io, at, end);
        }
        self.at += frames;
        out[0].clone()
    }
    fn run(&mut self, io: &Io, mut at: usize, to: usize) -> usize {
        while at < to {
            at = self.engine.run(io, at, to);
        }
        at
    }
}

fn told(messages: &[Message]) -> Vec<(u8, bool)> {
    let (mut keys, mut out) = (Keys::new(), Vec::new());
    messages.iter().for_each(|m| keys.take(*m, false, |note| out.push((note.key, note.on))));
    assert_eq!(keys.sounding() as usize, out.iter().filter(|n| n.1).count() - out.iter().filter(|n| !n.1).count());
    out
}

// ---- The table in the design ----

pub(super) const EVENTS: [Event; 8] = [Event::Press, Event::Lift, Event::PedalDown, Event::PedalUp, Event::Cut, Event::Stop, Event::Bypass, Event::Return];

/// All the situations there can be. A key is held by the pedal only while the pedal is down, and nothing sounds during Bypass
pub(super) fn situations() -> Vec<Now> {
    let all = [false, true].into_iter().flat_map(|bypass| [Key::Free, Key::Held, Key::Kept].into_iter().flat_map(move |key| [false, true].map(|pedal| Now { key, pedal, bypass })));
    all.filter(|now| (now.key != Key::Kept || now.pedal) && (!now.bypass || now.key == Key::Free)).collect()
}

/// Does every cell keep the promises? Finds mistakes made in writing the table itself
#[test]
fn note_promises_of_the_table() {
    let all = situations();
    assert_eq!(all.len(), 7);
    for now in all.iter().copied() {
        for event in EVENTS {
            let (to, tell) = next(now, event);
            let what = format!("{now:?} and {event:?} → {to:?} {tell:?}");
            assert!(all.contains(&to), "leads to an impossible situation: {what}");
            let (was, is) = (now.key != Key::Free, to.key != Key::Free);
            // It always agrees with the keys the product remembers. On Stop and Bypass the product forgets too
            let told = match tell {
                Tell::Nothing => was == is || (!is && matches!(event, Event::Stop | Event::Bypass)),
                Tell::On => !was && is,
                Tell::Off => was && !is,
                Tell::Again => was && is,
            };
            assert!(told, "differs from the keys the product thinks are held: {what}");
            assert!(!now.bypass || tell == Tell::Nothing, "tells something during Bypass: {what}");
            // With finger and pedal both up, it is always quiet. While either is left, nothing is cut without being asked
            let pedal = match event {
                Event::PedalDown => true,
                Event::PedalUp | Event::Stop => false,
                _ => now.pedal,
            };
            assert_eq!(to.pedal, pedal, "loses track of the pedal: {what}");
            let keeps = matches!(event, Event::PedalDown | Event::Return) || (event == Event::PedalUp && now.key == Key::Held) || (event == Event::Lift && now.pedal);
            assert!(!keeps || was == is, "is cut without being asked: {what}");
        }
    }
}

/// A product that only remembers how many keys it thinks are held, and the messages that arrived
#[derive(Default)]
struct Listener;
thread_local! {
    static HEARD: std::cell::RefCell<(i32, Vec<bool>)> = const { std::cell::RefCell::new((0, Vec::new())) };
}
impl Effect for Listener {
    type Params = Params;
    fn reset(&mut self) {
        HEARD.with_borrow_mut(|heard| heard.0 = 0);
    }
    fn note(&mut self, _: &Params, _: &Context, note: &Note) {
        HEARD.with_borrow_mut(|heard| {
            heard.0 += if note.on { 1 } else { -1 };
            heard.1.push(note.on);
        });
    }
    fn process(&mut self, _: &Params, b: &mut Block) {
        (0..b.frames()).for_each(|i| b.put(i, [0.0; 2]));
    }
}

/// Runs every order of five events (32,768 of them) through the real code: is each step as the table says?
#[test]
fn note_every_order_goes_as_the_table_says() {
    // If sound keeps coming in, there is no rest during Bypass either. That takes another path than when it rests
    std::thread::scope(|s| {
        s.spawn(|| every_order(&SYNTH, 0.0));
        s.spawn(|| every_order(&BOTH, 0.1));
    });
}
fn every_order(info: &'static PluginInfo, x: f32) {
    const LONG: u32 = 5;
    let bypass = SYNTH.params.iter().position(|p| p.id == "volund.bypass").unwrap();
    HEARD.with_borrow_mut(|heard| heard.1.reserve(1 << 10));
    let mut deck = Deck::with::<Listener>(info);
    let count = EVENTS.len() as u32;
    for order in 0..count.pow(LONG) {
        let mut now = Now { key: Key::Free, pedal: false, bypass: false };
        deck.engine.set(bypass, 0.0);
        deck.go(64, x);
        deck.engine.reset();
        let events = (0..LONG).map(|i| EVENTS[(order / count.pow(i) % count) as usize]);
        for (i, event) in events.clone().enumerate() {
            HEARD.with_borrow_mut(|heard| heard.1.clear());
            match event {
                Event::Press => deck.engine.note(on(60)),
                Event::Lift => deck.engine.note(off(60)),
                Event::PedalDown | Event::PedalUp => deck.engine.note(Message::Pedal { channel: 0, down: event == Event::PedalDown }),
                Event::Cut => deck.engine.note(Message::Cut { channel: Some(0), key: None }),
                Event::Stop => deck.engine.reset(),
                Event::Bypass | Event::Return => deck.engine.set(bypass, f64::from(u8::from(event == Event::Bypass))),
            }
            deck.go(if event == Event::Bypass { 1024 } else { 32 }, x); // for Bypass, only once it has gone in smoothly
            let (to, tell) = next(now, event);
            let told: &[bool] = match tell {
                Tell::Nothing => &[],
                Tell::On => &[true],
                Tell::Off => &[false],
                Tell::Again => &[false, true],
            };
            HEARD.with_borrow(|heard| {
                let what = || format!("{:?}, number {}, {now:?}", events.clone().collect::<Vec<_>>(), i + 1);
                assert_eq!(heard.1, told, "different messages: {}", what());
                // While the computation rests (Bypass, or no sound), the product stays as it was. It is made to forget on the way back to computing
                let asleep = to.bypass || deck.engine.is_resting();
                assert!(asleep || heard.0 == i32::from(to.key != Key::Free), "a key in the product is left held, or was cut without being asked: {}", what());
            });
            now = to;
        }
    }
}

#[test]
fn note_a_release_comes_only_for_a_press() {
    assert_eq!(told(&[off(60), on(60), off(60), off(60)]), [(60, true), (60, false)]);
    assert_eq!(told(&[on(60), on(60), off(60)]), [(60, true), (60, false), (60, true), (60, false)]);
    let all = Message::Off { channel: None, key: None, force: 0.0 };
    assert_eq!(told(&[on(64), on(60), all, all]), [(64, true), (60, true), (60, false), (64, false)]);
}

#[test]
fn note_pedal() {
    let pedal = |down| Message::Pedal { channel: 0, down };
    assert_eq!(told(&[pedal(true), on(60), on(62), off(60), pedal(false), off(62)]), [(60, true), (62, true), (60, false), (62, false)]);
    // Pressed again with the pedal down. The pedal of another channel has nothing to do with it
    assert_eq!(told(&[pedal(true), on(60), off(60), on(60), pedal(false)]), [(60, true), (60, false), (60, true)]);
    assert_eq!(told(&[Message::Pedal { channel: 1, down: true }, on(60), off(60)]), [(60, true), (60, false)]);
    let cut = Message::Cut { channel: Some(0), key: None };
    assert_eq!(told(&[pedal(true), on(60), off(60), cut, pedal(false)]), [(60, true), (60, false)]);
    assert_eq!(told(&[pedal(true), on(60), off(60), Message::Calm { channel: 0 }, on(61), off(61)]), [(60, true), (60, false), (61, true), (61, false)]);
}

#[test]
fn note_read_from_midi() {
    assert_eq!(Message::from_midi([0x93, 60, 127]), Some(Message::On { channel: 3, key: 60, force: 1.0, id: -1 }));
    assert_eq!(Message::from_midi([0x90, 60, 0]), Some(Message::Off { channel: Some(0), key: Some(60), force: 0.0 }));
    assert_eq!([[0xe0, 0, 64], [0xe0, 0, 0], [0xe0, 127, 127]].map(Message::from_midi), [0.0, -1.0, 1.0].map(|to| Some(Message::Bend { channel: 0, to })));
    assert_eq!(Message::from_midi([0xb0, 64, 63]), Some(Message::Pedal { channel: 0, down: false }));
    assert_eq!([[0xf8, 0, 0], [0xf2, 1, 0], [0xb0, 7, 100], [0, 0, 0]].map(Message::from_midi), [None; 4]);
    // What moves a single note, or a channel (docs/spec.md 5.6)
    let lean = |channel, axis, to| Some(Message::Lean { channel, axis, to });
    assert_eq!(Message::from_midi([0xa3, 60, 127]), Some(Message::Move { channel: Some(3), key: Some(60), id: None, axis: Axis::Press, to: 1.0 }));
    assert_eq!([[0xd2, 127, 0], [0xd2, 0, 9]].map(Message::from_midi), [1.0, 0.0].map(|to| lean(2, Axis::Press, to)));
    assert_eq!([[0xb1, 74, 0], [0xb1, 74, 64], [0xb1, 74, 127]].map(Message::from_midi), [-1.0, 0.0, 1.0].map(|to| lean(1, Axis::Slide, to)));
    assert_eq!([6, 100, 101].map(|control| Message::from_midi([0xbf, control, 5])), [6, 100, 101].map(|control| Some(Message::Set { channel: 15, control, to: 5 })));
    // No 3 bytes whatever make it crash. The number of sounding notes is always 0 or more
    let mut keys = Keys::new();
    for i in 0..1_u32 << 20 {
        let x = i.wrapping_mul(0x9e37_79b1).rotate_left(9);
        if let Some(message) = Message::from_midi([(x >> 16) as u8 | 0x80, (x >> 8) as u8, x as u8]) {
            keys.take(message, false, |note| assert!(note.key < 128 && note.channel < 16 && (0.0..=1.0).contains(&note.force)));
        }
    }
    keys.take(Message::Cut { channel: None, key: None }, false, |_| {});
    assert_eq!(keys.sounding(), 0);
}

/// The sound starts exactly at the time of the note
#[test]
fn note_exactly_on_time() {
    for time in [0, 1, 31, 32, 33, 500, 1023] {
        let y = Deck::new().play(2048, &[(time, on(69))], 512);
        assert_eq!(y.iter().position(|x| *x != 0.0), Some(time), "{time}");
    }
}

/// Not a single bit differs when the block length does. The same goes for a press after a long rest
#[test]
fn note_the_block_length_changes_nothing() {
    let whole = Deck::new().play(64000, SONG, 64000);
    assert!(whole[40000..60000].iter().all(|x| *x == 0.0) && whole[60000..].iter().any(|x| *x != 0.0));
    for length in [1, 7, 32, 480, 511, 4096] {
        let y = Deck::new().play(64000, SONG, length);
        let first = y.iter().zip(&whole).position(|(a, b)| a.to_bits() != b.to_bits());
        assert_eq!(first, None, "{length}");
    }
}

/// There is no rest while a key is held, and there is once it is released and has died away
#[test]
fn note_resting() {
    let mut deck = Deck::new();
    deck.play(9600, &[], 480);
    assert!(deck.engine.is_resting());
    deck.play(96000, &[(100, on(60))], 480);
    assert!(!deck.engine.is_resting());
    deck.play(4800, &[(100, off(60))], 480);
    assert!(deck.engine.is_resting());
    // After clearing, it can rest even if no release comes
    deck.play(480, &[(0, on(60))], 480);
    deck.engine.reset();
    deck.play(9600, &[], 480);
    assert!(deck.engine.is_resting());
}

/// Even if thousands come on one sample, it allocates no memory and loses none
#[test]
fn note_many_at_once() {
    let many: Vec<(usize, Message)> = (0..16).flat_map(|channel| (0..128).map(move |key| (40, Message::On { channel, key, force: 0.5, id: -1 }))).collect();
    let mut deck = Deck::new();
    deck.play(9600, &[], 480); // from a state of rest
    let y = deck.play(480, &many, 480);
    assert!(y[..40].iter().all(|x| *x == 0.0) && y[40..].iter().all(|x| x.is_finite()) && y[40] != 0.0);
    deck.play(9600, &[(3, Message::Off { channel: None, key: None, force: 0.0 })], 480);
    assert!(deck.engine.is_resting());
}

/// Pitch bend moves smoothly over 5 ms. Its range is 2 semitones
#[test]
fn note_movement_of_the_pitch_bend() {
    let mut wheels = crate::runtime::keys::Wheels::default();
    wheels.take(Message::Bend { channel: 0, to: 1.0 }, 48000.0);
    let all: Vec<f32> = (0..300).map(|i| wheels.bend.at(i)).collect();
    assert!(all.windows(2).all(|x| (0.0..0.01).contains(&(x[1] - x[0]))) && all[0] == 0.0 && all[240] == 2.0 && all[299] == 2.0, "{:?}", &all[..4]);
    wheels.take(Message::Bend { channel: 0, to: f32::NAN }, 48000.0);
    assert!(wheels.bend.at(240) == 0.0);
}

// ---- CLAP -------------------------------------------------------------------

/// A box that any kind of event fits in
#[repr(C, align(8))]
struct Slot([u8; 64]);
impl Slot {
    fn of<T>(event: T) -> Self {
        let mut slot = Slot([0; 64]);
        assert!(size_of::<T>() <= 64);
        // SAFETY: it is of a size that fits, and the alignment is right too
        unsafe { slot.0.as_mut_ptr().cast::<T>().write(event) };
        slot
    }
    fn head<T>(time: usize, kind: u16) -> abi::Header {
        abi::Header { size: size_of::<T>() as u32, time: time as u32, space: abi::CORE_SPACE, kind, flags: 0 }
    }
    fn note(time: usize, kind: u16, key: i16, channel: i16, velocity: f64) -> Self {
        Slot::of(abi::NoteEvent { header: Slot::head::<abi::NoteEvent>(time, kind), note: -1, port: 0, channel, key, velocity })
    }
    fn midi(time: usize, data: [u8; 3]) -> Self {
        Slot::of(abi::MidiEvent { header: Slot::head::<abi::MidiEvent>(time, abi::MIDI), port: 0, data })
    }
    fn message(time: usize, message: Message) -> Self {
        match message {
            Message::On { channel, key, force, .. } => Slot::note(time, abi::NOTE_ON, key.into(), channel.into(), force.into()),
            Message::Off { key, force, .. } => Slot::note(time, abi::NOTE_OFF, key.map_or(-1, Into::into), 0, force.into()),
            Message::Pedal { channel, down } => Slot::midi(time, [0xb0 | channel, 64, if down { 127 } else { 0 }]),
            Message::Bend { to: x, .. } => Slot::midi(time, [0xe0, 0, (64.0 + 64.0 * x) as u8]),
            Message::Wheel { channel, to } => Slot::midi(time, [0xb0 | channel, 1, (to * 127.0) as u8]),
            _ => unreachable!(),
        }
    }
}

/// Plays `events` as a product without input
fn play_clap(rig: &mut Rig, frames: usize, events: &[(usize, &dyn Fn(usize) -> Slot)], length: usize) -> Vec<f32> {
    unsafe extern "C" fn size(list: *const abi::InputEvents) -> u32 {
        // SAFETY: ctx is the slots passed below
        unsafe { (&(*(*list).ctx.cast::<Vec<Slot>>())).len() as u32 }
    }
    unsafe extern "C" fn get(list: *const abi::InputEvents, i: u32) -> *const abi::Header {
        // SAFETY: the same
        unsafe { (&(*(*list).ctx.cast::<Vec<Slot>>()))[i as usize].0.as_ptr().cast() }
    }
    unsafe extern "C" fn push(_: *const abi::OutputEvents, _: *const abi::Header) -> bool {
        true
    }
    let mut out = Audio::new(frames);
    for at in (0..frames).step_by(length) {
        let size_now = length.min(frames - at);
        let mut slots: Vec<Slot> = events.iter().filter(|(time, _)| (at..at + size_now).contains(time)).map(|(time, make)| make(time - at)).collect();
        let mut to = out.0.each_mut().map(|c| c[at..].as_mut_ptr());
        let mut output = abi::AudioBuffer { data32: to.as_mut_ptr(), data64: null_mut(), channels: 2, latency: 0, constant_mask: 0 };
        let process = abi::Process {
            steady_time: at as i64, frames: size_now as u32, transport: null(), inputs: null(), outputs: &raw mut output, input_count: 0, output_count: 1,
            in_events: &abi::InputEvents { ctx: (&raw mut slots).cast(), size: Some(size), get: Some(get) },
            out_events: &abi::OutputEvents { ctx: null_mut(), try_push: Some(push) },
        };
        let _guard = NoMemory::new();
        // SAFETY: all of them live until the call ends
        let status = unsafe { ((*rig.plugin).process)(rig.plugin, &process) };
        rig.failures += usize::from(status == abi::PROCESS_ERROR);
    }
    out.0[0].clone()
}
fn synth() -> Rig {
    Rig::new(product_of::<Chimes>(&SYNTH), &[], 48000.0, 2)
}
pub(super) fn first_difference(a: &[f32], b: &[f32]) -> Option<usize> {
    assert_eq!(a.len(), b.len());
    a.iter().zip(b).position(|(a, b)| a.to_bits() != b.to_bits())
}

/// A new note after Bypass must sound just as it does in a fresh instrument.
#[test]
fn note_after_bypass_on_an_instrument_with_latency() {
    const DELAY: usize = 33; // one sample beyond a whole cell
    #[derive(Default)]
    struct Voice(Option<usize>);
    impl Effect for Voice {
        type Params = Params;
        fn latency(&self, _: &Params) -> usize {
            DELAY
        }
        fn reset(&mut self) {
            self.0 = None;
        }
        fn note(&mut self, _: &Params, _: &Context, note: &Note) {
            self.0 = note.on.then_some(DELAY);
        }
        fn process(&mut self, _: &Params, b: &mut Block) {
            for i in 0..b.frames() {
                let sound = if self.0 == Some(0) { 0.5 } else { 0.0 };
                b.put(i, [sound; 2]);
                self.0 = self.0.map(|n| n.saturating_sub(1));
            }
        }
    }

    let fresh = || Rig::new(product_of::<Voice>(&SYNTH), &[], 48000.0, 2);
    let press = |time| Slot::message(time, on(60));
    let bypass = |time| Slot::of(super::turn((time, BYPASS, 1.0), 0));
    let resume = |time| Slot::of(super::turn((time, BYPASS, 0.0), 0));
    for block in [64, 97] {
        let events: &[(usize, &dyn Fn(usize) -> Slot)] = &[(0, &press), (4800, &bypass), (9600, &resume), (14400, &press)];
        let out = play_clap(&mut fresh(), 19200, events, block);
        let expected = play_clap(&mut fresh(), 4800, &[(0, &press)], block);
        assert_eq!(expected[DELAY], 0.5);
        assert_eq!(out[4700], 0.5);
        assert_eq!(out[9500], 0.0);
        assert_eq!(first_difference(&out[14400..], &expected), None, "block {block}");
    }
}

/// Notes are not late even when movements of knobs come in between
#[test]
fn note_arrives_through_clap() {
    let turned = |time| Slot::of(super::turn((time, GAIN, 0.3), 0));
    let turned: &dyn Fn(usize) -> Slot = &turned;
    let notes: Vec<_> = SONG.iter().map(|&(at, message)| (at, move |time| Slot::message(time, message))).collect();
    let mut events: Vec<(usize, &dyn Fn(usize) -> Slot)> = notes.iter().map(|(at, make)| (*at, make as &dyn Fn(usize) -> Slot)).collect();
    events.extend([1, 690, 1590, 2399, 59999].map(|time| (time, turned)));
    events.sort_by_key(|e| e.0);
    let whole = plain_song();
    for length in [1, 64, 511, 4096] {
        assert_eq!(first_difference(&play_clap(&mut synth(), 64000, &events, length), &whole), None, "{length}");
    }
}

#[test]
fn note_ports_of_clap() {
    let rig = synth();
    let (sound, notes): (&abi::AudioPorts, &abi::NotePorts) = (rig.find(abi::AUDIO_PORTS), rig.find(abi::NOTE_PORTS));
    // SAFETY: plugin is alive. info is read only when the answer is true
    unsafe {
        assert_eq!([(sound.count)(rig.plugin, true), (sound.count)(rig.plugin, false), (notes.count)(rig.plugin, true), (notes.count)(rig.plugin, false)], [0, 1, 1, 0]);
        let mut port = std::mem::zeroed::<abi::NotePortInfo>();
        assert!((notes.get)(rig.plugin, 0, true, &mut port) && !(notes.get)(rig.plugin, 0, false, &mut port) && !(notes.get)(rig.plugin, 1, true, &mut port));
        assert_eq!((port.dialects, port.preferred), (3, 1));
        let mut info = std::mem::zeroed::<abi::PortInfo>();
        assert!(!(sound.get)(rig.plugin, 0, true, &mut info) && (sound.get)(rig.plugin, 0, false, &mut info));
        assert_eq!((info.channels, info.in_place_pair), (2, abi::NOTHING));
        // a product that takes no notes has no port for notes
        let plain = self::rig::<Gain>(&[]);
        assert!(((*plain.plugin).get_extension)(plain.plugin, abi::NOTE_PORTS.as_ptr()).is_null());
    }
}

/// −1 means "all". Keys that do not exist and events shorter than their header are ignored
#[test]
fn note_strange_events_of_clap() {
    let mut rig = synth();
    let short = |time| Slot::of(abi::NoteEvent { header: abi::Header { size: 20, ..Slot::head::<abi::NoteEvent>(time, abi::NOTE_ON) }, note: -1, port: 0, channel: 0, key: 60, velocity: 1.0 });
    let events: [(usize, &dyn Fn(usize) -> Slot); 5] = [
        (0, &short), (1, &|t| Slot::note(t, abi::NOTE_ON, 128, 0, 1.0)), (2, &|t| Slot::note(t, abi::NOTE_ON, -1, 0, 1.0)),
        (3, &|t| Slot::note(t, abi::NOTE_ON, 60, 16, 1.0)), (4, &|t| Slot::midi(t, [0xff, 0xff, 0xff])),
    ];
    assert!(play_clap(&mut rig, 512, &events, 512).iter().all(|x| *x == 0.0));
    let events: [(usize, &dyn Fn(usize) -> Slot); 3] =
        [(0, &|t| Slot::note(t, abi::NOTE_ON, 60, 3, f64::NAN)), (9, &|t| Slot::note(t, abi::NOTE_ON, 64, 5, 1.0)), (4000, &|t| Slot::note(t, abi::NOTE_CHOKE, -1, -1, 0.0))];
    let out = play_clap(&mut rig, 9600, &events, 480);
    assert!(out[9] != 0.0 && out[8000..].iter().all(|x| *x == 0.0));
}

#[test]
fn program_changes_stay_on_their_channel_and_in_sample_order() {
    #[derive(Default)]
    struct Instrument(f32);
    impl Effect for Instrument {
        type Params = Params;
        fn note(&mut self, _: &Params, _: &Context, n: &Note) {
            if n.on {
                self.0 = f32::from(n.program.number) / 128.0;
            }
        }
        fn process(&mut self, _: &Params, b: &mut Block) {
            for i in 0..b.frames() {
                b.put(i, [self.0; 2]);
            }
        }
    }
    let choose = |t| Slot::midi(t, [0xc0, 20, 0]);
    let change = |t| Slot::midi(t, [0xc0, 40, 0]);
    let press = |t| Slot::midi(t, [0x90, 60, 90]);
    let other = |t| Slot::midi(t, [0x91, 60, 90]);
    for block in [1, 32, 97, 512] {
        let mut rig = Rig::new(product_of::<Instrument>(&SYNTH), &[], 48000.0, 2);
        let out = play_clap(&mut rig, 256, &[(31, &choose), (31, &press), (31, &change), (97, &press), (194, &other)], block);
        assert!(out[..31].iter().all(|&x| x == 0.0));
        assert!(out[31..97].iter().all(|&x| x == 20.0 / 128.0));
        assert!(out[97..194].iter().all(|&x| x == 40.0 / 128.0));
        assert!(out[194..].iter().all(|&x| x == 0.0));

        // Seek to the second press. The host sends the last selection before the note.
        let state = rig.save();
        rig.reset();
        let replay = |rig: &mut Rig| play_clap(rig, 159, &[(0, &change), (0, &press), (97, &other)], block);
        assert_eq!(replay(&mut rig), out[97..]);
        let mut reopened = Rig::new(product_of::<Instrument>(&SYNTH), &[], 48000.0, 2);
        assert!(reopened.load(&state));
        assert_eq!(replay(&mut reopened), out[97..]);
        reopened.reset();
        assert_eq!(play_clap(&mut reopened, 32, &[(0, &press)], block), [0.0; 32]);
    }
}

#[test]
fn program_bank_is_pending_until_selected() {
    let mut keys = Keys::new();
    let mut expected = [crate::Program::default(); 16];
    for action in super::rest::every_order(&[0, 1, 2, 3, 4], 4) {
        for channel in 0..16_u8 {
            let p = &mut expected[usize::from(channel)];
            let bytes = match action {
                0 => { p.pending = 384 + p.pending % 128; [0xb0 | channel, 0, 3] }
                1 => { p.pending = p.pending / 128 * 128 + 9; [0xb0 | channel, 32, 9] }
                2 => { p.bank = p.pending; p.number = 127 - channel; p.selected = true; [0xc0 | channel, p.number, 0] }
                3 => { keys.all(Event::Stop, false); expected.fill(Default::default()); break; }
                _ => { keys.all(Event::Bypass, false); [0xb0 | channel, 121, 0] }
            };
            let m = Message::from_midi(bytes).unwrap();
            assert_eq!(m.to_midi(), Some(bytes));
            keys.take(m, true, |_| panic!("unexpected note"));
            let mut seen = None;
            keys.take(Message::from_midi([0x90 | channel, 60, 1]).unwrap(), false, |n| {
                if n.on { seen = Some(n.program); }
            });
            assert_eq!(seen, Some(*p));
        }
    }
}
