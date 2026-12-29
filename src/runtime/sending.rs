//! The notes that a product sends, and the promise that each of them is released (docs/spec.md 5.7).
//! Only in products with `audio.midi_out`

use super::keys::{Message, within};
use crate::effect::Note;
use std::cell::Cell;

const KEYS: usize = 128;
const CHANNELS: usize = 16;
/// How many notes a product can send within one grid cell. More than that are not sent, and everything is released
const MOST: usize = 1024;

// ---- the table of the design ----
//
// The code looks it up, and the figure in the design document (docs/design.md 7.7) is drawn from it.
// Nothing is put together with `_`, so a new case does not compile until every cell is decided

/// One key of the instrument that listens
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Tone {
    Silent,
    /// It was told to sound, and not to stop
    Ringing,
}

/// What can happen to it
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Call {
    /// The product sends a note
    Press,
    /// The product releases it
    Lift,
    /// The product has forgotten what it sent: playback stops, the position jumps, Bypass goes on or off, or it starts over after a broken value
    Forget,
}

/// What the instrument is told
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Say {
    Nothing,
    On,
    Off,
    /// Release, then press
    Again,
}

pub(crate) const fn next(tone: Tone, call: Call) -> (Tone, Say) {
    match (call, tone) {
        (Call::Press, Tone::Silent) => (Tone::Ringing, Say::On),
        (Call::Press, Tone::Ringing) => (Tone::Ringing, Say::Again),
        (Call::Lift | Call::Forget, Tone::Ringing) => (Tone::Silent, Say::Off),
        (Call::Lift | Call::Forget, Tone::Silent) => (Tone::Silent, Say::Nothing),
    }
}

// ---- all of them ----

/// Something to tell the host, `time` samples after the start of the block
#[derive(Clone, Copy)]
struct Letter {
    time: u32,
    message: Message,
}

/// The product fills it through a shared reference (`&Context`), so what it writes to is in cells
pub(crate) struct Sender {
    letters: Box<[Cell<Letter>]>,
    count: Cell<usize>,
    spilled: Cell<bool>,  // there were too many
    at: u32,              // the next sample to compute, counted from the start of the block
    late: bool,           // what is computed now is behind that sample
    forgotten: Option<u32>, // since when nothing that was sent before counts any more
    tones: Box<[[Tone; KEYS]; CHANNELS]>,
    ringing: u32,
}

impl Sender {
    pub(crate) fn new() -> Self {
        let blank = Letter { time: 0, message: Message::Calm { channel: 0 } };
        Sender {
            letters: (0..MOST).map(|_| Cell::new(blank)).collect(), count: Cell::new(0), spilled: Cell::new(false), at: 0, late: false, forgotten: None,
            tones: Box::new([[Tone::Silent; KEYS]; CHANNELS]), ringing: 0,
        }
    }

    // ---- from the product ----

    /// `i` samples after the start of what is being computed now. Keys and channels that MIDI does not have are not sent
    pub(crate) fn send(&self, i: usize, note: &Note) {
        let Note { key, channel, on, force, .. } = *note;
        if usize::from(key) >= KEYS || usize::from(channel) >= CHANNELS {
            return;
        }
        let force = within(force);
        self.put(i, if on { Message::On { channel, key, force, id: -1 } } else { Message::Off { channel: Some(channel), key: Some(key), force } });
    }
    fn put(&self, i: usize, message: Message) {
        let count = self.count.get();
        let Some(place) = self.letters.get(count) else {
            return self.spilled.set(true);
        };
        let i = if self.late { 0 } else { i as u32 };
        place.set(Letter { time: self.at.saturating_add(i), message });
        self.count.set(count + 1);
    }

    // ---- from the engine ----

