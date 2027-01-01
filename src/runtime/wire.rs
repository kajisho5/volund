//! Carries the sound that was played and the values the product showed from the audio thread to the window. The audio thread neither waits nor allocates memory.
//! While no window is watching, nothing is copied. Peaks and frequencies are all computed on the side of the window

use crate::effect::GRID;
use crate::glue::{OwnInfo, PluginInfo, Reading};
use crate::runtime::atom::{AtomicU32, AtomicU64, fence};
use crate::runtime::core::readings;
use crate::runtime::keys::Lit;
use std::sync::atomic::Ordering;
use std::sync::{Arc, OnceLock};

pub(crate) const SOUND: usize = 1 << 14; // 0.34 seconds at 48 kHz. The window reads 60 times a second, so normally only 1/20 of it is used
const QUIET: f32 = 0.1; // if nothing arrives for this many seconds, the host is taken to have stopped

/// A ring that one writes and one reads. If the reader falls behind, the oldest part goes first
pub(crate) struct Ring {
    begun: AtomicU64, // writing has begun up to here
    done: AtomicU64,  // writing is done up to here
    cells: Box<[AtomicU64]>,
}

impl Ring {
    pub(crate) fn new(size: usize) -> Self {
        // If it is made with 0, the OS gives no memory until it is touched. To keep the audio thread from being the first to touch it, it is filled with a number other than 0
        Ring { begun: AtomicU64::new(0), done: AtomicU64::new(0), cells: (0..size).map(|_| AtomicU64::new(1)).collect() }
    }
    /// In tests, tells the places of the reads and writes apart. In the order of the numbers in the steps (src/tests/order.rs)
    #[cfg(test)]
    pub(crate) fn spots(&self) -> Vec<usize> {
        vec![self.begun.place(), self.done.place(), self.cells[0].place()]
    }
    fn cell(&self, i: u64) -> &AtomicU64 {
        &self.cells[(i % self.cells.len() as u64) as usize]
    }

    /// Only the audio thread calls this
    pub(crate) fn write(&self, count: usize, of: impl Fn(usize) -> u64) {
        let from = self.done.load(Ordering::Relaxed);
        let to = from + count as u64;
        self.begun.store(to, Ordering::Relaxed);
        fence(Ordering::Release); // whoever sees the new contents also sees the notice above
        for i in 0..count {
            self.cell(from + i as u64).store(of(i), Ordering::Relaxed);
        }
        self.done.store(to, Ordering::Release);
    }

    /// What has not been read yet, from `from` on. `from` moves on to the end of what was read
    pub(crate) fn read(&self, from: &mut u64, to: &mut Vec<u64>) {
        self.read_to(self.done.load(Ordering::Acquire), from, to);
    }
    /// Reads two rings up to the same place. The same amount is written to the first and then to the second, so whatever is done in the second is also in the first
    pub(crate) fn read_pair([a, b]: [&Ring; 2], [m, n]: [&mut u64; 2], [x, y]: [&mut Vec<u64>; 2]) {
        let done = b.done.load(Ordering::Acquire);
        a.read_to(done, m, x);
        b.read_to(done, n, y);
        // For when the reading began at different places, and when it fell behind and more was lost from one of them. The ends are the same, so both follow the shorter one
        let kept = x.len().min(y.len());
        for to in [x, y] {
            to.drain(..to.len() - kept);
        }
    }
    fn read_to(&self, done: u64, from: &mut u64, to: &mut Vec<u64>) {
        let size = self.cells.len() as u64;
        let first = (*from).max(done.saturating_sub(size));
        to.clear();
        to.extend((first..done).map(|i| self.cell(i).load(Ordering::Relaxed)));
        fence(Ordering::Acquire);
        // what was overwritten while reading is mixed with new sound, so it is thrown away
        let kept = self.begun.load(Ordering::Relaxed).saturating_sub(size);
        to.drain(..(kept.saturating_sub(first) as usize).min(to.len()));
        *from = done;
    }
}

/// The wire of one plugin, from the sound to the window
pub(crate) struct Wire {
    readings: Vec<Reading>, // the values the product shows, in the order of slot
    lights: bool,           // whether the window shows the keys that are held
    lit: [AtomicU32; 4],    // those keys. Each number is right by itself, so they need not arrive together
    hears: [bool; 2],       // whether the sound coming in and the sound going out are used
    eyes: AtomicU32,        // the number of windows watching
    rate: AtomicU32,        // the bits of an f32
    late: AtomicU32,        // how many samples the sound going out is behind the sound coming in
    rings: OnceLock<[Ring; 3]>, // the sound coming in, the sound going out, the values. Made when the window is first opened
}

impl Wire {
    /// None if the window shows neither values nor anything that depends on the sample rate
    pub(crate) fn new(info: &PluginInfo) -> Option<Arc<Self>> {
        // slots are numbered in order from 0
        let of = |slot| readings(info).find(|r| r.slot() == Some(slot));
        let count = readings(info).count();
        let readings = (0..count).map_while(of).collect();
        let hears = [Reading::Input, Reading::Output].map(|sound| info.readouts.iter().any(|r| r.reading == sound || r.reading == Reading::Change));
        let lights = info.notes && info.ui.has(OwnInfo::plays);
        (count > 0 || lights || info.ui.has(OwnInfo::needs_rate)).then(|| {
            Arc::new(Wire { readings, hears, lights, lit: Default::default(), eyes: AtomicU32::new(0), rate: AtomicU32::new(48000.0_f32.to_bits()), late: AtomicU32::new(0), rings: OnceLock::new() })
        })
    }
    /// Before the audio thread starts
    pub(crate) fn prepare(&self, rate: f64, late: usize) {
        self.rate.store((rate as f32).to_bits(), Ordering::Relaxed);
        self.late.store(late as u32, Ordering::Relaxed);
    }

