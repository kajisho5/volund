//! Unit tests. What is here are the tools: small products, and a small host that drives them through the CLAP interface
#![allow(clippy::needless_range_loop)] // computing sound reads better when written with the numbers of channels and positions

mod alloc;
mod aloud;
mod app;
mod au;
mod cost;
mod dsp;
mod focus;
mod foot;
mod frame;
mod gauge;
pub(crate) use gauge::play;
mod grid;
mod hand;
mod history;
mod host;
mod job;
mod knobs;
mod letters;
mod library;
mod math;
mod figure;
#[cfg(target_os = "linux")]
mod brought;
mod files;
mod foreign;
mod order;
mod curve;
mod place;
mod played;
mod plate;
mod blueprint;
mod button;
mod note;
mod notes;
mod ports;
mod press;
mod realtime;
mod replay;
mod reset;
mod rest;
mod saved;
mod screen;
mod song;
mod sounds;
mod state;
mod suite;
mod taste;
mod values;
mod kit;
mod surface;
mod view;
mod vst3;
mod wire;
mod words;
pub(crate) mod window;

use crate::effect::{Block, Context, Effect, Setup, Transport};
use crate::formats::Member;
use crate::formats::clap::{abi, factory_of, instance_of};
use crate::glue::{Curve, Knobs, ParamInfo, PluginInfo, Seat, UiInfo};
use crate::memory::Buffer;
use crate::params::{Choice, Level, Range, Steps};
use crate::runtime::instance::{Instance, Product};
use alloc::NoMemory;
use std::cell::Cell;
use std::ffi::{CStr, c_char, c_void};
use std::ops::RangeBounds;
use std::ptr::{null, null_mut};
use std::sync::{Arc, Mutex};
use std::sync::atomic::{AtomicUsize, Ordering};

// ---- Products ------------------------------------------------------------------

// The numbers of the knobs. 1 to 5 are the common frame, from 6 on they belong to the product
const BYPASS: u32 = 1;
const MIX: u32 = 2;
const OUTPUT: u32 = 3;
const AUTO: u32 = 4;
const DELTA: u32 = 5;
const GAIN: u32 = 6;
const LEVEL: u32 = 7;
const MODE: u32 = 8;
const SIZE: u32 = 9;

macro_rules! steps {
    ($kind:ident { $($step:ident),* }) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        enum $kind { $($step),* }
        impl Steps for $kind {
            fn from_index(index: usize) -> Self {
                [$($kind::$step),*][index]
            }
            fn index(self) -> usize {
                self as usize
            }
        }
    };
}
steps!(Mode { A, B, C });
steps!(Size { Small, Large });

struct Params {
    gain: Level,        // -60 to +12 dB. Joined over 20 ms
    level: Range,       // 0 to 1. Not joined, it changes at once
    mode: Choice<Mode>, // A, B and C
    size: Choice<Size>, // Small or Large. Changing it needs a restart
}

impl Knobs for Params {
    const INFO: &'static PluginInfo = &INFO;
    fn new() -> Self {
        Params { gain: Level::new(0), level: Range::new(1), mode: Choice::new(2), size: Choice::new(3) }
    }
    fn each(&mut self, visit: &mut dyn FnMut(Seat<'_>)) {
        visit(self.gain.seat());
        visit(self.level.seat());
        visit(self.mode.seat());
        visit(self.size.seat());
    }
}

const fn knob(n: u32, id: &'static str, name: &'static str, min: f64, max: f64, default: f64) -> ParamInfo {
    ParamInfo {
        n, id, name, help: "", unit: "", min, max, default, k: 1.0, smooth_ms: 0.0, curve: Curve::Lin, automate: true, restart: false,
        min_label: None, max_label: None, steps: &[], slot: None, look: None,
    }
}
const fn stepped(n: u32, id: &'static str, name: &'static str, steps: &'static [&'static str]) -> ParamInfo {
    ParamInfo { curve: Curve::Step, steps, ..knob(n, id, name, 0.0, steps.len() as f64 - 1.0, 0.0) }
}
const OFF_ON: &[&str] = &["Off", "On"];
const fn params() -> [ParamInfo; 9] {
    [
        stepped(BYPASS, "volund.bypass", "Bypass", OFF_ON),
        ParamInfo { unit: "%", smooth_ms: 20.0, ..knob(MIX, "volund.mix", "Mix", 0.0, 100.0, 100.0) },
        ParamInfo { unit: "dB", smooth_ms: 20.0, ..knob(OUTPUT, "volund.output", "Output", -24.0, 24.0, 0.0) },
        stepped(AUTO, "volund.autogain", "Auto Gain", OFF_ON),
        stepped(DELTA, "volund.delta", "Delta", OFF_ON),
        ParamInfo { unit: "dB", smooth_ms: 20.0, slot: Some(0), ..knob(GAIN, "gain", "Gain", -60.0, 12.0, 0.0) },
        ParamInfo { slot: Some(1), ..knob(LEVEL, "level", "Level", 0.0, 1.0, 0.0) },
        ParamInfo { slot: Some(2), ..stepped(MODE, "mode", "Mode", &["A", "B", "C"]) },
        ParamInfo { slot: Some(3), restart: true, ..stepped(SIZE, "size", "Size", &["Small", "Large"]) },
    ]
}

