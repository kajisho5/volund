//! Parts for instruments: spreading notes over voices, how a note comes and goes, oscillators

use crate::effect::{MAX_CHANNELS, Note, Setup, Touch};
use std::f32::consts::TAU;

/// The sound of one key. Write one of these, and [`Voices`] takes care of the chords
pub trait Voice: Default + Send + 'static {
    /// Before the sound starts. Buffers whose length depends on the sample rate come here
    fn prepare(&mut self, _s: &Setup) {}
    /// A key was pressed. Voices are used again and again, so put everything back to the beginning and leave nothing of the last sound
    fn start(&mut self, note: &Note);
    /// Where the finger is on this key: right after `start()`, and then whenever it moves (`audio.mpe`)
    fn touch(&mut self, _touch: &Touch) {}
    /// The key was released
    fn release(&mut self);
    /// 1 sample. Left and right
    fn next(&mut self) -> [f32; MAX_CHANNELS];
    /// Nothing left to hear
    fn done(&self) -> bool;
}

/// Spreads notes over up to `N` voices. When there are not enough, the oldest released voice gives way
pub struct Voices<V, const N: usize> {
    seats: [Seat<V>; N],
    turn: u32,
    left: [f32; MAX_CHANNELS], // the last level of a voice that gave way. Brought back to 0 quickly, so that it does not click
    fall: f32,
}
#[derive(Default)]
struct Seat<V> {
    voice: V,
    key: u8,
    channel: u8,
    held: bool,
    busy: bool,
    born: u32,
    last: [f32; MAX_CHANNELS],
}
impl<V: Voice, const N: usize> Default for Voices<V, N> {
    fn default() -> Self {
        Voices { seats: std::array::from_fn(|_| Seat::default()), turn: 0, left: [0.0; MAX_CHANNELS], fall: 0.0 }
    }
}
impl<V: Voice, const N: usize> Voices<V, N> {
    /// Call before the sound starts
    pub fn prepare(&mut self, s: &Setup) {
        self.fall = (-1.0 / (0.003 * s.rate as f32)).exp();
        self.seats.iter_mut().for_each(|seat| seat.voice.prepare(s));
    }
    /// Silences everything
    pub fn reset(&mut self) {
        // Forget the ages, too. Otherwise the next seat picked differs, the order of adding differs, and the last digit does not match the time before
        self.seats.iter_mut().for_each(|seat| (seat.busy, seat.held, seat.born) = (false, false, 0));
        (self.turn, self.left) = (0, [0.0; MAX_CHANNELS]);
    }
    /// Hands over a note that arrived. Call it from the product's `note()`. Returns the voice that just started, so give it the values of the knobs
    pub fn play(&mut self, note: &Note) -> Option<&mut V> {
        for seat in self.seats.iter_mut().filter(|seat| seat.held && seat.key == note.key && seat.channel == note.channel) {
            seat.held = false;
            seat.voice.release();
        }
        if !note.on {
            return None;
        }
        self.turn = self.turn.wrapping_add(1);
        let now = self.turn;
        // A free seat first, then the oldest released one, then the oldest one
        let seat = self.seats.iter_mut().max_by_key(|seat| (!seat.busy, !seat.held, now.wrapping_sub(seat.born)))?;
        if seat.busy {
            (0..MAX_CHANNELS).for_each(|c| self.left[c] += seat.last[c]);
        }
        (seat.key, seat.channel, seat.held, seat.busy, seat.born) = (note.key, note.channel, true, true, now);
        seat.voice.start(note);
        seat.voice.touch(&Touch { key: note.key, channel: note.channel, bend: note.bend, press: note.press, slide: note.slide });
        Some(&mut seat.voice)
    }
    /// A finger moved. Call it from the product's `touch()`. It goes to the latest voice of that key, also while it rings after the release
    pub fn touch(&mut self, touch: &Touch) {
        let now = self.turn;
        let seats = self.seats.iter_mut().filter(|seat| seat.busy && seat.key == touch.key && seat.channel == touch.channel);
        if let Some(seat) = seats.min_by_key(|seat| now.wrapping_sub(seat.born)) {
            seat.voice.touch(touch);
        }
    }
    /// For every voice that is sounding. Use it in `control()` to hand over the settings
    pub fn each(&mut self, mut to: impl FnMut(&mut V)) {
        self.seats.iter_mut().filter(|seat| seat.busy).for_each(|seat| to(&mut seat.voice));
    }
    /// 1 sample of all voices added up
    #[inline]
    #[expect(clippy::should_implement_trait, reason = "called the same way as the other parts. It has no end")]
    pub fn next(&mut self) -> [f32; MAX_CHANNELS] {
        let mut sum = self.left;
        self.left = self.left.map(|x| x * self.fall);
        for seat in self.seats.iter_mut().filter(|seat| seat.busy) {
            seat.last = seat.voice.next();
            (0..MAX_CHANNELS).for_each(|c| sum[c] += seat.last[c]);
            seat.busy = !seat.voice.done();
        }
        sum
    }
}

