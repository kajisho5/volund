//! Replay: no computing from the second time on (docs/spec.md 8.3).
//! If the sound and the settings just before are the same as last time at the same place in the song, returns the remembered sound without calling the product. Meanwhile the product is paused.
//! If they are not, goes on from where the product was paused or computes the sound just before, catches up with the present position, and moves over smoothly

use crate::effect::{GRID, MAX_CHANNELS, Transport};
use crate::memory::NoMemory;
use crate::runtime::core::Core;
use crate::runtime::hint::fetch;
use crate::runtime::knobs::Change;
use crate::runtime::print::{Chain, SALT, Stamp, mix, print_of};
use crate::runtime::reels::{Cabinet, Given, History, Moment, NOWHERE, Note, Past, REEL, REST, Reel, Seat, Supply, Warehouse};
use std::cell::Cell;
use std::sync::Arc;
use std::time::Instant;

/// For a product that computes one cell in less than this many seconds, there is little to gain from remembering
pub(crate) const WORTH: f64 = 0.8e-6;

const PROOF: i64 = 8; // after how many matching cells in a row the remembered sound is trusted
const SPARE: i64 = 64; // room to spare when looking ahead. If the next block gets longer, it takes more cells to get back to computing
const STRANGE: i64 = 4096; // once this many cells have the same fingerprint but a different sound, it is not used any more
const LONGEST: f64 = 30.0; // not used for products whose memory() is this many seconds or longer
const SHARE: f64 = 0.3; // the share of the length of the sound that the computing for catching up may use
const FADE_SECONDS: f64 = 0.005;
const HOLD_SECONDS: f64 = 10.0; // how long to wait before it looks back over a shorter length
const PROMISE: f64 = 0.020; // from the change until it has fully moved over to the new sound
const LONG_PROMISE: f64 = 0.200; // the same, for products whose memory() is longer than 1 second
const SAME: f32 = 1e-6; // the difference up to which it is treated as the same as the remembered sound (−120 dB)
const CLOSE: f32 = 1e-5; // the difference up to which the seconds of memory() are treated as enough (−100 dB)
const TOO_FAR: i64 = 1 << 24; // the product remembers sound for too long, so it cannot catch up

