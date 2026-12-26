//! What is behind a pointer of the library: a part, and what a product would do around it

use crate::dsp::Part;
use crate::effect::{Context, GRID, MAX_CHANNELS, Setup, Transport};
use crate::foreign::{WiredSetup, WiredTransport};
use crate::math;
use crate::runtime::denormals::NoDenormals;
use std::ffi::c_void;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::ptr::null_mut;

/// A part with what surrounds it. `S` is what has to be told again at the start of every cell: the settings of the parts that move with the song
#[repr(C)] // the first is the same for every part, so the functions that take any part find it
pub struct Held<P, S: Copy = ()> {
    kind: &'static Kind,
    pub(super) part: P,
    set: S,
    song: Option<Song<P, S>>,
    pub(super) channels: usize,
    fresh: bool, // nothing has sounded since the start or since reset
}
/// For a part that moves with the song
struct Song<P, S> {
    tell: fn(&mut P, &Context, S),
    cx: Context,
    at: i64, // the number of the sample that comes next
    play: Transport,
    play_at: i64, // the number of the sample `play` is about
    jumped: bool,
    told: bool, // begin() has told the part what it needs for the cell that begins with the next sample
}

/// What can be done with any part
struct Kind {
    free: unsafe fn(*mut c_void),
    reset: unsafe fn(*mut c_void),
    at: unsafe fn(*mut c_void, i64),
    play: unsafe fn(*mut c_void, Transport),
    #[cfg(any(test, volund_parts))]
    begin: unsafe fn(*mut c_void, i64, Transport),
    ask: unsafe fn(*const c_void) -> Answer,
}
#[derive(Clone, Copy, Default)]
pub(super) struct Answer {
    pub latency: usize,
    pub tail: f64,
    pub memory: f64,
}

/// The sound of one stretch within a cell. One row for each channel, or for whatever else goes in and comes out
pub(super) type Rows<const N: usize> = [[f32; GRID]; N];

/// If something goes wrong inside, the program that uses the library must not go down with it
pub(super) fn guard<T>(otherwise: T, go: impl FnOnce() -> T) -> T {
    catch_unwind(AssertUnwindSafe(go)).unwrap_or(otherwise)
}

impl<P: Part, S: Copy> Held<P, S> {
    /// Each is only given a pointer that came from make() of this very type, because make() put this Kind into it
    const KIND: Kind = Kind {
        // SAFETY: made with Box::into_raw, and nobody uses it any more
        free: |it| drop(unsafe { Box::from_raw(it.cast::<Self>()) }),
        // SAFETY: a living Self that nobody else uses at the moment. So for the next two
        reset: |it| unsafe { &mut *it.cast::<Self>() }.renew(),
        // SAFETY: the same
        at: |it, sample| unsafe { &mut *it.cast::<Self>() }.go_to(sample),
        // SAFETY: the same
        play: |it, play| unsafe { &mut *it.cast::<Self>() }.follow(play),
        #[cfg(any(test, volund_parts))]
        // SAFETY: the same
        begin: |it, grid, play| unsafe { &mut *it.cast::<Self>() }.begin(grid, play),
        ask: |it| {
            // SAFETY: a living Self that nobody changes at the moment
            let part = &unsafe { &*it.cast::<Self>() }.part;
            Answer { latency: part.latency(), tail: part.tail(), memory: part.memory() }
        },
    };

    /// NULL if the conditions are not possible, or if there is not enough memory
    ///
    /// # Safety
    /// `setup` is NULL or points to a `volund_setup`
    pub(super) unsafe fn make(setup: *const WiredSetup, set: S, tell: Option<fn(&mut P, &Context, S)>, build: impl FnOnce(&Setup) -> P) -> *mut Self {
        // SAFETY: the promise of this function
        let Some(setup) = (unsafe { setup.as_ref() }) else { return null_mut() };
        let (rate, channels) = (setup.rate, setup.channels as usize);
        if !(1000.0..=10e6).contains(&rate) || !(1..=MAX_CHANNELS).contains(&channels) {
            return null_mut();
        }
        guard(null_mut(), || {
            math::choose();
            let part = build(&Setup { live: setup.live, ..Setup::new(rate, channels, setup.offline) }); // without enough memory it ends here, and guard() returns NULL
            let song = tell.map(|tell| {
                let mut cx = Context::new(0, 0, &[]);
                cx.rate = rate as f32;
                Song { tell, cx, at: 0, play: Transport::default(), play_at: 0, jumped: false, told: false }
            });
            let mut held = Held { kind: const { &Self::KIND }, part, set, song, channels, fresh: true };
            held.renew();
            Box::into_raw(Box::new(held))
        })
    }