/// How a note comes and goes (ADSR)
#[derive(Clone, Copy, Debug, Default)]
pub struct Envelope {
    rate: f32,
    up: f32,
    down: f32,
    hold: f32,
    end: f32,
    at: f32,
    rising: bool,
    held: bool,
}
impl Envelope {
    /// Call before the sound starts
    pub fn prepare(&mut self, s: &Setup) {
        self.rate = s.rate as f32;
    }
    /// The attack, the decay and the length after the release are in milliseconds. `hold` is the level it settles at while the key is down (0 to 1)
    pub fn set(&mut self, attack: f32, decay: f32, hold: f32, release: f32) {
        let pull = |ms: f32, times: f32| 1.0 - (-times / (ms.max(0.1) * 0.001 * self.rate)).exp();
        (self.up, self.down, self.hold, self.end) = (pull(attack, 1.6), pull(decay, 4.6), hold, pull(release, 4.6));
    }
    /// The key was pressed
    pub fn start(&mut self) {
        (self.rising, self.held) = (true, true);
    }
    /// The key was released
    pub fn release(&mut self) {
        (self.rising, self.held) = (false, false);
    }
    /// Clears it
    pub fn reset(&mut self) {
        (self.at, self.rising, self.held) = (0.0, false, false);
    }
    /// Advances by 1 sample. 0 to 1
    #[inline]
    #[expect(clippy::should_implement_trait, reason = "called the same way as the other parts. It has no end")]
    pub fn next(&mut self) -> f32 {
        if self.rising {
            // It aims for 1.25 and stops at 1, which gives a rounded attack
            self.at += (1.25 - self.at) * self.up;
            if self.at >= 1.0 {
                (self.at, self.rising) = (1.0, false);
            }
        } else if self.held {
            self.at += (self.hold - self.at) * self.down;
        } else {
            self.at -= self.at * self.end;
        }
        self.at
    }
    /// The level now. Does not advance
    #[inline]
    pub fn now(&self) -> f32 {
        self.at
    }
    /// Nothing left to hear
    pub fn done(&self) -> bool {
        !self.rising && self.at < 1e-4
    }
}

/// A wave that keeps turning at its pitch. 1 is one turn
#[derive(Clone, Copy, Debug, Default)]
pub struct Osc {
    turn: f32,
}
impl Osc {
    /// Where it starts (0 to 1)
    pub fn new(turn: f32) -> Self {
        Osc { turn }
    }
    #[inline]
    fn go(&mut self, step: f32) -> f32 {
        let turn = self.turn;
        self.turn += step;
        self.turn -= self.turn.floor();
        turn
    }
    /// A smooth wave. `bend` shifts the position (1 is one turn)
    #[inline]
    pub fn sine(&mut self, step: f32, bend: f32) -> f32 {
        ((self.go(step) + bend) * TAU).sin()
    }
    /// A saw wave. The corners are rounded to hold down the aliasing
    #[inline]
    pub fn saw(&mut self, step: f32) -> f32 {
        let turn = self.go(step);
        2.0 * turn - 1.0 - corner(turn, step)
    }
    /// A square wave
    #[inline]
    pub fn square(&mut self, step: f32) -> f32 {
        let turn = self.go(step);
        let half = if turn < 0.5 { turn + 0.5 } else { turn - 0.5 };
        (if turn < 0.5 { 1.0 } else { -1.0 }) + corner(turn, step) - corner(half, step)
    }
}
#[inline]
fn corner(turn: f32, step: f32) -> f32 {
    if turn < step {
        let x = turn / step;
        2.0 * x - x * x - 1.0
    } else if turn > 1.0 - step {
        let x = (turn - 1.0) / step;
        x * x + 2.0 * x + 1.0
    } else {
        0.0
    }
}
