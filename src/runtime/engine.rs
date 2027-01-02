//! The part that runs on the audio thread: the grid, the rests, the common frame (docs/spec.md, chapter 7)

use crate::effect::{GRID, MAX_CHANNELS, Transport};
use crate::glue::{PluginInfo, Reading};
use crate::memory::NoMemory;
use crate::runtime::core::{Core, Fresh, Lanes};
use crate::runtime::frame::Frame;
use crate::runtime::feet::{Feet, Said};
use crate::runtime::keys::{Event, Keys, Message, Wheels};
use super::touch::Touches;
use crate::runtime::ports::{Further, Heard, Ports};
use crate::runtime::reels::NOWHERE;
use crate::runtime::replay::{Plan, Replay, Rest, Rows, Use, WORTH};
use crate::runtime::rest::{self, Do, State, Turn};
use crate::runtime::samples::{LOUD, average, bits_of, copy_bits, has_broken, read_bits, remove_broken};
use crate::runtime::vault::Chest;
use crate::wave::Wave;
use crate::runtime::wire::Wire;
use std::cell::Cell;
use std::sync::Arc;

const FOREVER: f64 = 3600.0; // a tail longer than this "goes on forever"
const FARTHEST: u64 = 1 << 60; // larger than any possible position in the song
const FAR_BEAT: f64 = 1.0e9; // the same, in beats
const LONGEST_LATENCY: f64 = 10.0; // seconds
const SILENCE: [f32; GRID] = [0.0; GRID];
const NOTES: usize = 512; // how many notes can pile up within one sample
const MOST: usize = 2048 + 3; // the most that can come out of one message (when every key is released, and then the sound is cut or three pedals go up)
const NEAR_BAR: f64 = 1.0e-6; // errors in the computing can put it slightly before the start of a bar (beats)

/// The places of the sound of one block, handed over by the host. One pointer per channel, null where there is none
pub(crate) struct Io<'a> {
    input: &'a [*const f32],
    side: &'a [*const f32],
    output: &'a [*mut f32],
    further: Option<&'a Further>, // the outputs and the side-chains after the first ones
}

impl<'a> Io<'a> {
    /// # Safety
    /// The pointers that are not null can be read (those in `output` can be written) over the whole range given to `Engine::run()` with this `Io`.
    /// The places in `output` do not overlap each other. `input` and `output` may be the same place
    pub(crate) unsafe fn new(input: &'a [*const f32], side: &'a [*const f32], output: &'a [*mut f32]) -> Self {
        Io { input, side, output, further: None }
    }
    /// The same, with the outputs and the side-chains after the first one
    ///
    /// # Safety
    /// As for `new()`. The places of all outputs, those in `output` included, do not overlap each other
    pub(crate) unsafe fn with(self, further: Option<&'a Further>) -> Self {
        Io { further, ..self }
    }

    /// `frames` samples of the output, from `at`
    ///
    /// # Safety
    /// Within the range promised in `new()`, and never borrowing the same place twice at once
    #[inline]
    unsafe fn out<'b>(&self, channel: usize, at: usize, frames: usize) -> Option<&'b mut [f32]>
    where
        'a: 'b,
    {
        let x = *self.output.get(channel)?;
        // SAFETY: as the caller promised
        (!x.is_null()).then(|| unsafe { std::slice::from_raw_parts_mut(x.add(at), frames) })
    }
}

/// The position in the song, as told by the host
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Place {
    pub transport: Transport,
    pub sample: Option<i64>, // samples counted from the start of the song
    pub has_bar: bool,       // whether transport.bar is known
}

/// Why the sound cannot start
#[derive(Debug)]
pub(crate) enum Trouble {
    NoMemory,
    TooLate, // latency() is too long
}

impl From<NoMemory> for Trouble {
    fn from(_: NoMemory) -> Self {
        Trouble::NoMemory
    }
}

/// Where a knob belongs
#[derive(Clone, Copy)]
enum Home {
    Effect(usize),
    Frame(usize),
}

/// For a product with more outputs or side-chains
struct More {
    heard: Box<[Heard]>, // the side-chains after the first one, as they arrived in this cell
    connected: u32,      // one bit each
    waste: Box<[Heard]>, // one for each output after the first one. For sound that nobody hears
    open: u32,           // those that the host has switched on. One bit each
}

#[repr(C, align(64))]
struct Spare([[f32; GRID]; MAX_CHANNELS]);

pub(crate) struct Engine {
    core: Core,
    frame: Frame,
    homes: Vec<Home>,
    params: Vec<usize>, // which parameter of the whole each knob of the product is
    sidechain: bool,
    can_replay: bool,
    plan: Plan,

    rate: f64,
    beats_per_sample: f64,
    channels: usize,
    phase: usize,
    quiet: u32,
    state: State,
    grid_quiet: bool,
    side_on: bool,
    sounded: bool,
    broken: bool,  // the product gave a broken value. Silent until the start of the next cell
    cut: bool,     // the song position jumped. Even in the middle of a cell, a new cell starts with the next sample
    placed: bool,  // whether the song position is known
    trusted: bool, // whether it can be trusted
    bar: f64,      // the length of one bar (beats). A very large number if the start of the bar is not known
    song: i64,     // the position of the next sample in the song
    count: i64,    // the number of the cell shown to the product when the song position is not known
    transport: Transport, // the values at the next sample
    stale: bool,          // the position shown to the product is far from the one above. All of it is copied at the start of the next cell
    tail: f64,
    tail_tempo: f64, // the tempo when tail was read
    faults: u32,

