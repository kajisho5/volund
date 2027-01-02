//! One plugin. The part that is the same for every format of the host: the values of the settings, the start and the end of the sound, saving

use crate::effect::Effect;
use crate::glue::{Knobs, OwnInfo, ParamInfo, PluginInfo};
use crate::memory::NoMemory;
use crate::runtime::atom::{AtomicBool, AtomicU8, AtomicU32, AtomicU64, fence};
use crate::runtime::core::{Fresh, make};
use crate::runtime::denormals::NoDenormals;
use crate::runtime::engine::{Engine, Io, Place, Trouble};
use crate::runtime::files::{Files, Owner};
use crate::runtime::fingers::{Fingers, Followed};
use crate::runtime::keys::Message;
use crate::runtime::replay::{Plan, Use, WORTH};
use crate::runtime::sounds::{Now, Origin, has_rows};
use crate::runtime::state::{Extra, load_state, save_state};
use crate::runtime::taste::{self, Taste};
use crate::runtime::vault::{Vault, defaults, lay};
use crate::runtime::wire::{News, Watch, Wire};
use crate::view::screen::Listen;
use std::any::Any;
use std::collections::BTreeMap;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex, MutexGuard, Once, PoisonError};

/// One product. With this, any number of plugins can be made
#[derive(Clone, Copy)]
pub(crate) struct Product {
    pub info: &'static PluginInfo,
    pub create: fn() -> Fresh,
}

impl Product {
    pub(crate) const fn of<E: Effect>() -> Self {
        Product { info: E::Params::INFO, create: make::<E> }
    }
}

/// What it wants to ask of the host
pub(crate) const ASK_RESTART: u8 = 1; // wants to be stopped and started again
pub(crate) const ASK_REPORT: u8 = 2; // wants report() to be called on the main thread
pub(crate) const ASK_DIRTY: u8 = 4; // the product kept something, so the project is no longer the one that was saved

/// What is in `Instance::hands`
const HELD: u8 = 1; // it is held
const TURNED: u8 = 2; // the value was changed. The audio thread has not seen it yet
/// What is in `Stage::told`
const GRABBED: u8 = 1; // the host has been told that it began to move
const DUE: u8 = 2; // the value has not been told yet

/// One message to the host. A knob begins to move, its value changes, and the move ends
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Note {
    Begin,
    Value,
    End,
}

struct AtomicF64(AtomicU64);

impl AtomicF64 {
    fn new(x: f64) -> Self {
        AtomicF64(AtomicU64::new(x.to_bits()))
    }
    fn load(&self, order: Ordering) -> f64 {
        f64::from_bits(self.0.load(order))
    }
    fn store(&self, x: f64, order: Ordering) {
        self.0.store(x.to_bits(), order);
    }
    fn swap(&self, x: f64, order: Ordering) -> f64 {
        f64::from_bits(self.0.swap(x.to_bits(), order))
    }
}

/// The part that may be touched from any thread
pub(crate) struct Instance {
    product: Product,
    index_of: Box<[Option<u16>]>, // number → which one it is
    values: Box<[AtomicF64]>,     // the latest host values
    hands: Box<[AtomicU8]>,       // how the knobs are being moved in the window (HELD and TURNED)
    presses: Box<[AtomicU32]>,    // for each button in the window, how many times it was pressed. Only goes up
    fingers: Option<Fingers>,     // the keys pressed in the window. Only for products with a keyboard there
    handed: Arc<AtomicBool>,      // something in hands, presses or fingers has changed
    zoom: AtomicU32,              // the size of the window, as the bits of an f32. 0 if the user never changed it
    loads: AtomicU32,             // twice the number of loads. While it is odd, writing is under way
    asks: AtomicU8,
    restarting: AtomicBool,
    active: AtomicBool,
    failed: AtomicBool,
    offline: AtomicBool,
    remembers: AtomicBool, // false if the program that runs the plugin does not want the replay memory
    main: AtomicU8, // the number of channels
    side: AtomicU8,
    starts: AtomicU32,
    faults: AtomicU32,
    latency: AtomicU32,
    tail: AtomicU32,
    plan: Mutex<Plan>,              // whether to use the replay memory. Normally the cost of computing decides
    trouble: Mutex<Option<String>>, // why the sound could not start
    sounds: Mutex<Now>, // which of the sounds with names it is. The audio thread does not look at it
    wire: Option<Arc<Wire>>, // the wire from the sound to the window. Only for products with values to show in the window
    vault: Option<Arc<Vault>>, // the numbers of [[saved]]. Only for products that have them
    files: Option<Owner>,      // the files the user chose. Only for products with [[file]]
}