    /// Forgets the sound, in the order in which a product does: first the settings, then the sound
    fn renew(&mut self) {
        let _fast = NoDenormals::new();
        self.tell();
        self.part.reset();
        self.fresh = true;
        self.song.iter_mut().for_each(|song| song.told = false);
    }
    /// Changes the settings. Before the first sound, nothing glides towards them
    pub(super) fn change(&mut self, how: impl FnOnce(&mut P)) {
        let _fast = NoDenormals::new();
        how(&mut self.part);
        if self.fresh {
            self.renew();
        }
    }
    /// Changes what is told at the start of the next cell
    pub(super) fn keep(&mut self, set: S) {
        self.set = set;
        self.song.iter_mut().for_each(|song| song.told = false);
        if self.fresh {
            self.renew(); // so that the latency and the tail can be asked at once
        }
    }
    fn tell(&mut self) {
        if let Some(song) = &mut self.song {
            let grid = song.at.div_euclid(GRID as i64);
            song.cx.grid = grid;
            song.cx.transport = song.play;
            if song.play.playing {
                let far = (grid * GRID as i64).wrapping_sub(song.play_at) as f64 / f64::from(song.cx.rate) * song.play.tempo / 60.0;
                song.cx.transport.beat += far;
            }
            (song.tell)(&mut self.part, &song.cx, self.set);
        }
    }
    fn go_to(&mut self, sample: i64) {
        if let Some(song) = &mut self.song {
            song.told &= song.at == sample;
            song.jumped |= song.at != sample;
            song.at = sample;
        }
    }
    fn follow(&mut self, play: Transport) {
        if let Some(song) = &mut self.song {
            (song.play, song.play_at) = (play, song.at);
        }
    }
    /// What control() of a product in Rust does with a part that moves with the song. The part knows about the new cell when this returns and not
    /// only when it runs, because VOLUND asks for its memory() in between
    #[cfg(any(test, volund_parts))]
    fn begin(&mut self, grid: i64, play: Transport) {
        let _fast = NoDenormals::new();
        self.go_to(grid.wrapping_mul(GRID as i64));
        self.follow(play);
        self.tell();
        self.song.iter_mut().for_each(|song| song.told = true);
    }

    /// # Safety
    /// Every pointer in `input` and `output` is NULL or has room for `frames` numbers
    unsafe fn cells<const IN: usize, const OUT: usize>(
        &mut self, input: [*const f32; IN], output: [*mut f32; OUT], frames: usize, go: impl Fn(&mut Self, &Rows<IN>, &mut Rows<OUT>, usize),
    ) {
        let _fast = NoDenormals::new();
        let (mut x, mut y) = ([[0.0; GRID]; IN], [[0.0; GRID]; OUT]);
        let mut done = 0;
        while done < frames {
            let mut count = GRID.min(frames - done);
            if let Some(song) = &mut self.song {
                let phase = song.at.rem_euclid(GRID as i64) as usize;
                let (starts, told) = (std::mem::take(&mut song.jumped) || self.fresh, std::mem::take(&mut song.told));
                count = count.min(GRID - phase);
                if (starts || phase == 0) && !told {
                    self.tell();
                }
                if starts && phase != 0 {
                    // It starts within a cell. Silence comes before it, so that the movement is where the song says
                    x = [[0.0; GRID]; IN];
                    go(self, &x, &mut y, phase);
                }
            }
            self.fresh = false;
            for (row, from) in x.iter_mut().zip(input) {
                for (i, to) in row[..count].iter_mut().enumerate() {
                    // SAFETY: the promise of this function, and done + i is less than frames
                    let v = if from.is_null() { 0.0 } else { unsafe { from.add(done + i).read() } };
                    *to = if v.is_finite() { v } else { 0.0 }; // as in a product: it would stay in the part for ever
                }
            }
            go(self, &x, &mut y, count);
            for (row, to) in y.iter().zip(output) {
                if !to.is_null() {
                    // SAFETY: the same, for writing. All the input of this stretch has been read, so it may be the same place
                    unsafe { to.add(done).copy_from(row.as_ptr(), count) };
                }
            }
            done += count;
            if let Some(song) = &mut self.song {
                song.at = song.at.wrapping_add(count as i64);
            }
        }
    }
}

