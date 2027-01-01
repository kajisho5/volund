//! The common frame (docs/spec.md, chapter 8): the processing of the product → Auto gain → Mix → Output → Delta → Bypass

use crate::effect::{GRID, MAX_CHANNELS};
use crate::glue::ParamInfo;
use crate::params::{Choice, Level, Range, Steps};
use crate::runtime::board::{Board, Socket};
use crate::runtime::knobs::{Inbox, Knobs};
use std::f64::consts::PI;

const AUTO_LIMIT_DB: f64 = 18.0;
const AUTO_SECONDS: f64 = 2.0;
const AUTO_GATE_LUFS: f64 = -60.0;
const BLOCK_SECONDS: f64 = 0.1;
const BYPASS_SECONDS: f64 = 0.01;

/// Some means hold dry for this cell and visit the next one, even for Some(0).
/// The number counts the cells still to fill after this one.
pub(crate) const fn fill_after_bypass(bypass: bool, left: usize) -> Option<usize> {
    match (bypass, left) {
        (false, 1..) => Some(left - 1),
        (false, 0) | (true, 0..) => None,
    }
}

/// Moves between 0 and 1 in a straight line over a fixed time. The value is decided at the start of a cell
#[derive(Default)]
struct Fade {
    speed: f64,
    start: f32,
    end: f32,
    step: f32,
}

impl Fade {
    fn new(rate: f64, seconds: f64) -> Self {
        Fade { speed: GRID as f64 / (rate * seconds), ..Fade::default() }
    }
    fn hold(&mut self, value: f32) {
        (self.start, self.end, self.step) = (value, value, 0.0);
    }
    fn jump(&mut self, on: bool) {
        self.hold(if on { 1.0 } else { 0.0 });
    }
    fn grid(&mut self, on: bool) {
        self.start = self.end;
        let start = f64::from(self.start);
        self.end = if on { (start + self.speed).min(1.0) } else { (start - self.speed).max(0.0) } as f32;
        self.step = (self.end - self.start) / GRID as f32;
    }
    fn at(&self, k: usize) -> f32 {
        self.start + self.step * k as f32
    }
    /// How long it takes
    fn cells(&self) -> usize {
        (1.0 / self.speed).ceil() as usize + 1 // the sum of the steps can end just short of it
    }
    fn is(&self, value: f32) -> bool {
        self.start == value && self.step == 0.0
    }
    fn is_still(&self) -> bool {
        self.step == 0.0
    }
}

// ---- loudness ---------------------------------------------------------------

const BLOCKS: usize = 30;

#[derive(Default)]
struct Biquad {
    b: [f64; 3],
    a: [f64; 2],
}

/// Loudness (the weighting of ITU-R BS.1770, the last 3 seconds)
#[derive(Default)]
pub(crate) struct Loudness {
    shelf: Biquad,
    highpass: Biquad,
    z: [[f64; 4]; MAX_CHANNELS],
    sums: [f64; MAX_CHANNELS], // added one sample at a time, by channel. Adding them in one go would make the rounding depend on the block length
    count: usize,
    blocks: [f64; BLOCKS],
    at: usize,
    filled: usize,
}

impl Loudness {
    pub(crate) fn new(rate: f64) -> Self {
        // The effect of the shape of the head (raises high sounds)
        let shelf = {
            let (k, q) = ((PI * (1_681.974_450_955_533 / rate).min(0.45)).tan(), 0.707_175_236_955_419_6);
            let vh = 10_f64.powf(3.999_843_853_973_347 / 20.0);
            let vb = vh.powf(0.499_666_774_154_541_6);
            let a0 = 1.0 + k / q + k * k;
            Biquad {
                b: [(vh + vb * k / q + k * k) / a0, 2.0 * (k * k - vh) / a0, (vh - vb * k / q + k * k) / a0],
                a: [2.0 * (k * k - 1.0) / a0, (1.0 - k / q + k * k) / a0],
            }
        };
        // Cuts low sounds
        let highpass = {
            let (k, q) = ((PI * 38.135_470_876_024_44 / rate).tan(), 0.500_327_037_323_877_3);
            let a0 = 1.0 + k / q + k * k;
            Biquad { b: [1.0, -2.0, 1.0], a: [2.0 * (k * k - 1.0) / a0, (1.0 - k / q + k * k) / a0] }
        };
        Loudness { shelf, highpass, ..Loudness::default() }
    }

    pub(crate) fn reset(&mut self) {
        self.z = Default::default();
        self.blocks = [0.0; BLOCKS];
        (self.sums, self.count, self.at, self.filled) = ([0.0; MAX_CHANNELS], 0, 0, 0);
    }