/// The part the audio thread uses. Only at the start and at the end does the main thread use it
pub(crate) struct Stage {
    engine: Engine,
    values: Vec<f64>,   // the values that have reached the audio thread
    incoming: Vec<f64>, // where a loaded state is copied to
    followed: Option<Followed>, // how far the sound is with fingers
    pressed: Vec<u32>,  // for each button, how many presses have been handed to the product
    told: Vec<u8>,      // what the host has been told of the values from write() and those moved in the window (GRABBED and DUE)
    waiting: bool,      // whether anything is left to tell
    seen_loads: u32,
    rate: f64,
    tail: f64,     // the tail shown to the host (seconds)
    spoiled: bool, // it panicked on the way. At the next start, the product is made anew
}

pub(crate) fn lock<T>(x: &Mutex<T>) -> MutexGuard<'_, T> {
    x.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The place and the reason of the latest panic
static LAST_PANIC: Mutex<Option<String>> = Mutex::new(None);

/// Receives the notices of panics, only those of this product. The standard behavior would print text to the screen on the audio thread
pub(crate) fn catch_panics() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        std::panic::set_hook(Box::new(|info| {
            let what = info.payload();
            let text = what.downcast_ref::<&str>().copied().or_else(|| what.downcast_ref::<String>().map(String::as_str));
            let text = text.unwrap_or("a panic without a reason");
            #[cfg(test)]
            eprintln!("{info}"); // in tests, we want to see where it failed
            *lock(&LAST_PANIC) = Some(info.location().map_or(text.into(), |at| format!("{}:{}: {text}", at.file(), at.line())));
        }));
    });
}

/// What the checking tool is shown. Unlike the message to the host, it does not go away when read
pub(crate) fn last_panic() -> String {
    lock(&LAST_PANIC).clone().unwrap_or_default()
}

/// Even if it panics on the way, does not let it out to the host. If it got out, the whole DAW would go down
pub(crate) fn shielded<R>(f: impl FnOnce() -> R) -> Result<R, Box<dyn Any + Send>> {
    catch_unwind(AssertUnwindSafe(f))
}

/// The seconds one cell of the product takes to compute. Passing test sound through the running instance could spoil learned values and the like,
/// so it is measured on a separate one. A product found to be light can get heavy with other settings, so it is measured again, up to 3 times
fn weigh(product: Product, rate: f64, channels: usize, host_values: &[f64]) -> f64 {
    static KNOWN: Mutex<BTreeMap<usize, (f64, u32)>> = Mutex::new(BTreeMap::new());
    let mut known = lock(&KNOWN);
    let (seconds, times) = known.entry(std::ptr::from_ref(product.info).addr()).or_default();
    if *seconds < WORTH && *times < 3 {
        *times += 1;
        // If it cannot be measured, it is treated as light. A real fault also happens in the real run after this, and is reported there
        *seconds = shielded(|| {
            let mut engine = Engine::new(product.info, (product.create)());
            engine.prepare(rate, channels, false, host_values).map_or(0.0, |()| engine.weigh())
        })
        .unwrap_or(0.0);
    }
    *seconds
}

fn engine_of(product: Product, wire: &Option<Arc<Wire>>) -> Engine {
    let mut engine = Engine::new(product.info, (product.create)());
    engine.connect(wire.clone());
    engine
}

impl Instance {
    pub(crate) fn new(product: Product) -> (Self, Stage) {
        let info = product.info;
        let last = info.params.iter().map(|p| p.n).max().unwrap_or(0);
        let index_of = (0..=last).map(|n| info.params.iter().position(|p| p.n == n).map(|i| i as u16)).collect();
        let main = if info.stereo { 2 } else { 1 };
        let handed = Arc::new(AtomicBool::new(false));
        let it = Instance {
            files: Files::of(info.files, &handed),
            product, index_of, values: info.params.iter().map(|p| AtomicF64::new(p.default_host())).collect(),
            hands: info.params.iter().map(|_| AtomicU8::new(0)).collect(), presses: info.actions.iter().map(|_| AtomicU32::new(0)).collect(), fingers: (info.notes && info.ui.has(OwnInfo::plays)).then(Fingers::new), handed, zoom: AtomicU32::new(0),
            loads: AtomicU32::new(0), asks: AtomicU8::new(0), restarting: AtomicBool::new(false), active: AtomicBool::new(false),
            failed: AtomicBool::new(false), offline: AtomicBool::new(false), remembers: AtomicBool::new(true), main: AtomicU8::new(main), side: AtomicU8::new(if info.sidechain { main } else { 0 }),
            starts: AtomicU32::new(0), faults: AtomicU32::new(0), latency: AtomicU32::new(0), tail: AtomicU32::new(0),
            plan: Mutex::default(), trouble: Mutex::new(None), sounds: Mutex::new(Now::new(info)), wire: Wire::new(info), vault: Vault::new(info.saved).map(Arc::new),
        };
        let values: Vec<f64> = info.params.iter().map(ParamInfo::default_host).collect();
        let stage = Stage {
            engine: engine_of(product, &it.wire), incoming: values.clone(), told: vec![0; values.len()], values, pressed: vec![0; info.actions.len()], followed: it.fingers.as_ref().map(|_| Followed::new()),
            waiting: false, seen_loads: 0, rate: 48000.0, tail: 0.0, spoiled: false,
        };
        (it, stage)
    }