    rows: Rows, // the sound that came in this cell. When there is a replay, the one in it is used
    spare: Spare,
    replay: Option<Box<Replay>>, // the replay memory. Light products do not use it
    wire: Option<Arc<Wire>>,     // the wire that carries sound and values to the window
    watched: bool,               // whether the window watches this block
    lasts: bool,                 // whether this block has any length
    sends: bool,                 // whether the product sends notes
    sent: bool,                  // whether there are any that the host has not been told yet
    silent: bool,                // no sound comes out of the product, only notes. Then `sends` holds too, and with it `careful`
    more: Option<Box<More>>,     // only for products with more outputs or more side-chains
    careful: bool,               // whether the window watches, notes are sent, or there are more outputs or side-chains. Then there is something to look after in every cell
    drop: Option<usize>,         // the first of the readouts of gain reduction
    presses: Box<[u8]>,          // for each button, how many presses have not reached the product yet
    pressing: bool,              // whether there are any, or a finger moves on a key
    handed: bool,                // handed over in this cell
    keys: Option<Keys>,          // only for products that take notes
    touches: Option<Box<Touches>>, // only for products with audio.mpe
    feet: Option<Box<Feet>>,       // only for products with audio.pedals
    notes: Vec<Said>,            // notes that have not reached the product yet. They are handed over just before the next sample. The room is taken at the beginning
    noted: bool,                 // whether there are any
    sounding: u32,               // the number of keys whose release the product has not been told yet, and of notes it sent and has not released. While it is not 0, there is no rest
    #[cfg(test)]
    pub(crate) short: [u32; 2], // the cells done by the short path, and the cells passed without computing
}

const _: () = assert!(GRID.is_power_of_two()); // the two below are worked out with bit operations

/// Where the sample is in its cell, with the cells counted from the start of the song
#[inline]
fn in_grid(sample: i64) -> usize {
    sample as usize % GRID
}
/// The number of the cell, counted from the start of the song. Negative before the start
#[inline]
fn grid_of(sample: i64) -> i64 {
    sample >> GRID.ilog2()
}

impl Engine {
    pub(crate) fn new(info: &'static PluginInfo, body: Fresh) -> Self {
        let (mut core, mut frame) = (Core::new(body, info), Frame::new());
        let drop = info.readouts.iter().find(|r| matches!(r.reading, Reading::Drop { .. })).and_then(|r| r.reading.slot());
        let (mut homes, mut params) = (Vec::new(), Vec::new());
        for (i, p) in info.params.iter().enumerate() {
            homes.push(match p.slot {
                Some(slot) => {
                    params.push(i);
                    Home::Effect(core.add(p, slot))
                }
                None => Home::Frame(frame.add(p)),
            });
        }
        let has_more = !info.outputs.is_empty() || !info.sidechains.is_empty();
        let more = has_more.then(|| Box::new(More { heard: vec![[[0.0; GRID]; MAX_CHANNELS]; info.sidechains.len()].into(), connected: 0, waste: vec![[[0.0; GRID]; MAX_CHANNELS]; info.outputs.len()].into(), open: 0 }));
        Engine {
            core, frame, homes, params, sidechain: info.sidechain, can_replay: info.replay && !info.notes && !info.sends && info.saved.is_empty() && info.files.is_empty() && info.sidechains.is_empty(), plan: Plan::default(),
            rate: 48000.0, beats_per_sample: 0.0, channels: 2, phase: 0, quiet: 0, state: State::Running,
            grid_quiet: true, side_on: false, sounded: false, broken: false, cut: false, placed: false, trusted: true,
            bar: 0.0, song: 0, count: -1, transport: Transport::default(), stale: false, tail: 0.0, tail_tempo: 0.0, faults: 0,
            rows: Rows([[0.0; GRID]; MAX_CHANNELS * 2]), spare: Spare([[0.0; GRID]; MAX_CHANNELS]), replay: None,
            wire: None, watched: false, lasts: false, sends: info.sends, sent: false, silent: info.silent, more, careful: false, drop, presses: vec![0; info.actions.len()].into(), pressing: false, handed: false,
            keys: info.notes.then(Keys::new), touches: (info.notes && info.mpe).then(|| Box::new(Touches::new())), feet: (info.notes && info.pedals).then(Default::default), notes: Vec::with_capacity(if info.notes { NOTES + 1 + MOST } else { 0 }), noted: false, sounding: 0,
            #[cfg(test)]
            short: [0; 2],
        }
    }
    /// Carries sound and values to the window
    pub(crate) fn connect(&mut self, wire: Option<Arc<Wire>>) {
        self.wire = wire;
    }

    pub(crate) fn latency(&self) -> usize {
        self.core.latency()
    }
    /// Takes effect from the next prepare()
    pub(crate) fn plan(&mut self, plan: Plan) {
        self.plan = plan;
    }
    /// Measures the seconds one cell takes to compute, by passing test sound through.
    /// This can change what the product has learned and the like, so it is called only on an instance made for this
    pub(crate) fn weigh(&mut self) -> f64 {
        self.core.weigh(WORTH, self.sidechain)
    }
    /// None if it is not in use
    pub(crate) fn replay(&self) -> Option<&Replay> {
        self.replay.as_deref()
    }
    /// Seconds
    pub(crate) fn tail(&self) -> f64 {
        self.tail
    }
    /// Seconds
    pub(crate) fn memory(&self) -> f64 {
        self.core.memory()
    }
    /// How many samples to play after reset() until the sound is, to the last bit, the same as if it had played from the start of the song.
    /// None if nobody can promise that. With `moving`, also if knobs moved before. Notes that are held are not in the input, so there is no such number for a product with notes.
    /// Start at the start of a cell: the product is told the position in the song once in a cell, and in a cell that starts late it is another one
    pub(crate) fn history(&self, moving: bool) -> Option<usize> {
        if self.keys.is_some() || self.core.is_hurried() {
            return None;
        }
        let (own, frame) = (self.core.history()?, self.frame.history(moving)?);
        if moving { own.checked_add(frame.max((self.core.knobs.reach() + 2) * GRID)) } else { Some(own.max(frame)) }
    }
    /// How many times a broken value came out. Goes back to 0 once asked
    pub(crate) fn take_faults(&mut self) -> u32 {
        std::mem::take(&mut self.faults)
    }

    // ---- knobs ----

