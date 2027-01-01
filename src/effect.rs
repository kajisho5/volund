//! What the audio processing of a product implements and receives

use crate::glue::SavedInfo;
use crate::memory::{Buffer, NoMemory, Number};
use crate::params::{Button, Output, Saved, Shown, Sidechain, Writable};
use crate::runtime::keys::Wheels;
use crate::runtime::ports::Ports;
use crate::runtime::sending::Sender;
use std::cell::Cell;

/// The grid: a boundary every 32 samples. While playing it counts from the start of the song. Knob values and coefficients change only at the start of a cell
pub const GRID: usize = 32;
/// The most channels there can be
pub const MAX_CHANNELS: usize = 2;

/// The audio processing of a product.
///
/// Everything except `prepare` runs on the audio thread. Do not allocate memory, take locks, touch files or print.
/// If it panics halfway, the DAW does not go down (the sound stops and the host is told)
#[diagnostic::on_unimplemented(message = "`{Self}` has no audio processing", label = "write `impl Effect for {Self}` with a `process()`")]
pub trait Effect: Default + Send + 'static {
    /// The set of parameters that `volund::params!()` makes
    type Params: crate::glue::Knobs;

    /// Before the sound starts. Buffers whose length depends on the sample rate come from [`Setup::buffer`] here. `reset` is always called after this
    fn prepare(&mut self, _p: &Self::Params, _s: &Setup) {}
    /// Clears the audio state. Does not allocate memory
    fn reset(&mut self) {}
    /// The start of a grid cell (every 32 samples). Compute coefficients here. Also called just before `reset`
    fn control(&mut self, _p: &Self::Params, _cx: &Context) {}
    /// Called at the time a note arrives. `process` is split there, so you need not care which sample it was.
    /// If it falls on the start of a cell, this is called after `control`
    fn note(&mut self, _p: &Self::Params, _cx: &Context, _note: &Note) {}
    /// A finger moves on its key, and the pitch, the pressure or the slide of that one note changes. Only in a product with `audio.mpe = true`.
    /// It comes at most once in every grid cell for each note, before `control()`, also while a released note still rings
    fn touch(&mut self, _p: &Self::Params, _cx: &Context, _touch: &Touch) {}
    /// A pedal moves. Only in a product with `audio.pedals = true`, where [`Effect::note`] tells of a release when the finger leaves the key, whatever the pedals do.
    /// It comes at the time of the movement, in order with the notes. After `reset()` all pedals are up, and those that are not are told again
    fn pedal(&mut self, _p: &Self::Params, _cx: &Context, _pedal: &Pedal) {}
    /// Everything has to be silent at once, also what rings after its release. Only in a product with `audio.pedals = true`
    fn cut(&mut self, _p: &Self::Params, _cx: &Context, _cut: &Cut) {}
    /// Computes the audio. One call covers 1 to 32 samples and never crosses into the next cell
    fn process(&mut self, p: &Self::Params, b: &mut Block);
    /// The latency in samples. Read right after `prepare`
    fn latency(&self, _p: &Self::Params) -> usize {
        0
    }
    /// Seconds until the sound has fallen by 80 dB after the input stops. `f64::INFINITY` if it never ends
    fn tail(&self, _p: &Self::Params) -> f64 {
        0.1
    }
    /// Seconds back to the oldest sound that still affects the sound now
    fn memory(&self, p: &Self::Params) -> f64 {
        self.tail(p) * 1.5
    }
    /// How many samples back the oldest input is that can still change the sound now by even one bit, with the latency in it. 0 if only the sample itself counts.
    /// It has to hold wherever the knobs are turned while it plays, and at every tempo, so return the longest. `p` is for the knobs that ask for a restart.
    /// `None`, if nobody can promise that: for a filter, a follower or anything else that only fades away, for what runs by itself since the start, for knobs that the product moves itself, and for random numbers.
    /// After `reset()` and this many samples, the sound has to be what it would be if it had played from the start of the song. A host uses this to start in the middle (`temper` checks it with S23)
    fn history(&self, _p: &Self::Params) -> Option<usize> {
        None
    }
}

