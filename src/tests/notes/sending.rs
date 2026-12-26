//! The notes that a product sends (docs/spec.md 5.7): each is released once, at the same time whatever the blocks, and in every format alike

use super::*;
use crate::formats::clap::abi;
use crate::runtime::sending::{Call, Say, Sender, Tone, next};

pub(in crate::tests) const TONES: [Tone; 2] = [Tone::Silent, Tone::Ringing];
pub(in crate::tests) const CALLS: [Call; 3] = [Call::Press, Call::Lift, Call::Forget];

/// Notes come in and go out, and there is no sound
pub(in crate::tests) static RUNNING: PluginInfo = PluginInfo { sends: true, silent: true, ..SYNTH };
/// The same with sound. It breaks when key 1 goes down, and panics with key 2
static LOUD: PluginInfo = PluginInfo { silent: false, ..RUNNING };

/// Hands on every key an octave higher at once, on channel 1. While keys are held, a run goes through them on channel 0.
/// It never takes care of the run when it has to forget everything. That is what VOLUND is for
#[derive(Default)]
pub(in crate::tests) struct Runner {
    held: Vec<u8>,
    at: usize,
    now: Option<u8>,
    breaks: bool,
}
impl Runner {
    const STEP: usize = 700;
    const LONG: usize = 500;
}
impl Effect for Runner {
    type Params = Params;
    fn prepare(&mut self, _: &Params, _: &Setup) {
        self.held = Vec::with_capacity(128);
    }
    fn reset(&mut self) {
        self.held.clear();
        (self.at, self.now, self.breaks) = (0, None, false);
    }
    fn note(&mut self, _: &Params, cx: &Context, note: &Note) {
        assert!(!(note.on && note.key == 2), "two");
        self.breaks |= note.on && note.key == 1;
        cx.send(&Note { key: note.key + 12, channel: 1, ..*note });
        if note.on {
            if self.held.is_empty() && self.now.is_none() {
                self.at = 0;
            }
            self.held.push(note.key);
            self.held.sort_unstable();
        } else {
            self.held.retain(|key| *key != note.key);
        }
    }
    fn process(&mut self, _: &Params, b: &mut Block) {
        for i in 0..b.frames() {
            let at = self.at % Self::STEP;
            if at == Self::LONG && let Some(key) = self.now.take() {
                b.send(i, &Note::off(key));
            }
            if at == 0 && !self.held.is_empty() {
                let key = self.held[self.at / Self::STEP % self.held.len()];
                b.send(i, &Note::on(key, 0.5));
                self.now = Some(key);
            }
            self.at += 1;
            b.put(i, [if self.breaks { f32::NAN } else { 0.0 }; 2]);
        }
    }
}

pub(in crate::tests) type Sent = Vec<(usize, Message)>;

/// What the product sends, with the time from the start. Blocks are `length` long
fn sent(deck: &mut Deck, frames: usize, notes: &[(usize, Message)], length: usize) -> Sent {
    let (mut all, mut from) = (Vec::with_capacity(8192), 0);
    let _watching = NoMemory::new();
    // SAFETY: there is nothing to read or write
    let io = unsafe { Io::new(&[], &[], &[]) };
    while from < frames {
        let end = (from + length).min(frames);
        deck.engine.begin_block(end - from);
        let mut at = from;
        let mut run = |engine: &mut Engine, mut at: usize, to: usize| {
            while at < to {
                at = from + engine.run(&io, at - from, to - from);
                engine.tell_sent(|time, message| all.push((from + time.min(end - from - 1), message)));
            }
            at
        };
        for (time, message) in notes.iter().filter(|(time, _)| (from..end).contains(time)) {
            at = run(&mut deck.engine, at, *time);
            deck.engine.note(*message);
        }
        from = run(&mut deck.engine, at, end);
    }
    all
}
fn runner() -> Deck {
    Deck::with::<Runner>(&RUNNING)
}
/// What the song brings about, without going through a format
pub(in crate::tests) const FRAMES: usize = 12_000;
pub(in crate::tests) fn plain_run() -> Sent {
    sent(&mut runner(), FRAMES, SONG, FRAMES)
}
/// Every key is pressed and released in turns. Returns the keys that still ring
fn check(all: &Sent) -> Vec<(u8, u8)> {
    assert!(all.is_sorted_by_key(|x| x.0), "{all:?}");
    let mut ringing = Vec::new();
    for (time, message) in all {
        match *message {
            Message::On { channel, key, .. } => {
                assert!(!ringing.contains(&(channel, key)), "{key} is pressed twice at {time}");
                ringing.push((channel, key));
            }
            Message::Off { channel: Some(channel), key: Some(key), .. } => {
                let there = ringing.iter().position(|x| *x == (channel, key));
                ringing.swap_remove(there.unwrap_or_else(|| panic!("{key} was not pressed at {time}")));
            }
            _ => {}
        }
    }
    ringing
}