    /// Takes effect from the start of the next cell
    pub(crate) fn set(&mut self, param: usize, x: f64) {
        match self.homes[param] {
            Home::Effect(i) => self.core.inbox.set(i, x),
            Home::Frame(i) => self.frame.inbox.set(i, x),
        }
    }
    /// The part of the movement up to set() that the host sent as a line
    pub(crate) fn along(&mut self, param: usize, moved: f64, samples: f64) {
        match self.homes[param] {
            Home::Effect(i) => self.core.inbox.along(i, moved, samples),
            Home::Frame(i) => self.frame.inbox.along(i, moved, samples),
        }
    }
    /// For when a state is loaded. At the start of the next cell, takes these values without smoothing
    pub(crate) fn jump(&mut self, host_values: &[f64]) {
        for (home, x) in self.homes.iter().zip(host_values) {
            match *home {
                Home::Effect(i) => self.core.inbox.jump(i, *x),
                Home::Frame(i) => self.frame.inbox.jump(i, *x),
            }
        }
    }
    /// Shows the product numbers of [[saved]] that were loaded, from the next cell
    pub(crate) fn deliver(&mut self, all: &[f32]) {
        self.core.deliver(all);
    }
    /// The same for a sound that was chosen. Its knobs come on their own, and glide
    pub(crate) fn choose(&mut self, all: &[f32]) {
        self.core.choose(all);
    }
    /// Shows the product another recording, or none, from the next cell
    pub(crate) fn bring(&mut self, slot: usize, wave: Option<Wave>) {
        self.core.bring(slot, wave);
    }
    pub(crate) fn bring_now(&mut self) {
        self.core.bring_now();
    }
    /// The same, right now. For before prepare()
    pub(crate) fn fill(&mut self, all: &[f32]) {
        self.core.fill(all);
    }
    /// Whether the product kept something that is not in the vault yet
    pub(crate) fn has_unsaved(&self) -> bool {
        self.core.unsaved() != 0
    }
    /// Whether there is anything to tell after a block: a broken value, or something the product kept. One look for both, since every block asks
    #[inline]
    pub(crate) fn has_news(&self) -> bool {
        self.faults | self.core.unsaved() != 0
    }
    /// Puts it there. True if it differs from what was there
    pub(crate) fn drain(&mut self, chest: &mut Chest) -> bool {
        self.core.drain(chest)
    }
    /// Whether any of the values the product gave to write() is due now
    #[inline]
    pub(crate) fn has_writes(&self) -> bool {
        self.phase == 0 && self.core.has_writes()
    }
    /// Whether the product sent notes that the host has not been told yet
    #[inline]
    pub(crate) fn has_sent(&self) -> bool {
        self.sent
    }
    /// The product panicked. The notes it sent are released
    pub(crate) fn hang_up(&mut self) {
        if let Some(sender) = self.core.sender() {
            sender.forget();
            self.sent = sender.has_news();
        }
    }
    /// Tells them in the order of time: (samples from the start of the block, message)
    pub(crate) fn tell_sent(&mut self, say: impl FnMut(usize, Message)) {
        if let Some(sender) = self.core.sender() {
            sender.tell(say);
        }
        self.sent = false;
        self.count_sounding();
    }
    /// A value the product gave to write(): (which parameter, host value). None when there are no more
    pub(crate) fn next_write(&mut self) -> Option<(usize, f64)> {
        let (knob, x) = self.core.next_write()?;
        Some((self.params[knob], x))
    }

    // ---- buttons ----

    /// It was pressed. It reaches the product at the start of the next cell. Presses during a time without computing arrive at the next computing
    pub(crate) fn press(&mut self, button: usize) {
        self.presses[button] = self.presses[button].saturating_add(1);
        self.pressing = true;
    }
    pub(crate) fn heeded(&self) -> u32 {
        self.core.heeded()
    }
    /// The buttons that have not arrived yet. One bit each
    pub(crate) fn waiting(&self) -> u32 {
        self.presses.iter().enumerate().map(|(i, &n)| u32::from(n > 0) << i).sum()
    }
    /// Hands over the presses at the control() that comes right after, one of each. While remembered sound is returned, goes back to computing first.
    /// The movements on the keys go to the product here too
    #[cold]
    fn hand_over(&mut self) {
        if let Some(touches) = &mut self.touches {
            touches.step(|touch| self.core.touch(touch));
        }
        if let Some(replay) = &mut self.replay
            && !replay.come_back(&mut self.core)
        {
            return;
        }
        self.core.press(self.waiting());
        self.presses.iter_mut().for_each(|n| *n = n.saturating_sub(1));
        self.pressing = self.waiting() != 0 || self.touches.as_ref().is_some_and(|touches| touches.is_moving());
        self.handed = true;
    }

    // ---- notes ----

    /// Reaches the product just before the next sample
    pub(crate) fn note(&mut self, message: Message) {
        if self.keys.is_none() {
            return;
        }
        let is_for_all = self.touches.as_mut().is_none_or(|touches| {
            let is_for_all = touches.take(message, self.rate);
            self.pressing |= touches.is_moving();
            is_for_all
        });
        if is_for_all {
            self.core.wheels().take(message, self.rate);
        }
        if let Some(sender) = self.core.sender() {
            sender.hand_on(message);
        }
        if self.notes.len() > NOTES {
            self.tell_notes(); // this many never come within one sample. Even so, hand them over early so that none is lost
        }
        let bypass = self.state == State::Bypassed && !self.sends; // a product that sends notes lets them through during Bypass
        let Some(keys) = &mut self.keys else { return };
        // The keys are not told of the pedals then, so every release goes on right away
        let is_pedal = self.feet.is_some() && matches!(message, Message::Pedal { .. });
        let id = if let Message::On { id, .. } = message { id } else { -1 };
        if !is_pedal {
            keys.take(message, bypass, |note| {
                if let Some(touches) = &mut self.touches {
                    touches.tell(&note, id);
                }
                self.notes.push(Said::Note(note));
            });
        }
        if let Some(feet) = &mut self.feet {
            feet.take(message, |said| self.notes.push(said));
        }
        self.count_sounding();
        self.noted = !self.notes.is_empty();
        if self.watched {
            self.light();
        }
    }
    /// Shows the keys that are held in the window
    #[inline(never)]
    fn light(&self) {
        if let (Some(wire), Some(keys)) = (self.wire.as_ref().filter(|wire| wire.lights()), &self.keys) {
            wire.light(keys.held());
        }
    }
    fn count_sounding(&mut self) {
        let feet = self.feet.as_ref().filter(|_| self.state == State::Running).map_or(0, |feet| feet.holding());
        self.sounding = self.keys.as_ref().map_or(0, Keys::sounding) + self.core.sender().map_or(0, |sender| sender.ringing()) + feet;
    }
    #[cold]
    fn tell_notes(&mut self) {
        self.turn(Turn::Sound);
        if self.state != State::Running {
            let Some(sender) = self.core.sender() else { return self.forget_notes(Event::Bypass) };
            self.notes.drain(..).for_each(|said| if let Said::Note(note) = said { sender.send(0, &note) });
            self.noted = false;
            return;
        }
        for said in self.notes.drain(..) {
            match said {
                Said::Note(mut note) => {
                    if let Some(touches) = &mut self.touches {
                        touches.fill(&mut note);
                    }
                    self.core.note(&note);
                }
                Said::Pedal(pedal) => {
                    self.feet.iter_mut().for_each(|feet| feet.heard(&pedal));
                    self.core.pedal(&pedal);
                }
                Said::Cut(cut) => self.core.cut(&cut),
            }
        }
        self.noted = false;
    }
    /// For when the sound of the product was cleared too. Forgets the keys that were held
    fn forget_notes(&mut self, event: Event) {
        self.notes.clear();
        if let Some(keys) = &mut self.keys {
            keys.all(event, self.state == State::Bypassed);
            self.noted = false;
            self.light();
        }
        if let Some(sender) = self.core.sender() {
            sender.forget();
        }
        if let Some(feet) = &mut self.feet {
            if event == Event::Stop {
                **feet = Feet::default();
            } else {
                feet.drop_waiting();
            }
        }
        self.count_sounding();
        if let Some(touches) = &mut self.touches {
            touches.forget();
        }
    }

