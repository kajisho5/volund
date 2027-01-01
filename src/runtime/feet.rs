//! Hands the pedals themselves to a product that asks for them, with the moment a finger really leaves its key (docs/spec.md 5.6).
//! Only in products with `audio.pedals`. In the others [`super::keys`] takes care of the sustain pedal, and nobody hears of the rest

use super::keys::Message;
use crate::effect::{Cut, Note, Pedal, PedalKind};

const CHANNELS: usize = 16;
const KINDS: [PedalKind; 3] = [PedalKind::Sustain, PedalKind::Sostenuto, PedalKind::Soft];

/// What waits to reach the product before the next sample, in the order of arrival
#[derive(Clone, Copy, Debug)]
pub(crate) enum Said {
    Note(Note),
    Pedal(Pedal),
    Cut(Cut),
}

/// How deep each pedal is, in the steps of MIDI
type Depths = [[u8; KINDS.len()]; CHANNELS];

#[derive(Default)]
pub(crate) struct Feet {
    now: Depths,
    told: Depths, // what the product has heard. It differs only while something waits
}

fn pedal(channel: usize, kind: usize, depth: u8) -> Pedal {
    Pedal { kind: KINDS[kind], depth: f32::from(depth) / 127.0, channel: channel as u8 }
}

impl Feet {
    /// Says only what changes. All of them are up after a stop and after a reset of the controllers
    pub(crate) fn take(&mut self, message: Message, mut say: impl FnMut(Said)) {
        match message {
            Message::Pedal { channel, kind, to } => self.go(channel, kind, to, say),
            Message::Calm { channel } => KINDS.iter().for_each(|&kind| self.go(channel, kind, 0, &mut say)),
            Message::Cut { channel, key } => say(Said::Cut(Cut { channel, key })),
            _ => {}
        }
    }
    fn go(&mut self, channel: u8, kind: PedalKind, to: u8, mut say: impl FnMut(Said)) {
        let (channel, kind) = (usize::from(channel & 15), kind as usize);
        if std::mem::replace(&mut self.now[channel][kind], to) != to {
            say(Said::Pedal(pedal(channel, kind, to)));
        }
    }
    /// It has reached the product
    pub(crate) fn heard(&mut self, pedal: &Pedal) {
        self.told[usize::from(pedal.channel)][pedal.kind as usize] = (pedal.depth * 127.0).round() as u8;
    }
    /// The product does not hear what still waits. It begins anew before it sounds again, and is told then
    pub(crate) fn drop_waiting(&mut self) {
        self.told = self.now;
    }
    /// The product has begun anew, with every pedal up. Tells it which ones are down
    pub(crate) fn tell_again(&self, mut tell: impl FnMut(&Pedal)) {
        for (channel, depths) in self.told.iter().enumerate() {
            depths.iter().enumerate().filter(|(_, depth)| **depth != 0).for_each(|(kind, &depth)| tell(&pedal(channel, kind, depth)));
        }
    }
    /// How many channels have a pedal down that keeps notes sounding. As long as there is one, the product may sound without a key
    pub(crate) fn holding(&self) -> u32 {
        self.now.iter().filter(|[sustain, sostenuto, _]| sustain | sostenuto != 0).count() as u32
    }
}