static INFO: PluginInfo = info(false);
static SIDE_INFO: PluginInfo = info(true); // with a side-chain

const fn info(sidechain: bool) -> PluginInfo {
    PluginInfo {
        id: c"com.example.unit", name: c"Unit", version: c"1.2.3", summary: c"for tests", vendor: c"Example Audio", url: c"https://example.com",
        features: &[c"audio-effect", c"stereo", c"mono"], vst3_features: "Fx", au_type: c"aufx", au_subtype: c"Unit", au_maker: c"Exmp",
        vst3_id: [0x10, 0x32, 0x54, 0x76, 0x98, 0xba, 0xdc, 0xfe, 1, 2, 3, 4, 5, 6, 7, 8],
        params: &const { params() },
        readouts: &[], actions: &[], saved: &[], files: &[], pages: &[], auto_pages: false, mono: true, stereo: true, sidechain, sidechains: &[], outputs: &[], notes: false, mpe: false, pedals: false, sends: false, instrument: false, silent: false, live_bypass: false, replay: false,
        ui: UiInfo { dark: Some(false), ..UiInfo::STANDARD }, // the same picture on every PC
        sounds: &[],
    }
}

/// Applies a gain to the input. B turns it upside down, C halves it
#[derive(Default)]
struct Gain;
impl Effect for Gain {
    type Params = Params;
    fn process(&mut self, p: &Params, b: &mut Block) {
        let s = [1.0, -1.0, 0.5][p.mode.now().index()];
        for c in 0..b.channels() {
            let (x, y) = b.io(c);
            for i in 0..x.len() {
                y[i] = x[i] * p.gain.gain(i) * s;
            }
        }
    }
    fn tail(&self, _: &Params) -> f64 {
        0.0
    }
}

/// A product that comes out late. Small is 100 samples, Large is 1000
#[derive(Default)]
struct Late {
    line: [Buffer<f32>; 2],
    at: usize,
}
impl Effect for Late {
    type Params = Params;
    fn prepare(&mut self, p: &Params, s: &Setup) {
        self.line = [0; 2].map(|_| s.buffer(self.latency(p)));
    }
    fn reset(&mut self) {
        self.line.iter_mut().for_each(|line| line.fill(0.0));
        self.at = 0;
    }
    fn process(&mut self, p: &Params, b: &mut Block) {
        for i in 0..b.frames() {
            for c in 0..b.channels() {
                let (x, y) = b.io(c);
                y[i] = self.line[c][self.at] * p.gain.gain(i);
                self.line[c][self.at] = x[i];
            }
            self.at = (self.at + 1) % self.line[0].len();
        }
    }
    fn latency(&self, p: &Params) -> usize {
        if p.size == Size::Small { 100 } else { 1000 }
    }
    fn tail(&self, _: &Params) -> f64 {
        0.0
    }
}