    /// The product has begun anew, but the pedals that are down are still down
    fn tell_pedals(&mut self) {
        if let Some(feet) = &self.feet {
            feet.tell_again(|pedal| self.core.pedal(pedal));
            self.count_sounding();
        }
    }

    // ---- the start ----

    /// Main thread
    pub(crate) fn prepare(&mut self, rate: f64, channels: usize, offline: bool, host_values: &[f64]) -> Result<(), Trouble> {
        crate::math::choose();
        self.replay = None;
        self.rate = rate;
        self.channels = channels;
        self.beats_per_sample = 0.0;
        self.transport = Transport::default();
        self.stale = true;
        self.jump(host_values);
        self.core.knobs.prepare(rate);
        self.frame.knobs.prepare(rate);
        self.settle();
        self.core.prepare(rate, channels, offline, self.plan.patient);
        if self.core.latency() as f64 > rate * LONGEST_LATENCY {
            return Err(Trouble::TooLate);
        }
        self.frame.prepare(rate, channels, self.core.latency());
        if let Some(wire) = &self.wire {
            wire.prepare(rate, self.core.latency());
        }
        let worth = match self.plan.usage {
            Use::Never => false,
            Use::WhenHeavy => self.plan.cost >= WORTH,
            Use::Always => true,
        };
        self.core.reset();
        self.core.start_over(); // Replay::new() asks how long the sound remains
        if self.can_replay && !offline && worth && !self.core.has_background() {
            self.replay = Some(Box::new(Replay::new(&self.core, rate, channels, self.sidechain, self.plan)?));
        }
        self.reset();
        Ok(())
    }

    /// Sets the changes that came in, and the movements still being smoothed, to their target values right now
    fn settle(&mut self) {
        for (inbox, knobs) in [(&mut self.core.inbox, &mut self.core.knobs), (&mut self.frame.inbox, &mut self.frame.knobs)] {
            knobs.settle(|i| inbox.wanted(i));
            inbox.clear();
        }
    }

    pub(crate) fn reset(&mut self) {
        self.settle();
        self.core.start_over();
        if let Some(replay) = &mut self.replay {
            replay.restart(&self.core);
        }
        self.frame.reset();
        (self.phase, self.quiet, self.count) = (0, 0, -1);
        (self.grid_quiet, self.trusted) = (true, true);
        (self.cut, self.placed, self.broken) = (false, false, false);
        self.state = rest::next(self.state, self.frame.is_resting(), Turn::Start).0; // the emptying was already done above
        if self.keys.is_some() {
            self.forget_notes(Event::Stop);
            *self.core.wheels() = Wheels::default();
            if let Some(touches) = &mut self.touches {
                touches.rest();
            }
        }
        self.read_tail();
    }

    fn read_tail(&mut self) {
        self.tail_tempo = self.transport.tempo;
        let tail = self.replay.as_ref().map_or_else(|| self.core.tail(), |r| r.tail(&self.core));
        self.tail = tail.max(0.0); // NaN becomes 0 too
    }

    // ---- the song position ----

    /// The position in the song of the next sound to run().
    /// During playback, cells are counted from the start of the song, so that the same place is computed with the same division however often it is played.
    /// If the position jumps, a new cell starts there
    #[inline]
    pub(crate) fn place(&mut self, p: &Place) {
        // Even if the host passes strange values, they do not reach the product
        let finite = |v: f64| if v.abs() < FAR_BEAT { v } else { 0.0 };
        let t = &p.transport;
        let meter = (1..=64).contains(&t.numerator) && (1..=64).contains(&t.denominator);
        let t = Transport {
            playing: t.playing,
            tempo: if t.tempo >= 1.0 && t.tempo <= 1000.0 { t.tempo } else { 0.0 },
            beat: finite(t.beat),
            bar: finite(t.bar),
            numerator: if meter { t.numerator } else { 4 },
            denominator: if meter { t.denominator } else { 4 },
        };
        self.transport = t;
        self.beats_per_sample = if t.playing { t.tempo / 60.0 / self.rate } else { 0.0 };
        self.bar = if p.has_bar && t.playing { 4.0 * f64::from(t.numerator) / f64::from(t.denominator) } else { 2.0 * FAR_BEAT };

        self.locate(p.sample.filter(|s| t.playing && s.unsigned_abs() <= FARTHEST));

        // If a new cell starts with the next sample, also write here what the product sees. Reading fresh values in head() to copy them makes the CPU wait
        self.stale = self.replay.is_some() || (self.phase != 0 && !self.cut);
        if !self.stale {
            self.core.place(&t);
        }
    }

    #[inline]
    fn locate(&mut self, sample: Option<i64>) {
        let Some(sample) = sample else {
            self.placed = false;
            self.trusted = true;
            return;
        };
        // A shift smaller than one cell is taken as rounding by the host, and the count goes on.
        // After two jumps in a row, the position is not trusted, until it moves on normally again
        let first = !self.placed;
        let steady = !first && (sample - self.song).abs() < GRID as i64;
        if !steady {
            self.song = sample;
        }
        if (steady || self.trusted) && (!steady || self.phase != in_grid(self.song)) {
            self.cut = self.cut || self.phase != 0 || in_grid(self.song) != 0;
            self.phase = in_grid(self.song);
        }
        self.placed = true;
        self.trusted = first || steady;
    }