    /// For hearing the shape of the sound with the knobs as they are now. Made separately from the instance that is sounding
    pub(crate) fn taste(&self) -> Listen {
        let mut taste = Taste::new(self.product, self.vault.clone());
        Box::new(move |values| taste.wave(values))
    }
    /// Plays the sample sound on a separate instance, and hands over what would reach the window
    pub(crate) fn play(&self, values: &[f64], hear: &mut dyn FnMut(&News, f32)) {
        taste::play(self.product, self.vault.as_deref(), values, hear);
    }
    /// A window begins to watch the sound and the values. None for a product with no values to show in the window
    pub(crate) fn watch(&self) -> Option<Watch> {
        self.wire.as_ref().map(Watch::new)
    }
    pub(crate) fn info(&self) -> &'static PluginInfo {
        self.product.info
    }
    pub(crate) fn param(&self, i: usize) -> &'static ParamInfo {
        &self.product.info.params[i]
    }
    /// Which knob has this number in volund.lock
    #[inline]
    pub(crate) fn index_of(&self, n: u32) -> Option<usize> {
        self.index_of.get(n as usize).copied().flatten().map(usize::from)
    }
    pub(crate) fn value(&self, i: usize) -> f64 {
        self.values[i].load(Ordering::Relaxed)
    }
    pub(crate) fn is_active(&self) -> bool {
        self.active.load(Ordering::Relaxed)
    }
    pub(crate) fn latency(&self) -> u32 {
        self.latency.load(Ordering::Relaxed)
    }
    /// In samples. The largest value if it goes on forever
    pub(crate) fn tail(&self) -> u32 {
        self.tail.load(Ordering::Relaxed)
    }
    /// How many times activate() has succeeded
    pub(crate) fn starts(&self) -> u32 {
        self.starts.load(Ordering::Relaxed)
    }

    /// In tests, tells the places of the reads and writes apart. In the order of the steps (src/tests/order.rs): requests, loading, moves and presses in the window
    #[cfg(test)]
    pub(crate) fn spots(&self) -> [Vec<usize>; 4] {
        let value = |i: usize| self.values[i].0.place();
        [vec![self.failed.place(), self.asks.place()], vec![self.loads.place(), value(0), value(1)], vec![self.hands[0].place(), self.handed.place(), value(0)], self.presses.iter().map(AtomicU32::place).chain([self.handed.place()]).collect()]
    }

    /// Like `presses` in `spots`: the count of one key, and the mark
    #[cfg(test)]
    pub(crate) fn finger_spots(&self, key: usize) -> [usize; 2] {
        [self.fingers.as_ref().unwrap().spot(key), self.handed.place()]
    }
    #[cfg(test)]
    pub(crate) fn vault(&self) -> &Vault {
        self.vault.as_ref().unwrap()
    }
    #[cfg(test)]
    pub(crate) fn vault_spot(&self) -> usize {
        self.vault.as_ref().unwrap().spots()[0]
    }

    // ---- requests to the host ----

    /// Call it after writing down what happened. Whoever gets it with takes() sees that too
    fn ask(&self, what: u8) {
        self.asks.fetch_or(what, Ordering::Release);
    }
    /// Whether requests to the host (ASK_*) are waiting
    #[inline]
    pub(crate) fn asks(&self, what: u8) -> bool {
        self.asks.load(Ordering::Relaxed) & what != 0
    }
    /// Asks the same, and takes them if they are waiting
    pub(crate) fn takes(&self, what: u8) -> bool {
        self.asks(what) && self.asks.fetch_and(!what, Ordering::Acquire) & what != 0
    }
    fn ask_restart(&self) {
        if !self.restarting.swap(true, Ordering::Relaxed) {
            self.ask(ASK_RESTART);
        }
    }
    /// Call it just before asking the host to start again. Even if the host does not do it, it can be asked again at the next change
    pub(crate) fn restart_asked(&self) {
        self.restarting.store(false, Ordering::Relaxed);
    }

    /// The notice of a fault that happened
    pub(crate) fn report(&self) -> Option<String> {
        let name = self.info().name.to_string_lossy();
        if let Some(why) = lock(&self.trouble).take() {
            return Some(format!("{name}: could not start the audio ({why})"));
        }
        if self.failed.swap(false, Ordering::Relaxed) {
            let why = lock(&LAST_PANIC).take().map_or(String::new(), |why| format!(" ({why})"));
            let cure = if cfg!(volund_app) { "It starts again by itself" } else { "Insert the plugin again in the host to bring it back" };
            return Some(format!("{name}: something went wrong while computing the audio, so it was stopped{why}. {cure}"));
        }
        let faults = self.faults.swap(0, Ordering::Relaxed);
        (faults > 0).then(|| format!("{name}: the audio had broken values (NaN or infinity) {faults} times, and those stretches were silenced"))
    }

    // ---- the layout of inputs and outputs ----

    pub(crate) fn main_channels(&self) -> usize {
        self.main.load(Ordering::Relaxed).into()
    }
    /// Are there outputs after the main one, or side-chains after the first one?
    #[inline]
    pub(crate) fn has_further(&self) -> bool {
        !self.info().outputs.is_empty() || !self.info().sidechains.is_empty()
    }
    /// The side-chain. 0 if there is none
    pub(crate) fn side_channels(&self) -> usize {
        self.side.load(Ordering::Relaxed).into()
    }
    pub(crate) fn can_layout(&self, main: usize, side: usize) -> bool {
        let info = self.info();
        let sides = if info.sidechain { 1..=2 } else { 0..=0 };
        ((main == 1 && info.mono) || (main == 2 && info.stereo)) && sides.contains(&side)
    }
    pub(crate) fn layout(&self, main: usize, side: usize) -> bool {
        if self.is_active() || !self.can_layout(main, side) {
            return false;
        }
        self.main.store(main as u8, Ordering::Relaxed);
        self.side.store(side as u8, Ordering::Relaxed);
        true
    }
    #[cfg(any(test, target_os = "macos"))] // only AU is asked which of the two it is now
    pub(crate) fn is_offline(&self) -> bool {
        self.offline.load(Ordering::Relaxed)
    }
    pub(crate) fn offline(&self, on: bool) {
        if self.offline.swap(on, Ordering::Relaxed) != on && self.is_active() {
            self.ask(ASK_RESTART);
        }
    }

    // ---- the start and the end ----

    pub(crate) fn activate(&self, stage: &mut Stage, rate: f64) -> bool {
        if !(1000.0..=1.0e7).contains(&rate) {
            return false;
        }
        let _guard = NoDenormals::new();
        let started = shielded(|| self.start(stage, rate));
        let why = match started {
            Ok(Ok(())) => None,
            Ok(Err(Trouble::NoMemory)) => Some("not enough memory".into()),
            Ok(Err(Trouble::TooLate)) => Some("latency() is longer than 10 seconds".into()),
            Err(panic) => {
                stage.spoiled = true;
                if panic.is::<NoMemory>() { Some("not enough memory".into()) } else { Some(lock(&LAST_PANIC).take().unwrap_or("a panic without a reason".into())) }
            }
        };
        if let Some(why) = why {
            *lock(&self.trouble) = Some(why);
            self.ask(ASK_REPORT);
            return false;
        }
        self.active.store(true, Ordering::Relaxed);
        self.starts.fetch_add(1, Ordering::Relaxed);
        self.restarting.store(false, Ordering::Relaxed);
        self.latency.store(stage.engine.latency() as u32, Ordering::Relaxed);
        self.show_tail(stage);
        // if another thread made a change again during the start, ask once more
        if (0..stage.values.len()).any(|i| self.param(i).restart && !self.param(i).same_host(self.value(i), stage.values[i])) {
            self.ask_restart();
        }
        true
    }

    fn start(&self, stage: &mut Stage, rate: f64) -> Result<(), Trouble> {
        if stage.spoiled {
            stage.engine = engine_of(self.product, &self.wire);
            stage.spoiled = false;
        }
        stage.rate = rate;
        stage.seen_loads = self.loads.load(Ordering::Acquire);
        for (to, from) in stage.values.iter_mut().zip(&self.values) {
            *to = from.load(Ordering::Relaxed);
        }
        if let Some(mut chest) = self.vault.as_ref().and_then(|vault| vault.open()) {
            stage.engine.fill(&chest.now);
            (chest.loaded, chest.chosen) = (false, false);
        }
        if let Some(files) = &self.files {
            files.settle();
            if files.take(true, |slot, wave| stage.engine.bring(slot, wave)) == Some(true) {
                self.ask(ASK_DIRTY);
            }
            stage.engine.bring_now();
        }
        if let (Some(fingers), Some(followed)) = (&self.fingers, &mut stage.followed) {
            fingers.skip(followed);
            self.handed.store(true, Ordering::Release);
        }
        let offline = self.offline.load(Ordering::Relaxed);
        let mut plan = *lock(&self.plan);
        if !self.info().replay || self.vault.is_some() || self.files.is_some() || !self.remembers.load(Ordering::Relaxed) {
            plan.usage = Use::Never;
        } else if !offline && plan.usage == Use::WhenHeavy {
            plan.cost = weigh(self.product, rate, self.main_channels(), &stage.values);
        }
        stage.engine.plan(plan);
        stage.engine.prepare(rate, self.main_channels(), offline, &stage.values)
    }

    pub(crate) fn deactivate(&self, stage: &mut Stage) {
        if self.is_active() {
            stage.collect_writes(self); // keep the values the product decided last, too
            if stage.engine.has_unsaved()
                && let Some(mut chest) = self.vault.as_ref().and_then(|vault| vault.open())
                && stage.engine.drain(&mut chest)
            {
                self.ask(ASK_DIRTY);
            }
        }
        self.active.store(false, Ordering::Relaxed);
        self.darken();
    }

    /// It panicked while computing sound. Until the next activate(), it makes no more sound
    pub(crate) fn fail(&self, stage: &mut Stage) {
        stage.spoiled = true;
        stage.engine.hang_up();
        self.active.store(false, Ordering::Relaxed);
        self.failed.store(true, Ordering::Relaxed);
        self.darken();
        self.ask(ASK_REPORT);
    }

    /// There is no sound any more, so no key is held in the window
    fn darken(&self) {
        if let Some(wire) = &self.wire {
            wire.light(Default::default());
        }
    }

    // ---- values and saving ----

    /// Remembers a value told by the host, for showing and saving. It reaches the sound through process()
    pub(crate) fn show(&self, i: usize, x: f64) {
        let p = self.param(i);
        let x = p.clean_host(x);
        let before = self.values[i].swap(x, Ordering::Relaxed);
        if p.restart && self.is_active() && !p.same_host(before, x) {
            self.ask_restart();
        }
    }

    // ---- moves in the window ----
    // The audio thread looks once at all that has piled up. It may skip values on the way, but the last value and whether it is held are always right

    /// A knob was grabbed or let go
    pub(crate) fn hold(&self, i: usize, on: bool) {
        if on { self.hands[i].fetch_or(HELD, Ordering::Relaxed) } else { self.hands[i].fetch_and(!HELD, Ordering::Relaxed) };
        self.handed.store(true, Ordering::Release);
    }
    /// A value was changed. It reaches the sound at the next begin()
    pub(crate) fn turn(&self, i: usize, x: f64) {
        self.show(i, x);
        self.hands[i].fetch_or(TURNED, Ordering::Release);
        self.handed.store(true, Ordering::Release);
    }
    /// A button was pressed. It reaches the product in the next cell
    pub(crate) fn press(&self, i: usize) {
        self.presses[i].fetch_add(1, Ordering::Release);
        self.handed.store(true, Ordering::Release);
    }

    pub(crate) fn files(&self) -> Option<&Arc<Files>> {
        self.files.as_deref()
    }
    /// The user chose a file in the window, or with None took it away
    pub(crate) fn choose(&self, i: usize, path: Option<&Path>) {
        if let Some(files) = &self.files {
            path.map_or_else(|| files.clear(i), |path| files.choose(i, path));
            self.ask(ASK_DIRTY);
        }
    }

    /// For the window, once in a while: frees what nobody plays any more, and has the host told if a file has been read that was saved without its print
    pub(crate) fn tend_files(&self) {
        if let Some(files) = &self.files {
            files.tidy();
            if files.unsaved() {
                self.ask(ASK_DIRTY);
            }
        }
    }
    /// The user wants the file that is there, although it is not the one the project was saved with
    pub(crate) fn accept(&self, i: usize) {
        if let Some(files) = &self.files {
            files.accept(i);
            self.ask(ASK_DIRTY);
        }
    }

    /// A key was pressed in the window (how hard, 0 to 1), or released. It reaches the sound in the next block. The host is not told
    pub(crate) fn finger(&self, key: u8, force: Option<f32>) {
        if let Some(fingers) = &self.fingers {
            fingers.play(key, force);
            self.handed.store(true, Ordering::Release);
        }
    }

    pub(crate) fn save(&self) -> Vec<u8> {
        self.files.iter().for_each(|files| files.tidy()); // the window may be closed
        let now = self.sounds();
        let changed = now.is_changed(self.info(), |i| self.value(i), &self.kept(&now));
        // The default does not need a name. Which knobs have moved can be seen from the values
        let sound = (now.sound.from != Origin::Default).then(|| (now.sound.clone(), changed));
        let saved = self.vault.as_ref().map(|vault| {
            let mut all = vault.copy().0;
            // A host may save while the knobs of a chosen sound are turning. Its numbers are on their way, and belong to them
            now.fill.iter().for_each(|fill| lay(self.info().saved, &mut all, fill));
            all
        });
        save_state(self.info(), |i| self.value(i), &Extra { zoom: self.zoom(), sound, saved, files: self.files.as_ref().map_or(Vec::new(), |files| files.places()) })
    }

    pub(crate) fn load(&self, data: &[u8]) -> bool {
        let Some((values, extra)) = load_state(self.info(), data) else { return false };
        extra.zoom.into_iter().for_each(|zoom| self.keep_zoom(zoom));
        self.sounds().opened(self.info(), extra.sound, &values, extra.saved.as_ref().unwrap_or(&defaults(self.info().saved)));
        if let Some(files) = &self.files {
            files.open(extra.files);
            if self.offline.load(Ordering::Relaxed) {
                files.settle(); // a bounce must not go on without them
            }
        }
        let mut restart = false;
        self.loads.fetch_add(1, Ordering::Relaxed); // while it is odd, writing is under way
        if let Some(vault) = &self.vault {
            vault.load(extra.saved);
        }
        for (i, x) in values.into_iter().enumerate() {
            let before = self.values[i].swap(x, Ordering::Release);
            restart |= self.param(i).restart && !self.param(i).same_host(before, x);
        }
        self.loads.fetch_add(1, Ordering::Release);
        if restart && self.is_active() {
            self.ask_restart();
        }
        true
    }

    /// The numbers of `[[saved]]` as they are now, or are about to be. Empty if none of them is part of a sound. Not for the audio thread
    pub(crate) fn kept(&self, now: &Now) -> Vec<f32> {
        let vault = self.vault.as_ref().filter(|_| has_rows(self.info()));
        vault.map_or(Vec::new(), |vault| now.fill.clone().unwrap_or_else(|| vault.copy().0))
    }
    /// Hands over the numbers of the sound that was just chosen. They reach the sound at the next begin(). Its knobs go their own way, as if by hand
    pub(crate) fn fill(&self) {
        let mut now = self.sounds(); // until they are in the vault, so that saving finds them in one place or the other
        if let Some((vault, all)) = self.vault.as_ref().zip(now.fill.take()) {
            vault.fill(&all);
            self.handed.store(true, Ordering::Release);
            self.ask(ASK_DIRTY);
        }
    }

    /// Which of the sounds with names it is. Not for the audio thread
    pub(crate) fn sounds(&self) -> MutexGuard<'_, Now> {
        lock(&self.sounds)
    }

    /// The size of the window that the user chose. 1 is 100 %. None if it was never changed
    pub(crate) fn zoom(&self) -> Option<f32> {
        Some(f32::from_bits(self.zoom.load(Ordering::Relaxed))).filter(|zoom| *zoom > 0.0)
    }
    pub(crate) fn keep_zoom(&self, zoom: f32) {
        self.zoom.store(zoom.to_bits(), Ordering::Relaxed);
    }

    fn show_tail(&self, stage: &mut Stage) {
        stage.tail = stage.engine.tail();
        let samples = (stage.tail * stage.rate).ceil() + f64::from(self.latency());
        self.tail.store(if samples < f64::from(i32::MAX) { samples as u32 } else { u32::MAX }, Ordering::Relaxed);
    }

    /// From the next start on, uses the replay memory or not
    pub(crate) fn remember(&self, on: bool) {
        self.remembers.store(on, Ordering::Relaxed);
    }

    // ---- for the checks ----

    /// Works without waiting for the keeper, so the result is the same on any PC, however often it is done
    pub(crate) fn force(&self, pace: i64) {
        let usage = if pace > 0 { Use::Always } else { Use::Never };
        let mut plan = lock(&self.plan);
        *plan = Plan { usage, pace: pace.max(0), direct: true, ..*plan };
    }
    /// From the next start on, a Job waits for its answer as in a bounce, so the sound does not depend on how fast the PC is
    pub(crate) fn patient(&self, on: bool) {
        lock(&self.plan).patient = on;
    }
}