/// A reverb that repeats every 48 samples at half the size. How bright it is gets decided in control()
#[derive(Default)]
struct Echo {
    line: [Buffer<f32>; 2],
    dull: [f32; 2],
    bright: f32,
    at: usize,
    rate: f64,
}
impl Echo {
    const EVERY: usize = 48;
}
impl Effect for Echo {
    type Params = Params;
    fn prepare(&mut self, _: &Params, s: &Setup) {
        self.line = [0; 2].map(|_| s.buffer(Self::EVERY));
        self.rate = s.rate;
    }
    fn reset(&mut self) {
        self.line.iter_mut().for_each(|line| line.fill(0.0));
        self.dull = [0.0; 2];
        self.at = 0;
    }
    fn control(&mut self, p: &Params, _: &Context) {
        self.bright = 0.5 + 0.5 * p.level.now();
    }
    fn process(&mut self, p: &Params, b: &mut Block) {
        for i in 0..b.frames() {
            for c in 0..b.channels() {
                let (x, y) = b.io(c);
                let old = &mut self.line[c][self.at];
                self.dull[c] += self.bright * (*old - self.dull[c]);
                *old = x[i] + 0.5 * self.dull[c];
                y[i] = *old * p.gain.gain(i);
            }
            self.at = (self.at + 1) % Self::EVERY;
        }
    }
    fn tail(&self, _: &Params) -> f64 {
        16.0 * Self::EVERY as f64 / self.rate // 6 dB each time. 96 dB after 16 times
    }
}

/// Keeps sounding even without input
#[derive(Default)]
struct Hum {
    at: usize,
}
impl Effect for Hum {
    type Params = Params;
    fn reset(&mut self) {
        self.at = 0;
    }
    fn process(&mut self, _: &Params, b: &mut Block) {
        for i in 0..b.frames() {
            for c in 0..b.channels() {
                let (x, y) = b.io(c);
                y[i] = x[i] + 0.001 * (self.at + 1) as f32;
            }
            self.at = (self.at + 1) % 100;
        }
    }
    fn tail(&self, _: &Params) -> f64 {
        f64::INFINITY
    }
}

/// Turns the values of the knobs straight into sound. Left is gain (dB), right is level
#[derive(Default)]
struct Scope;
impl Effect for Scope {
    type Params = Params;
    fn process(&mut self, p: &Params, b: &mut Block) {
        for i in 0..b.frames() {
            b.output(0)[i] = p.gain.at(i);
            b.output(1)[i] = p.level.at(i);
        }
    }
    fn tail(&self, _: &Params) -> f64 {
        f64::INFINITY
    }
}

/// Turns a knob with steps into sound. Left is mode, right is whether it changed
#[derive(Default)]
struct Digits;
impl Effect for Digits {
    type Params = Params;
    fn process(&mut self, p: &Params, b: &mut Block) {
        b.output(0).fill(p.mode.now().index() as f32);
        b.output(1).fill(p.mode.changed().into());
    }
    fn tail(&self, _: &Params) -> f64 {
        f64::INFINITY
    }
}

/// Adds the sound of the side-chain. Also remembers the tempo and the position in the song
#[derive(Default)]
struct Key;
thread_local! {
    static CONNECTED: Cell<bool> = const { Cell::new(false) };
    static HEARD: Cell<Option<Transport>> = const { Cell::new(None) };
}
impl Effect for Key {
    type Params = Params;
    fn control(&mut self, _: &Params, cx: &Context) {
        HEARD.set(Some(*cx.transport()));
    }
    fn process(&mut self, _: &Params, b: &mut Block) {
        CONNECTED.set(b.side(0).is_some());
        for c in 0..b.channels() {
            let side = b.side(c);
            let (x, y) = b.io(c);
            for i in 0..x.len() {
                y[i] = x[i] + side.map_or(0.0, |side| side[i]);
            }
        }
    }
    fn tail(&self, _: &Params) -> f64 {
        0.0
    }
}

// ---- Sound ---------------------------------------------------------------------