    /// The first start of a cell at or after `time`
    pub(crate) fn next_head(&self, at: usize, time: usize) -> usize {
        if self.cut && time <= at {
            return at;
        }
        let first = at + (GRID - self.phase) % GRID;
        if time <= first { first } else { first + (time - first).div_ceil(GRID) * GRID }
    }

    /// The number of the cell of the next sample, counted from the start of the song. NOWHERE if the song position and the grid do not line up
    fn grid(&self) -> i64 {
        if !self.placed || self.phase != in_grid(self.song) {
            return NOWHERE;
        }
        grid_of(self.song)
    }

    // ---- the start of a cell ----

    /// Whether no sound is left any more after silent input for `quiet` cells.
    /// This is checked in every cell until the sound has died away, so ceil is not used. A whole number that is x or more is also at least x rounded up
    #[inline]
    fn is_over(&self, quiet: u32, seconds: f64) -> bool {
        let s = seconds.max(0.0); // NaN becomes 0 too
        s < FOREVER && f64::from(quiet) - (self.core.latency().div_ceil(GRID) + 1) as f64 >= s * self.rate / GRID as f64
    }
    fn quiet_for(&self, seconds: f64) -> bool {
        self.is_over(self.quiet, seconds)
    }
    /// While running with [`Engine::is_calm`], whether it goes to rest at the start of the next cell
    #[inline]
    fn rests_next(&self) -> bool {
        let quiet = self.quiet.saturating_add(1);
        self.grid_quiet && self.is_over(quiet, self.frame.memory()) && self.is_over(quiet, self.core.memory())
    }

    fn can_rest(&self) -> bool {
        if self.state != State::Running {
            return self.quiet_for(0.0);
        }
        if !self.quiet_for(self.frame.memory()) {
            return false;
        }
        match self.replay.as_ref().map_or(Rest::Ask, |r| r.rest()) {
            Rest::Ask => self.quiet_for(self.core.memory()),
            Rest::Wait => false,
            Rest::Now => true,
        }
    }

    fn head(&mut self) {
        (self.cut, self.broken) = (false, false);
        self.quiet = if self.grid_quiet { self.quiet.saturating_add(1) } else { 0 };
        self.grid_quiet = true;
        self.cross_bar();
        if self.stale {
            self.core.place(&self.transport);
            self.stale = self.replay.is_some(); // when it computes again, it may show an earlier position
        } else {
            self.core.advance(self.transport.beat, self.transport.bar);
        }
        let grid = self.number();
        let before = self.state;
        if self.quiet != 0 && self.can_rest() {
            self.turn(Turn::Over);
        }

        let turned = self.frame.knobs.take(&mut self.frame.inbox);
        if self.frame.is_resting() && !self.frame.bypassed() {
            self.frame.woke();
        }
        if turned || self.frame.is_busy() {
            self.frame.grid();
        }
        self.turn(Turn::Grid);
        let running = self.state == State::Running;
        if running && self.pressing {
            self.hand_over();
        }
        let grid = if running && self.replay.is_some() { grid } else { NOWHERE };
        let moved = match &mut self.replay {
            Some(replay) if running => replay.head(&mut self.core, self.phase, grid, &self.transport),
            replay => {
                if let Some(replay) = replay
                    && before == State::Running
                {
                    replay.leave(&mut self.core, self.state == State::Silent);
                }
                let moved = self.core.knobs.take(&mut self.core.inbox); // the knobs move on even while the computing rests
                if !running {
                    return;
                }
                self.core.control();
                moved
            }
        };
        if std::mem::take(&mut self.handed) {
            self.core.press(0);
        }
        if moved || self.transport.tempo != self.tail_tempo {
            self.read_tail();
        }
    }

    /// Changes how it rests according to what happened. What to do in which case is in the table of [`rest::next`]
    #[inline]
    fn turn(&mut self, turn: Turn) {
        let act;
        (self.state, act) = rest::next(self.state, self.frame.is_resting(), turn);
        match act {
            Do::Nothing => {}
            Do::Empty => self.empty(),
            Do::CatchUp => self.catch_up(),
            Do::Forget => {
                if self.sounding | u32::from(self.noted) != 0 {
                    self.forget_notes(Event::Bypass);
                }
            }
            Do::Sleep => self.frame.sleep(),
        }
    }
    #[cold]
    fn empty(&mut self) {
        if self.sends {
            self.forget_notes(Event::Bypass); // those that went straight through during Bypass
        }
        self.core.knobs.tell_all(true);
        self.core.start_over();
        self.tell_pedals();
        if let Some(replay) = &mut self.replay {
            replay.restart(&self.core);
        }
    }
    /// Sound is back. When the rest began, the audio state was at −120 dB or less, so it starts from the empty state.
    /// In the middle of a cell, it goes back to the start and puts in silence, so that the sound is the same however the blocks are divided
    #[inline(never)]
    fn catch_up(&mut self) {
        self.core.knobs.tell_all(false);
        self.core.start_over();
        self.tell_pedals();
        let grid = self.grid();
        if let Some(replay) = &mut self.replay {
            replay.restart(&self.core);
            replay.wake(&mut self.core, self.phase, grid, &self.transport, self.side_on);
            self.read_tail();
            return;
        }
        if self.pressing {
            self.hand_over();
        }
        self.core.control();
        if std::mem::take(&mut self.handed) {
            self.core.press(0);
        }
        self.read_tail();
        if self.phase == 0 {
            return;
        }
        let zeros = [0.0; GRID];
        let silent = std::array::from_fn(|c| if c < self.channels { &zeros[..self.phase] } else { &[][..] });
        let [l, r] = &mut self.spare.0;
        let mut out = [&mut l[..self.phase], if self.channels > 1 { &mut r[..self.phase] } else { &mut [] }];
        if let Some(sender) = self.core.sender() {
            sender.catch_up(true);
        }
        let side = self.side_on.then_some(silent);
        if let Some(more) = &mut self.more {
            out.iter_mut().for_each(|x| x.fill(0.0));
            more.heard.iter_mut().chain(&mut more.waste).flatten().for_each(|x| x[..self.phase].fill(0.0));
            let mut places = Further::NOTHING.outs;
            for (_, (to, place)) in more.waste.iter_mut().zip(&mut places).enumerate().filter(|(i, _)| more.open >> i & 1 != 0) {
                *place = to.each_mut().map(|x| x.as_mut_ptr());
            }
            // SAFETY: each channel of `waste` is a place of its own, longer than `phase`, and nothing else uses them
            let ports = unsafe { Ports::new(&places, &more.heard, more.connected, self.channels, [0, 0, self.phase]) };
            self.core.process_all(silent, side, out, Some(&ports), 0);
        } else {
            self.core.process(silent, side, out, 0);
        }
        if let Some(sender) = self.core.sender() {
            sender.catch_up(false);
        }
    }