impl Stage {
    pub(crate) fn engine(&self) -> &Engine {
        &self.engine
    }
    pub(crate) fn rate(&self) -> f64 {
        self.rate
    }
    /// It panicked on the way. It makes no more sound until the next activate()
    pub(crate) fn is_spoiled(&self) -> bool {
        self.spoiled
    }
    /// The value that has reached the audio thread
    pub(crate) fn value(&self, i: usize) -> f64 {
        self.values[i]
    }

    /// Call it at the start of a block. Receives a state loaded on the main thread.
    /// If the next load begins during the copy, two states are mixed, so it is not used and is received in the next block
    #[inline]
    pub(crate) fn begin(&mut self, it: &Instance, frames: usize) {
        self.engine.begin_block(frames);
        let now = it.loads.load(Ordering::Acquire);
        if now != self.seen_loads && now.is_multiple_of(2) {
            self.receive(it, now);
        }
        if it.handed.load(Ordering::Relaxed) {
            let plays = self.engine.has_length(); // and not `frames`, which would have to be kept until here in every block
            self.follow(it, plays);
        }
    }

    /// Brings what was moved and pressed in the window to the sound. What was moved is remembered as something to tell the host.
    /// Without `plays` no sound follows, so the keys wait: one that went down and up would have no length
    #[cold]
    pub(crate) fn follow(&mut self, it: &Instance, plays: bool) {
        if !it.handed.swap(false, Ordering::Acquire) {
            return;
        }
        if let Some(vault) = &it.vault {
            match vault.try_open() {
                Some(mut chest) => {
                    if std::mem::take(&mut chest.chosen) {
                        self.engine.choose(&chest.now);
                    }
                }
                // Somebody is inside. Look again in the next block. A swap and not a store, so that what the main thread has just handed over is not lost
                None => drop(it.handed.swap(true, Ordering::Relaxed)),
            }
        }
        // Look at these before the knobs. If a press can be seen, the knobs moved before it are sure to arrive with it
        for (i, (now, seen)) in it.presses.iter().zip(&mut self.pressed).enumerate() {
            let now = now.load(Ordering::Acquire);
            (0..now.wrapping_sub(std::mem::replace(seen, now))).for_each(|_| self.engine.press(i));
        }
        if let Some(files) = &it.files {
            match files.take(false, |slot, wave| self.engine.bring(slot, wave)) {
                Some(true) => it.ask(ASK_DIRTY),
                Some(false) => {}
                None => drop(it.handed.swap(true, Ordering::Relaxed)),
            }
        }
        if let (Some(fingers), Some(followed)) = (&it.fingers, &mut self.followed)
            && (!plays || fingers.follow(followed, |message| self.engine.note(message)))
        {
            let _ = it.handed.swap(true, Ordering::Relaxed); // something is left for the next block
        }
        for (i, hand) in it.hands.iter().enumerate() {
            let hand = if hand.load(Ordering::Relaxed) & TURNED != 0 { hand.fetch_and(!TURNED, Ordering::Acquire) } else { hand.load(Ordering::Relaxed) };
            if hand & TURNED != 0 {
                let x = it.value(i);
                if !it.param(i).restart || !it.is_active() {
                    self.values[i] = x;
                    self.engine.set(i, x);
                }
                self.told[i] |= DUE;
            }
            self.waiting |= self.told[i] & DUE != 0 || (hand & HELD != 0) != (self.told[i] & GRABBED != 0);
        }
    }

