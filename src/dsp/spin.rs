//! The way from sound to frequencies and back that [`Convolution`](super::Convolution) uses.
//!
//! Sound has no imaginary part, so usually half of what is computed here is thrown away. Instead, every sample is turned by an angle that grows
//! up to a quarter of a circle over the stretch. Then the product of two stretches comes back with its first half in the real part and its second half
//! in the imaginary part, and nothing is wasted. The frequencies come out in a mixed-up order. Both factors have the same one, so they are never sorted.
//!
//! The work is divided into cells of equal weight, so that a long stretch can be spread over many grid cells

use super::four::{Four, V, flip};
use crate::effect::Setup;
use crate::memory::Buffer;
use std::f64::consts::PI;
use std::ops::Range;

/// For stretches of `size` samples: 32 or more, and a power of 2
#[derive(Default)]
pub(super) struct Spin {
    twist: Buffer<[Four; 8]>, // the growing angle. cos and sin for each quarter of the stretch
    first: Buffer<[Four; 6]>,
    turns: Buffer<[f32; 6]>, // for each length, from the largest down
    pairs: bool,             // the last length is 2
}
/// One length: its place in `turns` and the distance between the values that are put together
type Pass = (usize, usize);

#[inline(always)]
fn times((r, i): (V, V), (c, s): (V, V)) -> (V, V) {
    (r * c - i * s, r * s + i * c)
}
/// The other way round
#[inline(always)]
fn undo((r, i): (V, V), (c, s): (V, V)) -> (V, V) {
    (r * c + i * s, i * c - r * s)
}
#[inline(always)]
fn both(a: &[Four]) -> (V, V) {
    (V::of(&a[0]), V::of(&a[1]))
}

impl Spin {
    pub(super) fn new(s: &Setup, size: usize) -> Self {
        assert!(size >= 32 && size.is_power_of_two());
        // the point on the circle after k of n steps
        let at = |k: usize, n: usize| {
            let (sin, cos) = (-2.0 * PI * k as f64 / n as f64).sin_cos();
            [cos as f32, sin as f32]
        };
        let long = size / 4;
        let mut spin = Spin { twist: s.buffer(long / 4), first: s.buffer(long / 4), turns: s.buffer(long / 3 + 1), pairs: long.trailing_zeros() % 2 == 1 };
        for (g, (twist, first)) in spin.twist.iter_mut().zip(spin.first.iter_mut()).enumerate() {
            *twist = std::array::from_fn(|e| std::array::from_fn(|l| at(e / 2 * long + 4 * g + l, 4 * size)[e % 2]));
            *first = std::array::from_fn(|e| std::array::from_fn(|l| at((e / 2 + 1) * (4 * g + l), size)[e % 2]));
        }
        for (from, gap) in Self::passes(long) {
            for (j, turn) in spin.turns[from..from + gap].iter_mut().enumerate() {
                *turn = std::array::from_fn(|e| at((e / 2 + 1) * j, 4 * gap)[e % 2]);
            }
        }
        spin
    }
    fn passes(long: usize) -> impl DoubleEndedIterator<Item = Pass> + Clone {
        let count = long.trailing_zeros() as usize / 2;
        // the lengths before this one take long/4 + long/16 + …
        (0..count).map(move |n| ((long - (long >> (2 * n))) / 3, long >> (2 * n + 2)))
    }
    /// The number of cells of each step. Every step has the same number
    pub(super) fn cells(&self) -> usize {
        self.first.len()
    }
    /// The number of steps, there and back alike
    pub(super) fn steps(&self) -> usize {
        1 + Self::passes(4 * self.cells()).count() + usize::from(self.pairs)
    }

    /// One step of the way to the frequencies. `x` is the stretch, `re` and `im` have a quarter of its length.
    /// When `cells` has fewer than all, it is a multiple of 16
    pub(super) fn there(&self, step: usize, cells: Range<usize>, x: &[f32], re: &mut [Four], im: &mut [Four]) {
        match step.checked_sub(1).map(|n| Self::passes(re.len()).nth(n)) {
            None => self.enter(cells, x, re, im),
            Some(Some(pass)) => self.apart(pass, cells, re, im),
            Some(None) => [re, im].into_iter().for_each(|x| pairs(&mut x[4 * cells.start..4 * cells.end])),
        }
    }
    /// One step of the way back. The first half of the answer is added to `low` and the second to `high`
    pub(super) fn back(&self, step: usize, cells: Range<usize>, re: &mut [Four], im: &mut [Four], low: &mut [f32], high: &mut [f32]) {
        match (self.steps() - 1 - step).checked_sub(1).map(|n| Self::passes(re.len()).nth(n)) {
            None => self.leave(cells, re, im, low, high),
            Some(Some(pass)) => self.together(pass, cells, re, im),
            Some(None) => [re, im].into_iter().for_each(|x| pairs(&mut x[4 * cells.start..4 * cells.end])),
        }
    }