/// The conditions when the sound starts
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct Setup {
    /// Sample rate (Hz)
    pub rate: f64,
    /// 1 or 2
    pub channels: usize,
    /// The host is bouncing
    pub offline: bool,
    /// The recording switch is on. `latency` returns 0 (stage 4 in the design document; always false for now)
    pub live: bool,
    pub(crate) patient: bool,          // a Job waits for its answer
    pub(crate) background: Cell<bool>, // the product has a Job
}

impl Setup {
    pub(crate) fn new(rate: f64, channels: usize, offline: bool) -> Self {
        Setup { rate, channels, offline, live: false, patient: offline, background: Cell::new(false) }
    }

    /// A buffer for the audio state. It starts at 0 and uses no memory until it is touched.
    /// If there is not enough memory, `prepare` ends there and the host is told that it cannot start
    pub fn buffer<T: Number>(&self, count: usize) -> Buffer<T> {
        // when memory runs out, the standard Vec ends the whole application. Catch it here, so that the DAW is not taken along
        Buffer::new(count).unwrap_or_else(|NoMemory| std::panic::resume_unwind(Box::new(NoMemory)))
    }
}

/// The tempo and the position in the song, at the start of the cell. What the host does not tell is 0 (the time signature is 4/4)
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Transport {
    /// Playing
    pub playing: bool,
    /// Beats per minute (quarter notes)
    pub tempo: f64,
    /// Beats from the start of the song
    pub beat: f64,
    /// The beat at the start of the current bar
    pub bar: f64,
    /// The upper number of the time signature
    pub numerator: u32,
    /// The lower number of the time signature
    pub denominator: u32,
}

impl Default for Transport {
    fn default() -> Self {
        Transport { playing: false, tempo: 0.0, beat: 0.0, bar: 0.0, numerator: 4, denominator: 4 }
    }
}

/// The MIDI sound selected on one channel at the time of a note.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Program {
    /// Bank in use, from 0 to 16383.
    pub bank: u16,
    /// Bank prepared by CC0 and CC32 for the next Program Change.
    pub pending: u16,
    /// Sound in the active bank, from 0 to 127.
    pub number: u8,
    /// False until the first Program Change, so a product can offer a manual choice.
    pub selected: bool,
}

/// One note: a key was pressed or released
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct Note {
    /// Channel selection when this event arrived. A sounding voice keeps its original selection.
    pub program: Program,
    /// The number of the key. 60 is middle C
    pub key: u8,
    /// `true` when pressed, `false` when released
    pub on: bool,
    /// How hard it was pressed, or how fast it was released (0 to 1)
    pub force: f32,
    /// The MIDI channel (0 to 15)
    pub channel: u8,
    /// Where the finger already is as the note begins. All three are 0 in a product without `audio.mpe` ([`Touch`])
    pub bend: f32,
    /// See [`Touch::press`]
    pub press: f32,
    /// See [`Touch::slide`]
    pub slide: f32,
}

/// Where the finger is on one key, in a product with `audio.mpe = true`. All three are 0 when nothing is done
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[non_exhaustive]
pub struct Touch {
    /// The number of the key it belongs to
    pub key: u8,
    /// The MIDI channel it belongs to
    pub channel: u8,
    /// How far the pitch of this note is bent, in semitones. It comes on top of `cx.bend()`, which is for all notes
    pub bend: f32,
    /// How hard the finger presses now (0 to 1)
    pub press: f32,
    /// How far it has slid along the key (−1 to 1)
    pub slide: f32,
}