    #[cold]
    fn receive(&mut self, it: &Instance, now: u32) {
        // If the main thread is inside, everything waits for the next block, so that the knobs and the numbers of [[saved]] change together
        let mut chest = None;
        if let Some(vault) = &it.vault {
            chest = vault.try_open();
            if chest.is_none() {
                return;
            }
        }
        for (i, to) in self.incoming.iter_mut().enumerate() {
            // settings that need a rebuild keep sounding as before until it is rebuilt
            *to = if it.param(i).restart { self.values[i] } else { it.values[i].load(Ordering::Acquire) };
        }
        fence(Ordering::Acquire);
        if it.loads.load(Ordering::Relaxed) == now {
            self.seen_loads = now;
            std::mem::swap(&mut self.values, &mut self.incoming);
            self.engine.jump(&self.values);
            if let Some(chest) = &mut chest {
                self.engine.deliver(&chest.now);
                (chest.loaded, chest.chosen) = (false, false);
            }
        }
    }
    /// Puts what the product kept where saving finds it. If the main thread is inside, at the end of the next block
    fn hand_in(&mut self, it: &Instance) {
        if let Some(mut chest) = it.vault.as_ref().and_then(|vault| vault.try_open())
            && self.engine.drain(&mut chest)
        {
            it.ask(ASK_DIRTY);
        }
    }

