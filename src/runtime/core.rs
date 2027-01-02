//! The product and its knobs. The state here alone decides the sound that follows

use crate::effect::{Block, Context, Cut, Effect, GRID, MAX_CHANNELS, Note, Pedal, Setup, Touch, Transport};
use crate::glue::{Knobs as _, ParamInfo, PluginInfo, Reading};
use crate::runtime::board::{Board, Crate, Shelf, Socket};
use crate::runtime::keys::Wheels;
use crate::runtime::knobs::{Inbox, Knobs};
use crate::runtime::ports::Ports;
use crate::runtime::sending::Sender;
use crate::runtime::vault::Chest;
use crate::wave::Wave;
use std::cell::Cell;
use std::time::Instant;

/// Hides the type of the product. Most of the core need not be built again for each product
pub(crate) trait Body: Send {
    fn prepare(&mut self, s: &Setup);
    fn reset(&mut self);
    fn control(&mut self, cx: &Context);
    fn note(&mut self, cx: &Context, note: &Note);
    fn touch(&mut self, cx: &Context, touch: &Touch);
    fn pedal(&mut self, cx: &Context, pedal: &Pedal);
    fn cut(&mut self, cx: &Context, cut: &Cut);
    fn process(&mut self, b: &mut Block);
    fn latency(&self) -> usize;
    fn tail(&self) -> f64;
    fn memory(&self) -> f64;
    fn history(&self) -> Option<usize>;
}

struct Made<E: Effect> {
    effect: E,
    board: Board<E::Params>,
}

/// One product, and where to write what it reads in Params
pub(crate) struct Fresh {
    body: Box<dyn Body>,
    sockets: Vec<Socket>, // the knob values, in the order of the product's knobs
    shelves: Vec<Shelf>,  // the numbers of [[saved]]
    crates: Vec<Crate>,   // the recordings of [[file]]
}
pub(crate) fn make<E: Effect>() -> Fresh {
    let (mut board, sockets) = Board::new(E::Params::new(), |p, visit| p.each(visit));
    let shelves = board.shelves(|p, visit| p.saved(visit));
    let crates = board.crates(|p, visit| p.files(visit));
    Fresh { body: Box::new(Made { effect: E::default(), board }), sockets, shelves, crates }
}

impl<E: Effect> Body for Made<E> {
    fn prepare(&mut self, s: &Setup) {
        self.effect.prepare(self.board.get(), s);
    }
    fn reset(&mut self) {
        self.effect.reset();
    }
    fn control(&mut self, cx: &Context) {
        self.effect.control(self.board.get(), cx);
    }
    fn note(&mut self, cx: &Context, note: &Note) {
        self.effect.note(self.board.get(), cx, note);
    }
    fn touch(&mut self, cx: &Context, touch: &Touch) {
        self.effect.touch(self.board.get(), cx, touch);
    }
    fn pedal(&mut self, cx: &Context, pedal: &Pedal) {
        self.effect.pedal(self.board.get(), cx, pedal);
    }
    fn cut(&mut self, cx: &Context, cut: &Cut) {
        self.effect.cut(self.board.get(), cx, cut);
    }
    fn process(&mut self, b: &mut Block) {
        self.effect.process(self.board.get(), b);
    }
    fn latency(&self) -> usize {
        self.effect.latency(self.board.get())
    }
    fn tail(&self) -> f64 {
        self.effect.tail(self.board.get())
    }
    fn memory(&self) -> f64 {
        self.effect.memory(self.board.get())
    }
    fn history(&self) -> Option<usize> {
        self.effect.history(self.board.get())
    }
}

/// What goes to the window. The progress of a button works like the gain reduction: it starts at 0 in every cell, and the largest value stays
pub(crate) fn readings(info: &PluginInfo) -> impl Iterator<Item = Reading> {
    let buttons = info.actions.iter().map(|a| Reading::Drop { slot: a.slot, max: 1.0 });
    info.readouts.iter().map(|r| r.reading).chain(buttons)
}

/// The sound of the input or the side-chain, by channel. Unused channels are empty
pub(crate) type Lanes<'a> = [&'a [f32]; MAX_CHANNELS];

pub(crate) struct Core {
    pub inbox: Inbox,
    pub knobs: Knobs,
    body: Box<dyn Body>,
    sockets: Vec<Socket>,
    slots: Vec<usize>, // which of the product's knobs it is
    cx: Context,
    channels: usize,
    latency: usize,
    background: bool,   // the product has a Job
    hurried: bool,      // and does not wait for its answer
    writes: Vec<usize>, // the numbers of the knobs that had a write(). All the room is taken at the beginning
    read: usize,        // how many of them have been handed over already
    wrote: bool,
    rolls: bool,       // whether the product takes notes
    drops: Vec<usize>, // of the values given with show(), those that start at 0 in every cell
    shelves: Vec<Shelf>,
    crates: Vec<(Crate, Option<Option<Wave>>)>, // and what has come for the next cell
    chosen: u32, // which of them are part of a sound with a name, one bit each
    anew: bool, // at the next control(), all numbers of [[saved]] count as changed
}