    pub(crate) fn add(&mut self, x: &[&[f32]]) {
        let (s, h) = (&self.shelf, &self.highpass);
        for ((x, z), sum) in x.iter().zip(&mut self.z).zip(&mut self.sums) {
            for &v in *x {
                let v = f64::from(v);
                let a = s.b[0] * v + z[0];
                z[0] = s.b[1] * v - s.a[0] * a + z[1];
                z[1] = s.b[2] * v - s.a[1] * a;
                let b = h.b[0] * a + z[2];
                z[2] = h.b[1] * a - h.a[0] * b + z[3];
                z[3] = h.b[2] * a - h.a[1] * b;
                *sum += b * b;
            }
        }
        self.count += x[0].len();
    }

    /// It was silent
    fn skip(&mut self, frames: usize) {
        self.count += frames;
    }

    /// Every 100 ms
    pub(crate) fn close_block(&mut self) {
        self.blocks[self.at] = if self.count > 0 { self.sums.iter().sum::<f64>() / self.count as f64 } else { 0.0 };
        self.at = (self.at + 1) % BLOCKS;
        self.filled = (self.filled + 1).min(BLOCKS);
        (self.sums, self.count) = ([0.0; MAX_CHANNELS], 0);
    }

    /// The last 3 seconds. -200 if there is no sound
    pub(crate) fn lufs(&self) -> f64 {
        let mean = self.blocks[..self.filled].iter().sum::<f64>() / self.filled.max(1) as f64;
        if mean > 1e-20 { -0.691 + 10.0 * mean.log10() } else { -200.0 }
    }
}

// ---- the frame --------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Switch {
    Off,
    On,
}

impl Steps for Switch {
    fn from_index(index: usize) -> Self {
        if index == 0 { Switch::Off } else { Switch::On }
    }
    fn index(self) -> usize {
        self as usize
    }
}

pub(crate) struct FrameParams {
    bypass: Choice<Switch>,
    mix: Range,
    output: Level,
    autogain: Choice<Switch>,
    delta: Choice<Switch>,
}

/// The ids of the knobs of the frame. In the same order as FrameParams
const IDS: [&str; 5] = ["volund.bypass", "volund.mix", "volund.output", "volund.autogain", "volund.delta"];

pub(crate) struct Frame {
    pub inbox: Inbox,
    pub knobs: Knobs,
    board: Board<FrameParams>,
    sockets: Vec<Socket>,
    has: [bool; 5], // the knobs of the frame that the product has

    resting: bool,
    plain: bool,
    busy: bool,
    latency: usize,
    warm: usize, // how many cells it takes, after Bypass goes off, until the inside of a product with latency is filled
    ring: [Vec<f32>; MAX_CHANNELS],
    ring_at: usize,
    delayed: [[f32; GRID]; MAX_CHANNELS],
    bypass_fade: Fade,
    delta_fade: Fade,

    dry_loud: Loudness,
    wet_loud: Loudness,
    block_grids: usize,
    grids_left: usize,
    auto_db: f64,
    auto: [f32; 2], // the gains at the start and the end of this cell
    auto_step: f32,
}

impl Frame {
    pub(crate) fn new() -> Self {
        let params = FrameParams { bypass: Choice::new(0), mix: Range::new(1), output: Level::new(2), autogain: Choice::new(3), delta: Choice::new(4) };
        let (board, sockets) = Board::new(params, |p, visit| {
            visit(p.bypass.seat());
            visit(p.mix.seat());
            visit(p.output.seat());
            visit(p.autogain.seat());
            visit(p.delta.seat());
        });
        Frame {
            inbox: Inbox::default(), knobs: Knobs::default(), board, sockets, has: [false; 5],
            resting: false, plain: true, busy: true, latency: 0, warm: 0, ring: Default::default(), ring_at: 0, delayed: [[0.0; GRID]; MAX_CHANNELS],
            bypass_fade: Fade::default(), delta_fade: Fade::default(),
            dry_loud: Loudness::default(), wet_loud: Loudness::default(), block_grids: 150, grids_left: 150, auto_db: 0.0, auto: [1.0; 2], auto_step: 0.0,
        }
    }

    /// Adds a knob of the frame. Returns which one it became
    pub(crate) fn add(&mut self, info: &'static ParamInfo) -> usize {
        let i = IDS.iter().position(|id| *id == info.id).unwrap_or_else(|| panic!("not a knob of the common frame: {}", info.id));
        self.has[i] = true;
        self.inbox.add(info);
        // SAFETY: self holds board, and no method moves knobs while holding a reference from board.get()
        unsafe { self.knobs.add(info, self.sockets[i]) };
        self.knobs.len() - 1
    }