/// Whether to use the replay memory
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Use {
    Never,
    WhenHeavy,
    Always,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Plan {
    pub usage: Use,
    pub cost: f64,    // the seconds one cell takes to compute. Measured with Engine::weigh()
    pub pace: i64,    // how many cells may be computed again in the time of one cell. With 0, the time is measured to decide
    pub reels: usize, // how many reels it may hold when `direct`. 0 means 4096
    pub direct: bool, // gets the memory ready on the spot, without the thread of the keeper (for tests)
    pub patient: bool, // a Job waits for its answer when it is due, as in a bounce
}

impl Default for Plan {
    fn default() -> Self {
        Plan { usage: Use::WhenHeavy, cost: 0.0, pace: 0, reels: 0, direct: false, patient: false }
    }
}

/// Whether the computing may rest when the input is silent. With `Ask`, memory() of the product decides
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Rest {
    Ask,
    Wait,
    Now,
}

/// The sound that came in the present cell. From the top: the channels of the input, then the channels of the side-chain
#[repr(C, align(64))]
pub(crate) struct Rows(pub [[f32; GRID]; MAX_CHANNELS * 2]);

/// Computed sound
#[derive(Clone, Copy)]
#[repr(C, align(64))]
struct Fresh([[f32; GRID]; MAX_CHANNELS]);

/// Where the present sound comes from
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Source {
    Core, // computing
    Tape, // remembered sound
    Old,  // the earlier sound, until it has caught up
}

/// Where the remembered path goes on
#[derive(Clone, Copy)]
struct Trail {
    grid: i64,
    stamp: Stamp,
    id: u32,
}
const LOST: Trail = Trail { grid: NOWHERE, stamp: Stamp::EMPTY, id: 0 };

/// The place of one remembered cell
#[derive(Clone, Copy, PartialEq, Eq)]
struct Slot {
    seat: Seat,
    at: usize,
}

/// Where the product is paused
#[derive(Clone, Copy)]
struct Park {
    before: Stamp,
    after: Stamp,
    print: u64,
    n: i64,    // the running number of the cell
    to: usize, // how far into the cell
}
const NO_PARK: Park = Park { before: Stamp::EMPTY, after: Stamp::EMPTY, print: 0, n: 0, to: 0 };

#[derive(Clone, Copy)]
struct Visit {
    place: i64,
    time: i64,
}

pub(crate) struct Replay {
    rate: f64,
    channels: usize,
    lanes: usize,
    plan: Plan,
    cost: f64,  // the seconds one cell takes to compute
    reach: i64, // how many cells back the oldest change is that still affects the present values of the knobs
    on: bool,
    active: bool,
    misled: bool,
    spared: u64,

    // Exchange with the keeper
    supply: Arc<Supply>,
    given: Given, // used only with direct
    keeper: Option<Arc<Warehouse>>,

    // The ring of past cells. n is the running number of the present cell, and what lies from oldest to now affects the present sound
    history: Option<Box<History>>,
    n: i64,
    oldest: i64,
    index: usize,
    changed: u32,
    now: Moment, // the present cell
    chain: Chain,
    seconds: f64, // what the product last answered to memory(), the latency, and the number of cells these take
    latency: usize,
    asks: i64,
    need: i64,   // how many cells back to look. The oldest reach of them affect only the movement of the knobs
    recent: i64, // since less than need has been enough: the longest length, and the number of cells that have passed
    calm: i64,
    usable: bool, // whether the computing for catching up fits into the promised time
    begins: bool, // whether the next cell to open is a beginning
    marked: bool,
    thin: bool, // the range is not long enough yet
    called: bool, // once it is back to computing, it stops
    open: bool,
    sealed: bool,
    targets: u64,     // the fingerprint of the targets of the knobs
    goals: Vec<f64>,  // the present targets of the knobs
    before: Vec<f64>, // the targets just before oldest
    then: Vec<f64>,   // the targets at the place it went back to

    // Remembered sound
    cabinet: Cabinet,
    visits: Vec<Visit>, // which place of the song it passed, and when
    place: i64,         // the present place
    since: Option<i64>, // the time since it last passed. None if this is the first time
    last: Option<Slot>, // the previous cell
    timed: u64,         // counts the turns for measuring the time. Once in 64 cells

    // The flow of the sound
    source: Source,
    slot: Option<Slot>,  // the sound of the present cell, foreseen from the path passed before
    found: Option<Slot>, // the same, found by checking what came in
    old: Option<Slot>,
    heard: Option<Slot>, // the sound put out now. None if it was computed
    ahead_trail: Trail, // how far it has looked ahead
    trail: Trail,       // where the sound for the meantime goes on
    ahead: i64,         // how many cells from here on can go with remembered sound if the same sound comes
    endless: bool,      // it goes on until a rest begins
    agree: i64,
    strange: i64,
    here: Park, // the cell that has ended
    park: Park, // where the product was paused. If it comes here again, it can compute on from there without computing again
    chasing: bool,
    told: bool,
    doubt: bool,
    short: bool,  // while catching up, the length to look back over has grown
    played: bool, // the sound for the meantime has been put out already
    at: i64,      // the next cell to compute when catching up
    right: i64,   // the first cell whose sound is right
    allow: i64,
    near: i64,
    budget: f64,
    fade: usize,
    fade_len: usize,

    rows: Rows,
    fresh: Fresh,
}

fn place_of(grid: i64) -> i64 {
    grid.div_euclid(REEL as i64)
}
fn seat_of(grid: i64) -> usize {
    grid.rem_euclid(REEL as i64) as usize
}
fn grid_of(reel: &Reel, at: usize) -> i64 {
    reel.place * REEL as i64 + at as i64
}
fn trail_of(note: &Note) -> Trail {
    Trail { grid: note.next, stamp: note.after, id: note.next_id }
}

/// Drops the finest digits, so that rounding in the computing does not change the fingerprint
fn rounded(v: f64, scale: f64) -> u64 {
    (v * scale).round() as i64 as u64
}
const FINE: f64 = 4_294_967_296.0;
fn print_of_goal(knob: usize, goal: f64) -> u64 {
    mix(rounded(goal, FINE) ^ SALT[0], (knob as u64 + 1).wrapping_mul(SALT[1]))
}

/// Passes the sound that came in one cell through the product. Computes as much as the length of `out`
#[inline]
fn compute(core: &mut Core, channels: usize, rows: &[[f32; GRID]], side_on: bool, out: [&mut [f32]; MAX_CHANNELS], from: usize) {
    let frames = out[0].len();
    let lane = |first: usize| -> [&[f32]; MAX_CHANNELS] { std::array::from_fn(|c| if c < channels { &rows[first + c][from..from + frames] } else { &[][..] }) };
    let side = side_on.then(|| lane(channels));
    core.process(lane(0), side, out, from);
}

impl Fresh {
    /// The place from `from` to `to`
    fn part(&mut self, channels: usize, from: usize, to: usize) -> [&mut [f32]; MAX_CHANNELS] {
        let [l, r] = &mut self.0;
        [&mut l[from..to], if channels > 1 { &mut r[from..to] } else { &mut [] }]
    }
    fn whole(&self) -> [&[f32]; MAX_CHANNELS] {
        [&self.0[0], &self.0[1]]
    }
}

impl Drop for Replay {
    fn drop(&mut self) {
        if let Some(keeper) = &self.keeper {
            keeper.leave(&self.supply);
        }
    }
}

// ---- the start and the end --------------------------------------------------

impl Replay {
    /// Main thread. Made after prepare() and reset() of the product are done
    pub(crate) fn new(core: &Core, rate: f64, channels: usize, sidechain: bool, plan: Plan) -> Result<Self, NoMemory> {
        let lanes = if sidechain { channels * 2 } else { channels };
        let knobs = core.knobs.len();
        let transport = Transport::default();
        let now = Moment { before: Stamp::EMPTY, grid: NOWHERE, count: 0, transport, past: Past::default(), from: 0, to: 0, side_on: false, whole: false };
        let mut r = Replay {
            rate, channels, lanes, plan, cost: plan.cost.max(1e-9), reach: core.knobs.reach() as i64,
            on: true, active: false, misled: false, spared: 0,
            supply: Arc::new(Supply::new(rate, channels, lanes, knobs, core.shown().len())), given: Given::default(), keeper: None,
            history: None, n: 0, oldest: 0, index: 0, changed: 0, now, chain: Chain::default(),
            seconds: -1.0, latency: 0, asks: 0, need: 0, recent: 0, calm: 0,
            usable: false, begins: false, marked: false, thin: true, open: false, sealed: false,
            targets: 0, goals: vec![0.0; knobs], before: vec![0.0; knobs], then: vec![0.0; knobs],
            cabinet: Cabinet::new(), visits: vec![Visit { place: NOWHERE, time: 0 }; 4096], place: NOWHERE, since: None, last: None, timed: 0,
            called: false, source: Source::Core, slot: None, found: None, old: None, heard: None, ahead_trail: LOST, trail: LOST, ahead: 0, endless: false, agree: 0, strange: 0,
            here: NO_PARK, park: NO_PARK, chasing: false, told: false, doubt: false, short: false, played: false,
            at: 0, right: 0, allow: 0, near: 1, budget: 0.0, fade: 0, fade_len: ((rate * FADE_SECONDS) as usize).max(1),
            rows: Rows([[0.0; GRID]; MAX_CHANNELS * 2]), fresh: Fresh([[0.0; GRID]; MAX_CHANNELS]),
        };
        r.measure(core);
        if r.usable {
            r.history = Some(Box::new(History::new(r.room(), lanes, knobs)?));
        }
        if !plan.direct {
            match Warehouse::open() {
                Ok(keeper) => {
                    keeper.join(Arc::clone(&r.supply));
                    r.keeper = Some(keeper);
                }
                Err(_) => r.on = false, // the thread of the keeper cannot be made. Computes as always, without remembering
            }
        }
        r.begin_block(GRID);
        r.restart(core);
        Ok(r)
    }

    /// How many cells back it has to look to make the present sound again, if the product remembers sound for `seconds` seconds and the latency is `latency`
    fn needed(&self, seconds: f64, latency: usize) -> i64 {
        if seconds.is_nan() || seconds >= LONGEST {
            return TOO_FAR;
        }
        self.reach + (seconds.max(0.0) * self.rate / GRID as f64).ceil() as i64 + latency.div_ceil(GRID) as i64 + 2 + PROOF
    }

    /// How many cells of room the ring gets
    fn room(&self) -> usize {
        (self.need + self.need / 4 + 16) as usize
    }

    /// The settings of the product may have changed. Decides again how far to look back. If a setting makes it shorter, the longer one is kept for a while.
    /// The sound from the longer time is still there, and when it gets longer again, some products read the old sound from in between (delays and the like)
    fn measure(&mut self, core: &Core) {
        let (seconds, latency) = (core.memory(), core.latency());
        if !(seconds == self.seconds && latency == self.latency) {
            (self.seconds, self.latency) = (seconds, latency);
            self.asks = self.needed(seconds, latency);
        }
        let now = self.asks;
        if now >= self.need {
            if now > self.need && !self.chain.is_marked() {
                // the old cells have been taken off already
                (self.thin, self.short) = (true, true);
                if self.open {
                    self.now.whole = false;
                }
            }
            self.need = now;
            (self.recent, self.calm) = (0, 0);
        } else {
            self.recent = self.recent.max(now);
            self.calm += 1;
            if self.calm > self.need.max((HOLD_SECONDS * self.rate / GRID as f64) as i64) {
                self.need = self.recent;
                (self.recent, self.calm) = (0, 0);
            }
        }
        self.usable = self.need < TOO_FAR;
        if !self.usable || self.plan.usage == Use::Always {
            return;
        }
        let promise = if (self.work() * GRID as i64) as f64 <= self.rate { PROMISE } else { LONG_PROMISE };
        self.usable = self.work() as f64 * self.cost / SHARE + FADE_SECONDS <= promise;
    }

    /// The number of cells whose sound is computed again to catch up
    fn work(&self) -> i64 {
        self.need - self.reach
    }

    /// The time it took to compute one cell. It can look long because other work cut in, so the shorter one is believed
    #[inline(never)]
    fn learn(&mut self, seconds: f64) {
        self.cost += (seconds - self.cost) * if seconds < self.cost { 0.25 } else { 0.05 };
    }

    fn fits(&self) -> bool {
        self.history.as_ref().is_some_and(|h| h.len() as i64 >= self.need + 4)
    }

    fn ready(&mut self) -> bool {
        if !self.on || !self.usable {
            return false;
        }
        if self.fits() {
            return true;
        }
        self.supply.ask_history(self.room());
        if self.plan.direct {
            self.supply.serve(&mut self.given, self.supply.quota());
        }
        false
    }

    /// The product was reset(). The sound before that does not matter any more
    pub(crate) fn restart(&mut self, core: &Core) {
        self.source = Source::Core;
        (self.chasing, self.doubt, self.endless, self.open) = (false, false, false, false);
        (self.fade, self.agree, self.ahead) = (0, 0, 0);
        (self.last, self.slot, self.found, self.old) = (None, None, None, None);
        self.trail = LOST;
        self.park = NO_PARK;
        self.begins = true;
        self.marked = core.knobs.arrived();
        self.need = 0; // the earlier sound does not matter any more, so it starts from the length for the present settings
        self.measure(core);
        self.active = self.ready();
    }

    /// The computing rests, or Bypass has taken effect
    pub(crate) fn leave(&mut self, core: &mut Core, rests: bool) {
        if !self.active {
            return;
        }
        if rests && let Some(last) = self.last {
            self.lead(last, REST, 0);
        }
        if self.chasing {
            core.knobs.settle(|i| self.goals[i]);
        }
        self.source = Source::Core;
        (self.chasing, self.open) = (false, false);
        self.fade = 0;
        self.last = None;
    }

    /// It is not used any more
    #[inline(never)]
    fn stop(&mut self, core: &mut Core) {
        (self.on, self.called) = (false, false);
        self.supply.ask_reels(false);
        if self.chasing || self.source != Source::Core {
            // The product is in the past, so it goes on from the empty state
            core.reset();
            core.knobs.settle(|i| self.goals[i]);
            self.source = Source::Core;
            self.chasing = false;
            self.fade = 0;
        }
        if self.fade == 0 {
            (self.active, self.open) = (false, false);
        }
    }

    /// It is not used any more. Stops at once, even in the middle of a crossfade
    pub(crate) fn quit(&mut self, core: &mut Core) {
        self.fade = 0;
        self.stop(core);
    }

    /// The product changes by something other than sound and knobs, such as a button that was pressed. The remembered sound cannot be used any more.
    /// So that the sound does not break off, catches up with the computing before stopping. False if it has not done so yet
    pub(crate) fn come_back(&mut self, core: &mut Core) -> bool {
        if self.active && (self.chasing || self.source != Source::Core) {
            self.called = true;
            return false;
        }
        self.stop(core);
        true
    }

    fn pace(&self) -> i64 {
        if self.plan.pace > 0 {
            return self.plan.pace;
        }
        (SHARE * GRID as f64 / self.rate / self.cost).clamp(2.0, 4096.0) as i64
    }

    pub(crate) fn begin_block(&mut self, frames: usize) {
        let (grids, pace) = (frames.div_ceil(GRID).min(4096) as i64, self.pace());
        self.allow = pace * grids.max(1);
        self.budget = SHARE * frames as f64 / self.rate;
        self.near = self.work() / (pace - 1).max(1) + 2 * grids + PROOF;
    }

    // ---- for tests and checks ----

    /// The number of cells returned without computing
    pub(crate) fn spared(&self) -> u64 {
        self.spared
    }
    #[cfg(test)]
    pub(crate) fn is_working(&self) -> bool {
        self.on
    }
    /// Sound from before the seconds of memory() was still there
    #[cfg(test)]
    pub(crate) fn is_misled(&self) -> bool {
        self.misled
    }

    // ---- the present state ----

    /// The sound that came in the present cell
    #[inline]
    pub(crate) fn rows(&self) -> &Rows {
        &self.rows
    }
    /// The value the product showed in the window at the sound put out now. None if there is no sound
    pub(crate) fn shown(&self, core: &Core, i: usize) -> Option<f32> {
        match self.heard {
            Some(s) => self.cabinet.reel(s.seat).shown(s.at).get(i).copied(),
            None if self.source == Source::Old => None,
            None => core.shown().get(i).map(Cell::get),
        }
    }
    /// Where to put it
    #[inline]
    pub(crate) fn rows_mut(&mut self) -> &mut Rows {
        &mut self.rows
    }

    pub(crate) fn rest(&self) -> Rest {
        if !self.active {
            return Rest::Ask;
        }
        match self.source {
            Source::Core if self.fade == 0 => Rest::Ask,
            // Whether it rested here the last time it passed
            Source::Tape if self.last.is_some_and(|s| self.note(s).next == REST) => Rest::Now,
            _ => Rest::Wait,
        }
    }

    pub(crate) fn tail(&self, core: &Core) -> f64 {
        match self.slot {
            Some(slot) if self.source == Source::Tape => f64::from(self.note(slot).tail),
            _ => core.tail(),
        }
    }
}

// ---- past cells -------------------------------------------------------------

/// Where in the ring cell number `n` is. `index` is the one of number `now`
fn index_of(index: usize, now: i64, n: i64, len: usize) -> usize {
    let back = (now - n) as usize;
    if index >= back { index - back } else { index + len - back }
}

impl Replay {
    fn history(&self) -> &History {
        self.history.as_ref().expect("it runs without its ring")
    }
    fn index_of(&self, n: i64) -> usize {
        index_of(self.index, self.n, n, self.history().len())
    }
    fn past(&self, n: i64) -> Past {
        self.history().pasts[self.index_of(n)]
    }
    /// Only the cells since the product was paused
    fn moment(&self, n: i64) -> Moment {
        if n == self.n { self.now } else { self.history().moments[self.index_of(n)] }
    }
    fn window(&self) -> i64 {
        self.n - self.oldest + 1
    }

    /// A new cell begins with the next sample. After this, put the sound that came in into rows_mut()
    pub(crate) fn turn(&mut self, core: &mut Core) {
        if self.open {
            self.open = false;
            if !self.sealed {
                // It was cut off on the way
                self.seal(core);
                if self.source == Source::Core {
                    let fresh = self.fresh;
                    self.record(core, fresh.whole());
                } else if self.source == Source::Tape && !self.follow() {
                    self.stray(core);
                }
            }
            if self.source != Source::Core {
                self.keep();
            }
            self.n += 1;
            self.index = if self.index + 1 == self.history().len() { 0 } else { self.index + 1 };
        }
        if self.active && self.source == Source::Core && self.fade == 0 && !(self.on && self.usable && self.fits()) {
            self.active = false;
        }
        if !self.active {
            self.prepare_again();
        }
    }

    #[inline(never)]
    fn prepare_again(&mut self) {
        if self.on && self.usable {
            if let Some(history) = self.supply.history() {
                if let Some(old) = self.history.replace(history) {
                    self.supply.return_history(old);
                }
                self.index = 0;
            }
            if self.ready() {
                // It starts in the middle, so nothing is remembered until the range is long enough
                (self.active, self.begins) = (true, true);
                self.marked = false;
                self.last = None;
            }
        } else if !self.on && self.supply.can_return() && let Some(oldest) = self.cabinet.oldest() {
            self.supply.return_reel(self.cabinet.take(oldest));
        }
    }

    /// What comes in while the product is paused is kept, because it is used to catch up
    fn keep(&mut self) {
        let history = self.history.as_mut().expect("it runs without its ring");
        history.moments[self.index] = self.now;
        history.rows_mut(self.index).copy_from_slice(&self.rows.0[..self.lanes]);
        let next = if self.index + 1 == history.len() { 0 } else { self.index + 1 };
        fetch(&history.moments[next..=next]);
        fetch(history.rows(next));
    }

    /// Makes room for the changes of the knobs
    #[inline(never)]
    fn make_room(&mut self, core: &mut Core, changes: usize) {
        let (size, changes) = (self.history().changes.len() as u32, changes as u32);
        let at = self.changed & (size - 1);
        if at + changes > size {
            self.changed = self.changed.wrapping_add(size - at); // those of one cell are put next to each other
        }
        while self.oldest < self.n && self.changed.wrapping_add(changes).wrapping_sub(self.past(self.oldest).changes) > size {
            if self.source != Source::Core {
                if !self.chasing {
                    self.start_chase(core);
                }
                self.chase(core, true);
            }
            self.drop_oldest();
            self.thin = true;
        }
    }

    /// Begins the present cell. With `with_changes`, the changes of the knobs that have come in take effect in this cell
    fn open(&mut self, core: &mut Core, from: usize, grid: i64, t: &Transport, with_changes: bool) {
        if self.begins {
            self.begins = false;
            self.oldest = self.n;
            self.targets = 0;
            for (i, (goal, before)) in self.goals.iter_mut().zip(&mut self.before).enumerate() {
                *goal = core.knobs.goal(i);
                *before = *goal;
                self.targets = self.targets.wrapping_add(print_of_goal(i, *goal));
            }
            self.chain = if self.marked { Chain::start_from(mix(self.targets ^ SALT[2], SALT[3])) } else { Chain::start() };
            self.thin = !self.marked;
        }
        let seen = core.grid();
        let count = if with_changes { core.inbox.changes().len() } else { 0 };
        (self.now.before, self.now.whole) = (self.chain.stamp(), !self.thin);
        if count > 0 {
            self.make_room(core, count); // this may compute to catch up. That also looks at before and whole of the present cell
            core.count(seen);
        }
        self.now = Moment {
            before: self.chain.stamp(), whole: !self.thin, grid, count: seen, transport: *t, from: from as u8, to: from as u8, side_on: false,
            past: Past { print: 0, changes: self.changed, count: count as u32 },
        };
        if count > 0 {
            let history = self.history.as_mut().expect("it runs without its ring");
            let at = self.changed as usize & (history.changes.len() - 1);
            history.changes[at..at + count].copy_from_slice(core.inbox.changes());
            self.changed = self.changed.wrapping_add(count as u32);
            for c in core.inbox.changes() {
                let knob = c.knob as usize;
                self.targets = self.targets.wrapping_add(print_of_goal(knob, c.goal)).wrapping_sub(print_of_goal(knob, self.goals[knob]));
                self.goals[knob] = c.goal;
            }
            core.inbox.clear();
        }
        self.open = true;
        self.sealed = false;
        if grid != NOWHERE && place_of(grid) != self.place {
            self.visit(place_of(grid));
        }
    }

    fn print_of(&self, core: &Core, m: &Moment) -> u64 {
        let mut h = self.targets ^ SALT[4];
        for c in self.history().changes_of(m.past) {
            let which = (u64::from(c.knob) * 2 + u64::from(c.jump)).wrapping_mul(SALT[2]).wrapping_add(SALT[3]);
            h = mix(h ^ rounded(c.goal, FINE), which) ^ mix(rounded(c.moved, FINE) ^ SALT[0], rounded(c.length, 1024.0) ^ SALT[1]);
        }
        if core.asked() {
            // A product whose sound changes with the song position
            let t = &m.transport;
            let part = |v: f64| rounded(v, 1_048_576.0);
            h = mix(h ^ part(t.beat), part(t.bar) ^ SALT[1]);
            h = mix(h ^ part(t.tempo), u64::from(t.numerator * 512 + t.denominator * 2 + u32::from(t.playing)) ^ SALT[2]);
        }
        if core.counted() {
            h = mix(h ^ m.count as u64, SALT[1] ^ SALT[3]);
        }
        let (from, to) = (m.from as usize, m.to as usize);
        if (from, to) != (0, GRID) {
            h = mix(h ^ (from * 64 + to) as u64, SALT[3]);
        }
        let lanes = if m.side_on { self.lanes } else { self.channels };
        self.rows.0[..lanes].iter().fold(h, |h, row| print_of(&row[from..to], h))
    }

    /// The contents of the cell are complete. Makes the fingerprint and takes off the old cells that have no effect any more
    fn seal(&mut self, core: &Core) {
        let print = self.print_of(core, &self.now);
        self.now.past.print = print;
        let index = self.index;
        self.history.as_mut().expect("it runs without its ring").pasts[index] = self.now.past;
        self.chain.add(print);
        self.sealed = true;
        self.found = match self.slot {
            _ if self.source != Source::Tape => None,
            Some(slot) if self.note(slot).print == print => Some(slot),
            _ => self.exact(&self.now).0,
        };
        self.trim();
        self.here = Park { before: self.now.before, after: self.chain.stamp(), print, n: self.n, to: self.now.to as usize };
    }

    fn trim(&mut self) {
        while self.window() > self.need {
            self.drop_oldest();
        }
        if self.window() >= self.history().len() as i64 - 1 {
            self.drop_oldest();
            self.thin = true;
        } else if self.window() >= self.need {
            self.thin = false;
        }
    }

    fn drop_oldest(&mut self) {
        let p = self.past(self.oldest);
        self.oldest += 1;
        self.chain.drop_oldest(p.print);
        if p.count > 0 {
            let history = self.history.as_ref().expect("it runs without its ring");
            carry(&mut self.before, history.changes_of(p));
        }
    }

    /// Puts the knobs back to the state before cell number `n`
    fn rewind(&mut self, core: &mut Core, n: i64) {
        let from = self.oldest.max(n - self.reach.max(1)); // movement before this does not affect the values
        self.then.copy_from_slice(&self.before);
        let history = self.history.as_ref().expect("it runs without its ring");
        let changes = |n: i64| history.changes_of(history.pasts[index_of(self.index, self.n, n, history.len())]);
        for k in self.oldest..from {
            carry(&mut self.then, changes(k));
        }
        core.knobs.settle(|i| self.then[i]);
        for k in from..n {
            core.knobs.advance(changes(k));
        }
    }
}

/// Sets the targets of the knobs to those after the changes
fn carry(goals: &mut [f64], changes: &[Change]) {
    for c in changes {
        goals[c.knob as usize] = c.goal;
    }
}

// ---- remembered sound -------------------------------------------------------

impl Replay {
    #[inline]
    fn note(&self, s: Slot) -> &Note {
        &self.cabinet.reel(s.seat).notes[s.at]
    }
    fn trail(&self, s: Slot) -> Trail {
        trail_of(self.note(s))
    }
    fn grid(&self, s: Slot) -> i64 {
        grid_of(self.cabinet.reel(s.seat), s.at)
    }
    /// Where it went from here
    fn lead(&mut self, s: Slot, grid: i64, id: u32) {
        let note = &mut self.cabinet.reel_mut(s.seat).notes[s.at];
        (note.next, note.next_id) = (grid, id);
    }

    /// Where the remembered path goes on. If it branches from the same place, picks the one that was passed last time
    fn find(&self, t: Trail) -> Option<Slot> {
        if t.grid == NOWHERE || t.grid == REST {
            return None;
        }
        let at = seat_of(t.grid);
        let mut best: Option<(Seat, &Reel)> = None;
        for (seat, r) in self.cabinet.at(place_of(t.grid)) {
            if r.notes[at].before == t.stamp && best.is_none_or(|(_, b)| r.id == t.id || (b.id != t.id && r.used > b.used)) {
                best = Some((seat, r));
            }
        }
        best.map(|(seat, _)| Slot { seat, at })
    }

    /// What was remembered when the same came in, and the place where a new one can be written if there is none
    fn exact(&self, m: &Moment) -> (Option<Slot>, Option<Slot>) {
        if m.grid == NOWHERE || !m.whole {
            return (None, None);
        }
        let at = seat_of(m.grid);
        let (mut found, mut empty) = (None, None::<(Seat, i64)>);
        for (seat, r) in self.cabinet.at(place_of(m.grid)) {
            let note = &r.notes[at];
            if note.before == m.before && note.print == m.past.print {
                found = Some(Slot { seat, at });
            } else if note.before.is_empty() && empty.is_none_or(|(_, used)| r.used > used) {
                empty = Some((seat, r.used));
            }
        }
        (found, empty.map(|(seat, _)| Slot { seat, at }))
    }

    /// Last time the cell was cut off, and this time it goes on without a cut. One that begins at the same place and has sound up to `end`
    fn longer(&self, s: Slot, end: usize) -> Option<Slot> {
        let like = self.note(s);
        let fits = |note: &Note| note.before == like.before && note.from == like.from && note.to as usize >= end;
        let reels = self.cabinet.at(self.cabinet.reel(s.seat).place).filter(|(_, r)| fits(&r.notes[s.at]));
        newest(reels).map(|seat| Slot { seat, at: s.at })
    }

    fn any(&self, grid: i64) -> Option<Slot> {
        if grid == NOWHERE {
            return None;
        }
        let at = seat_of(grid);
        newest(self.cabinet.at(place_of(grid)).filter(|(_, r)| !r.notes[at].before.is_empty())).map(|seat| Slot { seat, at })
    }

    #[inline(never)]
    fn visit(&mut self, place: i64) {
        self.place = place;
        let len = self.visits.len();
        let v = &mut self.visits[place as u64 as usize % len];
        self.since = (v.place == place).then(|| self.n - v.time);
        *v = Visit { place, time: self.n };
    }

    /// Takes it out of the table
    fn take(&mut self, seat: Seat) -> Box<Reel> {
        for s in [&mut self.last, &mut self.slot, &mut self.found, &mut self.old, &mut self.heard] {
            if s.is_some_and(|s| s.seat == seat) {
                *s = None;
            }
        }
        self.cabinet.take(seat)
    }

    /// One new reel. None if it cannot get one
    #[inline(never)]
    fn blank(&mut self, place: i64) -> Option<Seat> {
        self.supply.ask_reels(true);
        if self.plan.direct {
            self.supply.serve(&mut self.given, if self.plan.reels > 0 { self.plan.reels } else { 4096 });
        }
        let quota = self.supply.quota();
        while self.cabinet.len() > quota && self.supply.can_return() && let Some(oldest) = self.cabinet.oldest() {
            let old = self.take(oldest);
            self.supply.return_reel(old);
        }
        let ways = self.cabinet.at(place).count();
        let reel = if ways >= Cabinet::WAYS {
            let oldest = self.cabinet.at(place).min_by_key(|(_, r)| r.used).map(|(seat, _)| seat);
            oldest.map(|seat| self.take(seat))
        } else if self.cabinet.is_full(place) {
            self.cabinet.oldest_at(place).map(|seat| self.take(seat))
        } else if self.cabinet.len() < quota {
            self.supply.reel()
        } else {
            // If it goes round the same place and not everything fits, this place is the one whose next use is furthest away. What was remembered earlier is kept
            let oldest = self.cabinet.oldest().filter(|&seat| self.since.is_none_or(|since| self.n - self.cabinet.reel(seat).used >= since));
            oldest.map(|seat| self.take(seat))
        };
        // There is sure to be a free seat, so putting it in cannot fail
        self.cabinet.put(reel?, place, self.n).ok()
    }

    /// Remembers one cell. `room` is the place returned by exact()
    fn store(&mut self, core: &Core, room: Option<Slot>, m: &Moment, after: Stamp, sound: [&[f32]; MAX_CHANNELS]) -> Option<Slot> {
        let s = match room {
            Some(room) => room,
            None => Slot { seat: self.blank(place_of(m.grid))?, at: seat_of(m.grid) },
        };
        let reel = self.cabinet.reel_mut(s.seat);
        let (next, next_id, tail) = (m.grid + 1, reel.id, core.tail() as f32);
        reel.notes[s.at] = Note { before: m.before, after, print: m.past.print, next, next_id, tail, from: m.from, to: m.to };
        self.write(core, s, m, sound);
        Some(s)
    }

    fn write(&mut self, core: &Core, s: Slot, m: &Moment, sound: [&[f32]; MAX_CHANNELS]) {
        for (kept, now) in self.cabinet.reel_mut(s.seat).shown_mut(s.at).iter_mut().zip(core.shown()) {
            *kept = now.get();
        }
        let (from, to) = (m.from as usize, m.to as usize);
        for (c, sound) in sound.iter().take(self.channels).enumerate() {
            let kept = self.cabinet.reel_mut(s.seat).sound_mut(c, s.at);
            if (from, to) == (0, GRID) {
                kept.copy_from_slice(sound);
            } else {
                kept[..from].fill(0.0);
                kept[from..to].copy_from_slice(&sound[from..to]);
                kept[to..].fill(0.0);
            }
        }
    }

    /// It passed this cell. If it is on the path it foresaw, one less is left. If it has come to another path, it looks ahead anew
    fn pass(&mut self, s: Slot) {
        let reel = self.cabinet.reel(s.seat);
        let (grid, id) = (grid_of(reel, s.at), reel.id);
        let mut foreseen = false;
        if let Some(last) = self.last {
            let note = self.note(last);
            foreseen = note.next == grid && note.next_id == id;
            self.lead(last, grid, id);
        }
        self.cabinet.touch(s.seat, self.n);
        self.last = Some(s);
        if s.at + 1 < REEL {
            // The next cell should use this reel too
            let reel = self.cabinet.reel(s.seat);
            fetch(&reel.notes[s.at + 1..=s.at + 1]);
            fetch(reel.sheets(s.at + 1));
        }
        if foreseen && self.ahead > 0 {
            self.ahead -= 1;
        } else {
            self.look_from(s);
        }
    }

    fn is_near(&self, s: Slot, m: &Moment, sound: [&[f32]; MAX_CHANNELS], tolerance: f32) -> bool {
        let (mut most, mut peak) = (0.0_f32, 1.0_f32);
        let reel = self.cabinet.reel(s.seat);
        let range = m.from as usize..m.to as usize;
        for (c, sound) in sound.iter().take(self.channels).enumerate() {
            for (new, kept) in sound[range.clone()].iter().zip(&reel.sound(c, s.at)[range.clone()]) {
                most = most.max((new - kept).abs());
                peak = peak.max(kept.abs());
            }
        }
        most <= tolerance * peak
    }

    /// If it jumped elsewhere from here last time and goes straight on this time, whether it can put out sound until it is back to computing
    fn is_covered(&self, mut s: Slot) -> bool {
        let note = self.note(s);
        if note.to as usize == GRID && note.next == self.grid(s) + 1 {
            return true; // it went straight on last time too
        }
        for _ in 0..self.near + SPARE {
            let note = self.note(s);
            if note.next == REST || (note.before == self.park.before && note.print == self.park.print) {
                return true; // either a rest begins, or it can compute on from the paused product
            }
            let next = if (note.to as usize) < GRID {
                self.longer(s, GRID)
            } else {
                self.find(Trail { grid: self.grid(s) + 1, stamp: note.after, id: note.next_id })
            };
            let Some(next) = next else { return false };
            s = next;
        }
        true
    }

    /// Looks into what comes next, a little at a time, along the path passed before. Does not stop computing until the path is known to go on for long
    #[inline(never)]
    fn look(&mut self, steps: i64) {
        let far = 2 * (self.work() + self.near) + PROOF;
        for _ in 0..steps {
            if self.endless || self.ahead >= far {
                return;
            }
            if self.ahead_trail.grid == REST {
                self.endless = true;
                return;
            }
            let Some(s) = self.find(self.ahead_trail).filter(|&s| self.is_covered(s)) else { return };
            self.ahead_trail = self.trail(s);
            self.ahead += 1;
        }
    }

    fn look_from(&mut self, s: Slot) {
        self.ahead_trail = self.trail(s);
        self.ahead = 0;
        self.endless = false;
    }
}

/// The one used most recently
fn newest<'a>(reels: impl Iterator<Item = (Seat, &'a Reel)>) -> Option<Seat> {
    let mut best: Option<(Seat, i64)> = None;
    for (seat, r) in reels {
        if best.is_none_or(|(_, used)| r.used > used) {
            best = Some((seat, r.used));
        }
    }
    best.map(|(seat, _)| seat)
}