/// Random numbers decided by a seed. The sequence is the same in every environment
struct Dice(u64);
impl Dice {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let x = (self.0 ^ (self.0 >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        let x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        x ^ (x >> 31)
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
    fn unit(&mut self) -> f64 {
        (self.next() >> 32) as f64 / 4_294_967_295.0 // 0 to 1
    }
}

#[derive(Clone, Debug, PartialEq)]
struct Audio([Vec<f32>; 2]);
impl Audio {
    fn new(frames: usize) -> Self {
        Audio([vec![0.0; frames], vec![0.0; frames]])
    }
    /// `sample(channel, position)`
    fn make(frames: usize, mut sample: impl FnMut(usize, usize) -> f64) -> Self {
        Audio([0, 1].map(|c| (0..frames).map(|i| sample(c, i) as f32).collect()))
    }
    fn noise(frames: usize) -> Self {
        Self::noise_of(frames, 0.5, 1)
    }
    fn noise_of(frames: usize, size: f64, seed: u64) -> Self {
        let mut dice = Dice(seed);
        Self::make(frames, |_, _| (dice.unit() * 2.0 - 1.0) * size)
    }
    fn late(&self, by: usize) -> Self {
        Self::make(self.len(), |c, i| if i < by { 0.0 } else { self.0[c][i - by].into() })
    }
    /// Sound, silence, and sound again
    fn gapped(sound: usize, gap: usize, again: usize) -> Self {
        let mut a = Self::noise(sound + gap + again);
        a.0.iter_mut().for_each(|c| c[sound..sound + gap].fill(0.0));
        a
    }
    /// Sound and silence take turns, with random lengths
    fn bursts(frames: usize, longest_sound: usize, longest_silence: usize, seed: u64) -> Self {
        let (mut dice, mut a, mut at) = (Dice(seed), Self::new(frames), 0);
        while at < frames {
            let sound = 1 + dice.below(longest_sound);
            for i in at..frames.min(at + sound) {
                a.0.iter_mut().for_each(|c| c[i] = (dice.unit() - 0.5) as f32);
            }
            at += sound + dice.below(longest_silence);
        }
        a
    }
    fn len(&self) -> usize {
        self.0[0].len()
    }
    fn is_quiet(&self, range: std::ops::Range<usize>) -> bool {
        self.0.iter().all(|c| c[range.clone()].iter().all(|x| *x == 0.0))
    }
    fn part(&self, range: impl RangeBounds<usize> + Clone) -> Self {
        Audio([0, 1].map(|c| self.0[c][(range.start_bound().cloned(), range.end_bound().cloned())].to_vec()))
    }
    /// The first position that differs by even one bit. +0 and -0 are both silence, so they count as the same
    fn differs_at(&self, other: &Self) -> Option<usize> {
        assert_eq!(self.len(), other.len());
        (0..self.len()).find(|&i| (0..2).any(|c| self.0[c][i] != other.0[c][i] || self.0[c][i].is_nan()))
    }
    /// The largest difference (dBFS). NaN counts as the largest difference
    fn worst_db(&self, other: &Self) -> f64 {
        assert_eq!(self.len(), other.len());
        let all = self.0.iter().flatten().zip(other.0.iter().flatten());
        let worst = all.map(|(a, b)| (f64::from(*a) - f64::from(*b)).abs()).fold(0.0, |w, d| if d <= w { w } else { d });
        20.0 * (worst + 1e-30).log10()
    }
    /// The mean square
    fn level_db(&self, range: std::ops::Range<usize>) -> f64 {
        let sum: f64 = self.0.iter().flat_map(|c| &c[range.clone()]).map(|x| f64::from(*x) * f64::from(*x)).sum();
        10.0 * (sum / (2 * range.len()) as f64 + 1e-30).log10()
    }
}

// ---- The host ------------------------------------------------------------------

/// (position counted from the start of the sound, knob, host value)
type Event = (usize, u32, f64);

/// Moves random knobs at random times
fn moves(frames: usize, every: usize, which: &[u32], seed: u64) -> Vec<Event> {
    let (mut dice, mut events, mut at) = (Dice(seed), Vec::new(), 0);
    loop {
        at += dice.below(2 * every);
        if at >= frames {
            return events;
        }
        let param = which[dice.below(which.len())];
        let steps = INFO.params[param as usize - 1].steps.len();
        events.push((at, param, if steps > 0 { dice.below(steps) as f64 } else { dice.unit() }));
    }
}

/// What the plugin calls back, on the side of the host
struct Desk {
    host: abi::Host,
    restarts: AtomicUsize,
    callbacks: AtomicUsize,
    dirty: AtomicUsize,
    wakes: AtomicUsize, // how many times it was told that the project has changed
    log: Mutex<String>,
}
impl Desk {
    unsafe fn of<'a>(host: *const abi::Host) -> &'a Desk {
        // SAFETY: made by Rig, and not used for longer than Rig
        unsafe { &*(*host).data.cast::<Desk>() }
    }
}

/// The result of one block
#[derive(Clone, Copy, Debug)]
struct Part {
    at: usize,
    frames: usize,
    resting: bool,
    silent: bool,
}

/// A notice that came from the plugin
#[derive(Clone, Copy, Debug, PartialEq)]
struct Told {
    at: usize,
    kind: u16,
    param: u32,
    value: f64,
}

/// The part used from the main thread. It can be used while sound is being processed too. Not used after Rig is gone
#[derive(Clone, Copy)]
struct Front {
    plugin: *const abi::Plugin,
    desk: *mut Desk,
    params: &'static abi::Params,
    state: &'static abi::State,
}
// SAFETY: apart from processing sound, it may be called from any thread
unsafe impl Send for Front {}

struct Rig {
    front: Front,
    channels: usize,
    parts: Vec<Part>,
    told: Vec<Told>,
    side: Option<Audio>,
    side_channels: Option<usize>, // if not there, the same number as the main one
    room: usize,                  // how many notices from the plugin it takes in one block
    tempo: f64,                   // if 0, the tempo and the position in the song are not passed
    tempo_at: usize,              // if not 0, they are told at this time inside the block, not at its start
    now: usize,                   // the position counted from start()
    failures: usize,              // the number of blocks that failed to process
}

impl std::ops::Deref for Rig {
    type Target = Front;
    fn deref(&self) -> &Front {
        &self.front
    }
}

/// The usual conditions: 48 kHz, stereo
fn rig<E: Effect>(settings: &[(u32, f64)]) -> Rig {
    Rig::new(Product::of::<E>(), settings, 48000.0, 2)
}
fn product_of<E: Effect>(info: &'static PluginInfo) -> Product {
    Product { info, ..Product::of::<E>() }
}
/// With a side-chain
fn side_rig<E: Effect>(settings: &[(u32, f64)]) -> Rig {
    Rig::new(product_of::<E>(&SIDE_INFO), settings, 48000.0, 2)
}
/// The description of a product with only the rules for gain changed
fn other_gain(change: impl Fn(&mut ParamInfo)) -> &'static PluginInfo {
    let params = Box::leak(Box::new(params()));
    change(&mut params[GAIN as usize - 1]);
    Box::leak(Box::new(PluginInfo { params, ..info(false) }))
}

impl Front {
    fn it<'a>(self) -> &'a Instance {
        // SAFETY: made by Rig, and not used for longer than Rig
        unsafe { instance_of(self.plugin) }
    }
    fn desk(&self) -> &Desk {
        // SAFETY: it lives until Rig is gone
        unsafe { &*self.desk }
    }
    fn find<T>(&self, id: &CStr) -> &'static T {
        find(self.plugin, id)
    }
    /// Moves knobs while no sound is running
    fn flush(&self, settings: &[(u32, f64)]) {
        let events: Vec<_> = settings.iter().map(|&(param, value)| turn((0, param, value), 0)).collect();
        let list = List { turns: &events, transport: None };
        // SAFETY: all of them live until the call is over
        unsafe { (self.params.flush)(self.plugin, &list.events(), null()) };
    }
    fn on_main_thread(&self) {
        // SAFETY: the same
        unsafe { ((*self.plugin).on_main_thread)(self.plugin) };
    }
    fn restarts(&self) -> usize {
        self.desk().restarts.load(Ordering::Relaxed)
    }
    fn callbacks(&self) -> usize {
        self.desk().callbacks.load(Ordering::Relaxed)
    }
    fn dirty(&self) -> usize {
        self.desk().dirty.load(Ordering::Relaxed)
    }
    /// What was left in the log of the host. Reading it empties it
    fn take_log(&self) -> String {
        std::mem::take(&mut *self.desk().log.lock().unwrap())
    }
    fn value(&self, param: u32) -> f64 {
        let mut x = -1.0;
        // SAFETY: plugin lives until Rig is gone
        unsafe { assert!((self.params.value)(self.plugin, param, &mut x)) };
        x
    }
    /// All values as they are now
    fn settings(&self) -> Vec<(u32, f64)> {
        INFO.params.iter().map(|p| (p.n, self.value(p.n))).collect()
    }
    fn latency(&self) -> u32 {
        // SAFETY: the same
        unsafe { (self.find::<abi::Samples>(abi::LATENCY).get)(self.plugin) }
    }
    fn tail(&self) -> u32 {
        // SAFETY: the same
        unsafe { (self.find::<abi::Samples>(abi::TAIL).get)(self.plugin) }
    }