// For all that follows, `it` is NULL, or comes from a function that ends in _new, has not been given to volund_free(),
// and is not used by anyone else at the same time. The header asks for it

/// # Safety
/// See above
pub(super) unsafe fn look<P, S: Copy, T>(it: *const Held<P, S>, otherwise: T, go: impl FnOnce(&P) -> T) -> T {
    // SAFETY: the promise of this function
    unsafe { it.as_ref() }.map_or(otherwise, |it| go(&it.part))
}
/// Something happens to the part (a key is pressed, a goal is set). It is not a setting
///
/// # Safety
/// See above
pub(super) unsafe fn tell<P, S: Copy>(it: *mut Held<P, S>, go: impl FnOnce(&mut P)) {
    // SAFETY: the promise of this function
    if let Some(it) = unsafe { it.as_mut() } {
        go(&mut it.part);
    }
}
/// A setting that takes effect at once
///
/// # Safety
/// See above
pub(super) unsafe fn set<P: Part, S: Copy>(it: *mut Held<P, S>, how: impl FnOnce(&mut P)) {
    // SAFETY: the promise of this function
    if let Some(it) = unsafe { it.as_mut() } {
        guard((), || it.change(how));
    }
}
/// A setting that takes effect at the start of the next cell
///
/// # Safety
/// See above
pub(super) unsafe fn keep<P: Part, S: Copy>(it: *mut Held<P, S>, set: S) {
    // SAFETY: the promise of this function
    if let Some(it) = unsafe { it.as_mut() } {
        guard((), || it.keep(set));
    }
}
/// # Safety
/// See above. Every pointer in `input` and `output` is NULL or has room for `frames` numbers
pub(super) unsafe fn run<P: Part, S: Copy, const IN: usize, const OUT: usize>(
    it: *mut Held<P, S>, input: [*const f32; IN], output: [*mut f32; OUT], frames: u32, go: impl Fn(&mut Held<P, S>, &Rows<IN>, &mut Rows<OUT>, usize),
) {
    // SAFETY: the promise of this function
    if let Some(it) = unsafe { it.as_mut() } {
        // SAFETY: the same
        guard((), || unsafe { it.cells(input, output, frames as usize, go) });
    }
}
/// The sound of each channel goes through on its own
///
/// # Safety
/// See above. `input` and `output` are NULL or point to as many pointers as there are channels, and those are NULL or have room for `frames` numbers
pub(super) unsafe fn each<P: Part, S: Copy>(it: *mut Held<P, S>, input: *const *const f32, output: *const *mut f32, frames: u32, next: impl Fn(&mut P, usize, f32) -> f32) {
    // SAFETY: the promise of this function
    unsafe {
        run(it, from(it, input), to(it, output), frames, |it, x: &Rows<MAX_CHANNELS>, y: &mut Rows<MAX_CHANNELS>, count| {
            for (c, (x, y)) in x.iter().zip(y).take(it.channels).enumerate() {
                for (x, y) in x.iter().zip(y).take(count) {
                    *y = next(&mut it.part, c, *x);
                }
            }
        });
    }
}
/// Left and right go through together. With one channel, both are the same sound
///
/// # Safety
/// The same as each()
pub(super) unsafe fn both<P: Part, S: Copy>(
    it: *mut Held<P, S>, input: *const *const f32, output: *const *mut f32, frames: u32, next: impl Fn(&mut P, [f32; MAX_CHANNELS]) -> [f32; MAX_CHANNELS],
) {
    // SAFETY: the promise of this function
    unsafe {
        run(it, from(it, input), to(it, output), frames, |it, x: &Rows<MAX_CHANNELS>, y: &mut Rows<MAX_CHANNELS>, count| {
            let right = it.channels - 1;
            for i in 0..count {
                [y[0][i], y[1][i]] = next(&mut it.part, [x[0][i], x[right][i]]);
            }
        });
    }
}
/// One number in, one number out: from a level to a gain
///
/// # Safety
/// See above. `input` and `output` are NULL or have room for `frames` numbers
pub(super) unsafe fn one<P: Part, S: Copy>(it: *mut Held<P, S>, input: *const f32, output: *mut f32, frames: u32, next: impl Fn(&mut P, f32) -> f32) {
    // SAFETY: the promise of this function
    unsafe {
        run(it, [input], [output], frames, |it, [x], [y], count| {
            for (x, y) in x.iter().zip(y).take(count) {
                *y = next(&mut it.part, *x);
            }
        });
    }
}
/// Nothing in, one channel each out
///
/// # Safety
/// See above. `output` is as in each()
pub(super) unsafe fn make_each<P: Part, S: Copy>(it: *mut Held<P, S>, output: *const *mut f32, frames: u32, next: impl Fn(&mut P, usize) -> f32) {
    // SAFETY: the promise of this function
    unsafe {
        run(it, [], to(it, output), frames, |it, [], y: &mut Rows<MAX_CHANNELS>, count| {
            for (c, y) in y.iter_mut().take(it.channels).enumerate() {
                y[..count].fill_with(|| next(&mut it.part, c));
            }
        });
    }
}