// ---- the flow of the sound --------------------------------------------------

impl Replay {
    /// The start of a cell. True if a knob moved
    pub(crate) fn head(&mut self, core: &mut Core, from: usize, grid: i64, t: &Transport) -> bool {
        if !self.active {
            let moved = core.knobs.take(&mut core.inbox);
            core.control();
            self.measure(core);
            return moved;
        }
        self.open(core, from, grid, t, true);
        if self.source == Source::Core && !self.called && self.leap(from) {
            self.source = Source::Tape;
        }
        let mut moved = false;
        if !self.chasing {
            moved = core.knobs.advance(self.history().changes_of(self.now.past));
            if self.source == Source::Core {
                // While it returns remembered sound, it does not call the product
                core.control();
                self.measure(core);
            }
        }
        if self.source == Source::Tape {
            let id = self.last.map_or(0, |s| self.note(s).next_id);
            let before = self.now.before;
            let slot = if self.now.whole { self.find(Trail { grid, stamp: before, id }) } else { None };
            self.slot = slot.filter(|&s| self.note(s).from as usize == from);
            if self.slot.is_some() {
                if !self.chasing && self.called {
                    self.start_chase(core);
                } else if !self.chasing && !self.endless && self.ahead <= self.near {
                    self.look(self.near + 1 - self.ahead);
                    if !self.endless && self.ahead <= self.near {
                        self.start_chase(core); // the remembered path ends soon. Catches up early, while the sound still goes on
                    }
                }
            } else if !self.chasing && self.now.whole && !self.park.after.is_empty() && before == self.park.after {
                self.resume();
                core.control();
                self.measure(core);
                moved = true;
            } else {
                self.stray(core);
            }
        } else if self.source == Source::Old || self.fade > 0 {
            self.follow_old();
        }
        if self.chasing {
            self.chase(core, false);
            if self.at == self.n {
                self.arrive(core, from);
            }
        }
        if self.chasing {
            return self.source == Source::Tape;
        }
        moved | std::mem::take(&mut self.told)
    }