impl Core {
    pub(crate) fn new(Fresh { body, sockets, shelves, crates }: Fresh, info: &PluginInfo) -> Self {
        let drops = readings(info).filter_map(|r| if let Reading::Drop { slot, .. } = r { Some(slot) } else { None }).collect();
        let count = readings(info).filter(|r| r.slot().is_some()).count();
        let chosen = info.saved.iter().enumerate().map(|(i, one)| u32::from(one.preset) << i).sum();
        let mut cx = Context::new(sockets.len(), count, info.saved);
        cx.sender = info.sends.then(|| Box::new(Sender::new()));
        Core {
            inbox: Inbox::default(), knobs: Knobs::default(), body, cx, sockets, slots: Vec::new(),
            channels: 2, latency: 0, background: false, hurried: false, writes: Vec::new(), read: 0, wrote: false, rolls: info.notes, drops, shelves, crates: crates.into_iter().map(|one| (one, None)).collect(), chosen, anew: false,
        }
    }

    /// Adds knob number `slot` of the product. Returns which one it became
    pub(crate) fn add(&mut self, info: &'static ParamInfo, slot: usize) -> usize {
        self.inbox.add(info);
        // SAFETY: self.body holds the Board. By the time a method of body returns, the & it lent has ended
        unsafe { self.knobs.add(info, self.sockets[slot]) };
        self.slots.push(slot);
        self.writes.reserve_exact(self.slots.len());
        self.slots.len() - 1
    }

    /// Main thread. Call it after the knob values are decided
    pub(crate) fn prepare(&mut self, rate: f64, channels: usize, offline: bool, patient: bool) {
        self.channels = channels;
        self.writes.clear();
        self.read = 0;
        self.wrote = false;
        self.cx.wrote.set(false);
        self.cx.requests.iter().for_each(|r| r.set(None));
        self.cx.rate = rate as f32;
        self.cx.transport = Transport::default();
        self.cx.wheels = Wheels::default();
        let setup = Setup { patient: offline || patient, ..Setup::new(rate, channels, offline) };
        self.body.prepare(&setup);
        self.background = setup.background.get();
        self.hurried = self.background && !setup.patient;
        self.latency = self.body.latency();
    }

    #[inline]
    pub(crate) fn latency(&self) -> usize {
        self.latency
    }
    /// It does not wait for that either, so the same song can sound different from one time to the next
    pub(crate) fn is_hurried(&self) -> bool {
        self.hurried
    }
    /// The product computes something in the background, so when an answer arrives is not decided by the sound alone
    pub(crate) fn has_background(&self) -> bool {
        self.background
    }

    // ---- from here on, the audio thread ----

