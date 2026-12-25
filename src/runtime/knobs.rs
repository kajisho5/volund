//! Knobs: the changes that come in take effect at the start of a cell and are joined smoothly (docs/spec.md 7.2)

use crate::effect::GRID;
use crate::glue::ParamInfo;
use crate::memory::Number;
use crate::runtime::board::Socket;

const TINY: f64 = 1e-6; // a difference in host values smaller than this is not treated as a sudden change
const SAME_SLOPE: f64 = 0.1; // slopes that differ by no more than this share are treated as one line

// ---- the changes that came in ------------------------------------------------

/// The change that reached one knob since the start of the previous cell
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Change {
    pub knob: u32,
    pub jump: bool,  // goes to the value at once, without joining
    pub goal: f64,   // the host value the knob points to
    pub moved: f64,  // of the movement the host sent as lines, how far the longest line moved
    pub length: f64, // its length (samples)
}
// SAFETY: if all bits are 0, it is the same value as default()
unsafe impl Number for Change {}

/// Collects the changes that come in until the start of the next cell
#[derive(Default)]
pub(crate) struct Inbox {
    seats: Vec<Wish>,
    changes: Vec<Change>, // at most one for each knob. All the room is taken at the beginning, so it does not grow later
}

struct Wish {
    info: &'static ParamInfo,
    wanted: f64,       // the last host value that was asked for
    at: Option<usize>, // which one in changes the change that came in is
    line: (f64, f64),  // how far the line that goes on now has moved, and its length
}

impl Inbox {
    pub(crate) fn add(&mut self, info: &'static ParamInfo) {
        self.seats.push(Wish { info, wanted: info.tidy_host(info.default_host()), at: None, line: (0.0, 0.0) });
        self.changes.reserve_exact(self.seats.len());
    }

    fn change(&mut self, i: usize) -> &mut Change {
        let seat = &mut self.seats[i];
        let at = *seat.at.get_or_insert_with(|| {
            seat.line = (0.0, 0.0);
            self.changes.push(Change { knob: i as u32, goal: seat.wanted, ..Change::default() });
            self.changes.len() - 1
        });
        &mut self.changes[at]
    }

    pub(crate) fn set(&mut self, i: usize, x: f64) {
        let seat = &mut self.seats[i];
        let x = seat.info.tidy_host(x);
        if x != seat.wanted {
            seat.wanted = x;
            self.change(i).goal = x;
        }
    }

    /// The part of the movement up to set() that the host sent as a line.
    /// While the slope stays the same it is treated as one line, and the longest line up to the start of the next cell is remembered
    pub(crate) fn along(&mut self, i: usize, moved: f64, samples: f64) {
        if moved == 0.0 {
            return;
        }
        self.change(i);
        let line = &mut self.seats[i].line;
        if (moved * line.1 - line.0 * samples).abs() <= SAME_SLOPE * (line.0 * samples).abs() {
            *line = (line.0 + moved, line.1 + samples);
        } else {
            *line = (moved, samples);
        }
        let line = *line;
        let c = self.change(i);
        if line.1 > c.length {
            (c.moved, c.length) = line;
        }
    }

    pub(crate) fn jump(&mut self, i: usize, x: f64) {
        let seat = &mut self.seats[i];
        let x = seat.info.tidy_host(x);
        seat.wanted = x;
        let c = self.change(i);
        c.goal = x;
        c.jump = true;
    }

    pub(crate) fn wanted(&self, i: usize) -> f64 {
        self.seats[i].wanted
    }

    #[inline]
    pub(crate) fn changes(&self) -> &[Change] {
        &self.changes
    }

    #[inline]
    pub(crate) fn clear(&mut self) {
        if !self.changes.is_empty() {
            self.forget();
        }
    }

    fn forget(&mut self) {
        for c in &self.changes {
            self.seats[c.knob as usize].at = None;
        }
        self.changes.clear();
    }
}

// ---- knobs ------------------------------------------------------------------

#[derive(Default)]
pub(crate) struct Knobs {
    slots: Vec<Slot>,
    moving: Vec<usize>, // all the room is taken at the beginning
    past: Vec<u32>,
    base: usize, // where in the cell the row of values begins
}

struct Slot {
    info: &'static ParamInfo,
    socket: Socket,
    width: f64,  // over how many cells a sudden change is joined (fractions count too). With 0 it moves at once
    span: usize, // the same, rounded up
    past: usize, // the targets of the past span cells while joining: where they begin in Knobs::past. 0 to 1 is stored as an integer
    sum: u64,    // of those, the sum of the newest window ones
    window: usize, // with 0, nothing is being joined
    at: usize,     // where to write next
    calm: usize,   // the number of cells since the last sudden change
    still: usize,  // the number of cells since the target last moved
    x: f64,        // the host value now (on its way while being joined smoothly)
    goal: f64,     // the host value the knob points to
    aim: f64,      // the same, turned into the unit people read
    shown: f64,    // the value the knob points to, as shown to the product
    last: f64,     // the target at the start of the previous cell
    end: f64,      // the value at the end of this cell
    gain_end: f64, // the gain at the end of this cell (for dB)
    moved: f64,    // what was in the Change of this cell
    length: f64,
    moving: bool,
    fresh: bool,
}