    /// Comes back from a rest in the middle of a cell. Call it after restart()
    pub(crate) fn wake(&mut self, core: &mut Core, from: usize, grid: i64, t: &Transport, side_on: bool) {
        if self.active {
            self.open(core, 0, grid, t, false); // the changes of the knobs that came in during this cell take effect in the next one
        }
        core.control();
        let side_on = side_on && self.lanes > self.channels;
        if self.active {
            self.now.side_on = side_on;
            self.now.to = from as u8;
        }
        if from == 0 {
            return;
        }
        for row in &mut self.rows.0[..if side_on { self.lanes } else { self.channels }] {
            row[..from].fill(0.0);
        }
        compute(core, self.channels, &self.rows.0, side_on, self.fresh.part(self.channels, 0, from), 0);
    }

    /// In `out`, only the channels in use have a length
    pub(crate) fn process(&mut self, core: &mut Core, mut out: [&mut [f32]; MAX_CHANNELS], from: usize, side_on: bool) {
        let side_on = side_on && self.lanes > self.channels;
        if !self.active {
            compute(core, self.channels, &self.rows.0, side_on, out, from);
            if self.on && core.wrote() {
                self.stop(core);
            }
            return;
        }
        let end = from + out[0].len();
        let last = end == GRID;
        if self.now.to == self.now.from {
            self.now.side_on = side_on; // how the side-chain is connected is decided for each cell
        } else if self.now.side_on && !side_on {
            for row in &mut self.rows.0[self.channels..self.lanes] {
                row[from..end].fill(0.0);
            }
        }
        self.now.to = end as u8;
        if last {
            self.seal(core);
        }

        let mut start = from;
        if self.source == Source::Tape {
            // If the contents of the cell are complete, checks them and then returns the sound. If not, returns it first and checks when they are complete
            if !last && let Some(slot) = self.slot && (self.note(slot).to as usize) < end {
                self.slot = self.longer(slot, end).or(self.slot);
            }
            let goes = if last { self.follow() } else { self.slot.is_some_and(|s| self.note(s).to as usize >= end) };
            if goes {
                self.heard = if last { self.last } else { self.slot };
                self.play(self.heard, out, from);
                return;
            }
            if let Some(parked) = self.parked_in(core, from, end) {
                // Remembered sound up to where the product was paused, and computing from there on
                let (first, to) = (self.now.from as usize, self.park.to);
                self.play(Some(parked), out.each_mut().map(|x| if x.is_empty() { &mut [][..] } else { &mut x[..to - from] }), from);
                let reel = self.cabinet.reel(parked.seat);
                for (c, fresh) in self.fresh.0.iter_mut().take(self.channels).enumerate() {
                    fresh[first..to].copy_from_slice(&reel.sound(c, parked.at)[first..to]);
                }
                start = to;
                self.resume();
            } else {
                self.stray(core);
                self.chase(core, false);
                if self.at == self.n {
                    self.arrive(core, from);
                }
            }
        }
        if self.source == Source::Old {
            self.play(self.old, out, from);
            self.heard = self.old;
            self.played = true;
            return;
        }
        self.heard = None;

        let mut timer = None;
        if last && start == 0 && self.plan.pace == 0 {
            timer = (self.timed.is_multiple_of(64)).then(Instant::now);
            self.timed += 1;
        }
        let mut rest = out.each_mut().map(|x| if x.is_empty() { &mut [][..] } else { &mut x[start - from..] });
        compute(core, self.channels, &self.rows.0, self.now.side_on, rest.each_mut().map(|x| &mut **x), start);
        if let Some(timer) = timer {
            self.learn(timer.elapsed().as_secs_f64());
        }
        if self.on && core.wrote() {
            // A product that moves its knobs by itself would move them differently if it were not called
            self.stop(core);
            return;
        }
        if last && start == 0 && self.fade == 0 {
            // One cell was computed in one piece
            self.record(core, rest.each_ref().map(|x| &**x));
            return;
        }
        if self.now.whole {
            for (fresh, new) in self.fresh.0.iter_mut().zip(&rest).take(self.channels) {
                fresh[start..end].copy_from_slice(new);
            }
        }
        if self.fade > 0 {
            self.blend(rest, start);
        }
        if last {
            let fresh = self.fresh;
            self.record(core, fresh.whole());
        }
    }

