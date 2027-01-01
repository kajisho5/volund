//! Turns the MIDI that comes in into notes for the product: pressing again, the sustain pedal, pitch bend (docs/spec.md 5.6)

use super::touch::Axis;
use crate::effect::{Note, PedalKind, Program};

const KEYS: usize = 128;
const CHANNELS: usize = 16;
/// The range of the pitch bend (semitones)
const SPAN: f32 = 2.0;
/// The time the pitch bend and the wheel take to move to the next value (seconds). Keeps the coarse steps of MIDI from being heard as steps
const GLIDE: f64 = 0.005;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Select {
    High(u8),
    Low(u8),
    Sound(u8),
}

/// A bank alone never changes a sounding instrument.
pub(crate) const fn select(now: Program, change: Select) -> Program {
    match change {
        Select::High(n) => Program { pending: ((n as u16) << 7) | (now.pending & 127), ..now },
        Select::Low(n) => Program { pending: (now.pending & !127) | n as u16, ..now },
        Select::Sound(number) => Program { bank: now.pending, number, selected: true, ..now },
    }
}

/// A bit for each of the 128 keys
pub(crate) type Lit = [u32; 4];

/// One message that came in. There are no differences between the formats any more
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Message {
    Select { channel: u8, change: Select },
    /// `id` is the number of the note at the host. Less than 0 if it has none
    On { channel: u8, key: u8, force: f32, id: i32 },
    /// All of them, if there is no `key` or no `channel`
    Off { channel: Option<u8>, key: Option<u8>, force: f32 },
    /// Releases even while the pedal is down
    Cut { channel: Option<u8>, key: Option<u8> },
    /// How deep a pedal is, 0 to 127. From 64 on it counts as down. Only the sustain pedal does anything to the keys
    Pedal { channel: u8, kind: PedalKind, to: u8 },
    /// −1 to 1
    Bend { channel: u8, to: f32 },
    /// The pressure or the slide of everything on a channel (docs/spec.md 5.6)
    Lean { channel: u8, axis: Axis, to: f32 },
    /// The pitch (semitones), the pressure or the slide of the notes it names. Without a name, of all of them
    Move { channel: Option<u8>, key: Option<u8>, id: Option<i32>, axis: Axis, to: f32 },
    /// A controller that sets up the instrument (6, 100 and 101)
    Set { channel: u8, control: u8, to: u8 },
    /// 0 to 1
    Wheel { channel: u8, to: f32 },
    /// Puts the pedal, the bend and the wheel back to where they began
    Calm { channel: u8 },
}

impl Message {
    /// For tests: the sustain pedal as a switch
    #[cfg(test)]
    pub(crate) const fn sustain(channel: u8, down: bool) -> Self {
        Message::Pedal { channel, kind: PedalKind::Sustain, to: if down { 127 } else { 0 } }
    }
    /// None if it is one that is not used
    pub(crate) fn from_midi([status, a, b]: [u8; 3]) -> Option<Self> {
        let (channel, a, b) = (status & 15, a & 127, b & 127);
        let force = f32::from(b) / 127.0;
        Some(match (status >> 4, a) {
            (9, _) if b > 0 => Message::On { channel, key: a, force, id: -1 },
            (8 | 9, _) => Message::Off { channel: Some(channel), key: Some(a), force },
            (10, _) => Message::Move { channel: Some(channel), key: Some(a), id: None, axis: Axis::Press, to: force },
            (13, _) => Message::Lean { channel, axis: Axis::Press, to: f32::from(a) / 127.0 },
            (11, 0) => Message::Select { channel, change: Select::High(b) },
            (11, 32) => Message::Select { channel, change: Select::Low(b) },
            (12, _) => Message::Select { channel, change: Select::Sound(a) },
            (11, 1) => Message::Wheel { channel, to: force },
            (11, 6 | 100 | 101) => Message::Set { channel, control: a, to: b },
            (11, 74) => Message::Lean { channel, axis: Axis::Slide, to: around(b.into(), 64) },
            (11, 64) => Message::Pedal { channel, kind: PedalKind::Sustain, to: b },
            (11, 66) => Message::Pedal { channel, kind: PedalKind::Sostenuto, to: b },
            (11, 67) => Message::Pedal { channel, kind: PedalKind::Soft, to: b },
            (11, 120) => Message::Cut { channel: Some(channel), key: None },
            (11, 121) => Message::Calm { channel },
            (11, 123..=127) => Message::Off { channel: Some(channel), key: None, force: 0.0 },
            (14, _) => Message::Bend { channel, to: around(i32::from(b) << 7 | i32::from(a), 8192) },
            _ => return None,
        })
    }