    /// Call it at the end of a block
    #[inline]
    pub(crate) fn end(&mut self, it: &Instance) {
        if self.engine.has_news() {
            self.tell(it);
        }
        if self.engine.tail() != self.tail {
            it.show_tail(self);
        }
    }
    #[cold]
    fn tell(&mut self, it: &Instance) {
        let faults = self.engine.take_faults();
        if faults > 0 {
            it.faults.fetch_add(faults, Ordering::Relaxed);
            it.ask(ASK_REPORT);
        }
        if self.engine.has_unsaved() {
            self.hand_in(it);
        }
    }

    pub(crate) fn reset(&mut self, it: &Instance) {
        let _guard = NoDenormals::new();
        self.begin(it, 0);
        self.engine.reset();
        if let (Some(fingers), Some(followed)) = (&it.fingers, &mut self.followed) {
            fingers.again(followed);
            it.handed.store(true, Ordering::Release);
        }
        self.end(it);
    }

    /// The host sets the knob to this value, from the start of the next cell
    pub(crate) fn change(&mut self, it: &Instance, i: usize, x: f64) {
        let (p, shown) = (it.param(i), &it.values[i]);
        // In VST3, what was turned in the window comes back this way, so compare with what is shown and not with the sound so far
        // (the same as finer(), but what is shown is clean already. This saves half of the instructions)
        let now = shown.load(Ordering::Relaxed);
        let x = if f64::from(now as f32) == x { now } else { p.clean_host(x) };
        if p.restart && it.is_active() {
            it.show(i, x);
            return;
        }
        shown.store(x, Ordering::Relaxed);
        self.values[i] = x;
        self.engine.set(i, x);
    }
    /// The part of the movement up to change() that the host sent as a line
    pub(crate) fn along(&mut self, it: &Instance, i: usize, moved: f64, samples: f64) {
        if !it.param(i).restart {
            self.engine.along(i, moved, samples);
        }
    }