/// Which pedal
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PedalKind {
    /// Lets every note ring (controller 64)
    Sustain,
    /// Lets only those notes ring whose keys are down when it goes down (controller 66)
    Sostenuto,
    /// Changes the notes that begin while it is down (controller 67)
    Soft,
}
impl PedalKind {
    pub(crate) const fn controller(self) -> u8 {
        match self {
            PedalKind::Sustain => 64,
            PedalKind::Sostenuto => 66,
            PedalKind::Soft => 67,
        }
    }
}

/// How deep a pedal is now, in a product with `audio.pedals = true`
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct Pedal {
    /// Which pedal
    pub kind: PedalKind,
    /// 0 is up and 1 is all the way down. A pedal that is only a switch counts as down from 0.5
    pub depth: f32,
    /// The MIDI channel (0 to 15)
    pub channel: u8,
}

/// What has to be silent at once, in a product with `audio.pedals = true`
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Cut {
    /// The MIDI channel (0 to 15). `None` is all of them
    pub channel: Option<u8>,
    /// The key. `None` is all of them
    pub key: Option<u8>,
}
impl Cut {
    /// Is it about this note?
    pub fn hits(&self, channel: u8, key: u8) -> bool {
        self.channel.is_none_or(|one| one == channel) && self.key.is_none_or(|one| one == key)
    }
}

impl Note {
    /// A key goes down, to be sent with [`Context::send`] or [`Block::send`]. `force` is 0 to 1
    pub fn on(key: u8, force: f32) -> Note {
        Note { program: Program::default(), key, on: true, force, channel: 0, bend: 0.0, press: 0.0, slide: 0.0 }
    }
    /// A key is released
    pub fn off(key: u8) -> Note {
        Note { on: false, ..Note::on(key, 0.0) }
    }
    /// The pitch. The A above middle C (69) is 440 Hz
    pub fn hz(&self) -> f32 {
        440.0 * 2.0_f32.powf((f32::from(self.key) - 69.0) / 12.0)
    }
}

/// What a product can use while computing
pub struct Context {
    pub(crate) rate: f32,
    pub(crate) transport: Transport,
    pub(crate) asked: Cell<bool>, // has transport() ever been read?
    pub(crate) grid: i64,
    pub(crate) counted: Cell<bool>, // has grid() ever been read?
    pub(crate) wrote: Cell<bool>, // there was a write()
    pub(crate) misused: Cell<bool>, // a core in another language sent a note without midi_out. It is told after its call, because it cannot unwind
    pub(crate) deaf: Cell<bool>,  // write() and keep() are not accepted
    pub(crate) requests: Box<[Cell<Option<f64>>]>, // values asked for with write(), one per knob
    pub(crate) shown: Box<[Cell<f32>]>, // values given to show(), for this cell
    pub(crate) pressed: u32, // buttons pressed in this cell, one bit each
    pub(crate) wheels: Wheels, // pitch bend and wheel
    pub(crate) heeded: Cell<u32>, // buttons the product asked about. The checks use it to find one that is never read
    pub(crate) kept: Box<[Box<[Cell<f32>]>]>, // numbers given to keep(), one row per [[saved]]
    pub(crate) arrived: Cell<u32>, // which of them the product has not been shown yet, one bit each
    pub(crate) unsaved: Cell<u32>, // which of them are not in the vault yet
    pub(crate) lively: Cell<bool>, // the next control() has something to do with [[saved]]
    pub(crate) loading: Cell<u32>, // where what is in kept was loaded, and the product has not been shown it yet. One bit each
    pub(crate) sender: Option<Box<Sender>>, // only for products that send notes
}

impl Context {
    pub(crate) fn new(knobs: usize, shown: usize, saved: &[SavedInfo]) -> Self {
        Context {
            rate: 48000.0,
            transport: Transport::default(),
            asked: Cell::new(false),
            grid: 0,
            counted: Cell::new(false),
            wrote: Cell::new(false),
            misused: Cell::new(false),
            deaf: Cell::new(false),
            requests: (0..knobs).map(|_| Cell::new(None)).collect(),
            shown: (0..shown).map(|_| Cell::new(0.0)).collect(),
            pressed: 0,
            wheels: Wheels::default(),
            heeded: Cell::new(0),
            kept: saved.iter().map(|one| (0..one.count).map(|_| Cell::new(one.default)).collect()).collect(),
            arrived: Cell::new(0),
            unsaved: Cell::new(0),
            lively: Cell::new(false),
            loading: Cell::new(0),
            sender: None,
        }
    }