    /// Whether what came in agrees with the remembered path
    fn follow(&mut self) -> bool {
        let Some(found) = self.found else { return false };
        self.spared += 1;
        self.pass(found);
        self.look(32);
        true
    }

    /// Remembers one computed cell. If it keeps matching what was remembered and that goes on for long, stops computing and moves to the remembered sound
    fn record(&mut self, core: &mut Core, sound: [&[f32]; MAX_CHANNELS]) {
        let m = self.now;
        if !self.on || !m.whole || m.grid == NOWHERE {
            self.last = None;
            self.agree = 0;
            return;
        }
        let s = match self.exact(&m) {
            (None, room) => {
                self.agree = 0;
                self.store(core, room, &m, self.here.after, sound)
            }
            (Some(s), _) if self.is_near(s, &m, sound, SAME) => {
                self.agree += 1;
                self.strange = (self.strange - 1).max(0);
                Some(s)
            }
            (Some(s), _) => {
                // Sound that the input and the settings alone do not decide (movement, random numbers)
                self.agree = 0;
                self.write(core, s, &m, sound);
                self.strange += 1;
                if self.strange > STRANGE {
                    self.stop(core);
                    return;
                }
                Some(s)
            }
        };
        let Some(s) = s else {
            self.last = None;
            return;
        };
        self.pass(s);
        if self.agree < PROOF {
            return;
        }
        self.look(32);
        if self.called || self.fade > 0 || (!self.endless && self.ahead < 2 * (self.work() + self.near) + PROOF) {
            return;
        }
        self.source = Source::Tape;
        self.park = self.here;
    }