    #[inline(never)]
    fn enter(&self, cells: Range<usize>, x: &[f32], re: &mut [Four], im: &mut [Four]) {
        let [a, b, c, d] = quarters(x.as_chunks().0, self.cells()).map(|x| &x[cells.clone()]);
        let to = re.as_chunks_mut::<4>().0[cells.clone()].iter_mut().zip(&mut im.as_chunks_mut::<4>().0[cells.clone()]);
        let turns = self.twist[cells.clone()].iter().zip(&self.first[cells]);
        for ((((a, b), (c, d)), (twist, first)), (re, im)) in a.iter().zip(b).zip(c.iter().zip(d)).zip(turns).zip(to) {
            let turned = |x: &Four, turn: &[Four]| (V::of(x) * V::of(&turn[0]), V::of(x) * V::of(&turn[1]));
            let (y0, y1, y2, y3) = split(turned(a, &twist[0..2]), turned(b, &twist[2..4]), turned(c, &twist[4..6]), turned(d, &twist[6..8]));
            let (y1, y2, y3) = (times(y1, both(&first[0..2])), times(y2, both(&first[2..4])), times(y3, both(&first[4..6])));
            // from here on, the 4 quarters lie next to each other and go through the same computation at once
            flip([y0.0, y1.0, y2.0, y3.0]).into_iter().zip(re).for_each(|(v, to)| v.to(to));
            flip([y0.1, y1.1, y2.1, y3.1]).into_iter().zip(im).for_each(|(v, to)| v.to(to));
        }
    }
    #[inline(never)]
    fn apart(&self, (from, gap): Pass, cells: Range<usize>, re: &mut [Four], im: &mut [Four]) {
        blocks(gap, cells, re, im, |j, [r0, r1, r2, r3], [i0, i1, i2, i3]| {
            let rows = r0.iter_mut().zip(i0).zip(r1.iter_mut().zip(i1)).zip(r2.iter_mut().zip(i2)).zip(r3.iter_mut().zip(i3));
            for ((((a, b), c), d), t) in rows.zip(&self.turns[from + j..]) {
                let get = |x: &(&mut Four, &mut Four)| (V::of(x.0), V::of(x.1));
                let (y0, y1, y2, y3) = split(get(&a), get(&b), get(&c), get(&d));
                put(a, y0);
                put(b, times(y1, (V::all(t[0]), V::all(t[1]))));
                put(c, times(y2, (V::all(t[2]), V::all(t[3]))));
                put(d, times(y3, (V::all(t[4]), V::all(t[5]))));
            }
        });
    }
    #[inline(never)]
    fn together(&self, (from, gap): Pass, cells: Range<usize>, re: &mut [Four], im: &mut [Four]) {
        blocks(gap, cells, re, im, |j, [r0, r1, r2, r3], [i0, i1, i2, i3]| {
            let rows = r0.iter_mut().zip(i0).zip(r1.iter_mut().zip(i1)).zip(r2.iter_mut().zip(i2)).zip(r3.iter_mut().zip(i3));
            for ((((a, b), c), d), t) in rows.zip(&self.turns[from + j..]) {
                let get = |x: &(&mut Four, &mut Four)| (V::of(x.0), V::of(x.1));
                let (y1, y2, y3) = (
                    undo(get(&b), (V::all(t[0]), V::all(t[1]))),
                    undo(get(&c), (V::all(t[2]), V::all(t[3]))),
                    undo(get(&d), (V::all(t[4]), V::all(t[5]))),
                );
                // the same as on the way there, but turning the other way: what was second comes out last
                let (x0, x3, x2, x1) = split(get(&a), y1, y2, y3);
                put(a, x0);
                put(b, x1);
                put(c, x2);
                put(d, x3);
            }
        });
    }
    #[inline(never)]
    fn leave(&self, cells: Range<usize>, re: &[Four], im: &[Four], low: &mut [f32], high: &mut [f32]) {
        let count = self.cells();
        let [l0, l1, l2, l3] = quarters_mut(low.as_chunks_mut().0, count).map(|x| &mut x[cells.clone()]);
        let [h0, h1, h2, h3] = quarters_mut(high.as_chunks_mut().0, count).map(|x| &mut x[cells.clone()]);
        let from = re.as_chunks::<4>().0[cells.clone()].iter().zip(&im.as_chunks::<4>().0[cells.clone()]);
        let turns = self.twist[cells.clone()].iter().zip(&self.first[cells]);
        let to = l0.iter_mut().zip(h0).zip(l1.iter_mut().zip(h1)).zip(l2.iter_mut().zip(h2)).zip(l3.iter_mut().zip(h3));
        for ((((a, b), c), d), ((re, im), (twist, first))) in to.zip(from.zip(turns)) {
            let row = |x: &[Four; 4]| flip([V::of(&x[0]), V::of(&x[1]), V::of(&x[2]), V::of(&x[3])]);
            let ([r0, r1, r2, r3], [i0, i1, i2, i3]) = (row(re), row(im));
            let (y1, y2, y3) = (undo((r1, i1), both(&first[0..2])), undo((r2, i2), both(&first[2..4])), undo((r3, i3), both(&first[4..6])));
            let (x0, x3, x2, x1) = split((r0, i0), y1, y2, y3);
            for (((low, high), x), twist) in [a, b, c, d].into_iter().zip([x0, x1, x2, x3]).zip(twist.as_chunks::<2>().0) {
                let (r, i) = undo(x, both(twist));
                (V::of(low) + r).to(low);
                (V::of(high) - i).to(high); // it was turned backwards, by up to −i
            }
        }
    }
}