/// Does every cell keep the promises?
#[test]
fn sending_promises_of_the_table() {
    for tone in TONES {
        for call in CALLS {
            let (to, say) = next(tone, call);
            // What the instrument is told always agrees with what is remembered
            let heard = match say {
                Say::Nothing => tone,
                Say::On => {
                    assert_eq!(tone, Tone::Silent);
                    Tone::Ringing
                }
                Say::Off => Tone::Silent,
                Say::Again => Tone::Ringing,
            };
            assert_eq!(heard, to, "{tone:?} {call:?}");
            assert_eq!(to == Tone::Ringing, call == Call::Press, "{tone:?} {call:?}");
            assert!(say != Say::Off || tone == Tone::Ringing, "releases what does not ring");
        }
    }
}

/// Whatever a product sends, in whatever order, nothing is left ringing, and the times are in order
#[test]
fn sending_anything_at_all() {
    let mut dice = Dice(7);
    for _ in 0..200 {
        let (mut sender, mut all, mut start) = (Sender::new(), Vec::new(), 0);
        for _ in 0..40 {
            sender.begin();
            let mut at = 0;
            for _ in 0..dice.below(6) {
                let frames = 1 + dice.below(32);
                for _ in 0..dice.below(9) {
                    let key = 60 + dice.below(4) as u8;
                    let note = if dice.below(2) == 0 { Note::on(key, 0.5) } else { Note::off(key) };
                    sender.send(dice.below(frames), &note);
                }
                if dice.below(9) == 0 {
                    sender.forget();
                }
                sender.pass(frames);
                at += frames;
                if dice.below(3) > 0 {
                    sender.tell(|time, message| all.push((start + time, message)));
                    assert_eq!(check(&all).len(), sender.ringing() as usize);
                }
            }
            start += at;
        }
        sender.forget();
        sender.begin();
        sender.tell(|time, message| all.push((start + time, message)));
        assert!(check(&all).is_empty() && sender.ringing() == 0 && !sender.has_news());
    }
}

#[test]
fn sending_is_the_same_whatever_the_blocks() {
    let whole = plain_run();
    assert!(whole.len() > 15 && check(&whole).is_empty(), "{whole:?}");
    // the key itself goes on in the same instant, and the run begins with it
    assert_eq!(whole[..3], [(5, Message::On { channel: 1, key: 72, force: 1.0, id: -1 }), (5, Message::On { channel: 1, key: 76, force: 1.0, id: -1 }), (5, Message::On { channel: 0, key: 60, force: 0.5, id: -1 })]);
    // the pitch bend, which is none of its business, goes straight on
    assert!(whole.contains(&(700, Message::Bend { channel: 0, to: -0.5 })));
    for length in [1, 7, 32, 33, 480, 4096] {
        assert_eq!(sent(&mut runner(), FRAMES, SONG, length), whole, "{length}");
    }
}

/// During Bypass the keys go straight through. What rang before that is released, and so is what went through when Bypass goes off
#[test]
fn sending_during_bypass() {
    let bypass = RUNNING.params.iter().position(|p| p.id == "volund.bypass").unwrap();
    let mut deck = runner();
    let before = sent(&mut deck, 4300, &[(0, on(60))], 480); // 100 samples into a note of the run
    assert_eq!(check(&before).len(), 2);
    deck.engine.set(bypass, 1.0);
    let mut all = before;
    let mut go = |deck: &mut Deck, notes: &[(usize, Message)]| {
        let start = all.last().map_or(0, |x| x.0) + 1;
        let new = sent(deck, 4800, notes, 480);
        all.extend(new.iter().map(|x| (start + x.0, x.1)));
        (new, check(&all))
    };
    assert!(go(&mut deck, &[]).1.is_empty(), "the notes of the product still ring");
    let (through, ringing) = go(&mut deck, &[(9, off(60)), (100, on(50)), (200, on(51)), (300, off(50))]);
    assert_eq!(through, [(100, on(50)), (200, on(51)), (300, off(50))]);
    assert_eq!(ringing, [(0, 51)]);
    deck.engine.set(bypass, 0.0);
    let (_, ringing) = go(&mut deck, &[]);
    assert!(ringing.is_empty(), "a key that went through still rings");
    assert!(go(&mut deck, &[(5, off(51))]).0.is_empty()); // pressed during Bypass, so it was never pressed
    let (again, _) = go(&mut deck, &[(5, on(60))]);
    assert!(again.len() > 4 && again[0] == (5, Message::On { channel: 1, key: 72, force: 1.0, id: -1 }), "{again:?}");
}