    /// Sample rate (Hz)
    #[inline]
    pub fn rate(&self) -> f32 {
        self.rate
    }
    /// The tempo and the position in the song
    #[inline]
    pub fn transport(&self) -> &Transport {
        self.asked.set(true);
        &self.transport
    }
    /// The number of the current grid cell. It counts from the start of the song while playing, and from when the audio started while stopped.
    /// If you derive modulation and random numbers from it, the same place sounds the same wherever playback starts
    #[inline]
    pub fn grid(&self) -> i64 {
        self.counted.set(true);
        self.grid
    }
    /// Pitch bend, in semitones from −2 to +2. 0 in a product that takes no notes
    #[inline]
    pub fn bend(&self) -> f32 {
        self.wheels.bend.at(0)
    }
    /// Modulation wheel, 0 to 1
    #[inline]
    pub fn wheel(&self) -> f32 {
        self.wheels.wheel.at(0)
    }
    /// The product sets the value of a knob itself and has the host record it (a learn button, for example). It takes effect from the next cell
    pub fn write<K: Writable>(&self, knob: &K, value: K::Value) {
        let (slot, value) = knob.request(value);
        self.request(slot, value);
    }
    pub(crate) fn request(&self, slot: usize, value: f64) {
        if self.deaf.get() {
            return;
        }
        self.requests[slot].set(Some(value));
        self.wrote.set(true);
    }
    /// Changes numbers that are saved with the product (`[[saved]]`): what it learned, for example. They take effect from the next cell.
    /// A number that is NaN or infinite is left as it was
    pub fn keep<const N: usize>(&self, to: &Saved<N>, values: &[f32; N]) {
        self.keep_all(to.slot(), to.now(), values);
    }
    pub(crate) fn keep_all(&self, slot: usize, now: &[f32], values: &[f32]) {
        if self.deaf.get() || self.loading.get() >> slot & 1 != 0 {
            return; // it was decided from what is about to go away
        }
        for ((cell, x), old) in self.kept[slot].iter().zip(values).zip(now) {
            cell.set(if x.is_finite() { *x } else { *old });
        }
        self.arrived.set(self.arrived.get() | 1 << slot);
        self.unsaved.set(self.unsaved.get() | 1 << slot);
        self.lively.set(true);
    }
    /// Sends a note to the instrument behind this product, right now: at the time of the note in `note()`, and at the start of the cell in `control()`.
    /// `audio.midi_out = true` has to be in volund.toml. Every note that was pressed is released once, even if the product forgets to
    #[track_caller]
    pub fn send(&self, note: &Note) {
        self.send_at(0, note);
    }
    #[inline]
    #[track_caller]
    pub(crate) fn send_at(&self, i: usize, note: &Note) {
        match &self.sender {
            Some(sender) if !self.deaf.get() => sender.send(i, note),
            Some(_) => {}
            None => no_sender(),
        }
    }
    /// Whether a button in the window was pressed. One press makes this true once, in `control` of the next cell.
    /// A press while the product rests for lack of sound arrives when sound comes
    #[inline]
    pub fn pressed(&self, button: &Button) -> bool {
        self.heeded.set(self.heeded.get() | 1 << button.slot);
        self.pressed >> button.slot & 1 != 0
    }
    /// Shows a measured value in the window. For `gain-reduction`, give the amount it was lowered (dB, positive). If you give several within 32 samples,
    /// the largest stays. For `value`, the last one stays. For a button, give its progress from 0 to 1 (0 if you give none).
    /// It is light, so you may call it while the window is closed
    #[inline]
    pub fn show(&self, to: &impl Shown, value: f32) {
        let readout = to.readout();
        let cell = &self.shown[readout.slot];
        if value.is_finite() {
            cell.set(if readout.deepest { cell.get().max(value) } else { value });
        }
    }
}

