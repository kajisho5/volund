//! A plug-in as the checks see it. Everything below here hides the differences between .clap and .vst3

use crate::wav::{self, Wave};
use std::cell::{Cell, RefCell};
use std::f64::consts::TAU;
use std::ffi::c_char;
use std::ops::Deref;
use std::ptr::NonNull;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use volund::glue::abi::{History, Inspector};

pub const CHANNELS: usize = 2; // only mono or stereo
pub const ENDLESS: u32 = u32::MAX; // a tail that never ends

/// The reason why it cannot go on
pub enum Stop {
    /// Stopped in the middle of the audio processing. The text is the place and the reason, if they are known
    Broken(String),
    /// Cannot be opened, or cannot be started
    Refused(String),
}
pub type Done<T> = Result<T, Stop>;

pub fn refused<T>(what: &str) -> Done<T> {
    Err(Stop::Refused(what.into()))
}

/// The value of a knob is 0 to 1 in every format. For one with steps, it is "which one / (number of steps - 1)"
#[derive(Clone, Default)]
pub struct Param {
    pub id: u32,
    pub name: String,
    pub steps: usize, // the number of steps. 0 for a continuous value
    pub initial: f64,
    pub automate: bool,
    pub bypass: bool,
    pub read_only: bool,
}

#[derive(Clone, Copy)]
pub struct Point {
    pub time: usize, // from the start of the block
    pub param: usize,
    pub value: f64,
}

/// Presses or releases a key, or moves the finger on it
#[derive(Clone, Copy)]
pub struct Key {
    pub time: usize,
    pub key: u8,
    pub force: f32, // how hard it is pressed. 0 means release. For a movement, where to
    pub finger: Option<Finger>,
}
/// Which movement (audio.mpe)
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Finger {
    Bend, // semitones
    Press, // 0 to 1
    Slide, // −1 to 1
}
impl Key {
    pub fn press(time: usize, key: u8, force: f32) -> Self {
        Key { time, key, force, finger: None }
    }
    pub fn release(time: usize, key: u8) -> Self {
        Self::press(time, key, 0.0)
    }
}

#[derive(Clone, Copy)]
pub struct Transport {
    pub playing: bool,
    pub sample: i64, // the number of samples from the start of the song
    pub tempo: f64,
    pub beat: f64,
    pub bar: f64,
    pub numerator: i32,
    pub denominator: i32,
}
impl Default for Transport {
    fn default() -> Self {
        Transport { playing: true, sample: 0, tempo: 120.0, beat: 0.0, bar: 0.0, numerator: 4, denominator: 4 }
    }
}

