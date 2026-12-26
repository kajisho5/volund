//! The product, played by the sound device of the computer. The same `Instance` as in every plug-in format, so it sounds the same as in a DAW

use crate::effect::{MAX_CHANNELS, Transport};
use crate::formats::Unit;
use crate::runtime::denormals::NoDenormals;
use crate::runtime::engine::{Io, Place};
use crate::runtime::instance::{Instance, Product, Stage, catch_panics, shielded};
use crate::runtime::keys::Message;
use crate::runtime::struck::{Played, Struck};
use std::iter::from_fn;
use std::time::Instant;

/// Left and right at one moment. A device with one channel gives the same to both, and plays the middle of both
pub(crate) type Both = [f32; 2];

/// The most samples that are computed at once. A longer block of the device is computed in several goes
const MOST: usize = 1024;

/// The tempo of a product that follows one. There is no song here that would have its own
const TEMPO: f64 = 120.0;

/// The time of a note, counted in this from the start of the program. In 32 bits that is 119 hours; after that, notes begin at the start of a block
const TICKS: f64 = 10_000.0;

pub(crate) struct Player {
    unit: Unit<Own>,
    struck: Struck,
    begun: Instant,
}

/// What only the audio thread uses
pub(crate) struct Own {
    played: Played,
    sound: [[Vec<f32>; MAX_CHANNELS]; 2], // the input and the output
    last: u32,                            // when the last block began
}

impl Player {
    pub(crate) fn new(product: Product) -> Self {
        catch_panics();
        let notes = product.info.notes;
        let line = || std::array::from_fn(|_| vec![0.0; MOST]);
        let own = |_: &Instance| Own { played: Struck::list(notes), sound: [line(), line()], last: 0 };
        Player { unit: Unit::new(product, own), struck: Struck::new(notes), begun: Instant::now() }
    }
    pub(crate) fn it(&self) -> &Instance {
        &self.unit.it
    }

    // ---- From the main thread ----

    /// Starts, or starts anew at another rate or because the product asked for it. false if it cannot: `Instance::report()` tells why
    pub(crate) fn start(&self, rate: f64) -> bool {
        let Some(mut sound) = self.unit.room.enter() else { return false };
        self.it().deactivate(&mut sound.stage);
        self.struck.clear();
        self.it().activate(&mut sound.stage, rate)
    }
    pub(crate) fn stop(&self) {
        self.unit.stop();
    }

    // ---- From the thread of a MIDI device ----

    pub(crate) fn strike(&self, message: Message) {
        self.strike_at(self.now(), message);
    }
    pub(crate) fn strike_at(&self, time: u32, message: Message) {
        if self.it().info().notes {
            self.struck.push(time, message);
        }
    }
    /// Of the MIDI devices that are open, those that are still plugged in stay. Nobody can let go of the keys of the others any more, so all
    /// notes end
    pub(crate) fn unplug<T>(&self, open: &mut Vec<T>, is_there: impl FnMut(&T) -> bool) {
        let before = open.len();
        open.retain(is_there);
        if open.len() < before {
            self.strike(Message::Cut { channel: None, key: None });
        }
    }
    fn now(&self) -> u32 {
        (self.begun.elapsed().as_secs_f64() * TICKS) as u32 // stays at the largest number once it is reached
    }

    // ---- From the audio thread ----

    /// Computes one block. `read` tells the input at a sample, and `write` takes the output. Silence if the product cannot sound
    pub(crate) fn play(&self, frames: usize, read: impl Fn(usize) -> Both, write: impl FnMut(usize, Both)) {
        self.play_at(self.now(), frames, read, write);
    }
    pub(crate) fn play_at(&self, now: u32, frames: usize, read: impl Fn(usize) -> Both, mut write: impl FnMut(usize, Both)) {
        let has_sounded = match self.unit.room.try_enter() {
            Some(mut sound) if self.it().is_active() => {
                let (stage, own) = sound.both();
                let done = shielded(|| self.render(stage, own, now, frames, &read, &mut write));
                if done.is_err() {
                    self.it().fail(stage);
                }
                done.is_ok()
            }
            _ => false,
        };
        if !has_sounded {
            (0..frames).for_each(|i| write(i, [0.0; 2]));
        }
    }