/// One stretch of audio, given to `process`. It is 1 to 32 samples long
pub struct Block<'a> {
    pub(crate) cx: &'a Context,
    pub(crate) frames: usize,
    pub(crate) channels: usize,
    pub(crate) offset: usize,
    pub(crate) input: [&'a [f32]; MAX_CHANNELS],
    pub(crate) side: Option<[&'a [f32]; MAX_CHANNELS]>,
    pub(crate) output: [&'a mut [f32]; MAX_CHANNELS],
    pub(crate) ports: Option<&'a Ports<'a>>, // only with `[[output]]` or `[[sidechain]]`
}

impl<'a> Block<'a> {
    /// Length
    #[inline]
    pub fn frames(&self) -> usize {
        self.frames.min(GRID) // always GRID or less. Written this way, the compiler knows it too
    }
    /// 1 or 2
    #[inline]
    pub fn channels(&self) -> usize {
        self.channels
    }
    /// Where in the cell it starts (0 to 31). One cell can arrive in several parts
    #[inline]
    pub fn offset(&self) -> usize {
        self.offset
    }

    /// Input and output. Both are `frames()` long
    #[inline]
    #[track_caller]
    pub fn io(&mut self, channel: usize) -> (&[f32], &mut [f32]) {
        (self.input(channel), self.output(channel))
    }
    /// Input
    #[inline]
    #[track_caller]
    pub fn input(&self, channel: usize) -> &'a [f32] {
        match self.input.get(channel).and_then(|x| x.get(..self.frames())) {
            Some(x) => x,
            None => no_channel(channel, self.channels),
        }
    }
    /// Output. Always a different place from the input
    #[inline]
    #[track_caller]
    pub fn output(&mut self, channel: usize) -> &mut [f32] {
        let (n, channels) = (self.frames(), self.channels);
        match self.output.get_mut(channel).and_then(|y| y.get_mut(..n)) {
            Some(y) => y,
            None => no_channel(channel, channels),
        }
    }
    /// Left and right input and output. `None` in mono
    #[inline]
    #[allow(clippy::type_complexity)]
    pub fn stereo(&mut self) -> Option<([&[f32]; 2], [&mut [f32]; 2])> {
        if self.channels != 2 {
            return None;
        }
        let n = self.frames();
        let [l, r] = &mut self.output;
        Some(([&self.input[0][..n], &self.input[1][..n]], [&mut l[..n], &mut r[..n]]))
    }
    /// Left and right input at `i`. In mono, the same sound goes to both. For DSP parts that take left and right together
    #[inline]
    #[track_caller]
    pub fn both(&self, i: usize) -> [f32; 2] {
        let l = self.input(0)[i];
        [l, if self.channels == 2 { self.input(1)[i] } else { l }]
    }
    /// Left and right output at `i`. In mono, only the left is used
    #[inline]
    #[track_caller]
    pub fn put(&mut self, i: usize, [l, r]: [f32; 2]) {
        self.output(0)[i] = l;
        if self.channels == 2 {
            self.output(1)[i] = r;
        }
    }
    /// Left and right sidechain at `i`. In mono, the same sound goes to both. `None` if nothing is connected
    #[inline]
    #[track_caller]
    pub fn side_both(&self, i: usize) -> Option<[f32; 2]> {
        let l = self.side(0)?[i];
        Some([l, if self.channels == 2 { self.side(1)?[i] } else { l }])
    }
    /// The sidechain. `None` if nothing is connected
    #[inline]
    #[track_caller]
    pub fn side(&self, channel: usize) -> Option<&'a [f32]> {
        let side = self.side?;
        match side.get(channel).and_then(|x| x.get(..self.frames())) {
            Some(x) => Some(x),
            None => no_channel(channel, self.channels),
        }
    }

    /// Adds sound to the main output at `i`. In mono, only the left is used. In a product with `[[output]]`, every output starts silent
    #[inline]
    #[track_caller]
    pub fn add(&mut self, i: usize, [l, r]: [f32; 2]) {
        self.output(0)[i] += l;
        if self.channels == 2 {
            self.output(1)[i] += r;
        }
    }
    /// Adds sound to another output at `i`. If the host has that one switched off, the sound goes to the main output, so that it is not lost
    #[inline]
    #[track_caller]
    pub fn add_to(&mut self, to: &Output, i: usize, [l, r]: [f32; 2]) {
        let Some(out) = self.out(to, 0) else { return self.add(i, [l, r]) };
        out[i] += l;
        if let Some(out) = self.out(to, 1) {
            out[i] += r;
        }
    }
    /// The sound of another output, silent at first. `None` if the host has it switched off, and for the second channel in mono
    #[inline]
    pub fn out(&mut self, to: &Output, channel: usize) -> Option<&mut [f32]> {
        // SAFETY: what it returns borrows all of self, so there is only one at a time
        unsafe { self.ports?.out(to.port, channel) }
    }
    /// The sound of a side-chain besides the first one. `None` if nothing is connected
    #[inline]
    #[track_caller]
    pub fn key(&self, from: &Sidechain, channel: usize) -> Option<&'a [f32]> {
        if channel >= self.channels {
            no_channel(channel, self.channels);
        }
        self.ports?.side(from.port, channel)
    }
    /// Left and right of a side-chain besides the first one at `i`. In mono, the same sound goes to both. `None` if nothing is connected
    #[inline]
    #[track_caller]
    pub fn key_both(&self, from: &Sidechain, i: usize) -> Option<[f32; 2]> {
        let l = self.key(from, 0)?[i];
        Some([l, if self.channels == 2 { self.key(from, 1)?[i] } else { l }])
    }

    /// Sample rate (Hz)
    #[inline]
    pub fn rate(&self) -> f32 {
        self.cx.rate()
    }
    /// Pitch bend at sample `i`, in semitones from −2 to +2
    #[inline]
    pub fn bend(&self, i: usize) -> f32 {
        self.cx.wheels.bend.at(i)
    }
    /// Modulation wheel at sample `i`, 0 to 1
    #[inline]
    pub fn wheel(&self, i: usize) -> f32 {
        self.cx.wheels.wheel.at(i)
    }
    /// The tempo and the position in the song, at the start of the cell
    #[inline]
    pub fn transport(&self) -> &'a Transport {
        self.cx.transport()
    }
    /// The same as [`Context::show`]
    #[inline]
    pub fn show(&self, to: &impl Shown, value: f32) {
        self.cx.show(to, value);
    }
    /// Sends a note at sample `i` of this block. The rest is the same as [`Context::send`]
    #[inline]
    #[track_caller]
    pub fn send(&self, i: usize, note: &Note) {
        assert!(i < self.frames, "there is no sample {i} (frames() is {})", self.frames);
        self.cx.send_at(i, note);
    }
    /// The same as [`Context::write`]
    pub fn write<K: Writable>(&self, knob: &K, value: K::Value) {
        self.cx.write(knob, value);
    }
    /// The same as [`Context::keep`]
    pub fn keep<const N: usize>(&self, to: &Saved<N>, values: &[f32; N]) {
        self.cx.keep(to, values);
    }
}

#[cold]
#[track_caller]
pub(crate) fn no_sender() -> ! {
    panic!("send() needs midi_out = true under [audio] in volund.toml")
}
#[cold]
#[track_caller]
fn no_channel(channel: usize, channels: usize) -> ! {
    panic!("there is no channel {channel} (channels() is {channels})")
}