impl Knobs {
    /// # Safety
    /// The `Board` that `socket` came from is alive and not lent out while the methods of this `Knobs` are called
    pub(crate) unsafe fn add(&mut self, info: &'static ParamInfo, socket: Socket) {
        let mut s = Slot {
            info, socket, width: 0.0, span: 0, past: 0, sum: 0, window: 0, at: 0, calm: 0, still: 0,
            x: 0.0, goal: 0.0, aim: 0.0, shown: 0.0, last: 0.0, end: 0.0, gain_end: 1.0, moved: 0.0, length: 0.0,
            moving: false, fresh: true,
        };
        s.aim(info.tidy_host(info.default_host()));
        s.jump();
        self.slots.push(s);
        self.moving.reserve_exact(self.slots.len());
    }

    pub(crate) fn prepare(&mut self, rate: f64) {
        let mut all = 0;
        for s in &mut self.slots {
            s.width = if s.socket.is_range() { (rate * f64::from(s.info.smooth_ms) * 0.001 / GRID as f64).max(0.0) } else { 0.0 };
            s.span = s.width.ceil() as usize;
            s.past = all;
            all += s.span;
            (s.window, s.at, s.sum) = (0, 0, 0);
        }
        self.past.clear();
        self.past.resize(all, 0);
    }

    pub(crate) fn len(&self) -> usize {
        self.slots.len()
    }
    pub(crate) fn info(&self, i: usize) -> &'static ParamInfo {
        self.slots[i].info
    }
    pub(crate) fn goal(&self, i: usize) -> f64 {
        self.slots[i].goal
    }

    /// The value at the end of this cell
    #[cfg(test)]
    pub(crate) fn end(&self, i: usize) -> f64 {
        self.slots[i].end
    }

    /// How many cells back the oldest change is that still affects the values now
    pub(crate) fn reach(&self) -> usize {
        3 * self.slots.iter().map(|s| s.span).max().unwrap_or(0)
    }

    /// All have reached their target values, and nothing is being joined
    pub(crate) fn arrived(&self) -> bool {
        self.moving.iter().map(|&i| &self.slots[i]).all(|s| {
            // SAFETY: as promised in add(), the place of the values is not lent out
            !s.socket.is_range() || (s.window == 0 && s.end == s.aim && unsafe { s.socket.knob() }.flat)
        })
    }

    /// No change has come in, and nothing is on the move
    #[inline]
    pub(crate) fn is_calm(&self, inbox: &Inbox) -> bool {
        inbox.changes().is_empty() && self.moving.is_empty()
    }
    /// The start of a cell. True if any value differs from the previous cell or is still on the move
    #[inline(always)]
    pub(crate) fn advance(&mut self, changes: &[Change]) -> bool {
        if changes.is_empty() && self.moving.is_empty() {
            return false;
        }
        self.turn(changes);
        true
    }

    /// Takes the changes that came in and empties them
    #[inline(always)]
    pub(crate) fn take(&mut self, inbox: &mut Inbox) -> bool {
        let moved = self.advance(inbox.changes());
        inbox.clear();
        moved
    }

    fn turn(&mut self, changes: &[Change]) {
        self.base = 0;
        for c in changes {
            let i = c.knob as usize;
            let s = &mut self.slots[i];
            if c.goal != s.goal {
                s.aim(c.goal);
            }
            (s.moved, s.length) = (c.moved, c.length);
            if c.jump {
                s.jump();
            }
            self.touch(i);
        }
        let Knobs { slots, moving, past, .. } = self;
        moving.retain(|&i| {
            let s = &mut slots[i];
            s.moving = s.step(past);
            s.moving
        });
    }

    fn touch(&mut self, i: usize) {
        let s = &mut self.slots[i];
        if !s.moving {
            s.moving = true;
            self.moving.push(i);
        }
    }

    /// Sets them to these values right now. At the start of the next cell, reports all of them as "changed"
    pub(crate) fn settle(&mut self, host_value: impl Fn(usize) -> f64) {
        for (i, s) in self.slots.iter_mut().enumerate() {
            s.aim(host_value(i));
            s.jump();
        }
        self.tell_all(true);
    }

    /// Reports all of them as "changed", right now or at the start of the next cell
    pub(crate) fn tell_all(&mut self, at_next: bool) {
        for i in 0..self.slots.len() {
            let s = &mut self.slots[i];
            s.fresh = at_next;
            // SAFETY: as promised in add(), the place of the values is not lent out
            unsafe { s.socket.knob() }.changed = true;
            self.touch(i);
        }
    }

    /// Where in the cell the next part to compute begins. Lines up the start of the rows of moving values with it
    #[inline]
    pub(crate) fn offset(&mut self, from: usize) {
        if from != self.base {
            self.shift(from);
        }
    }

    fn shift(&mut self, from: usize) {
        if let Some(by) = from.checked_sub(self.base) {
            for &i in &self.moving {
                // SAFETY: as promised in add(), the place of the values is not lent out
                unsafe { self.slots[i].socket.shift(by) };
            }
        }
        self.base = from;
    }
}