    /// The position in the song at the start of the cell
    #[inline]
    pub(crate) fn place(&mut self, t: &Transport) {
        self.cx.transport = *t;
    }
    /// The number of the grid cell
    #[inline]
    pub(crate) fn count(&mut self, grid: i64) {
        self.cx.grid = grid;
    }
    /// Only time has moved on since place()
    #[inline]
    pub(crate) fn advance(&mut self, beat: f64, bar: f64) {
        (self.cx.transport.beat, self.cx.transport.bar) = (beat, bar);
    }
    /// The product forgets the sound, and with it the notes that it sent
    pub(crate) fn reset(&mut self) {
        self.body.reset();
        if let Some(sender) = &mut self.cx.sender {
            sender.forget();
        }
    }
    /// Hands over the knobs as they are now, then makes it forget the sound. A product whose tail depends on its settings can then answer correctly right away
    pub(crate) fn start_over(&mut self) {
        self.cx.deaf.set(true); // values the product decided from the sound before forgetting are not accepted
        self.renew();
        self.control();
        self.cx.deaf.set(false);
        self.reset();
        self.renew();
    }
    pub(crate) fn touch(&mut self, touch: &Touch) {
        self.body.touch(&self.cx, touch);
    }
    pub(crate) fn pedal(&mut self, pedal: &Pedal) {
        self.body.pedal(&self.cx, pedal);
    }
    pub(crate) fn cut(&mut self, cut: &Cut) {
        self.body.cut(&self.cx, cut);
    }
    pub(crate) fn note(&mut self, note: &Note) {
        self.body.note(&self.cx, note);
    }
    /// None if the product sends no notes
    #[inline]
    pub(crate) fn sender(&mut self) -> Option<&mut Sender> {
        self.cx.sender.as_deref_mut()
    }
    pub(crate) fn wheels(&mut self) -> &mut Wheels {
        &mut self.cx.wheels
    }
    /// Shows the product numbers that were loaded, from the next cell. What it kept before that is dropped
    pub(crate) fn deliver(&mut self, all: &[f32]) {
        self.lay_out(all, (1 << self.shelves.len()) - 1);
    }
    /// The same for a sound that was chosen: only the rows that are part of it
    pub(crate) fn choose(&mut self, all: &[f32]) {
        self.lay_out(all, self.chosen);
    }
    fn lay_out(&mut self, all: &[f32], rows: u32) {
        let mut all = all.iter();
        for (slot, row) in self.cx.kept.iter().enumerate() {
            let own = row.iter().zip(&mut all);
            if rows >> slot & 1 != 0 { own.for_each(|(to, x)| to.set(*x)) } else { own.for_each(drop) }
        }
        self.cx.arrived.set(self.cx.arrived.get() | rows);
        self.cx.unsaved.set(self.cx.unsaved.get() & !rows);
        self.cx.loading.set(self.cx.loading.get() | rows);
        self.cx.lively.set(true);
    }
    /// The same, right now. For before prepare()
    pub(crate) fn fill(&mut self, all: &[f32]) {
        self.deliver(all);
        self.turn_shelves();
        self.renew();
    }
    /// Shows the product another recording, or none, from the next cell. What is given back here is never the last one of its kind (see Files)
    pub(crate) fn bring(&mut self, slot: usize, wave: Option<Wave>) {
        self.crates[slot].1 = Some(wave);
        self.cx.lively.set(true);
    }
    /// The same, right now. For before prepare()
    pub(crate) fn bring_now(&mut self) {
        self.turn_shelves();
        self.renew();
    }
    /// All numbers of [[saved]] and all files count as changed at the next control()
    fn renew(&mut self) {
        self.anew = true;
        self.cx.lively.set(!(self.shelves.is_empty() && self.crates.is_empty()));
    }
    /// What the product kept and is not in the vault yet. One bit for each `[[saved]]`
    #[inline]
    pub(crate) fn unsaved(&self) -> u32 {
        self.cx.unsaved.get()
    }
    /// Puts what the product kept into the vault. True if it differs from what was there
    #[cold]
    pub(crate) fn drain(&mut self, chest: &mut Chest) -> bool {
        let mut unsaved = self.cx.unsaved.replace(0);
        if chest.loaded {
            return false; // a loaded state is on its way here, and it wins
        }
        if chest.chosen {
            unsaved &= !self.chosen; // and so are the rows of a sound
        }
        let (mut at, mut differs) = (0, false);
        for (slot, row) in self.cx.kept.iter().enumerate() {
            if unsaved >> slot & 1 != 0 {
                for (to, x) in chest.now[at..].iter_mut().zip(row) {
                    differs |= to.to_bits() != x.get().to_bits();
                    *to = x.get();
                }
            }
            at += row.len();
        }
        chest.count = chest.count.wrapping_add(differs.into());
        differs
    }
    /// The start of a cell in which numbers of [[saved]] or a file change, or of the one after it
    #[cold]
    fn turn_shelves(&mut self) {
        let (arrived, anew, mut changed) = (self.cx.arrived.replace(0), std::mem::take(&mut self.anew), false);
        for (slot, shelf) in self.shelves.iter().enumerate() {
            // SAFETY: self.body holds the Board. By the time a method of body returns, the & it lent has ended
            let held = unsafe { shelf.held() };
            held.changed = anew;
            if arrived >> slot & 1 != 0 {
                for (to, x) in held.now.iter_mut().zip(&self.cx.kept[slot]) {
                    held.changed |= to.to_bits() != x.get().to_bits();
                    *to = x.get();
                }
            }
            changed |= held.changed;
        }
        for (one, arrived) in &mut self.crates {
            // SAFETY: the same
            let file = unsafe { one.file() };
            file.changed = anew;
            if let Some(wave) = arrived.take() {
                file.changed |= match (&file.now, &wave) {
                    (Some(old), Some(new)) => !old.is_same(new),
                    (None, None) => false,
                    _ => true,
                };
                file.now = wave;
            }
            changed |= file.changed;
        }
        self.cx.loading.set(0);
        self.cx.lively.set(changed); // once more, to take it back
    }