    fn render(&self, stage: &mut Stage, own: &mut Own, now: u32, frames: usize, read: &impl Fn(usize) -> Both, write: &mut impl FnMut(usize, Both)) {
        let _guard = NoDenormals::new();
        let it = self.it();
        let channels = it.main_channels();
        let Own { played, sound: [input, output], last } = own;
        // What was played while the last block sounded is played now, at the same distance from the start: always late by one block, and never uneven
        self.struck.take(played);
        let since = std::mem::replace(last, now);
        let samples = stage.rate() / TICKS;
        let place = |time: u32| ((f64::from(time.saturating_sub(since)) * samples) as usize).min(frames.saturating_sub(1));
        let mut played = played.drain(..).map(|(time, _, message)| (place(time), message)).peekable();

        let transport = Transport { tempo: TEMPO, ..Transport::default() };
        for from in (0..frames).step_by(MOST) {
            let count = (frames - from).min(MOST);
            for i in 0..count {
                let x = read(from + i);
                input.iter_mut().zip(x).for_each(|(to, x)| to[i] = x);
            }
            stage.begin(it, count);
            stage.place(&Place { transport, ..Place::default() });
            let (ins, outs) = (input.each_ref().map(|x| x.as_ptr()), output.each_mut().map(|x| x.as_mut_ptr()));
            // SAFETY: each of them has MOST samples, they are all different, and nothing else uses them while io is there
            let io = unsafe { Io::new(&ins[..channels], &[], &outs[..channels]) };
            let mut at = 0;
            let mut run = |stage: &mut Stage, to: usize| {
                while at < to {
                    at = stage.run(&io, at, to);
                }
            };
            for (time, message) in from_fn(|| played.next_if(|note| note.0 < from + count)) {
                run(stage, time - from);
                stage.note(message);
            }
            run(stage, count);
            stage.end(it);
            for i in 0..count {
                write(from + i, [output[0][i], output[channels - 1][i]]);
            }
        }
        if stage.has_writes() {
            stage.send_writes(it, false, |_, _| true); // the window looks at the values by itself, and nobody else needs to know
        }
    }
}

/// The messages in bytes that came from a MIDI device all at once. What is not for one channel is left out: the clock, and long messages of a maker
#[cfg(any(test, target_os = "macos"))]
pub(crate) fn messages(bytes: &[u8]) -> impl Iterator<Item = Message> {
    let mut rest = bytes.iter().copied().filter(|x| *x < 0xf8).peekable(); // those from 0xF8 on are one byte long, and may be in the middle of another message
    from_fn(move || {
        loop {
            let status = rest.next()?;
            if !(0x80..0xf0).contains(&status) {
                continue;
            }
            let long = !matches!(status >> 4, 0xc | 0xd);
            let mut value = || rest.next_if(|x| *x < 0x80);
            let whole = value().and_then(|a| if long { value().map(|b| [status, a, b]) } else { Some([status, a, 0]) });
            if let Some(message) = whole.and_then(Message::from_midi) {
                return Some(message);
            }
        }
    })
}

/// What a device with this many channels says at one moment, as left and right
#[inline]
pub(crate) fn heard(of: &[f32]) -> Both {
    match *of {
        [] => [0.0; 2],
        [x] => [x; 2],
        [left, right, ..] => [left, right],
    }
}
/// The other way round. The channels after the second stay silent
#[inline]
pub(crate) fn spoken([left, right]: Both, to: &mut [f32]) {
    match to {
        [] => {}
        [x] => *x = 0.5 * (left + right),
        [a, b, rest @ ..] => {
            (*a, *b) = (left, right);
            rest.fill(0.0);
        }
    }
}