    fn has_auto(&self) -> bool {
        self.has[3]
    }
    fn auto_on(&self) -> bool {
        self.has_auto() && self.board.get().autogain == Switch::On
    }
    fn delta_on(&self) -> bool {
        self.has[4] && self.board.get().delta == Switch::On
    }
    pub(crate) fn bypassed(&self) -> bool {
        self.board.get().bypass == Switch::On
    }

    pub(crate) fn prepare(&mut self, rate: f64, channels: usize, latency: usize) {
        self.latency = latency;
        for (c, ring) in self.ring.iter_mut().enumerate() {
            *ring = vec![0.0; if c < channels { latency } else { 0 }];
        }
        self.bypass_fade = Fade::new(rate, BYPASS_SECONDS);
        self.delta_fade = Fade::new(rate, BYPASS_SECONDS);
        self.block_grids = ((rate * BLOCK_SECONDS / GRID as f64).round() as usize).max(1);
        self.dry_loud = Loudness::new(rate);
        self.wet_loud = Loudness::new(rate);
        self.reset();
    }

    pub(crate) fn reset(&mut self) {
        for ring in &mut self.ring {
            ring.fill(0.0);
        }
        self.ring_at = 0;
        self.settle();
        self.dry_loud.reset();
        self.wet_loud.reset();
        self.grids_left = self.block_grids;
        (self.auto_db, self.auto, self.auto_step) = (0.0, [1.0; 2], 0.0);
    }

    /// If a switch is under way, finishes it at once
    fn settle(&mut self) {
        let (bypass, delta) = (self.bypassed(), self.delta_on());
        self.warm = 0;
        self.busy = true;
        self.bypass_fade.jump(bypass);
        self.delta_fade.jump(delta);
        self.resting = bypass;
    }

    /// grid() is needed at the start of the next cell even if no knob moves
    #[inline]
    pub(crate) fn is_busy(&self) -> bool {
        self.busy
    }
    /// apply() would change nothing
    #[inline]
    pub(crate) fn is_idle(&self) -> bool {
        self.plain && !self.has_auto()
    }
    /// The knobs stand still and the frame does nothing. There is no latency either
    #[inline]
    pub(crate) fn is_calm(&self) -> bool {
        self.is_idle() && !self.busy && !self.resting && self.latency == 0 && self.knobs.is_calm(&self.inbox)
    }
    /// A complete pass through. The processing of the product may rest
    #[inline]
    pub(crate) fn is_resting(&self) -> bool {
        self.resting
    }
    /// Bypass went off
    pub(crate) fn woke(&mut self) {
        self.sleep(); // the sound from before that no longer matters
        self.warm = self.latency.div_ceil(GRID);
        self.busy = true;
    }
    /// Starts to rest. Empties the filters that measure the loudness too.
    /// If they stopped half way, the measured loudness would depend on how the blocks are divided where the sound comes back
    pub(crate) fn sleep(&mut self) {
        self.dry_loud.z = Default::default();
        self.wet_loud.z = Default::default();
    }
    /// Rested and put out silence
    #[inline]
    pub(crate) fn rest(&mut self, frames: usize) {
        if self.has_auto() && !self.resting {
            // During Bypass nothing is measured, resting or not. If only the rest were counted, it would depend on how the blocks are divided where the sound comes back
            self.dry_loud.skip(frames);
            self.wet_loud.skip(frames);
        }
    }
    /// How many seconds back a sound still affects the sound now
    pub(crate) fn memory(&self) -> f64 {
        if self.auto_on() { 3.2 } else { 0.0 }
    }
    /// How many samples back a sound or, with `moving`, a knob can still change the sound now by even one bit. None if the loudness is measured: that follows what was heard so far
    pub(crate) fn history(&self, moving: bool) -> Option<usize> {
        match moving {
            false => (!self.auto_on()).then_some(self.latency),
            // after Bypass the sound comes back once the delay is full
            true => (!self.has_auto()).then(|| self.latency + (self.knobs.reach().max(self.bypass_fade.cells()) + 2) * GRID),
        }
    }