    fn save(&self) -> Vec<u8> {
        self.save_by(usize::MAX)
    }
    /// `step` is the most that is handed over at a time
    fn save_by(&self, step: usize) -> Vec<u8> {
        unsafe extern "C" fn write(to: *const abi::OutStream, from: *const c_void, n: u64) -> i64 {
            // SAFETY: ctx is what is passed below. n bytes can be read from `from`
            unsafe {
                let (data, step) = &mut *(*to).ctx.cast::<(Vec<u8>, usize)>();
                let n = (n as usize).min(*step);
                data.extend_from_slice(std::slice::from_raw_parts(from.cast(), n));
                n as i64
            }
        }
        let mut to = (Vec::new(), step);
        // SAFETY: all of them live until the call is over
        unsafe { assert!((self.state.save)(self.plugin, &abi::OutStream { ctx: (&raw mut to).cast(), write: Some(write) })) };
        to.0
    }
    fn load(&self, data: &[u8]) -> bool {
        self.load_by(data, usize::MAX).0
    }
    /// Whether it could be read, and how much was read
    fn load_by(&self, data: &[u8], step: usize) -> (bool, usize) {
        unsafe extern "C" fn read(from: *const abi::InStream, to: *mut c_void, n: u64) -> i64 {
            // SAFETY: ctx is what is passed below. n bytes can be written to `to`
            unsafe {
                let (data, step, at) = &mut *(*from).ctx.cast::<(&[u8], usize, usize)>();
                let n = (n as usize).min(*step).min(data.len() - *at);
                to.cast::<u8>().copy_from_nonoverlapping(data[*at..].as_ptr(), n);
                *at += n;
                n as i64
            }
        }
        let mut from = (data, step, 0);
        // SAFETY: the same
        let loaded = unsafe { (self.state.load)(self.plugin, &abi::InStream { ctx: (&raw mut from).cast(), read: Some(read) }) };
        (loaded, from.2)
    }
}