/// Holds the sound of as many channels as there are. The rest are empty
pub struct Block<'a> {
    pub frames: usize,
    pub input: [&'a [f32]; CHANNELS],
    pub side: Option<[&'a [f32]; CHANNELS]>, // None if it is not connected
    pub output: [&'a mut [f32]; CHANNELS],
    pub more_sides: Vec<Option<[&'a [f32]; CHANNELS]>>, // those after the first one
    pub more_outs: Vec<Option<[&'a mut [f32]; CHANNELS]>>, // those after the main one. None if it is switched off
    pub points: &'a [Point], // in the order of time
    pub keys: &'a [Key],     // in the order of time
    pub transport: Transport,
}

/// One plug-in, as it looks from outside
#[derive(Default)]
pub struct Face {
    pub params: Vec<Param>,
    pub channels: usize,
    pub inputs: usize, // audio inputs. 0 for an instrument, otherwise the same as channels
    pub outputs: usize, // audio outputs. 0 for a product that only sends notes (.clap)
    pub notes: bool,   // is there an input for notes?
    pub sends: bool,   // is there an output for notes?
    pub side_channels: usize, // 0 if there is no sidechain input
    pub more_outs: usize,  // outputs after the main one. They have as many channels as the main one
    pub more_sides: usize, // side-chains after the first one. The same
    pub plugged: [u32; 2], // which of more_outs and of more_sides are switched on, one bit for each
    pub history: Option<NonNull<History>>, // the same
    pub inspector: Option<NonNull<Inspector>>, // None if it was not made with VOLUND
}
impl Face {
    /// process() returned an error
    pub fn broke(&self) -> Stop {
        let mut text = [0 as c_char; 1000];
        if let Some(inspector) = self.inspector {
            // SAFETY: the interface exists until the plug-in is gone. text can be written to up to the length that is passed
            unsafe { (inspector.as_ref().trouble)(inspector.as_ref().this, text.as_mut_ptr(), text.len()) };
        }
        Stop::Broken(read_text(&text))
    }
}

/// Gives a product that plays files of the user something to play: every `[[file]]`, or without `all` only those a project that was loaded has a file for.
/// The path in that project leads nowhere on this computer
pub fn lend(face: &Face, all: bool) {
    static DATA: OnceLock<Vec<u8>> = OnceLock::new();
    let Some(inspector) = face.inspector else { return };
    let data = DATA.get_or_init(|| wav::write(&Wave::new(48000, vec![note()])));
    // SAFETY: the interface exists until the plug-in is gone
    unsafe { (inspector.as_ref().lend)(inspector.as_ref().this, data.as_ptr(), data.len(), all.into()) };
}
/// 4 seconds of a middle C that fades, like a struck string
fn note() -> Vec<f32> {
    (0..4 * 48000).map(|i| {
        let t = f64::from(i) / 48000.0;
        let sum: f64 = (1..=6).map(|k| f64::from(k).powi(-2) * (-t * f64::from(k)).exp() * (TAU * 261.625_565 * f64::from(k) * t).sin()).sum();
        (sum * 0.5 * (1.0 - t / 4.0)) as f32
    }).collect()
}

pub trait Plugin {
    fn face(&self) -> &Face;
    /// Is it a format that joins the delivered points with straight lines?
    fn draws_lines(&self) -> bool;

    /// Changes the number of channels going in. `connected` is whether the sidechain is connected. false if it is not accepted
    fn layout(&mut self, channels: usize, side_channels: usize, connected: bool) -> Done<bool>;
    /// Switches the outputs after the main one and the side-chains after the first one on and off, one bit for each, while it is stopped. `Bench::create()` does this
    fn plug(&mut self, outs: u32, sides: u32);
    /// Puts in the values of all the knobs while it is stopped
    fn set(&mut self, values: &[f64]);
    fn start(&mut self, rate: f64, max_frames: usize, offline: bool) -> bool;
    fn stop(&mut self);
    fn reset(&mut self);
    fn process(&mut self, block: Block) -> Done<()>;
    fn latency(&self) -> usize;
    fn tail(&self) -> u32;

    fn value(&self, param: usize) -> f64;
    /// Empty if it cannot be done
    fn text(&self, param: usize, value: f64) -> String;
    fn parse(&self, param: usize, text: &str) -> Option<f64>;

    fn save(&self) -> Option<Vec<u8>>;
    /// Lets it read `piece` bytes at a time
    fn load(&mut self, data: &[u8], piece: usize) -> bool;

    /// The notes it has sent since this was last asked. The times count from then
    fn take_sent(&mut self) -> Vec<Letter>;

    /// Has it asked for a restart since this was last asked?
    fn take_restart(&self) -> bool;
    /// Has it reported an error since this was last asked? (always false for a format without a way to report)
    fn take_complaint(&self) -> bool;
    /// Has it, since it was made, decided the value of this knob by itself and told us?
    fn wrote(&self, param: usize) -> bool;
}

/// The file of a plug-in that was loaded
pub trait Module {
    fn create(&self) -> Done<Box<dyn Plugin + '_>>;
}

// ---- Parts used for both formats ----

/// The knobs whose values the product has decided by itself and told us
pub struct Heard(Vec<(u32, AtomicBool)>);
impl Heard {
    pub fn new(params: &[Param]) -> Self {
        Heard(params.iter().map(|p| (p.id, AtomicBool::new(false))).collect())
    }
    /// Called in the middle of process(), so it allocates no memory
    pub fn note(&self, id: u32) {
        self.0.iter().filter(|(known, _)| *known == id).for_each(|(_, wrote)| wrote.store(true, Relaxed));
    }
    pub fn wrote(&self, param: usize) -> bool {
        self.0[param].1.load(Relaxed)
    }
}

/// A note that the product sent
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Letter {
    pub time: usize,
    pub channel: i16,
    pub key: i16,
    pub force: Option<f32>, // None if it was released
    pub fits: bool,         // its time is within the block, and not earlier than the one before
}

/// Where the notes that the product sends arrive. That is in the middle of process(), so the room is made beforehand; beyond it, they are not kept
pub struct Post {
    all: RefCell<Vec<Letter>>,
    start: Cell<usize>, // of this block
    frames: Cell<usize>,
    last: Cell<usize>, // the time of the one before, in this block
}
impl Post {
    pub fn new() -> Self {
        Post { all: RefCell::new(Vec::with_capacity(1 << 15)), start: Cell::default(), frames: Cell::default(), last: Cell::default() }
    }
    pub fn begin(&self, frames: usize) {
        self.start.set(self.start.get() + self.frames.replace(frames));
        self.last.set(0);
    }
    pub fn put(&self, time: i64, channel: i16, key: i16, force: Option<f32>) {
        let (at, mut all) = (usize::try_from(time).unwrap_or(usize::MAX), self.all.borrow_mut());
        let fits = at < self.frames.get() && at >= self.last.replace(at);
        if all.len() < all.capacity() {
            all.push(Letter { time: self.start.get().saturating_add(at), channel, key, force, fits });
        }
    }
    pub fn take(&self) -> Vec<Letter> {
        self.start.set(0);
        self.frames.set(0);
        let mut all = self.all.borrow_mut();
        all.drain(..).collect()
    }
}

/// Something the plug-in keeps a pointer to. Its place does not change even if its owner moves
pub struct Fixed<T>(NonNull<T>);
impl<T> Fixed<T> {
    pub fn new(it: T) -> Self {
        Fixed(NonNull::from(Box::leak(Box::new(it))))
    }
    pub fn as_ptr(&self) -> *mut T {
        self.0.as_ptr()
    }
}
impl<T> Deref for Fixed<T> {
    type Target = T;
    fn deref(&self) -> &T {
        // SAFETY: it exists from new() until drop(). To change it, use a Cell or the like inside it
        unsafe { self.0.as_ref() }
    }
}
impl<T> Drop for Fixed<T> {
    fn drop(&mut self) {
        // SAFETY: this came out of a Box in new(). It has one owner
        drop(unsafe { Box::from_raw(self.0.as_ptr()) });
    }
}

/// Text that ends with a 0. Places that are not UTF-8 are replaced
pub fn read_text(from: &[c_char]) -> String {
    let bytes: Vec<u8> = from.iter().take_while(|x| **x != 0).map(|x| x.to_ne_bytes()[0]).collect();
    String::from_utf8_lossy(&bytes).into_owned()
}