    /// The way back. None if it takes more than one MIDI message, or none can say it
    pub(crate) fn to_midi(self) -> Option<[u8; 3]> {
        let seven = |x: f32| (within(x) * 127.0).round() as u8;
        let away = |x: f32, middle: i32| middle + (x.clamp(-1.0, 1.0) * if x < 0.0 { middle } else { middle - 1 } as f32).round() as i32;
        Some(match self {
            Message::Select { channel, change } => match change {
                Select::High(n) => [0xb0 | channel, 0, n],
                Select::Low(n) => [0xb0 | channel, 32, n],
                Select::Sound(n) => [0xc0 | channel, n, 0],
            },
            Message::On { channel, key, force, .. } => [0x90 | channel, key, seven(force).max(1)], // 0 would release it
            Message::Off { channel: Some(channel), key: Some(key), force } => [0x80 | channel, key, seven(force)],
            Message::Pedal { channel, kind, to } => [0xb0 | channel, kind.controller(), to],
            Message::Bend { channel, to } => {
                let x = away(to, 8192);
                [0xe0 | channel, (x & 127) as u8, (x >> 7) as u8]
            }
            Message::Lean { channel, axis: Axis::Press, to } => [0xd0 | channel, seven(to), 0],
            Message::Lean { channel, axis: Axis::Slide, to } => [0xb0 | channel, 74, away(to, 64) as u8],
            Message::Wheel { channel, to } => [0xb0 | channel, 1, seven(to)],
            Message::Set { channel, control, to } => [0xb0 | channel, control, to],
            Message::Calm { channel } => [0xb0 | channel, 121, 0],
            Message::Lean { axis: Axis::Bend, .. } | Message::Off { .. } | Message::Cut { .. } | Message::Move { .. } => return None,
        })
    }
}

/// A number whose `middle` is rest: exactly 0 there, and exactly ±1 at both ends
pub(crate) fn around(x: i32, middle: i32) -> f32 {
    (x - middle) as f32 / if x < middle { middle } else { middle - 1 } as f32
}

// ---- the table of the design ----
//
// Everything that can happen to one key. This table is looked up both when a key is pressed and when the figure in the design document (docs/design.md 7.7) is drawn.
// The rest is not put together with `_`. Add a state or an event, and it does not compile until every cell of the table is decided

/// One key
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Key {
    /// Not sounding. The product has been told of the release too
    Free,
    /// Held with a finger
    Held,
    /// The finger has let go. The pedal is down, so the product has not been told yet
    Kept,
}

/// The state now
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Now {
    pub key: Key,
    pub pedal: bool,
    pub bypass: bool,
}

/// What can happen
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Event {
    /// A key is pressed
    Press,
    /// A key is released. All keys are released
    Lift,
    /// The pedal goes down
    PedalDown,
    /// The pedal goes up. The controllers are put back to where they began
    PedalUp,
    /// The sound is cut, even while the pedal is down
    Cut,
    /// Playback stops, or the song position jumps. The sound of the product goes away too
    Stop,
    /// Bypass takes full effect. The sound of the product goes away too
    Bypass,
    /// Coming back from Bypass. Nothing happens to the keys, so it is only in the table of the design
    #[cfg_attr(not(test), expect(dead_code))]
    Return,
}