impl Rig {
    fn new(product: Product, settings: &[(u32, f64)], rate: f64, channels: usize) -> Rig {
        Rig::of(Member::only(product), INFO.id, settings, rate, channels)
    }
    /// The product with this id in a file that holds all of these
    fn of(all: &'static [Member], id: &CStr, settings: &[(u32, f64)], rate: f64, channels: usize) -> Rig {
        unsafe extern "C" fn extension(_: *const abi::Host, id: *const c_char) -> *const c_void {
            unsafe extern "C" fn log(host: *const abi::Host, _: i32, text: *const c_char) {
                // SAFETY: valid, passed by the plugin
                unsafe { Desk::of(host).log.lock().unwrap().push_str(&CStr::from_ptr(text).to_string_lossy()) };
            }
            unsafe extern "C" fn mark_dirty(host: *const abi::Host) {
                // SAFETY: the same
                unsafe { Desk::of(host) }.dirty.fetch_add(1, Ordering::Relaxed);
            }
            static LOG: abi::HostLog = abi::HostLog { log: Some(log) };
            static STATE: abi::HostState = abi::HostState { mark_dirty: Some(mark_dirty) };
            // SAFETY: the same
            let id = unsafe { CStr::from_ptr(id) };
            if id == abi::LOG { (&raw const LOG).cast() } else if id == abi::STATE { (&raw const STATE).cast() } else { null() }
        }
        unsafe extern "C" fn restart(host: *const abi::Host) {
            // SAFETY: the same
            unsafe { Desk::of(host) }.restarts.fetch_add(1, Ordering::Relaxed);
        }
        unsafe extern "C" fn callback(host: *const abi::Host) {
            // SAFETY: the same
            unsafe { Desk::of(host) }.callbacks.fetch_add(1, Ordering::Relaxed);
        }
        unsafe extern "C" fn wake(host: *const abi::Host) {
            // SAFETY: the same
            unsafe { Desk::of(host) }.wakes.fetch_add(1, Ordering::Relaxed);
        }
        let (name, empty, version) = (c"Unit".as_ptr(), c"".as_ptr(), abi::VERSION);
        let host = abi::Host {
            version, data: null_mut(), name, vendor: empty, url: empty, host_version: c"1".as_ptr(), get_extension: Some(extension),
            request_restart: Some(restart), request_process: Some(wake), request_callback: Some(callback),
        };
        let desk = Box::into_raw(Box::new(Desk { host, restarts: AtomicUsize::new(0), callbacks: AtomicUsize::new(0), dirty: AtomicUsize::new(0), wakes: AtomicUsize::new(0), log: Mutex::default() }));
        let factory = factory_of(all);
        // SAFETY: factory is always there. desk lives longer than the plugin. The same holds everywhere in this function
        let plugin = unsafe {
            (*desk).host.data = desk.cast();
            ((*factory).create)(factory, &raw const (*desk).host, id.as_ptr())
        };
        assert!(!plugin.is_null());
        // SAFETY: the same
        unsafe { assert!(((*plugin).init)(plugin)) };
        let mut rig = Rig {
            front: Front { plugin, desk, params: find(plugin, abi::PARAMS), state: find(plugin, abi::STATE) }, channels, parts: Vec::new(),
            told: Vec::with_capacity(1 << 16), // so that the side of the host does not allocate while sound is being processed
            side: None, side_channels: None, room: usize::MAX, tempo: 0.0, tempo_at: 0, now: 0, failures: 0,
        };
        if channels == 1 {
            let port = |input| abi::PortRequest { input, index: 0, channels: 1, kind: abi::MONO.as_ptr(), details: null() };
            let ports: &abi::ConfigurablePorts = rig.find(abi::CONFIGURABLE_PORTS);
            // SAFETY: the same
            unsafe { assert!((ports.apply)(plugin, [port(false), port(true)].as_ptr(), if rig.it().info().instrument { 1 } else { 2 })) };
        }
        rig.flush(settings);
        assert!(rig.start(rate));
        rig
    }

