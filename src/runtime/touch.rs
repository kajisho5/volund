//! What a finger does on a key that is already down: the pitch, the pressure and the slide of a single note (docs/spec.md 5.6).
//! Only in products with `audio.mpe`

use super::keys::{Glide, Message};
use crate::GRID;
use crate::effect::{Note, Touch};

/// How many notes are followed at the same time. With more than that, the one that was released first gives way
const MOST: usize = 32;
/// How far the pitch bend of one finger reaches, unless the instrument says something else (semitones). MPE prescribes it
const SPAN: f32 = 48.0;
const CHANNELS: usize = 16;

// ---- the tables of the design ----
//
// The code looks them up, and the figure in the design document (docs/design.md 7.7) is drawn from them.
// Nothing is put together with `_`, so a new case does not compile until every cell is decided

/// What moves
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Axis {
    Bend,
    Press,
    Slide,
}

/// What a MIDI channel is used for
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Role {
    /// All keys share it, as on an ordinary keyboard
    Shared,
    /// It belongs to one finger (MPE)
    Finger,
    /// It belongs to the whole hand (MPE)
    Hand,
}

/// Whom a movement reaches
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Reach {
    /// The note that the message names
    Named,
    /// The notes on that channel
    Channel,
    /// The notes of every finger of that hand
    Hand,
    /// The whole product, through `cx.bend()`
    All,
}

/// `named`: the message says which note it means
pub(crate) const fn reach(axis: Axis, role: Role, named: bool) -> Reach {
    match (named, role, axis) {
        (true, Role::Shared | Role::Finger | Role::Hand, Axis::Bend | Axis::Press | Axis::Slide) => Reach::Named,
        (false, Role::Finger, Axis::Bend | Axis::Press | Axis::Slide) => Reach::Channel,
        (false, Role::Shared, Axis::Press | Axis::Slide) => Reach::Channel,
        (false, Role::Hand, Axis::Press | Axis::Slide) => Reach::Hand,
        (false, Role::Shared | Role::Hand, Axis::Bend) => Reach::All,
    }
}

/// Whether a note is followed
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Life {
    #[default]
    Unknown,
    Held,
    /// Released. It may still ring, so it is still followed
    Ringing,
}

/// What can happen to it
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Turn {
    /// The product is told that it was pressed
    Press,
    /// The product is told that it was released
    Lift,
    /// The finger moves
    Move,
    /// The same finger begins another note. Its channel belongs to that one now
    Leave,
    /// Playback stops, the position jumps, or Bypass takes full effect
    Forget,
}

/// What to do with its values
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Act {
    Nothing,
    /// Begin where its channel and its hand are now
    Begin,
    /// Go there in 5 ms
    Glide,
}

pub(crate) const fn next(life: Life, turn: Turn) -> (Life, Act) {
    match (turn, life) {
        (Turn::Press, Life::Unknown | Life::Held | Life::Ringing) => (Life::Held, Act::Begin),
        (Turn::Lift, Life::Held | Life::Ringing) => (Life::Ringing, Act::Nothing),
        (Turn::Move, Life::Held | Life::Ringing) => (life, Act::Glide),
        (Turn::Lift | Turn::Move | Turn::Leave, Life::Unknown) => (Life::Unknown, Act::Nothing),
        (Turn::Leave, Life::Held) => (Life::Held, Act::Nothing),
        (Turn::Leave, Life::Ringing) => (Life::Unknown, Act::Nothing), // it rings out the way it is
        (Turn::Forget, Life::Unknown | Life::Held | Life::Ringing) => (Life::Unknown, Act::Nothing),
    }
}

// ---- which channel is what ----

/// How many channels belong to fingers. The low hand has channel 1 for itself and its fingers from 2 up, the high hand has 16 and from 15 down
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Hands {
    pub low: u8,
    pub high: u8,
}
impl Hands {
    /// Channels count from 0 here
    pub(crate) const fn role(self, channel: u8) -> Role {
        match channel {
            0 if self.low > 0 => Role::Hand,
            15 if self.high > 0 => Role::Hand,
            c if c > 0 && c <= self.low => Role::Finger,
            c if c < 15 && c + self.high >= 15 => Role::Finger,
            _ => Role::Shared,
        }
    }
    fn is_low(self, channel: u8) -> bool {
        channel <= self.low
    }
    /// The instrument says how many fingers a hand has. If the two hands need more channels than there are, the other one gets smaller
    pub(crate) fn set(self, channel: u8, count: u8) -> Self {
        let count = count.min(15);
        let rest = 14_u8.saturating_sub(count);
        match channel {
            0 => Hands { low: count, high: self.high.min(rest) },
            15 => Hands { low: self.low.min(rest), high: count },
            _ => self,
        }
    }
}

// ---- the notes that are followed ----