    // ---- sound ----

    /// Computes `frames` samples from sample `phase` of the cell.
    /// `CALM` is for when [`Engine::is_calm`] holds, it is running, and no rest begins at the start of this cell. Same answer, fewer things to check
    #[inline]
    fn step<const CALM: bool>(&mut self, io: &Io, at: usize, phase: usize, frames: usize) {
        let starts = phase == 0 || self.cut;
        if !CALM
            && starts
            && let Some(replay) = &mut self.replay
        {
            replay.turn(&mut self.core);
        }
        // While a key is held, there is no rest even without input
        let mut sound = self.receive(io, at, phase, frames) | self.sounding | u32::from(self.noted);
        if !CALM && self.more.is_some() {
            sound |= self.receive_more(io, at, phase, frames);
        }
        if CALM {
            self.calm_head();
        } else if starts {
            self.head();
        }
        if sound != 0 {
            self.grid_quiet = false;
            if !CALM {
                self.turn(Turn::Sound);
            }
        }
        if !CALM && self.noted {
            self.tell_notes();
        }
        if !CALM && self.more.is_some() {
            self.piece::<false, true>(io, at, phase, frames);
        } else {
            self.piece::<CALM, false>(io, at, phase, frames);
        }
        if !CALM && self.watched {
            self.tell(io, at, phase, frames);
        }
        if !CALM && self.sends {
            self.sent_in(frames);
        }
        self.pass(phase, frames);
    }
    /// A product that sends notes has computed `frames` samples
    #[inline(never)]
    fn sent_in(&mut self, frames: usize) {
        if let Some(sender) = self.core.sender() {
            sender.pass(frames);
            self.sent = sender.has_news();
        }
    }
    /// Moves the time on
    #[inline(always)]
    fn pass(&mut self, phase: usize, frames: usize) {
        self.phase = if phase + frames < GRID { phase + frames } else { 0 };
        self.song += frames as i64;
        self.transport.beat += self.beats_per_sample * frames as f64;
    }
    /// Copies the sound that came in. Returns 0 if it is silent
    #[inline(always)]
    fn receive(&mut self, io: &Io, at: usize, phase: usize, frames: usize) -> u32 {
        let rows = match &mut self.replay {
            Some(replay) => replay.rows_mut(), // receives it directly into the place that keeps past sound
            None => &mut self.rows,
        };
        // Looks for broken values and silence while copying the input. Because of the copy, the host may pass the same place for input and output
        let range = phase..phase + frames;
        let (input, side) = rows.0.split_at_mut(self.channels);
        // SAFETY: as promised in Io::new(), `frames` samples from `at` can be read
        let mut sound = unsafe { take(io.input, at, input, range.clone()) };
        self.side_on = !io.side.is_empty();
        if self.side_on {
            // SAFETY: the same
            sound |= unsafe { take(io.side, at, &mut side[..self.channels], range.clone()) };
            if self.channels == 1
                && let Some(&right) = io.side.get(1)
                && !right.is_null()
            {
                // SAFETY: the same
                sound |= unsafe { average(right.add(at), &mut side[0][range]) };
            }
        }
        sound
    }

    /// The same for the side-chains after the first one. Notes down which outputs are open as well
    #[inline(never)]
    fn receive_more(&mut self, io: &Io, at: usize, phase: usize, frames: usize) -> u32 {
        let Some(more) = &mut self.more else { return 0 };
        (more.connected, more.open) = (0, 0);
        let Some(further) = io.further else { return 0 };
        let (mut sound, range) = (0, phase..phase + frames);
        more.open = (0..more.waste.len()).filter(|i| !further.outs[*i][0].is_null()).fold(0, |open, i| open | 1 << i);
        for (i, (rows, from)) in more.heard.iter_mut().zip(&further.sides).enumerate().filter(|(_, (_, from))| from.channels > 0) {
            more.connected |= 1 << i;
            // SAFETY: as promised in Io::with(), `frames` samples from `at` can be read
            sound |= unsafe { take(&from.at[..from.channels], at, &mut rows[..self.channels], range.clone()) };
            if self.channels == 1 && from.channels == 2 && !from.at[1].is_null() {
                // SAFETY: the same
                sound |= unsafe { average(from.at[1].add(at), &mut rows[0][range.clone()]) };
            }
        }
        sound
    }