    /// false if it was refused
    fn start(&mut self, rate: f64) -> bool {
        self.now = 0;
        // SAFETY: plugin lives until Rig is gone
        unsafe { ((*self.plugin).activate)(self.plugin, rate, 1, 4096) && ((*self.plugin).start_processing)(self.plugin) }
    }
    fn stop(&self) {
        // SAFETY: the same
        unsafe {
            ((*self.plugin).stop_processing)(self.plugin);
            ((*self.plugin).deactivate)(self.plugin);
        }
    }
    fn reset(&self) {
        let _guard = NoMemory::new();
        // SAFETY: the same
        unsafe { ((*self.plugin).reset)(self.plugin) };
    }
    fn run(&mut self, input: &Audio) -> Audio {
        self.play(input, &[], 64)
    }
    /// `cut` is the length of a block. If negative, random lengths (0 to 199) with that number as the seed
    fn play(&mut self, input: &Audio, events: &[Event], cut: isize) -> Audio {
        let (mut dice, mut out) = (Dice(cut.unsigned_abs() as u64), Audio::new(input.len()));
        let (mut at, mut next) = (0, 0);
        while at < input.len() {
            let frames = (input.len() - at).min(if cut > 0 { cut as usize } else { dice.below(200) });
            let first = next;
            while events.get(next).is_some_and(|e| e.0 < at + frames) {
                next += 1;
            }
            let turns: Vec<_> = events[first..next].iter().map(|&e| turn(e, at)).collect();
            self.block(input, &mut out, at, frames, &turns);
            at += frames;
        }
        out
    }