#[derive(Clone, Copy, Default)]
struct Slot {
    life: Life,
    key: u8,
    channel: u8,
    id: i32,         // the number the host gave it. Less than 0 if it has none
    born: u32,
    is_told: bool,   // the product knows that it began
    is_moving: bool,
    own: [f32; 3],   // what was said to this note by name
    now: [Glide; 3],
}

/// All values are in the order of [`Axis`]: semitones, 0 to 1, −1 to 1
pub(crate) struct Touches {
    slots: [Slot; MOST],
    born: u32,
    is_moving: bool,
    hands: Hands,
    spans: [f32; 2],               // of the fingers of the low and of the high hand
    channels: [[f32; 3]; CHANNELS], // what was said to a whole channel
    chosen: [[u8; 2]; CHANNELS],   // which setting (RPN) the next value on this channel is for
}

const NONE: [u8; 2] = [127, 127];

impl Touches {
    pub(crate) fn new() -> Self {
        Touches {
            slots: [Slot::default(); MOST], born: 0, is_moving: false, hands: Hands::default(), spans: [SPAN; 2],
            channels: [[0.0; 3]; CHANNELS], chosen: [NONE; CHANNELS],
        }
    }

    /// A note that is about to be told to the product. `id` is its number at the host
    pub(crate) fn tell(&mut self, note: &Note, id: i32) {
        let turn = if note.on { Turn::Press } else { Turn::Lift };
        let known = self.slots.iter().position(|slot| slot.life != Life::Unknown && slot.key == note.key && slot.channel == note.channel);
        let i = match known {
            Some(i) => i,
            None if !note.on => return,
            // a free one first, then the one released first, then the oldest
            None => {
                let age = |slot: &Slot| self.born.wrapping_sub(slot.born);
                let order = |slot: &Slot| (slot.life == Life::Unknown, slot.life == Life::Ringing, age(slot));
                (0..MOST).max_by_key(|i| order(&self.slots[*i])).unwrap_or(0)
            }
        };
        if note.on && self.hands.role(note.channel) == Role::Finger {
            for slot in self.slots.iter_mut().filter(|slot| slot.channel == note.channel && slot.key != note.key) {
                slot.life = next(slot.life, Turn::Leave).0;
                slot.is_moving &= slot.life != Life::Unknown;
            }
        }
        let (life, act) = next(if known.is_some() { self.slots[i].life } else { Life::Unknown }, turn);
        self.slots[i].life = life;
        if act == Act::Begin {
            self.born = self.born.wrapping_add(1);
            self.slots[i] = Slot { life, key: note.key, channel: note.channel, id, born: self.born, ..Slot::default() };
            self.settle(i);
        }
    }
    /// Its values as they are now. From here on, they move without steps
    pub(crate) fn fill(&mut self, note: &mut Note) {
        if let Some(slot) = self.slots.iter_mut().find(|slot| slot.life != Life::Unknown && slot.key == note.key && slot.channel == note.channel) {
            slot.is_told = true;
            [note.bend, note.press, note.slide] = slot.now.map(|x| x.at(0));
        }
    }

    pub(crate) fn is_moving(&self) -> bool {
        self.is_moving
    }

    /// Whether the message is also for the pitch bend and the wheel of the whole product
    pub(crate) fn take(&mut self, message: Message, rate: f64) -> bool {
        match message {
            Message::Bend { channel, to } => {
                let hands = self.hands;
                let span = self.spans[usize::from(!hands.is_low(channel))];
                return self.lean(channel, Axis::Bend, to * span, rate);
            }
            Message::Lean { channel, axis, to } => {
                self.lean(channel, axis, to, rate);
            }
            Message::Move { channel, key, id, axis, to } => {
                let to = within(axis, to);
                self.each(rate, |slot| {
                    let is_meant = channel.is_none_or(|c| c == slot.channel) && key.is_none_or(|k| k == slot.key) && id.is_none_or(|id| id == slot.id);
                    if is_meant {
                        slot.own[axis as usize] = to;
                    }
                    is_meant
                });
            }
            Message::Calm { channel } => {
                self.channels[usize::from(channel & 15)] = [0.0; 3];
                self.each(rate, |slot| {
                    if slot.channel == channel {
                        slot.own = [0.0; 3];
                    }
                    true
                });
            }
            Message::Set { channel, control, to } => self.set(channel, control, to, rate),
            Message::Select { .. } | Message::On { .. } | Message::Off { .. } | Message::Cut { .. } | Message::Pedal { .. } | Message::Wheel { .. } => {}
        }
        matches!(message, Message::Calm { .. } | Message::Wheel { .. })
    }