    /// Computes from `from` to `to`. Returns how far it got.
    /// When it reaches the time at which a value from write() takes effect, or the product has sent notes, it stops there, even before `to`, so that the host can be told
    pub(crate) fn run(&mut self, io: &Io, from: usize, to: usize) -> usize {
        let mut at = from;
        while at < to {
            let frames = (GRID - self.phase).min(to - at);
            // In most cells nothing happens. Then everything that prepares for events is left out
            let mut done = 0;
            if frames == GRID && self.is_calm() {
                done = match self.state {
                    _ if self.noted => 0,
                    State::Silent => self.doze(io, at, to),
                    _ if self.pressing => 0,
                    _ => self.stride(io, at, to),
                };
            }
            if done == 0 {
                self.careful_step(io, at, frames);
                done = frames;
                if self.has_sent() {
                    at += done;
                    break;
                }
            }
            at += done;
            if self.has_writes() {
                break;
            }
        }
        at
    }
    /// Moves on in a way that is ready for anything. Mixed into run(), it would slow down even the times when nothing happens
    #[inline(never)]
    fn careful_step(&mut self, io: &Io, at: usize, frames: usize) {
        if self.silent {
            return self.silent_step(io, at, frames);
        }
        self.step::<false>(io, at, self.phase, frames);
    }
    /// For a product that only sends notes. An output is there only for the hosts that want one, and stays silent
    #[inline(never)]
    fn silent_step(&mut self, io: &Io, at: usize, frames: usize) {
        for c in 0..io.output.len() {
            // SAFETY: within what Io::new() promised. Borrowed one at a time
            if let Some(out) = unsafe { io.out(c, at, frames) } {
                out.fill(0.0);
            }
        }
        self.step::<false>(&Io { output: &[], ..*io }, at, self.phase, frames);
        self.sounded = false;
    }
    /// At the start of the next cell, the knobs of the frame, jumps in the song position, the replay memory and the window need no attention
    #[inline]
    fn is_calm(&self) -> bool {
        self.phase == 0 && !self.cut && !self.stale && !self.careful && self.replay.is_none() && self.frame.is_calm()
    }
    /// While running, goes through the cells in a row that can be done with [`Engine::is_calm`]. Returns the length it moved.
    /// The time after the sound stops and before the rest, while the tail still sounds, comes through here too
    #[inline]
    fn stride(&mut self, io: &Io, from: usize, to: usize) -> usize {
        let mut at = from;
        while to - at >= GRID && self.state == State::Running && !self.rests_next() {
            #[cfg(test)]
            (self.short[0] += 1);
            self.step::<true>(io, at, 0, GRID);
            at += GRID;
            if self.has_writes() {
                break;
            }
        }
        at - from
    }
    /// While resting, goes through silent cells in a row. Returns the length it moved
    #[inline(never)]
    fn doze(&mut self, io: &Io, from: usize, to: usize) -> usize {
        // SAFETY: as promised in Io::new(), it can be read up to `to`
        let silent = |at| io.input.iter().chain(io.side).all(|x| x.is_null() || unsafe { read_bits(x.add(at)) } == 0);
        let mut at = from;
        while to - at >= GRID && self.core.is_calm() && silent(at) {
            #[cfg(test)]
            (self.short[1] += 1);
            self.count += 1;
            self.pass(0, GRID); // the bars crossed are counted all at once by head() when sound comes next
            at += GRID;
        }
        for c in 0..io.output.len() {
            // SAFETY: within what Io::new() promised. Borrowed one at a time
            if let Some(out) = unsafe { io.out(c, from, at - from) } {
                out.fill(0.0);
            }
        }
        at - from
    }