/// Playback stops: the product forgets, and VOLUND releases, at the start of the next block
#[test]
fn sending_and_then_a_stop() {
    let mut deck = runner();
    let mut all = sent(&mut deck, 480, &[(0, on(60)), (3, on(64))], 480);
    assert_eq!(check(&all).len(), 3);
    deck.engine.reset();
    let after = sent(&mut deck, 480, &[], 480);
    assert!(after.len() == 3 && after.iter().all(|x| x.0 == 0));
    all.extend(after.iter().map(|x| (480 + x.0, x.1)));
    assert!(check(&all).is_empty());
    assert!(sent(&mut deck, 48000, &[], 480).is_empty() && deck.engine.is_resting());
}

/// While a note rings, there is no rest, even if every key is up and it is silent
#[test]
fn sending_keeps_awake() {
    let mut deck = runner();
    deck.engine.tell_sent(|_, _| {});
    let all = sent(&mut deck, 480, &[(0, on(60)), (10, off(60))], 480);
    assert_eq!(check(&all), [(0, 60)]);
    let after = sent(&mut deck, 48000, &[], 480);
    assert_eq!(after, [(Runner::LONG - 480, Message::Off { channel: Some(0), key: Some(60), force: 0.0 })]);
    assert!(deck.engine.is_resting());
}

/// The product breaks, and forgets what it sent
#[test]
fn sending_and_then_a_broken_value() {
    let mut deck = Deck::with::<Runner>(&LOUD);
    let mut all = sent(&mut deck, 480, &[(0, on(60)), (100, on(1))], 480);
    all.extend(sent(&mut deck, 480, &[], 480).iter().map(|x| (480 + x.0, x.1)));
    assert!(check(&all).is_empty(), "{all:?}");
}

/// Keys and channels that MIDI does not have are not sent. Too many at once are not sent either, and nothing is left ringing
#[test]
fn sending_what_cannot_be_sent() {
    let mut sender = Sender::new();
    for note in [Note::on(128, 1.0), Note { channel: 16, ..Note::on(60, 1.0) }, Note::off(255)] {
        sender.send(0, &note);
    }
    assert!(!sender.has_news());
    let (mut all, _watching) = (Vec::with_capacity(8192), NoMemory::new());
    for i in 0..5000_usize {
        sender.send(i % 32, &Note { channel: (i / 128 % 16) as u8, ..Note::on((i % 128) as u8, f32::NAN) });
    }
    sender.pass(32);
    sender.tell(|time, message| all.push((time, message)));
    drop(_watching);
    assert!(all.len() > 1000 && check(&all).is_empty());
}

/// A message becomes MIDI and comes back as the same one
#[test]
fn sending_as_midi() {
    let back = |message: Message| Message::from_midi(message.to_midi().unwrap()).unwrap();
    for status in [0x80, 0x90, 0xb0, 0xd0, 0xe0_u8] {
        for a in 0..128_u8 {
            for b in 0..128_u8 {
                let bytes = [status | (a ^ b) & 15, a, b];
                let Some(message) = Message::from_midi(bytes).filter(|m| m.to_midi().is_some()) else {
                    assert!(status == 0xb0, "{bytes:?}");
                    continue;
                };
                assert_eq!(back(message), message, "{bytes:?}");
                if status == 0xe0 || (status == 0xb0 && a == 74) {
                    assert_eq!(message.to_midi().unwrap(), bytes);
                }
            }
        }
    }
    assert_eq!(Message::On { channel: 3, key: 60, force: 0.0, id: -1 }.to_midi(), Some([0x93, 60, 1]), "0 would release it");
}

#[test]
#[should_panic(expected = "midi_out = true")]
fn sending_without_saying_so() {
    static QUIET: PluginInfo = PluginInfo { sends: false, ..LOUD };
    sent(&mut Deck::with::<Runner>(&QUIET), 480, &[(0, on(60))], 480);
}

// ---- CLAP -------------------------------------------------------------------