    /// Something was said to a whole channel. True if it is for the whole product
    fn lean(&mut self, channel: u8, axis: Axis, to: f32, rate: f64) -> bool {
        let channel = channel & 15;
        let hands = self.hands;
        let whom = reach(axis, hands.role(channel), false);
        if whom == Reach::All {
            return true;
        }
        self.channels[usize::from(channel)][axis as usize] = within(axis, to);
        self.each(rate, |slot| match whom {
            Reach::Channel => slot.channel == channel,
            Reach::Hand => hands.role(slot.channel) != Role::Shared && hands.is_low(slot.channel) == hands.is_low(channel),
            Reach::Named | Reach::All => false,
        });
        false
    }

    /// RPN: which setting is meant comes first (controllers 101 and 100), then its value (6)
    fn set(&mut self, channel: u8, control: u8, to: u8, rate: f64) {
        let at = usize::from(channel & 15);
        match (control, self.chosen[at]) {
            (101, _) => self.chosen[at][0] = to,
            (100, _) => self.chosen[at][1] = to,
            // how far the pitch bend reaches. It holds for all fingers of the hand
            (6, [0, 0]) if self.hands.role(channel) == Role::Finger => self.spans[usize::from(!self.hands.is_low(channel))] = f32::from(to.min(96)),
            // how many fingers a hand has. Everything begins anew
            (6, [0, 6]) if channel == 0 || channel == 15 => {
                self.hands = self.hands.set(channel, to);
                (self.spans, self.channels) = ([SPAN; 2], [[0.0; 3]; CHANNELS]);
                self.each(rate, |slot| {
                    slot.own = [0.0; 3];
                    true
                });
            }
            _ => {}
        }
    }

    /// Where a note is going: what was said to it, to its channel and to its hand, together
    fn goal(&self, slot: &Slot) -> [f32; 3] {
        let mut goal = slot.own;
        let channel = self.channels[usize::from(slot.channel & 15)];
        let hand = match self.hands.role(slot.channel) {
            Role::Finger => self.channels[if self.hands.is_low(slot.channel) { 0 } else { 15 }],
            Role::Shared | Role::Hand => [0.0; 3],
        };
        for (axis, goal) in [Axis::Bend, Axis::Press, Axis::Slide].into_iter().zip(&mut goal) {
            *goal = within(axis, *goal + channel[axis as usize] + hand[axis as usize]);
        }
        goal
    }
    fn settle(&mut self, i: usize) {
        let goal = self.goal(&self.slots[i]);
        for (now, goal) in self.slots[i].now.iter_mut().zip(goal) {
            *now = Glide::still(goal);
        }
    }
    /// Sends the notes for which `is_meant` is true to where they should be now
    fn each(&mut self, rate: f64, mut is_meant: impl FnMut(&mut Slot) -> bool) {
        for i in 0..MOST {
            let act = next(self.slots[i].life, Turn::Move).1;
            if act != Act::Glide || !is_meant(&mut self.slots[i]) {
                continue;
            }
            if !self.slots[i].is_told {
                self.settle(i); // it has not made a sound yet, so there is nothing to move from
                continue;
            }
            let goal = self.goal(&self.slots[i]);
            let slot = &mut self.slots[i];
            for (now, goal) in slot.now.iter_mut().zip(goal) {
                if now.goal() != goal {
                    now.go(goal, rate);
                    (slot.is_moving, self.is_moving) = (true, true);
                }
            }
        }
    }

    /// Once in every grid cell, before `control()`. Tells about each note that has moved
    #[inline]
    pub(crate) fn step(&mut self, mut tell: impl FnMut(&Touch)) {
        if !self.is_moving {
            return;
        }
        self.is_moving = false;
        for slot in self.slots.iter_mut().filter(|slot| slot.is_moving) {
            slot.now.iter_mut().for_each(|x| x.pass(GRID));
            slot.is_moving = slot.now.iter().any(|x| !x.is_there());
            self.is_moving |= slot.is_moving;
            let [bend, press, slide] = slot.now.map(|x| x.at(0));
            tell(&Touch { key: slot.key, channel: slot.channel, bend, press, slide });
        }
    }

    /// Forgets the notes. What the channels are for stays, because the instrument says it only once
    pub(crate) fn forget(&mut self) {
        self.slots.iter_mut().for_each(|slot| *slot = Slot { life: next(slot.life, Turn::Forget).0, ..Slot::default() });
        (self.is_moving, self.born) = (false, 0);
    }
    /// Playback begins somewhere else: every finger is taken to be at rest
    pub(crate) fn rest(&mut self) {
        self.channels = [[0.0; 3]; CHANNELS];
    }
}

/// NaN becomes 0
fn within(axis: Axis, x: f32) -> f32 {
    let (low, high) = match axis {
        Axis::Bend => (-120.0, 120.0),
        Axis::Press => (0.0, 1.0),
        Axis::Slide => (-1.0, 1.0),
    };
    if x.is_nan() { 0.0 } else { x.clamp(low, high) }
}