/// The channels behind a pointer to pointers. NULL for one that is not there
///
/// # Safety
/// `rows` is NULL or points to as many pointers as `it` has channels
pub(super) unsafe fn from<P, S: Copy>(it: *const Held<P, S>, rows: *const *const f32) -> [*const f32; MAX_CHANNELS] {
    // SAFETY: the promise of this function
    let channels = unsafe { it.as_ref() }.map_or(0, |it| it.channels);
    // SAFETY: the same
    std::array::from_fn(|c| if c < channels && !rows.is_null() { unsafe { rows.add(c).read() } } else { std::ptr::null() })
}
/// # Safety
/// The same
pub(super) unsafe fn to<P, S: Copy>(it: *const Held<P, S>, rows: *const *mut f32) -> [*mut f32; MAX_CHANNELS] {
    // SAFETY: the promise of this function
    unsafe { from(it, rows.cast()) }.map(<*const f32>::cast_mut)
}

// ---- For any part ----

/// # Safety
/// See above
unsafe fn kind<'a>(part: *const c_void) -> Option<&'a Kind> {
    // SAFETY: the Kind is the first in every Held
    unsafe { part.cast::<&'static Kind>().as_ref() }.copied()
}
/// # Safety
/// See above. Nobody uses it any more
pub(super) unsafe fn free(part: *mut c_void) {
    // SAFETY: the promise of this function
    if let Some(kind) = unsafe { kind(part) } {
        // SAFETY: the Kind of this part
        guard((), || unsafe { (kind.free)(part) });
    }
}
/// # Safety
/// See above
pub(super) unsafe fn reset(part: *mut c_void) {
    // SAFETY: the same
    if let Some(kind) = unsafe { kind(part) } {
        // SAFETY: the Kind of this part
        guard((), || unsafe { (kind.reset)(part) });
    }
}
/// # Safety
/// See above
pub(super) unsafe fn at(part: *mut c_void, sample: i64) {
    // SAFETY: the same
    if let Some(kind) = unsafe { kind(part) } {
        // SAFETY: the Kind of this part
        unsafe { (kind.at)(part, sample) };
    }
}
/// # Safety
/// See above. `song` is NULL or points to a `volund_transport`
pub(super) unsafe fn play(part: *mut c_void, song: *const WiredTransport) {
    // SAFETY: the same
    if let (Some(kind), Some(&WiredTransport { tempo, beat, bar, numerator, denominator, playing })) = unsafe { (kind(part), song.as_ref()) } {
        let sane = |x: f64| if x.is_finite() { x } else { 0.0 };
        let play = Transport { playing, tempo: sane(tempo), beat: sane(beat), bar: sane(bar), numerator, denominator };
        // SAFETY: the Kind of this part
        unsafe { (kind.play)(part, play) };
    }
}
/// # Safety
/// See above
#[cfg(any(test, volund_parts))]
pub(super) unsafe fn begin(part: *mut c_void, grid: i64, play: Transport) {
    // SAFETY: the same
    if let Some(kind) = unsafe { kind(part) } {
        // SAFETY: the same
        guard((), || unsafe { (kind.begin)(part, grid, play) });
    }
}
/// # Safety
/// See above
pub(super) unsafe fn ask(part: *const c_void) -> Answer {
    // SAFETY: the same
    unsafe { kind(part) }.map_or(Answer::default(), |kind| guard(Answer::default(), || unsafe { (kind.ask)(part) }))
}