    fn block(&mut self, input: &Audio, out: &mut Audio, at: usize, frames: usize, turns: &[abi::ParamValue]) {
        unsafe extern "C" fn push(list: *const abi::OutputEvents, e: *const abi::Header) -> bool {
            // SAFETY: ctx is the told passed below, how many are left, and the position. A notice can be read for the length given in its header
            unsafe {
                let (told, room, at) = &mut *(*list).ctx.cast::<(&mut Vec<Told>, usize, usize)>();
                if *room == 0 {
                    return false;
                }
                *room -= 1;
                let head = *e;
                // every notice about a knob has the number right after the header
                let param = (*e.cast::<abi::Gesture>()).param;
                let value = if head.kind == abi::PARAM_VALUE { (*e.cast::<abi::ParamValue>()).value } else { 0.0 };
                told.push(Told { at: *at + head.time as usize, kind: head.kind, param, value });
            }
            true
        }
        let port = |data: &mut [*mut f32; 2], channels: usize| abi::AudioBuffer {
            data32: data.as_mut_ptr(), data64: null_mut(), channels: channels as u32, latency: 0, constant_mask: 0,
        };
        let mut from = [0, 1].map(|c| input.0[c][at..].as_ptr().cast_mut());
        let mut key = [0, 1].map(|c| self.side.as_ref().map_or(null_mut(), |side| side.0[c][at..].as_ptr().cast_mut()));
        let mut to = out.0.each_mut().map(|c| c[at..].as_mut_ptr());
        let inputs = [port(&mut from, self.channels), port(&mut key, self.side_channels.unwrap_or(self.channels))];
        let mut output = port(&mut to, self.channels);

        let beats = (self.now + self.tempo_at) as f64 * self.tempo / 60.0 / 48000.0 * abi::FRACTION;
        let header = abi::Header { size: size_of::<abi::Transport>() as u32, time: self.tempo_at as u32, space: abi::CORE_SPACE, kind: abi::TRANSPORT, flags: 0 };
        let transport = abi::Transport {
            header, flags: abi::IS_PLAYING | abi::HAS_TEMPO | abi::HAS_BEATS, song_beats: beats.round() as i64, song_seconds: 0, tempo: self.tempo,
            tempo_step: 0.0, loop_start_beats: 0, loop_end_beats: 0, loop_start_seconds: 0, loop_end_seconds: 0, bar_start: 0, bar_number: 0,
            numerator: 0, denominator: 0,
        };
        let inside = (1..frames).contains(&self.tempo_at);
        let list = List { turns, transport: inside.then_some(&transport) };
        let mut told = (&mut self.told, self.room, at);
        let process = abi::Process {
            steady_time: self.now as i64, frames: frames as u32,
            transport: if self.tempo > 0.0 && self.tempo_at == 0 { &raw const transport } else { null() },
            inputs: inputs.as_ptr(), outputs: &raw mut output, input_count: if self.side.is_some() { 2 } else { 1 }, output_count: 1,
            in_events: &raw const *Box::new(list.events()), out_events: &abi::OutputEvents { ctx: (&raw mut told).cast(), try_push: Some(push) },
        };
        let status = {
            let _guard = NoMemory::new();
            // SAFETY: all of them live until the call is over
            unsafe { ((*self.plugin).process)(self.plugin, &process) }
        };
        self.failures += usize::from(status == abi::PROCESS_ERROR);
        let silent = output.constant_mask == (1 << self.channels) - 1;
        self.parts.push(Part { at, frames, resting: status == abi::PROCESS_SLEEP, silent });
        self.now += frames;
    }

    fn ever_rested(&self) -> bool {
        self.parts.iter().any(|x| x.resting)
    }
}

impl Drop for Rig {
    fn drop(&mut self) {
        self.stop();
        // SAFETY: nobody uses it after this
        unsafe {
            ((*self.plugin).destroy)(self.plugin);
            drop(Box::from_raw(self.desk));
        }
        if !std::thread::panicking() {
            assert_eq!(self.failures, 0, "some blocks failed to process");
        }
    }
}

fn find<T>(plugin: *const abi::Plugin, id: &CStr) -> &'static T {
    // SAFETY: the table of an extension is there as long as the plugin is loaded. The caller picks T to match id
    unsafe { ((*plugin).get_extension)(plugin, id.as_ptr()).cast::<T>().as_ref() }.expect("no such extension")
}

fn turn((at, param, value): Event, from: usize) -> abi::ParamValue {
    let header = abi::Header { size: size_of::<abi::ParamValue>() as u32, time: (at - from) as u32, space: abi::CORE_SPACE, kind: abi::PARAM_VALUE, flags: 0 };
    abi::ParamValue { header, param, cookie: null_mut(), note: -1, port: -1, channel: -1, key: -1, value }
}

/// The notices delivered to the plugin
struct List<'a> {
    turns: &'a [abi::ParamValue],
    transport: Option<&'a abi::Transport>,
}
impl List<'_> {
    fn events(&self) -> abi::InputEvents {
        unsafe extern "C" fn size(e: *const abi::InputEvents) -> u32 {
            // SAFETY: ctx is the List passed below
            let list = unsafe { &*(*e).ctx.cast::<List>() };
            (list.turns.len() + usize::from(list.transport.is_some())) as u32
        }
        unsafe extern "C" fn get(e: *const abi::InputEvents, i: u32) -> *const abi::Header {
            // SAFETY: the same
            let list = unsafe { &*(*e).ctx.cast::<List>() };
            match (list.turns.get(i as usize), list.transport) {
                (Some(turn), _) => std::ptr::from_ref(turn).cast(),
                (None, Some(transport)) => std::ptr::from_ref(transport).cast(),
                (None, None) => null(),
            }
        }
        abi::InputEvents { ctx: std::ptr::from_ref(self).cast_mut().cast(), size: Some(size), get: Some(get) }
    }
}