    /// If the place where the product was paused lies between `from` and `end` of the present cell, the sound up to there
    #[inline(never)]
    fn parked_in(&self, core: &Core, from: usize, end: usize) -> Option<Slot> {
        let (park, mut m) = (&self.park, self.now);
        if self.chasing || park.before.is_empty() || park.to < from || park.to >= end || !m.whole || park.to <= m.from as usize || m.before != park.before {
            return None;
        }
        m.to = park.to as u8;
        m.past.print = self.print_of(core, &m);
        if m.past.print == park.print { self.exact(&m).0 } else { None }
    }

    /// For a jump from the end of a loop to its beginning. If the place it jumps to is remembered too, pauses the product here and moves to the remembered sound at once.
    /// If it comes here again and goes on without a jump, it computes on from where the product was paused
    fn leap(&mut self, from: usize) -> bool {
        if self.agree < PROOF || self.fade > 0 || !self.on || !self.now.whole {
            return false;
        }
        let Some(last) = self.last else { return false };
        let note = self.note(last);
        if self.now.grid == self.grid(last) + 1 && note.to as usize == GRID {
            return false;
        }
        let there = self.find(Trail { grid: self.now.grid, stamp: self.now.before, id: note.next_id });
        let Some(s) = there.filter(|&s| self.note(s).from as usize == from) else { return false };
        self.park = self.here;
        self.look_from(s);
        self.look(self.near + SPARE);
        if self.endless || self.ahead > self.near + SPARE / 2 {
            return true;
        }
        self.park = NO_PARK;
        false
    }