    /// The position in the song of the next sound to run()
    #[inline]
    pub(crate) fn place(&mut self, p: &Place) {
        self.engine.place(p);
    }
    pub(crate) fn note(&mut self, message: Message) {
        self.engine.note(message);
    }
    pub(crate) fn next_head(&self, at: usize, time: usize) -> usize {
        self.engine.next_head(at, time)
    }
    #[inline]
    pub(crate) fn run(&mut self, io: &Io, from: usize, to: usize) -> usize {
        self.engine.run(io, from, to)
    }
    pub(crate) fn is_resting(&self) -> bool {
        self.engine.is_resting()
    }
    pub(crate) fn has_sounded(&self) -> bool {
        self.engine.has_sounded()
    }

    // ---- notes the product sent ----

    #[inline]
    pub(crate) fn has_sent(&self) -> bool {
        self.engine.has_sent()
    }
    /// Tells them in the order of time, with `say(samples from the start of the block, message)`
    pub(crate) fn tell_sent(&mut self, say: impl FnMut(usize, Message)) {
        self.engine.tell_sent(say);
    }

    // ---- values the product gave to write(), and values moved in the window ----

    #[inline]
    pub(crate) fn has_writes(&self) -> bool {
        self.waiting || self.engine.has_writes()
    }

    /// Tells them in order with `send(which one, message)`. With `whole`, the beginnings and the ends too, and otherwise only the values.
    /// If the host is out of room and `send` returns false, the rest is sent from there at the next call
    pub(crate) fn send_writes(&mut self, it: &Instance, whole: bool, mut send: impl FnMut(usize, Note) -> bool) {
        self.collect_writes(it);
        for (i, told) in self.told.iter_mut().enumerate() {
            let held = it.hands[i].load(Ordering::Relaxed) & HELD != 0;
            if whole && *told & GRABBED == 0 && (held || *told & DUE != 0) {
                if !send(i, Note::Begin) {
                    return;
                }
                *told |= GRABBED;
            }
            if *told & DUE != 0 {
                if !send(i, Note::Value) {
                    return;
                }
                *told &= !DUE;
            }
            if *told & GRABBED != 0 && !held {
                if !send(i, Note::End) {
                    return;
                }
                *told &= !GRABBED;
            }
        }
        self.waiting = false;
    }

    fn collect_writes(&mut self, it: &Instance) {
        while let Some((i, x)) = self.engine.next_write() {
            let p = it.param(i);
            if p.same_host(it.value(i), x) {
                continue; // it already has that value
            }
            if p.restart {
                it.show(i, x);
            } else {
                it.values[i].store(x, Ordering::Relaxed);
                self.values[i] = x;
            }
            self.told[i] |= DUE;
            self.waiting = true;
        }
    }
}