    #[inline(always)]
    fn piece<const CALM: bool, const MORE: bool>(&mut self, io: &Io, at: usize, phase: usize, frames: usize) {
        for c in self.channels..io.output.len() {
            // SAFETY: within what Io::new() promised. Each channel is a separate place. The same goes for the two just below
            if let Some(extra) = unsafe { io.out(c, at, frames) } {
                extra.fill(0.0);
            }
        }
        let Engine { core, frame, replay, rows, spare, more, channels, side_on, .. } = self;
        let (channels, side_on) = (*channels, *side_on);
        // SAFETY: within what Io::with() promised
        let ports = if !MORE { None } else { more.as_ref().map(|more| unsafe { Ports::new(io.further.map_or(&[], |further| &further.outs), &more.heard, more.connected, channels, [at, phase, frames]) }) };
        let hush = || {
            if let Some(ports) = &ports {
                // SAFETY: what the product borrowed has ended
                unsafe { ports.silence() };
            }
        };
        if MORE {
            hush(); // the product adds to them
        }
        let [l, r] = &mut spare.0;
        // SAFETY: the same as just above
        let mut out = unsafe {
            [
                io.out(0, at, frames).unwrap_or(&mut l[..frames]),
                if channels > 1 { io.out(1, at, frames).unwrap_or(&mut r[..frames]) } else { &mut [] },
            ]
        };
        if !CALM && self.state == State::Silent {
            silence(&mut out);
            frame.rest(frames);
            return;
        }
        self.sounded = true;
        #[inline(always)]
        fn dry(rows: &Rows, channels: usize, phase: usize, frames: usize) -> Lanes<'_> {
            lanes(rows, 0, channels, phase, frames)
        }
        let late = !CALM && frame.is_late();
        if late {
            frame.delay(&dry(replay.as_ref().map_or(&*rows, |r| r.rows()), channels, phase, frames)[..channels]);
        }
        if !CALM && self.state == State::Bypassed {
            let input = dry(replay.as_ref().map_or(&*rows, |r| r.rows()), channels, phase, frames);
            for (c, out) in out.iter_mut().take(channels).enumerate() {
                out.copy_from_slice(if late { frame.delayed(c, frames) } else { input[c] });
            }
            return;
        }
        if !CALM && self.broken {
            silence(&mut out);
            frame.rest(frames);
            return;
        }
        match replay {
            Some(replay) if !CALM => replay.process(core, out.each_mut().map(|x| &mut **x), phase, side_on),
            _ => {
                let side = side_on.then(|| lanes(rows, channels, channels, phase, frames));
                if MORE {
                    silence(&mut out);
                }
                core.process_all(dry(rows, channels, phase, frames), side, out.each_mut().map(|x| &mut **x), ports.as_ref(), phase);
            }
        }
        let mut fine = is_fine(&out[..channels], frames);
        if MORE && let Some(ports) = &ports {
            // SAFETY: what the product borrowed has ended
            unsafe {
                fine = fine && ports.is_fine();
                if fine && !frame.is_idle() {
                    // an instrument has no dry sound, and the frame has only Bypass and Output
                    ports.each(|out| frame.apply(out, Some(&[&SILENCE[..frames]; MAX_CHANNELS][..channels]), phase));
                    fine = ports.is_fine();
                }
            }
        }
        if !CALM && fine && !frame.is_idle() {
            let input = dry(replay.as_ref().map_or(&*rows, |r| r.rows()), channels, phase, frames);
            frame.apply(&mut out[..channels], (!late).then_some(&input[..channels]), phase);
            fine = is_fine(&out[..channels], frames);
        }
        if !fine {
            silence(&mut out);
            if MORE {
                hush();
            }
            self.broke();
        }
    }

    /// Carries the present sound and the values the product showed to the window
    #[inline(never)]
    fn tell(&self, io: &Io, at: usize, phase: usize, frames: usize) {
        let Some(wire) = &self.wire else { return };
        let right = self.channels - 1; // in mono, the same as the left
        let input = lanes(self.replay.as_ref().map_or(&self.rows, |r| r.rows()), 0, self.channels, phase, frames);
        wire.hear(0, input[0], input[right]);
        // SAFETY: within what Io::new() promised. What piece() borrowed has already ended. Left and right are separate places, and in mono only one is read
        let out = |c: usize| unsafe { io.out(c, at, frames) }.map_or(&self.spare.0[c][..frames], |x| &*x);
        let left = out(0);
        let right = if right == 0 { left } else { out(right) };
        if self.more.is_none() {
            wire.hear(1, left, right);
        } else {
            // everything that goes out together
            let mut all = [left, right].map(|main| std::array::from_fn::<_, GRID, _>(|i| main.get(i).copied().unwrap_or(0.0)));
            for place in io.further.map_or(&[][..], |further| &further.outs).iter().filter(|place| !place[0].is_null()) {
                for (c, all) in all.iter_mut().enumerate() {
                    // SAFETY: within what Io::with() promised. What piece() borrowed has already ended
                    let from = unsafe { std::slice::from_raw_parts(place[c.min(self.channels - 1)].add(at), frames) };
                    all.iter_mut().zip(from).for_each(|(all, x)| *all += x);
                }
            }
            wire.hear(1, &all[0][..frames], &all[1][..frames]);
        }
        if phase + frames == GRID {
            wire.show(|i| self.shown(i));
            self.light(); // for a window that was opened while keys are held
        }
    }
    /// A value the product showed in the window. None if the sound of the product is not coming out
    fn shown(&self, i: usize) -> Option<f32> {
        if self.state != State::Running || self.broken {
            return None;
        }
        match &self.replay {
            Some(replay) => replay.shown(&self.core, i),
            None => self.core.shown().get(i).map(Cell::get),
        }
    }
    /// How much gain reduction there is now (dB, positive). None for a product that does not show it
    pub(crate) fn dropping(&self) -> Option<f32> {
        self.drop.map(|i| self.shown(i).unwrap_or(0.0))
    }

    /// The product gave a broken value. Silences the rest of this cell, and starts over from the empty state at the start of the next one
    #[cold]
    fn broke(&mut self) {
        self.core.reset();
        if let Some(replay) = &mut self.replay {
            replay.quit(&mut self.core);
        }
        self.core.knobs.tell_all(true);
        self.tell_pedals();
        self.broken = true;
        self.faults = self.faults.saturating_add(1);
    }

    /// Whether the next bar began in the middle of a block
    #[inline(always)]
    fn cross_bar(&mut self) {
        let Transport { beat, bar, .. } = self.transport;
        if beat - bar >= self.bar - NEAR_BAR {
            let bar = bar + ((beat - bar + NEAR_BAR) / self.bar).floor() * self.bar;
            (self.transport.beat, self.transport.bar) = (beat.max(bar), bar);
        }
    }
    /// Tells the product the number of the cell
    #[inline(always)]
    fn number(&mut self) -> i64 {
        self.count += 1;
        let grid = self.grid();
        self.core.count(if grid == NOWHERE { self.count } else { grid });
        grid
    }
    /// The part of head() that is needed while running with [`Engine::is_calm`]
    #[inline(always)]
    fn calm_head(&mut self) {
        self.broken = false;
        self.quiet = if self.grid_quiet { self.quiet.saturating_add(1) } else { 0 };
        self.grid_quiet = true;
        self.cross_bar();
        self.core.advance(self.transport.beat, self.transport.bar);
        self.number();
        let moved = self.core.knobs.take(&mut self.core.inbox);
        self.core.control();
        if moved || self.transport.tempo != self.tail_tempo {
            self.read_tail();
        }
    }
    #[inline(never)]
    fn begin_sending(&mut self) {
        if let Some(sender) = self.core.sender() {
            sender.begin();
            self.sent = sender.has_news();
        }
    }
    pub(crate) fn has_length(&self) -> bool {
        self.lasts
    }
    pub(crate) fn begin_block(&mut self, frames: usize) {
        self.sounded = false;
        self.lasts = frames > 0;
        self.watched = self.wire.as_ref().is_some_and(|wire| wire.is_watched());
        self.careful = self.watched | self.sends | self.more.is_some();
        if self.sends {
            self.begin_sending();
        }
        if let Some(replay) = &mut self.replay {
            replay.begin_block(frames);
        }
    }
    #[cfg(test)]
    pub(crate) fn state(&self) -> State {
        self.state
    }
    /// The computing rests now
    pub(crate) fn is_resting(&self) -> bool {
        self.state == State::Silent
    }
    /// Sound that is not silent may have been put out since begin_block()
    pub(crate) fn has_sounded(&self) -> bool {
        self.sounded
    }
}

/// Channels that are missing use the last channel (for example with a mono side-chain). Returns 0 if it is silent
///
/// # Safety
/// From the pointers in `from` that are not null, the length of `range` can be read, starting at `at`
#[inline(always)]
unsafe fn take(from: &[*const f32], at: usize, rows: &mut [[f32; GRID]], range: std::ops::Range<usize>) -> u32 {
    let mut all = 0;
    for (c, row) in rows.iter_mut().enumerate() {
        let to = &mut row[range.clone()];
        let x = from.get(c).or(from.last()).copied().unwrap_or(std::ptr::null());
        if x.is_null() {
            to.fill(0.0);
            continue;
        }
        // SAFETY: as the caller promised
        let bits = unsafe { copy_bits(x.add(at), to) };
        if bits >= LOUD {
            remove_broken(to);
        }
        all |= bits;
    }
    all
}

/// The sound of each channel, from row `first` of `rows`. Unused channels are empty
#[inline(always)]
fn lanes(rows: &Rows, first: usize, channels: usize, phase: usize, frames: usize) -> Lanes<'_> {
    let lane = |c: usize| &rows.0[c][phase..phase + frames];
    [lane(first), if channels > 1 { lane(first + 1) } else { &[] }]
}

#[inline(always)]
fn is_fine(out: &[&mut [f32]], frames: usize) -> bool {
    let mut all = 0;
    for x in out {
        all |= bits_of(&x[..frames]);
    }
    all < LOUD || !out.iter().any(|x| has_broken(x))
}

fn silence(out: &mut [&mut [f32]]) {
    for x in out {
        x.fill(0.0);
    }
}