/// Plays through CLAP and returns what was sent
pub(in crate::tests) fn sent_by_clap(rig: &mut Rig, frames: usize, notes: &[(usize, Message)], length: usize) -> Sent {
    unsafe extern "C" fn size(list: *const abi::InputEvents) -> u32 {
        // SAFETY: ctx is the slots passed below
        unsafe { (&(*(*list).ctx.cast::<Vec<Slot>>())).len() as u32 }
    }
    unsafe extern "C" fn get(list: *const abi::InputEvents, i: u32) -> *const abi::Header {
        // SAFETY: the same
        unsafe { (&(*(*list).ctx.cast::<Vec<Slot>>()))[i as usize].0.as_ptr().cast() }
    }
    unsafe extern "C" fn push(list: *const abi::OutputEvents, e: *const abi::Header) -> bool {
        // SAFETY: ctx is the list passed below. The event has the form that its header says
        unsafe {
            let (all, header) = (&mut *(*list).ctx.cast::<Sent>(), *e);
            let message = match header.kind {
                abi::NOTE_ON | abi::NOTE_OFF => {
                    let n = *e.cast::<abi::NoteEvent>();
                    assert_eq!((n.note, n.port, header.size as usize), (-1, 0, size_of::<abi::NoteEvent>()));
                    let (channel, key, force) = (n.channel as u8, n.key as u8, n.velocity as f32);
                    if header.kind == abi::NOTE_ON { Message::On { channel, key, force, id: -1 } } else { Message::Off { channel: Some(channel), key: Some(key), force } }
                }
                abi::MIDI => Message::from_midi((*e.cast::<abi::MidiEvent>()).data).unwrap(),
                _ => return true,
            };
            all.push((header.time as usize, message));
        }
        true
    }
    let mut all: Sent = Vec::with_capacity(8192);
    for at in (0..frames).step_by(length) {
        let size_now = length.min(frames - at);
        let mut slots: Vec<Slot> = notes.iter().filter(|(time, _)| (at..at + size_now).contains(time)).map(|(time, message)| Slot::message(time - at, *message)).collect();
        let first = all.len();
        let process = abi::Process {
            steady_time: at as i64, frames: size_now as u32, transport: null(), inputs: null(), outputs: null_mut(), input_count: 0, output_count: 0,
            in_events: &abi::InputEvents { ctx: (&raw mut slots).cast(), size: Some(size), get: Some(get) },
            out_events: &abi::OutputEvents { ctx: (&raw mut all).cast(), try_push: Some(push) },
        };
        let _guard = NoMemory::new();
        // SAFETY: all of them live until the call ends
        let status = unsafe { ((*rig.plugin).process)(rig.plugin, &process) };
        rig.failures += usize::from(status == abi::PROCESS_ERROR);
        all[first..].iter_mut().for_each(|x| x.0 += at);
    }
    all
}

#[test]
fn sending_through_clap() {
    let whole = plain_run();
    for length in [1, 64, 511, 4096] {
        let mut rig = Rig::new(product_of::<Runner>(&RUNNING), &[], 48000.0, 2);
        assert_eq!(sent_by_clap(&mut rig, FRAMES, SONG, length), whole, "{length}");
        assert_eq!(rig.failures, 0);
    }
}

/// Notes on both sides, and no sound
#[test]
fn sending_ports_of_clap() {
    let rig = Rig::new(product_of::<Runner>(&RUNNING), &[], 48000.0, 2);
    let (sound, notes): (&abi::AudioPorts, &abi::NotePorts) = (rig.find(abi::AUDIO_PORTS), rig.find(abi::NOTE_PORTS));
    // SAFETY: plugin is alive
    unsafe {
        assert_eq!([true, false].map(|input| ((sound.count)(rig.plugin, input), (notes.count)(rig.plugin, input))), [(0, 1); 2]);
        let mut port = std::mem::zeroed::<abi::NotePortInfo>();
        for input in [true, false] {
            assert!((notes.get)(rig.plugin, 0, input, &mut port) && !(notes.get)(rig.plugin, 1, input, &mut port));
            let mut port = std::mem::zeroed::<abi::PortInfo>();
            assert!(!(sound.get)(rig.plugin, 0, input, &mut port));
        }
    }
}

/// The product panics. What it sent is released in the same block, because there may not be another one
#[test]
fn sending_and_then_a_panic() {
    let mut rig = Rig::new(product_of::<Runner>(&LOUD), &[], 48000.0, 2);
    let all = sent_by_clap(&mut rig, 960, &[(0, on(60)), (700, on(2))], 480);
    assert!(std::mem::take(&mut rig.failures) == 1 && all.len() >= 4 && check(&all).is_empty(), "{all:?}");
}