/// What the product is told
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Tell {
    Nothing,
    On,
    Off,
    /// Release, then press
    Again,
}

/// The next state, and what the product is told
pub(crate) const fn next(now: Now, event: Event) -> (Now, Tell) {
    use Key::{Free, Held, Kept};
    let Now { key, pedal, bypass } = now;
    let (key, tell) = match (event, key) {
        // during Bypass, it does not count as pressed
        (Event::Press, Free) => if bypass { (Free, Tell::Nothing) } else { (Held, Tell::On) },
        (Event::Press, Held | Kept) => (Held, Tell::Again),
        (Event::Lift, Held | Kept) => if pedal { (Kept, Tell::Nothing) } else { (Free, Tell::Off) },
        (Event::PedalUp, Kept) => (Free, Tell::Off),
        (Event::Cut, Held | Kept) => (Free, Tell::Off),
        (Event::Lift | Event::Cut, Free) => (Free, Tell::Nothing),
        (Event::PedalDown | Event::Return, Free | Held | Kept) | (Event::PedalUp, Free | Held) => (key, Tell::Nothing),
        // the product, too, forgets the sound that was playing
        (Event::Stop | Event::Bypass, Free | Held | Kept) => (Free, Tell::Nothing),
    };
    // the pedal is watched during Bypass too
    let pedal = match event {
        Event::PedalDown => true,
        Event::PedalUp | Event::Stop => false,
        Event::Press | Event::Lift | Event::Cut | Event::Bypass | Event::Return => pedal,
    };
    let bypass = match event {
        Event::Bypass => true,
        Event::Return => false,
        Event::Press | Event::Lift | Event::PedalDown | Event::PedalUp | Event::Cut | Event::Stop => bypass,
    };
    (Now { key, pedal, bypass }, tell)
}

// ---- all the keys ----

/// Which key is in which state
pub(crate) struct Keys {
    programs: [Program; CHANNELS],
    state: Box<[[Key; KEYS]; CHANNELS]>,
    pedals: [bool; CHANNELS],
    sounding: u32,
}

impl Keys {
    pub(crate) fn new() -> Self {
        Keys { programs: [Program::default(); CHANNELS], state: Box::new([[Key::Free; KEYS]; CHANNELS]), pedals: [false; CHANNELS], sounding: 0 }
    }
    /// The number of keys whose release the product has not been told yet
    pub(crate) fn sounding(&self) -> u32 {
        self.sounding
    }

    /// The keys that are held, whatever their channel: bit `key % 32` of number `key / 32`
    pub(crate) fn held(&self) -> Lit {
        let mut held = [0; 4];
        if self.sounding > 0 {
            for (key, lit) in self.state.iter().flat_map(|channel| channel.iter().enumerate()) {
                held[key / 32] |= u32::from(*lit == Key::Held) << (key % 32);
            }
        }
        held
    }

    /// Hands them on as notes. A release comes only for what was pressed, once each
    pub(crate) fn take(&mut self, message: Message, bypass: bool, tell: impl FnMut(Note)) {
        let (event, channel, key, force) = match message {
            Message::Select { channel, change } => {
                let program = &mut self.programs[usize::from(channel & 15)];
                *program = select(*program, change);
                return;
            }
            Message::On { channel, key, force, .. } => (Event::Press, Some(channel), Some(key), force),
            Message::Off { channel, key, force } => (Event::Lift, channel, key, force),
            Message::Cut { channel, key } => (Event::Cut, channel, key, 0.0),
            Message::Pedal { channel, kind: PedalKind::Sustain, to } => (if to >= 64 { Event::PedalDown } else { Event::PedalUp }, Some(channel), None, 0.0),
            Message::Calm { channel } => (Event::PedalUp, Some(channel), None, 0.0),
            Message::Pedal { kind: PedalKind::Sostenuto | PedalKind::Soft, .. } => return,
            Message::Bend { .. } | Message::Wheel { .. } | Message::Lean { .. } | Message::Move { .. } | Message::Set { .. } => return,
        };
        self.happen(event, bypass, channel, key, force, tell);
    }
    /// What happens to all the keys
    pub(crate) fn all(&mut self, event: Event, bypass: bool) {
        // Stop and Bypass clear every key without sending a release (see next).
        if matches!(event, Event::Stop | Event::Bypass) {
            if event == Event::Stop {
                self.programs.fill(Program::default());
                self.pedals.fill(false);
            }
            self.state.fill([Key::Free; KEYS]);
            self.sounding = 0;
        } else {
            self.happen(event, bypass, None, None, 0.0, |_| {});
        }
    }

