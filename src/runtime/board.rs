//! Where the knob values are kept. Products borrow them with &, and only while they are not lent out does the knob part (knobs.rs) rewrite them

use crate::params::{File, Held, Knob, Line, Seat};
use std::ptr::NonNull;

/// `P` is `Params`, made by `volund::params!()`, and the like
pub(crate) struct Board<P> {
    root: NonNull<P>, // held the same way as a Box. Every pointer that writes is made from this one
}

/// Where the values of one knob are written
#[derive(Clone, Copy)]
pub(crate) struct Socket {
    knob: NonNull<Knob>,
    line: Option<NonNull<Line>>,
    gains: Option<NonNull<Line>>,
}
// SAFETY: the same owner holds it and the Board it points to, and they move to another thread together
unsafe impl Send for Socket {}

/// Where the numbers of one `[[saved]]` are written
#[derive(Clone, Copy)]
pub(crate) struct Shelf(NonNull<Held>);
// SAFETY: the same as Socket
unsafe impl Send for Shelf {}
impl Shelf {
    /// # Safety
    /// The same as [`Socket::knob`]
    pub(crate) unsafe fn held<'a>(self) -> &'a mut Held {
        // SAFETY: as the caller promised
        unsafe { &mut *self.0.as_ptr() }
    }
}

/// Where the recording of one `[[file]]` is written
#[derive(Clone, Copy)]
pub(crate) struct Crate(NonNull<File>);
// SAFETY: the same as Socket
unsafe impl Send for Crate {}
impl Crate {
    /// # Safety
    /// The same as [`Socket::knob`]
    pub(crate) unsafe fn file<'a>(self) -> &'a mut File {
        // SAFETY: as the caller promised
        unsafe { &mut *self.0.as_ptr() }
    }
}

/// At which byte of P a part of it is
fn within<P, T>(root: NonNull<P>, part: &mut T) -> usize {
    let offset = (std::ptr::from_mut(part) as usize).wrapping_sub(root.as_ptr() as usize);
    assert!(offset <= size_of::<P>() && size_of::<T>() <= size_of::<P>() - offset, "a part is outside Params");
    offset
}
fn part<P, T>(root: NonNull<P>, offset: usize) -> NonNull<T> {
    // SAFETY: within() has checked that all of T is inside P
    unsafe { root.cast::<u8>().add(offset) }.cast()
}

impl<P> Board<P> {
    /// `each` is a function that shows the knobs one by one. Returns where to write, in the same order
    pub(crate) fn new(params: P, each: impl FnOnce(&mut P, &mut dyn FnMut(Seat<'_>))) -> (Self, Vec<Socket>) {
        let root = NonNull::from(Box::leak(Box::new(params)));
        let board = Board { root };
        // Remember only at which byte of P the knob is, and make the pointer again from root, so that it can be used after the &mut given to each has ended
        let mut offsets = Vec::new();
        // SAFETY: root was made just now and nobody else can see it
        each(unsafe { &mut *root.as_ptr() }, &mut |seat| {
            offsets.push((within(root, seat.knob), seat.line.map(|x| within(root, x)), seat.gains.map(|x| within(root, x))));
        });
        let sockets = offsets.into_iter().map(|(knob, line, gains)| Socket { knob: part(root, knob), line: line.map(|x| part(root, x)), gains: gains.map(|x| part(root, x)) });
        (board, sockets.collect())
    }
    /// Where to write the numbers of `[[saved]]`. `each` is the same as in new()
    pub(crate) fn shelves(&mut self, each: impl FnOnce(&mut P, &mut dyn FnMut(&mut Held))) -> Vec<Shelf> {
        let (root, mut offsets) = (self.root, Vec::new());
        // SAFETY: with &mut self, it is not lent out
        each(unsafe { &mut *root.as_ptr() }, &mut |held| offsets.push(within(root, held)));
        offsets.into_iter().map(|offset| Shelf(part(root, offset))).collect()
    }

    /// The same for `[[file]]`
    pub(crate) fn crates(&mut self, each: impl FnOnce(&mut P, &mut dyn FnMut(&mut File))) -> Vec<Crate> {
        let (root, mut offsets) = (self.root, Vec::new());
        // SAFETY: with &mut self, it is not lent out
        each(unsafe { &mut *root.as_ptr() }, &mut |file| offsets.push(within(root, file)));
        offsets.into_iter().map(|offset| Crate(part(root, offset))).collect()
    }

    #[inline]
    pub(crate) fn get(&self) -> &P {
        // SAFETY: root is alive, and nobody rewrites it while it is lent out (the promise of Socket)
        unsafe { self.root.as_ref() }
    }
}

impl<P> Drop for Board<P> {
    fn drop(&mut self) {
        // SAFETY: turns the Box of new() back, only once
        drop(unsafe { Box::from_raw(self.root.as_ptr()) });
    }
}

// SAFETY: nobody else holds what is inside
unsafe impl<P: Send> Send for Board<P> {}

impl Socket {
    pub(crate) fn is_range(self) -> bool {
        self.line.is_some()
    }
    pub(crate) fn is_level(self) -> bool {
        self.gains.is_some()
    }

    /// Rewrites the common part
    ///
    /// # Safety
    /// The [`Board`] it came from is alive and not lent out through `Board::get()` while the returned reference is used
    #[inline]
    pub(crate) unsafe fn knob<'a>(self) -> &'a mut Knob {
        // SAFETY: as the caller promised
        unsafe { &mut *self.knob.as_ptr() }
    }

    /// Makes the values of one grid cell a straight line from `from` to `to`
    ///
    /// # Safety
    /// The same as [`Socket::knob`]
    #[inline]
    pub(crate) unsafe fn fill(self, from: f64, to: f64) {
        // SAFETY: as the caller promised
        unsafe {
            let knob = &mut *self.knob.as_ptr();
            knob.now = from as f32;
            knob.flat = from == to;
            if let Some(line) = self.line {
                fill(&mut *line.as_ptr(), from, to);
            }
        }
    }

    /// Makes the same values turned into gains a straight line from `from` to `to`
    ///
    /// # Safety
    /// The same as [`Socket::knob`]
    #[inline]
    pub(crate) unsafe fn fill_gains(self, from: f64, to: f64) {
        if let Some(gains) = self.gains {
            // SAFETY: as the caller promised
            fill(unsafe { &mut *gains.as_ptr() }, from, to);
        }
    }

    /// Moves the row of values forward by `by`
    ///
    /// # Safety
    /// The same as [`Socket::knob`]
    pub(crate) unsafe fn shift(self, by: usize) {
        for line in [self.line, self.gains].into_iter().flatten() {
            // SAFETY: as the caller promised
            unsafe { &mut *line.as_ptr() }.copy_within(by.., 0);
        }
    }
}

#[inline]
fn fill(line: &mut Line, from: f64, to: f64) {
    let (start, step) = (from as f32, ((to - from) / line.len() as f64) as f32);
    for (i, v) in line.iter_mut().enumerate() {
        *v = start + step * i as f32;
    }
}