    /// The start of a cell. Call it after the knobs have moved on
    pub(crate) fn grid(&mut self) {
        let bypass = self.bypassed();
        let fill = fill_after_bypass(bypass, self.warm);
        if let Some(left) = fill {
            self.warm = left;
            self.bypass_fade.hold(1.0);
        } else {
            self.bypass_fade.grid(bypass);
        }
        self.resting = bypass && self.bypass_fade.is(1.0);

        if self.has_auto() {
            self.grids_left -= 1;
            if self.grids_left == 0 {
                self.grids_left = self.block_grids;
                self.update_auto_gain();
            }
            let goal = if self.auto_on() { 10_f64.powf(self.auto_db / 20.0) as f32 } else { 1.0 };
            let [_, now] = self.auto;
            let next = now + (goal - now) * 0.05;
            let next = if (goal - next).abs() < 1e-6 { goal } else { next };
            self.auto = [now, next];
            self.auto_step = (next - now) / GRID as f32;
        }
        if self.has[4] {
            self.delta_fade.grid(self.delta_on());
        }

        let p = self.board.get();
        let [_, has_mix, has_output, has_auto, has_delta] = self.has;
        self.plain = self.bypass_fade.is(0.0)
            && (!has_auto || (self.auto[0] == 1.0 && self.auto_step == 0.0))
            && (!has_delta || self.delta_fade.is(0.0))
            && (!has_mix || (p.mix.flat() && p.mix.now() == 100.0))
            && (!has_output || (p.output.flat() && p.output.now() == 0.0));
        self.busy = has_auto || fill.is_some() || !self.bypass_fade.is_still() || (has_delta && !self.delta_fade.is_still());
    }

    fn update_auto_gain(&mut self) {
        self.dry_loud.close_block();
        self.wet_loud.close_block();
        let (dry, wet) = (self.dry_loud.lufs(), self.wet_loud.lufs());
        if dry <= AUTO_GATE_LUFS || wet <= -199.0 {
            return;
        }
        let goal = (dry - wet).clamp(-AUTO_LIMIT_DB, AUTO_LIMIT_DB);
        self.auto_db += (goal - self.auto_db) * (1.0 - (-BLOCK_SECONDS / AUTO_SECONDS).exp());
    }

    /// The product has latency, so the dry sound is delayed too
    #[inline]
    pub(crate) fn is_late(&self) -> bool {
        self.latency > 0
    }
    /// The sound delayed with delay()
    #[inline]
    pub(crate) fn delayed(&self, channel: usize, frames: usize) -> &[f32] {
        &self.delayed[channel][..frames]
    }

    /// Delays the dry sound by the latency of the product
    pub(crate) fn delay(&mut self, input: &[&[f32]]) {
        let mut end = self.ring_at;
        for ((x, ring), out) in input.iter().zip(&mut self.ring).zip(&mut self.delayed) {
            let mut at = self.ring_at;
            for (x, out) in x.iter().zip(out) {
                *out = std::mem::replace(&mut ring[at], *x);
                at = if at + 1 == ring.len() { 0 } else { at + 1 };
            }
            end = at;
        }
        self.ring_at = end;
    }

    /// Applies the frame to `wet`, the sound of the product. `dry` is the dry sound, or `None` for the one delayed with delay(). `k` is where in the cell it begins
    pub(crate) fn apply(&mut self, wet: &mut [&mut [f32]], dry: Option<&[&[f32]]>, k: usize) {
        let frames = wet[0].len();
        self.knobs.offset(k);
        let Frame { board, delayed, dry_loud, wet_loud, bypass_fade, delta_fade, auto, auto_step, .. } = self;
        let mut late: [&[f32]; MAX_CHANNELS] = [&[]; MAX_CHANNELS];
        let dry = dry.unwrap_or_else(|| {
            for (late, x) in late.iter_mut().zip(&*delayed) {
                *late = &x[..frames];
            }
            &late[..wet.len()]
        });
        let [_, has_mix, has_output, has_auto, has_delta] = self.has;
        if has_auto {
            dry_loud.add(dry);
            let now: [&[f32]; MAX_CHANNELS] = std::array::from_fn(|c| wet.get(c).map_or(&[][..], |x| &**x));
            wet_loud.add(&now[..wet.len()]);
        }
        if self.plain {
            return;
        }

        let p = board.get();
        let mut keep = [1.0_f32; GRID];
        let mut level = [1.0_f32; GRID];
        let mut delta = [0.0_f32; GRID];
        let mut fade = [0.0_f32; GRID];
        for i in 0..frames.min(GRID) {
            if has_output {
                level[i] = p.output.gain(i);
            }
            if has_mix {
                keep[i] = p.mix.at(i) * 0.01;
            }
            if has_delta {
                delta[i] = delta_fade.at(k + i);
            }
            fade[i] = bypass_fade.at(k + i);
        }
        for (w, d) in wet.iter_mut().zip(dry) {
            let n = frames.min(GRID);
            let (w, d) = (&mut w[..n], &d[..n]);
            for i in 0..n {
                let automatic = auto[0] + *auto_step * (k + i) as f32;
                let full = w[i] * automatic;
                let mixed = if keep[i] >= 1.0 { full } else { d[i] + keep[i] * (full - d[i]) };
                let y = mixed * level[i] - delta[i] * d[i]; // Delta is "only what has changed"
                w[i] = if fade[i] <= 0.0 { y } else if fade[i] >= 1.0 { d[i] } else { y + fade[i] * (d[i] - y) };
            }
        }
    }
}