    /// Computes on from where the product was paused
    #[inline(never)]
    fn resume(&mut self) {
        self.source = Source::Core;
        self.park = NO_PARK;
        self.agree = 0;
    }

    fn play(&self, s: Option<Slot>, out: [&mut [f32]; MAX_CHANNELS], from: usize) {
        for (c, out) in out.into_iter().take(self.channels).enumerate() {
            match s {
                Some(s) => {
                    let n = out.len();
                    out.copy_from_slice(&self.cabinet.reel(s.seat).sound(c, s.at)[from..from + n]);
                }
                None => out.fill(0.0),
            }
        }
    }

    /// It has left the remembered path. Until it has caught up, the earlier sound goes on
    #[inline(never)]
    fn stray(&mut self, core: &mut Core) {
        self.source = Source::Old;
        self.played = false;
        self.old = self.slot;
        self.trail = self.old.or(self.last).map_or(LOST, |s| self.trail(s));
        if self.old.is_none() {
            self.follow_old();
        }
        self.last = None;
        if !self.chasing {
            self.start_chase(core);
        }
    }

    /// The sound for the meantime: the earlier path goes on. After a jump to another place in the song, another sound remembered there
    #[inline(never)]
    fn follow_old(&mut self) {
        let grid = self.now.grid;
        let mut s = self.find(self.trail);
        if s.is_none_or(|s| self.grid(s) != grid) {
            s = self.any(grid).or(s);
        }
        self.old = s;
        if let Some(s) = s {
            self.trail = self.trail(s);
            self.cabinet.touch(s.seat, self.n);
        }
    }