#[inline(always)]
fn put(to: (&mut Four, &mut Four), (r, i): (V, V)) {
    r.to(to.0);
    i.to(to.1);
}
/// The 4 frequencies of 4 values
#[inline(always)]
#[allow(clippy::type_complexity)]
fn split(a: (V, V), b: (V, V), c: (V, V), d: (V, V)) -> ((V, V), (V, V), (V, V), (V, V)) {
    let (p, q) = ((a.0 + c.0, a.1 + c.1), (a.0 - c.0, a.1 - c.1));
    let (r, s) = ((b.0 + d.0, b.1 + d.1), (b.0 - d.0, b.1 - d.1));
    ((p.0 + r.0, p.1 + r.1), (q.0 + s.1, q.1 - s.0), (p.0 - r.0, p.1 - r.1), (q.0 - s.1, q.1 + s.0))
}
fn pairs(x: &mut [Four]) {
    for [a, b] in x.as_chunks_mut::<2>().0 {
        let (x, y) = (V::of(a), V::of(b));
        (x + y).to(a);
        (x - y).to(b);
    }
}
/// Goes through the cells of one pass, in rows that lie next to each other. `each` gets the place in the row and the 4 parts
#[inline(always)]
fn blocks(gap: usize, cells: Range<usize>, re: &mut [Four], im: &mut [Four], mut each: impl FnMut(usize, [&mut [Four]; 4], [&mut [Four]; 4])) {
    let mut at = cells.start;
    while at < cells.end {
        let (block, j) = (at / gap, at % gap);
        let count = (gap - j).min(cells.end - at);
        let (re, im) = (&mut re[4 * gap * block..][..4 * gap], &mut im[4 * gap * block..][..4 * gap]);
        each(j, quarters_mut(re, gap).map(|x| &mut x[j..j + count]), quarters_mut(im, gap).map(|x| &mut x[j..j + count]));
        at += count;
    }
}
#[inline(always)]
fn quarters(x: &[Four], n: usize) -> [&[Four]; 4] {
    let ((a, b), (c, d)) = (x[..2 * n].split_at(n), x[2 * n..4 * n].split_at(n));
    [a, b, c, d]
}
#[inline(always)]
fn quarters_mut(x: &mut [Four], n: usize) -> [&mut [Four]; 4] {
    let (x, y) = x[..4 * n].split_at_mut(2 * n);
    let ((a, b), (c, d)) = (x.split_at_mut(n), y.split_at_mut(n));
    [a, b, c, d]
}

/// Adds the product of two stretches to `ar` and `ai`
#[inline(never)]
pub(super) fn gather((ar, ai): (&mut [Four], &mut [Four]), (xr, xi): (&[Four], &[Four]), (hr, hi): (&[Four], &[Four])) {
    let to = ar.iter_mut().zip(ai);
    for (((ar, ai), (xr, xi)), (hr, hi)) in to.zip(xr.iter().zip(xi)).zip(hr.iter().zip(hi)) {
        let (r, i) = times((V::of(xr), V::of(xi)), (V::of(hr), V::of(hi)));
        (V::of(ar) + r).to(ar);
        (V::of(ai) + i).to(ai);
    }
}
/// Adds up the products of `count` pairs of stretches that are as short as the sum. The sum stays inside the CPU until it is done
#[inline(never)]
pub(super) fn meet((ar, ai): (&mut [Four], &mut [Four]), (xr, xi): (&[Four], &[Four]), (hr, hi): (&[Four], &[Four]), count: usize, is_first: bool) {
    let long = ar.len();
    fn rows(x: &[Four], j: usize, long: usize, count: usize) -> impl Iterator<Item = V> {
        x[..count * long][j..].iter().step_by(long).map(V::of)
    }
    for (j, (ar, ai)) in ar.iter_mut().zip(ai).enumerate() {
        let (mut r, mut i) = if is_first { (V::all(0.0), V::all(0.0)) } else { (V::of(ar), V::of(ai)) };
        if count > 0 {
            for ((xr, xi), (hr, hi)) in rows(xr, j, long, count).zip(rows(xi, j, long, count)).zip(rows(hr, j, long, count).zip(rows(hi, j, long, count))) {
                let one = times((xr, xi), (hr, hi));
                (r, i) = (r + one.0, i + one.1);
            }
        }
        r.to(ar);
        i.to(ai);
    }
}
