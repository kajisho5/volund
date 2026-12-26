//! Filters

use super::held::{Held, each, from, keep, look, run, set, to};
use super::{shown, volund_setup};
use crate::dsp::{Dc, Filter, Ladder, Part, Pole, Quadrature, Shift, Slope, Split};
use crate::effect::{MAX_CHANNELS, Setup};
use std::ptr::null_mut;

/// The number of bands is chosen when it is made
#[expect(clippy::large_enum_variant, reason = "there is only ever one, inside the memory that was asked for")]
pub enum Bands {
    Two(Split<2>),
    Three(Split<3>),
    Four(Split<4>),
    Five(Split<5>),
    Six(Split<6>),
}
macro_rules! bands {
    ($it:expr, $split:ident => $do:expr) => {
        match $it {
            Bands::Two($split) => $do,
            Bands::Three($split) => $do,
            Bands::Four($split) => $do,
            Bands::Five($split) => $do,
            Bands::Six($split) => $do,
        }
    };
}
impl Bands {
    fn new(s: &Setup, bands: u32) -> Self {
        let mut it = match bands {
            0..=2 => Bands::Two(Split::default()),
            3 => Bands::Three(Split::default()),
            4 => Bands::Four(Split::default()),
            5 => Bands::Five(Split::default()),
            _ => Bands::Six(Split::default()),
        };
        bands!(&mut it, split => split.prepare(s));
        it
    }
    fn count(&self) -> usize {
        bands!(self, split => count(split))
    }
}
fn count<const N: usize>(_: &Split<N>) -> usize {
    N
}
impl Part for Bands {
    fn reset(&mut self) {
        bands!(self, split => split.reset());
    }
    fn tail(&self) -> f64 {
        bands!(self, split => split.tail())
    }
    fn memory(&self) -> f64 {
        bands!(self, split => split.memory())
    }
}
const MOST: usize = 6 * MAX_CHANNELS;

fn ready<P: Default>(s: &Setup, prepare: fn(&mut P, &Setup)) -> P {
    let mut part = P::default();
    prepare(&mut part, s);
    part
}