    /// Picks the nearer one: computing on from where the product was paused, or computing the sound just before again from the empty state
    #[inline(never)]
    fn start_chase(&mut self, core: &mut Core) {
        self.at = self.park.n + 1;
        if self.n - self.at < self.work() {
            // If it goes on, the sound is the same as if it had been computed all along
            self.right = self.at;
            self.rewind(core, self.at);
        } else {
            self.at = self.n - self.work() + 1;
            self.right = if self.thin { i64::MAX } else { self.at + self.work() - PROOF };
            core.reset();
            self.rewind(core, self.at);
            core.knobs.tell_all(true);
        }
        self.park = NO_PARK;
        self.chasing = true;
        (self.doubt, self.short) = (false, false);
    }

    #[inline(never)]
    fn chase(&mut self, core: &mut Core, now: bool) {
        if self.plan.pace > 0 {
            while self.at < self.n && (now || self.allow > 0) {
                self.again(core);
                self.allow -= 1;
            }
            return;
        }
        if self.at == self.n {
            return;
        }
        let (start, first) = (Instant::now(), self.at);
        while self.at < self.n {
            self.again(core);
            if !now && (self.at - first) % 4 == 0 && start.elapsed().as_secs_f64() >= self.budget {
                break;
            }
        }
        let spent = start.elapsed().as_secs_f64();
        self.budget -= spent;
        if self.at - first >= PROOF {
            self.learn(spent / (self.at - first) as f64);
        }
    }

    /// Computes one past cell again
    fn again(&mut self, core: &mut Core) {
        let n = self.at;
        self.at += 1;
        let m = self.moment(n);
        let history = self.history.as_ref().expect("it runs without its ring");
        core.knobs.advance(history.changes_of(m.past));
        core.place(&m.transport);
        core.count(m.count);
        core.control();
        let (from, to) = (m.from as usize, m.to as usize);
        let rows = history.rows(index_of(self.index, self.n, n, history.len()));
        compute(core, self.channels, rows, m.side_on, self.fresh.part(self.channels, from, to), from);
        self.measure(core);
        if n < self.right || !m.whole || self.short || m.grid == NOWHERE {
            return;
        }
        let fresh = self.fresh;
        match self.exact(&m) {
            (Some(s), _) => self.doubt |= !self.is_near(s, &m, fresh.whole(), CLOSE),
            (None, room) => {
                let next = self.moment(n + 1);
                if next.whole {
                    self.store(core, room, &m, next.before, fresh.whole());
                }
            }
        }
    }

    /// It has caught up to the end of the previous cell. From here on, the sound is computed
    #[inline(never)]
    fn arrive(&mut self, core: &mut Core, from: usize) {
        let m = self.now;
        core.knobs.advance(self.history().changes_of(m.past));
        core.place(&m.transport);
        core.count(m.count);
        core.control();
        let first = m.from as usize;
        if from > first {
            compute(core, self.channels, &self.rows.0, m.side_on, self.fresh.part(self.channels, first, from), first);
        }
        self.fade = if self.source == Source::Old && self.played { self.fade_len } else { 0 };
        if self.source == Source::Tape {
            self.agree = PROOF; // while catching up, it was checked that the computing agrees with the remembered sound
        } else {
            self.agree = 0;
            self.last = None;
        }
        self.source = Source::Core;
        self.chasing = false;
        self.told = true;
        self.measure(core);
        if self.doubt {
            self.misled = true;
            self.stop(core);
        } else if core.wrote() {
            self.stop(core);
        }
    }

    #[inline(never)]
    fn blend(&mut self, out: [&mut [f32]; MAX_CHANNELS], from: usize) {
        let step = 1.0 / self.fade_len as f32;
        let frames = out[0].len();
        for (c, out) in out.into_iter().take(self.channels).enumerate() {
            let old = self.old.map(|s| &self.cabinet.reel(s.seat).sound(c, s.at)[from..]);
            for (i, y) in out.iter_mut().take(self.fade).enumerate() {
                let before = old.map_or(0.0, |old| old[i]);
                *y += (before - *y) * (self.fade - i) as f32 * step;
            }
        }
        self.fade = self.fade.saturating_sub(frames);
        if self.fade == 0 {
            self.old = None;
        }
    }
}