    #[inline]
    pub(crate) fn control(&mut self) {
        for &slot in &self.drops {
            self.cx.shown[slot].set(0.0);
        }
        if self.cx.lively.get() {
            self.turn_shelves();
        }
        self.body.control(&self.cx);
    }
    #[inline]
    pub(crate) fn is_calm(&self) -> bool {
        self.knobs.is_calm(&self.inbox)
    }
    /// `from` is where in the cell it begins. `side` is `None` if it is not connected
    #[inline]
    pub(crate) fn process(&mut self, input: Lanes, side: Option<Lanes>, output: [&mut [f32]; MAX_CHANNELS], from: usize) {
        self.process_all(input, side, output, None, from);
    }
    /// The same, with the further outputs and side-chains
    #[inline]
    pub(crate) fn process_all(&mut self, input: Lanes, side: Option<Lanes>, output: [&mut [f32]; MAX_CHANNELS], ports: Option<&Ports>, from: usize) {
        self.knobs.offset(from);
        let frames = input[0].len();
        self.body.process(&mut Block { cx: &self.cx, frames, channels: self.channels, offset: from, input, side, output, ports });
        if self.rolls {
            self.cx.wheels.pass(frames);
        }
        if self.cx.wrote.replace(false) {
            self.collect_writes();
        }
    }
    /// Seconds
    pub(crate) fn tail(&self) -> f64 {
        self.body.tail()
    }
    /// Seconds
    pub(crate) fn memory(&self) -> f64 {
        self.body.memory()
    }
    /// Samples. None if the product does not promise it
    pub(crate) fn history(&self) -> Option<usize> {
        self.body.history()
    }
    /// The values the product showed in the window in this cell
    pub(crate) fn shown(&self) -> &[Cell<f32>] {
        &self.cx.shown
    }
    /// The number of the grid cell shown to the product
    pub(crate) fn grid(&self) -> i64 {
        self.cx.grid
    }
    /// Whether the product has ever read it
    pub(crate) fn counted(&self) -> bool {
        self.cx.counted.get()
    }
    /// Whether the product has ever read the position in the song
    pub(crate) fn asked(&self) -> bool {
        self.cx.asked.get()
    }
    /// Whether the product has called write() even once since prepare()
    #[inline]
    pub(crate) fn wrote(&self) -> bool {
        self.wrote
    }
    #[inline]
    pub(crate) fn has_writes(&self) -> bool {
        self.read < self.writes.len()
    }

    /// Settings that need a rebuild keep sounding with the previous value until then, so they are not changed here
    #[cold]
    fn collect_writes(&mut self) {
        self.wrote = true;
        for i in 0..self.slots.len() {
            let slot = self.slots[i];
            let Some(value) = self.cx.requests[slot].get() else { continue };
            let info = self.knobs.info(i);
            if !info.restart {
                self.cx.requests[slot].set(None);
                self.inbox.set(i, info.to_host(value));
            }
            if !self.writes[self.read..].contains(&i) {
                self.make_room();
                self.writes.push(i);
            }
        }
    }

    /// Closes up what has been handed over, so that no more room is needed
    fn make_room(&mut self) {
        if self.writes.len() == self.writes.capacity() {
            self.writes.drain(..self.read);
            self.read = 0;
        }
    }

    /// A value the product gave to write(): (which knob, host value). `None` when there are no more
    pub(crate) fn next_write(&mut self) -> Option<(usize, f64)> {
        let Some(&i) = self.writes.get(self.read) else {
            self.writes.clear();
            self.read = 0;
            return None;
        };
        self.read += 1;
        let info = self.knobs.info(i);
        let asked = self.cx.requests[self.slots[i]].take();
        Some((i, asked.map_or(self.inbox.wanted(i), |value| info.to_host(value))))
    }

    /// Shows the pressed buttons to the next control()
    #[inline]
    pub(crate) fn press(&mut self, buttons: u32) {
        self.cx.pressed = buttons;
    }
    /// The buttons the product asked about
    pub(crate) fn heeded(&self) -> u32 {
        self.cx.heeded.get()
    }

    /// Measures the seconds one cell takes to compute, with test sound. Stops as soon as it turns out to be less than half of `light`
    pub(crate) fn weigh(&mut self, light: f64, sidechain: bool) -> f64 {
        const ROUNDS: usize = 5;
        const GRIDS: u32 = 32; // some products compute in batches, so averages over 1,024 samples are compared
        let mut seed = 1_u32;
        let noise: [[f32; GRID]; MAX_CHANNELS] = std::array::from_fn(|_| {
            std::array::from_fn(|_| {
                seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                seed as i32 as f32 * 1e-10
            })
        });
        let mut out = [[0.0; GRID]; MAX_CHANNELS];
        let input: Lanes = std::array::from_fn(|c| if c < self.channels { &noise[c][..] } else { &[] });
        let mut seconds = [0.0; ROUNDS];
        self.reset();
        for s in &mut seconds {
            let start = Instant::now();
            for _ in 0..GRIDS {
                self.knobs.advance(&[]);
                self.control();
                let [l, r] = &mut out;
                self.process(input, sidechain.then_some(input), [l, r], 0);
            }
            *s = start.elapsed().as_secs_f64() / f64::from(GRIDS);
            if *s < light * 0.5 {
                return *s;
            }
        }
        seconds.sort_by(f64::total_cmp);
        seconds[ROUNDS / 2]
    }
}