    /// If there is no `channel` or no `key`, it happens to all of them
    fn happen(&mut self, event: Event, bypass: bool, channel: Option<u8>, key: Option<u8>, force: f32, mut tell: impl FnMut(Note)) {
        for channel in channel.map_or(0..CHANNELS as u8, |c| c & 15..(c & 15) + 1) {
            let pedal = &mut self.pedals[usize::from(channel)];
            let was = *pedal;
            for key in key.map_or(0..KEYS as u8, |k| k & 127..(k & 127) + 1) {
                let state = &mut self.state[usize::from(channel)][usize::from(key)];
                let (now, told) = next(Now { key: *state, pedal: was, bypass }, event);
                self.sounding = self.sounding + u32::from(now.key != Key::Free) - u32::from(*state != Key::Free);
                (*state, *pedal) = (now.key, now.pedal);
                let note = |on, force| Note { program: self.programs[usize::from(channel)], key, on, force, channel, bend: 0.0, press: 0.0, slide: 0.0 };
                match told {
                    Tell::Nothing => {}
                    Tell::On => tell(note(true, within(force))),
                    Tell::Off => tell(note(false, within(force))),
                    Tell::Again => {
                        tell(note(false, 0.0));
                        tell(note(true, within(force)));
                    }
                }
            }
        }
    }
}

pub(super) fn within(force: f32) -> f32 {
    if force > 0.0 { force.min(1.0) } else { 0.0 } // NaN becomes 0 too
}

/// Moves to the next value in a straight line. It is worked out from the samples left, so that the value is the same however the blocks are divided
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Glide {
    to: f32,
    step: f32,
    left: u32,
}
impl Glide {
    /// `i` samples from now
    #[inline]
    pub(crate) fn at(&self, i: usize) -> f32 {
        self.to - self.step * self.left.saturating_sub(i as u32) as f32
    }
    pub(crate) fn go(&mut self, to: f32, rate: f64) {
        let from = self.at(0);
        self.left = (rate * GLIDE) as u32;
        (self.to, self.step) = (to, if self.left == 0 { 0.0 } else { (to - from) / self.left as f32 });
    }
    #[inline]
    pub(crate) fn pass(&mut self, frames: usize) {
        self.left = self.left.saturating_sub(frames as u32);
    }
    /// There already, without moving
    pub(crate) fn still(at: f32) -> Self {
        Glide { to: at, step: 0.0, left: 0 }
    }
    pub(crate) fn goal(&self) -> f32 {
        self.to
    }
    pub(crate) fn is_there(&self) -> bool {
        self.left == 0
    }
}

/// The pitch bend (semitones) and the modulation wheel (0 to 1)
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Wheels {
    pub bend: Glide,
    pub wheel: Glide,
}
impl Wheels {
    pub(crate) fn take(&mut self, message: Message, rate: f64) {
        match message {
            Message::Bend { to: x, .. } => self.bend.go(if x.abs() <= 1.0 { x * SPAN } else { 0.0 }, rate),
            Message::Wheel { to, .. } => self.wheel.go(within(to), rate),
            Message::Calm { .. } => {
                self.bend.go(0.0, rate);
                self.wheel.go(0.0, rate);
            }
            _ => {}
        }
    }
    #[inline]
    pub(crate) fn pass(&mut self, frames: usize) {
        self.bend.pass(frames);
        self.wheel.pass(frames);
    }
}