    /// A new block begins. What the host has not heard yet comes at its start
    pub(crate) fn begin(&mut self) {
        self.at = 0;
        self.letters[..self.count.get()].iter_mut().for_each(|letter| letter.get_mut().time = 0);
        self.forgotten = self.forgotten.map(|_| 0);
    }
    pub(crate) fn pass(&mut self, frames: usize) {
        self.at += frames as u32;
    }
    /// Hands on a controller that came in and is none of the business of VOLUND
    pub(crate) fn hand_on(&self, message: Message) {
        match message {
            Message::Bend { .. } | Message::Lean { .. } | Message::Wheel { .. } | Message::Calm { .. } | Message::Set { .. } => self.put(0, message),
            Message::Select { .. } | Message::On { .. } | Message::Off { .. } | Message::Cut { .. } | Message::Pedal { .. } | Message::Move { .. } => {}
        }
    }
    /// From now on (`true`), the product catches up on a time that has passed already. What it sends then comes right away
    pub(crate) fn catch_up(&mut self, late: bool) {
        self.late = late;
    }
    /// The product has forgotten what it sent. The controllers still go on their way
    pub(crate) fn forget(&mut self) {
        let mut kept = 0;
        for i in 0..self.count.get() {
            if !matches!(self.letters[i].get().message, Message::On { .. } | Message::Off { .. }) {
                self.letters.swap(kept, i);
                kept += 1;
            }
        }
        self.count.set(kept);
        self.forgotten = Some(self.at);
    }
    /// How many notes sound in the instrument that listens
    pub(crate) fn ringing(&self) -> u32 {
        self.ringing
    }
    #[inline]
    pub(crate) fn has_news(&self) -> bool {
        self.count.get() != 0 || (self.forgotten.is_some() && self.ringing != 0)
    }

    /// Tells the host, in the order of time. A release comes only for what was pressed, once each
    pub(crate) fn tell(&mut self, mut say: impl FnMut(usize, Message)) {
        if let Some(time) = self.forgotten.take() {
            self.release(time, &mut say);
        }
        let count = self.count.replace(0);
        self.sort(count);
        for i in 0..count {
            let Letter { time, message } = self.letters[i].get();
            let (call, channel, key, force) = match message {
                Message::On { channel, key, force, .. } => (Call::Press, channel, key, force),
                Message::Off { channel: Some(channel), key: Some(key), force } => (Call::Lift, channel, key, force),
                _ => {
                    say(time as usize, message);
                    continue;
                }
            };
            self.happen(call, channel, key, force, |message| say(time as usize, message));
        }
        if self.spilled.replace(false) {
            self.release(self.at, &mut say); // one of those that found no room may have been a release
        }
    }
    fn release(&mut self, time: u32, say: &mut impl FnMut(usize, Message)) {
        for channel in 0..CHANNELS as u8 {
            for key in 0..KEYS as u8 {
                if self.ringing == 0 {
                    return;
                }
                self.happen(Call::Forget, channel, key, 0.0, |message| say(time as usize, message));
            }
        }
    }
    #[inline]
    fn happen(&mut self, call: Call, channel: u8, key: u8, force: f32, mut say: impl FnMut(Message)) {
        let tone = &mut self.tones[usize::from(channel)][usize::from(key)];
        let (now, told) = next(*tone, call);
        self.ringing = self.ringing + u32::from(now == Tone::Ringing) - u32::from(*tone == Tone::Ringing);
        *tone = now;
        let on = Message::On { channel, key, force, id: -1 };
        let off = |force| Message::Off { channel: Some(channel), key: Some(key), force };
        match told {
            Say::Nothing => {}
            Say::On => say(on),
            Say::Off => say(off(force)),
            Say::Again => {
                say(off(0.0));
                say(on);
            }
        }
    }
    /// Those at the same time stay in the order in which they were sent. Most are in order already, so each only looks a little way back
    fn sort(&mut self, count: usize) {
        let letters = &mut self.letters[..count];
        for i in 1..count {
            let mut j = i;
            while j > 0 && letters[j - 1].get().time > letters[j].get().time {
                letters.swap(j - 1, j);
                j -= 1;
            }
        }
    }
}