shown! {
    #![doc = " Filters"]

    parts {
        /// A filter whose shape you choose with one of its functions. Until you do, it lets everything through
        type volund_filter = Held<Filter>;
        /// A filter that cuts gently, by 6 dB per octave
        type volund_pole = Held<Pole>;
        /// Takes away a constant offset (DC)
        type volund_dc = Held<Dc>;
        /// A filter that cuts steeply
        type volund_slope = Held<Slope>;
        /// Splits sound into 2 to 6 bands. Added together, every frequency is back at its original level
        type volund_split = Held<Bands>;
        /// A low-pass with a resonance that can sing
        type volund_ladder = Held<Ladder>;
        /// Makes two copies of the sound, a quarter turn apart at every frequency
        type volund_quadrature = Held<Quadrature>;
        /// Moves every frequency by the same number of Hz. It moves with the song
        type volund_shift = Held<Shift, f32>;
    }

    fn volund_filter_new(setup: *const volund_setup) -> *mut volund_filter {
        Held::make(setup, (), None, |s| ready(s, Filter::prepare))
    }
    /// The shapes. q is how narrow or how sharp it is (0.707 is flat), db is how much it lifts or lowers
    fn volund_filter_low_pass(it: *mut volund_filter, hz: f32, q: f32) {
        set(it, |p| p.low_pass(hz, q))
    }
    fn volund_filter_high_pass(it: *mut volund_filter, hz: f32, q: f32) {
        set(it, |p| p.high_pass(hz, q))
    }
    fn volund_filter_band_pass(it: *mut volund_filter, hz: f32, q: f32) {
        set(it, |p| p.band_pass(hz, q))
    }
    fn volund_filter_notch(it: *mut volund_filter, hz: f32, q: f32) {
        set(it, |p| p.notch(hz, q))
    }
    fn volund_filter_all_pass(it: *mut volund_filter, hz: f32, q: f32) {
        set(it, |p| p.all_pass(hz, q))
    }
    fn volund_filter_bell(it: *mut volund_filter, hz: f32, q: f32, db: f32) {
        set(it, |p| p.bell(hz, q, db))
    }
    fn volund_filter_low_shelf(it: *mut volund_filter, hz: f32, q: f32, db: f32) {
        set(it, |p| p.low_shelf(hz, q, db))
    }
    fn volund_filter_high_shelf(it: *mut volund_filter, hz: f32, q: f32, db: f32) {
        set(it, |p| p.high_shelf(hz, q, db))
    }
    /// Lifts the high side by db and lowers the low side by as much
    fn volund_filter_tilt(it: *mut volund_filter, hz: f32, db: f32) {
        set(it, |p| p.tilt(hz, db))
    }
    /// How many times louder it makes this frequency. For drawing the curve
    fn volund_filter_response(it: *const volund_filter, hz: f32) -> f32 {
        look(it, 1.0, |p| p.response(hz))
    }
    fn volund_filter_run(it: *mut volund_filter, in_: *const *const f32, out: *const *mut f32, frames: u32) {
        each(it, in_, out, frames, |p, c, x| p.next(c, x))
    }

    fn volund_pole_new(setup: *const volund_setup) -> *mut volund_pole {
        Held::make(setup, (), None, |s| ready(s, Pole::prepare))
    }
    fn volund_pole_low_pass(it: *mut volund_pole, hz: f32) {
        set(it, |p| p.low_pass(hz))
    }
    fn volund_pole_high_pass(it: *mut volund_pole, hz: f32) {
        set(it, |p| p.high_pass(hz))
    }
    fn volund_pole_all_pass(it: *mut volund_pole, hz: f32) {
        set(it, |p| p.all_pass(hz))
    }
    fn volund_pole_run(it: *mut volund_pole, in_: *const *const f32, out: *const *mut f32, frames: u32) {
        each(it, in_, out, frames, |p, c, x| p.next(c, x))
    }

    fn volund_dc_new(setup: *const volund_setup) -> *mut volund_dc {
        Held::make(setup, (), None, |s| ready(s, Dc::prepare))
    }
    fn volund_dc_run(it: *mut volund_dc, in_: *const *const f32, out: *const *mut f32, frames: u32) {
        each(it, in_, out, frames, |p, c, x| p.next(c, x))
    }

    fn volund_slope_new(setup: *const volund_setup) -> *mut volund_slope {
        Held::make(setup, (), None, |s| ready(s, Slope::prepare))
    }
    /// db_per_octave is a multiple of 6
    fn volund_slope_low_pass(it: *mut volund_slope, hz: f32, db_per_octave: u32) {
        set(it, |p| p.low_pass(hz, db_per_octave))
    }
    fn volund_slope_high_pass(it: *mut volund_slope, hz: f32, db_per_octave: u32) {
        set(it, |p| p.high_pass(hz, db_per_octave))
    }
    fn volund_slope_run(it: *mut volund_slope, in_: *const *const f32, out: *const *mut f32, frames: u32) {
        each(it, in_, out, frames, |p, c, x| p.next(c, x))
    }

    /// bands is 2 to 6
    fn volund_split_new(setup: *const volund_setup, bands: u32) -> *mut volund_split {
        if !(2..=6).contains(&bands) {
            return null_mut();
        }
        Held::make(setup, (), None, |s| Bands::new(s, bands))
    }
    /// Where it splits: bands - 1 numbers, from low to high
    fn volund_split_set(it: *mut volund_split, hz: *const f32) {
        if hz.is_null() {
            return;
        }
        let mut all = [0.0; 5];
        let count = look(it, 1, Bands::count) - 1;
        hz.copy_to(all.as_mut_ptr(), count);
        set(it, |p| bands!(p, split => split.set(&all[..count])))
    }
    /// out has bands x channels pointers: the lowest band of every channel first, then the next band
    fn volund_split_run(it: *mut volund_split, in_: *const *const f32, out: *const *mut f32, frames: u32) {
        let (bands, channels) = (look(it, 0, Bands::count), it.as_ref().map_or(0, |it| it.channels));
        let to: [*mut f32; MOST] = std::array::from_fn(|i| if i < bands * channels && !out.is_null() { out.add(i).read() } else { null_mut() });
        run(it, from(it, in_), to, frames, |it, x, y, count| {
            for (c, x) in x.iter().take(it.channels).enumerate() {
                for (i, x) in x.iter().take(count).enumerate() {
                    bands!(&mut it.part, split => for (band, v) in split.next(c, *x).into_iter().enumerate() {
                        y[band * it.channels + c][i] = v;
                    });
                }
            }
        })
    }

    fn volund_ladder_new(setup: *const volund_setup) -> *mut volund_ladder {
        Held::make(setup, (), None, |s| ready(s, Ladder::prepare))
    }
    /// resonance is 0 to 1. At 1 it sings by itself
    fn volund_ladder_set(it: *mut volund_ladder, hz: f32, resonance: f32) {
        set(it, |p| p.set(hz, resonance))
    }
    fn volund_ladder_run(it: *mut volund_ladder, in_: *const *const f32, out: *const *mut f32, frames: u32) {
        each(it, in_, out, frames, |p, c, x| p.next(c, x))
    }

    fn volund_quadrature_new(setup: *const volund_setup) -> *mut volund_quadrature {
        Held::make(setup, (), None, |s| ready(s, Quadrature::prepare))
    }
    /// The two copies go to out and to quarter
    fn volund_quadrature_run(it: *mut volund_quadrature, in_: *const *const f32, out: *const *mut f32, quarter: *const *mut f32, frames: u32) {
        let ([a, b], [c, d]) = (to(it, out), to(it, quarter));
        run(it, from(it, in_), [a, b, c, d], frames, |it, x, y, count| {
            for (c, x) in x.iter().take(it.channels).enumerate() {
                for (i, x) in x.iter().take(count).enumerate() {
                    (y[c][i], y[MAX_CHANNELS + c][i]) = it.part.next(c, *x);
                }
            }
        })
    }

    fn volund_shift_new(setup: *const volund_setup) -> *mut volund_shift {
        Held::make(setup, 0.0, Some(|p, cx, hz| p.set(cx, hz)), |s| ready(s, Shift::prepare))
    }
    /// By how many Hz. Negative values go down
    fn volund_shift_set(it: *mut volund_shift, hz: f32) {
        keep(it, hz)
    }
    fn volund_shift_run(it: *mut volund_shift, in_: *const *const f32, out: *const *mut f32, frames: u32) {
        each(it, in_, out, frames, |p, c, x| p.next(c, x))
    }
}