    // ---- the audio thread ----

    /// Whether a window is watching
    #[inline]
    pub(crate) fn is_watched(&self) -> bool {
        self.eyes.load(Ordering::Relaxed) > 0
    }
    #[cfg(test)]
    pub(crate) fn has_room(&self) -> bool {
        self.rings.get().is_some()
    }
    #[cfg(test)]
    pub(crate) fn reading(&self, slot: usize) -> Reading {
        self.readings[slot]
    }
    /// Whether the window shows the keys that are held
    #[inline]
    pub(crate) fn lights(&self) -> bool {
        self.lights
    }
    pub(crate) fn light(&self, keys: Lit) {
        self.lit.iter().zip(keys).for_each(|(to, now)| to.store(now, Ordering::Relaxed));
    }
    /// Carries sound. `which` is 0 for the sound coming in and 1 for the sound going out
    pub(crate) fn hear(&self, which: usize, left: &[f32], right: &[f32]) {
        if let Some(rings) = self.rings.get().filter(|_| self.hears[which]) {
            rings[which].write(left.len().min(right.len()), |i| u64::from(left[i].to_bits()) << 32 | u64::from(right[i].to_bits()));
        }
    }
    /// Carries the values of one cell. `of` gives None if there is no sound
    pub(crate) fn show(&self, of: impl Fn(usize) -> Option<f32>) {
        if let Some(rings) = self.rings.get().filter(|_| !self.readings.is_empty()) {
            rings[2].write(self.readings.len(), |i| {
                // When the level is not turned down, the gain reduction is 0. Other values stay as they were
                let rest = if matches!(self.readings[i], Reading::Drop { .. }) { 0.0 } else { f32::NAN };
                u64::from(of(i).unwrap_or(rest).to_bits())
            });
        }
    }
}

/// The side of the window. Only while this exists does the audio thread carry anything
pub(crate) struct Watch {
    wire: Arc<Wire>,
    from: [u64; 3],
    raw: Vec<u64>,
    more: Vec<u64>,
    news: News,
    idle: f32,
}

/// What has arrived since the last reading
#[derive(Default)]
pub(crate) struct News {
    pub rate: f32,
    /// How many samples the sound going out is behind the sound coming in
    pub late: usize,
    /// Left and right of the sound coming in and of the sound going out
    pub sound: [[Vec<f32>; 2]; 2],
    /// The values the product showed, for each slot, in the order of the cells. NaN means as before
    pub shown: Vec<Vec<f32>>,
    /// The keys that are held
    pub lit: Lit,
}

impl Watch {
    /// Main thread
    pub(crate) fn new(wire: &Arc<Wire>) -> Self {
        let count = wire.readings.len();
        let rings = wire.rings.get_or_init(|| {
            let of = |used: bool, size: usize| Ring::new(if used { size } else { 1 });
            [of(wire.hears[0], SOUND), of(wire.hears[1], SOUND), of(count > 0, SOUND / GRID * count)]
        });
        let from = rings.each_ref().map(|ring| ring.done.load(Ordering::Acquire));
        if !wire.is_watched() {
            wire.light(Lit::default()); // from an earlier window. What is held now comes with the next block
        }
        wire.eyes.fetch_add(1, Ordering::Release);
        let news = News { shown: vec![Vec::new(); count], ..News::default() };
        Watch { wire: Arc::clone(wire), from, raw: Vec::new(), more: Vec::new(), news, idle: 0.0 }
    }

    /// `seconds` is the time since the last call
    pub(crate) fn read(&mut self, seconds: f32) -> &News {
        let Watch { wire, from, raw, more, news, idle } = self;
        news.rate = f32::from_bits(wire.rate.load(Ordering::Relaxed));
        news.lit = wire.lit.each_ref().map(|keys| keys.load(Ordering::Relaxed));
        news.late = wire.late.load(Ordering::Relaxed) as usize;
        news.shown.iter_mut().chain(news.sound.iter_mut().flatten()).for_each(Vec::clear);
        let Some(rings) = wire.rings.get() else { return news };
        let before = *from;
        let [a, b, _] = &mut *from;
        let [input, output, shown] = rings;
        if wire.hears == [true; 2] {
            Ring::read_pair([input, output], [a, b], [raw, more]);
        } else {
            input.read(a, raw);
            output.read(b, more);
        }
        for ([left, right], raw) in news.sound.iter_mut().zip([&*raw, &*more]) {
            left.extend(raw.iter().map(|&x| f32::from_bits((x >> 32) as u32)));
            right.extend(raw.iter().map(|&x| f32::from_bits(x as u32)));
        }
        shown.read(&mut from[2], raw);
        // Even if a part on the way is lost, it is read in units of one cell
        let count = news.shown.len();
        if count > 0 {
            let whole = raw.len() - raw.len() % count;
            for one in raw[raw.len() - whole..].chunks_exact(count) {
                news.shown.iter_mut().zip(one).for_each(|(to, &x)| to.push(f32::from_bits(x as u32)));
            }
        }
        *idle = if *from == before { *idle + seconds } else { 0.0 };
        if *idle > QUIET {
            // The host has stopped the sound. So that the needles do not stop half way, lets them hear silence
            let frames = (seconds * news.rate) as usize;
            news.sound.iter_mut().flatten().for_each(|x| x.resize(frames, 0.0));
            for (to, reading) in news.shown.iter_mut().zip(&wire.readings) {
                if matches!(reading, Reading::Drop { .. }) {
                    to.resize(frames.div_ceil(GRID), 0.0);
                }
            }
        }
        news
    }
}

impl Drop for Watch {
    fn drop(&mut self) {
        self.wire.eyes.fetch_sub(1, Ordering::Release);
    }
}