impl Slot {
    fn aim(&mut self, host_value: f64) {
        self.goal = host_value;
        self.aim = self.info.to_plain(host_value);
    }

    /// Moves on by one. True if it has to be looked at in the next cell too
    fn step(&mut self, past: &mut [u32]) -> bool {
        // SAFETY: as promised in Knobs::add(), the place of the values is not lent out
        let knob = unsafe { self.socket.knob() };
        let mut changed = std::mem::take(&mut self.fresh);

        if !self.socket.is_range() {
            let index = self.goal as usize;
            changed |= index != knob.index;
            knob.index = index;
            knob.changed = changed;
            self.x = self.goal;
            return changed;
        }

        let mut from = self.end;
        if self.window > 0 || self.last != self.goal {
            self.x = self.approach(past);
        }
        self.length = 0.0;
        let to = if self.x == self.goal { self.aim } else { self.info.to_plain(self.x) };
        if self.span == 0 {
            from = to;
        }
        changed |= from as f32 != knob.now || self.aim != self.shown;
        self.shown = self.aim;
        self.end = to;
        knob.target = self.aim as f32;
        knob.changed = changed;
        // SAFETY: the same as above. knob is not used any more
        unsafe { self.socket.fill(from, to) };
        if self.socket.is_level() {
            let gain = if from == to && !changed { self.gain_end } else { self.info.plain_to_gain(to) };
            // SAFETY: the same as above
            unsafe { self.socket.fill_gains(if self.span == 0 { gain } else { self.gain_end }, gain) };
            self.gain_end = gain;
        }
        changed || self.window > 0 || from != to
    }

    /// Goes to the target value without joining
    fn jump(&mut self) {
        (self.x, self.last) = (self.goal, self.goal);
        (self.shown, self.end) = (self.aim, self.aim);
        self.length = 0.0;
        (self.window, self.sum) = (0, 0);
        self.fresh = true;
        // SAFETY: as promised in Knobs::add(), the place of the values is not lent out
        unsafe {
            let knob = self.socket.knob();
            knob.target = self.aim as f32;
            knob.index = self.goal as usize;
            self.socket.fill(self.aim, self.aim);
            if self.socket.is_level() {
                self.gain_end = self.info.plain_to_gain(self.aim);
                self.socket.fill_gains(self.gain_end, self.gain_end);
            }
        }
    }

    /// Moves one cell toward the target, and returns the value at the end of the cell.
    /// Movement sent as a line is followed as it is (one cell late). A sudden change is joined with an average
    fn approach(&mut self, past: &mut [u32]) -> f64 {
        let goal = self.goal;
        let step = goal - self.last;
        // The part that came as a line. A line faster than crossing the full range in width cells is treated as a sudden change
        let steady = if self.length > (GRID / 2) as f64 && self.moved * step > 0.0 {
            (self.moved.abs() / self.length * GRID as f64).min(1.0 / self.width)
        } else {
            0.0
        };
        let sudden = step.abs() > steady + TINY;
        let x = if self.span > 1 && (sudden || self.window > 0) { self.average(past, sudden) } else { goal };
        self.last = goal;
        x
    }

    /// After a sudden change, the value is the average of the targets over the past width cells. A single change becomes a straight line that arrives in width cells.
    /// If no sudden change comes for span cells, the average is made shorter one cell at a time, until it is following lines again.
    /// Integers are added and subtracted, so nothing from before 3 * span cells is left in the value now (the replay memory relies on this)
    fn average(&mut self, past: &mut [u32], sudden: bool) -> f64 {
        const ONE: f64 = 4_294_967_295.0;
        let whole = |x: f64| (x * ONE + 0.5) as u32;
        let (goal, span) = (self.goal, self.span);
        let past = &mut past[self.past..self.past + span];
        let back = |at: usize, n: usize| if at >= n { at - n } else { at + span - n }; // n cells ago
        if sudden {
            let before = whole(self.x); // the cells before those in the average are taken to have had the present value all along
            while self.window < span {
                self.window += 1;
                past[back(self.at, self.window)] = before;
                self.sum += u64::from(before);
            }
            self.calm = 0;
        }
        let now = whole(goal);
        self.sum += u64::from(now);
        self.sum -= u64::from(past[back(self.at, self.window)]);
        past[self.at] = now;
        self.at = if self.at + 1 < span { self.at + 1 } else { 0 };
        if !sudden {
            self.calm += 1;
            if self.calm >= span {
                self.sum -= u64::from(past[back(self.at, self.window)]);
                self.window -= 1;
            }
        }
        self.still = if goal == self.last { self.still + 1 } else { 0 };
        if self.still + 1 < self.window {
            let sum = self.sum as f64;
            if self.window < span {
                return sum / (ONE * self.window as f64);
            }
            // Only the fraction of the oldest cell is counted
            return (sum - (span as f64 - self.width) * f64::from(past[back(self.at, span)])) / (ONE * self.width);
        }
        (self.window, self.sum) = (0, 0); // everything in the average has become the present target
        goal
    }
}
