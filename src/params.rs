//! Knob values as the product sees them

use crate::effect::GRID;
use crate::wave::Wave;
use std::marker::PhantomData;

/// Turns dB into a gain: 10^(db / 20). From -120 to +60 dB the error is below one part in a million. A loop can compute many at once
#[inline]
pub fn gain(db: f32) -> f32 {
    let x = db * 0.166_096_4_f32;
    let x = if x < -125.0 { -125.0 } else { x };
    let x = if x > 125.0 { 125.0 } else { x };
    let shifted = x + 12_582_912.0; // 1.5 * 2^23: adding it leaves the nearest whole number in the low bits
    let whole = shifted.to_bits().wrapping_sub(0x4B40_0000);
    let f = x - (shifted - 12_582_912.0);
    let mut y = 1.540_353e-4_f32; // 2^f (-0.5 <= f <= 0.5)
    y = y * f + 1.333_355_8e-3;
    y = y * f + 9.618_129e-3;
    y = y * f + 5.550_411e-2;
    y = y * f + 2.402_265e-1;
    y = y * f + std::f32::consts::LN_2;
    y = y * f + 1.0;
    y * f32::from_bits(whole.wrapping_add(127) << 23)
}

/// The values for one grid cell
pub(crate) type Line = [f32; GRID];

/// What every kind of knob has in common
#[doc(hidden)]
#[derive(Clone, Debug)]
pub struct Knob {
    pub(crate) slot: usize,   // which of the product's knobs it is
    pub(crate) index: usize,  // the number of the step
    pub(crate) now: f32,      // the value at the start of this cell
    pub(crate) target: f32,   // the value the knob points at
    pub(crate) changed: bool, // did it change since the last cell?
    pub(crate) flat: bool,    // the value does not move during this cell
}

impl Knob {
    const fn new(slot: usize) -> Self {
        Knob { slot, index: 0, now: 0.0, target: 0.0, changed: true, flat: true }
    }
}

/// Where the knob part writes its values
#[doc(hidden)]
pub struct Seat<'a> {
    pub(crate) knob: &'a mut Knob,
    pub(crate) line: Option<&'a mut Line>,
    pub(crate) gains: Option<&'a mut Line>,
}

/// A continuous value
#[derive(Clone, Debug)]
pub struct Range {
    knob: Knob,
    line: Line,
}

impl Range {
    #[doc(hidden)]
    pub const fn new(slot: usize) -> Self {
        Range { knob: Knob::new(slot), line: [0.0; GRID] }
    }
    #[doc(hidden)]
    pub fn seat(&mut self) -> Seat<'_> {
        Seat { knob: &mut self.knob, line: Some(&mut self.line), gains: None }
    }

    /// The value at `i` in this stretch, on its smooth way to the target
    #[inline]
    #[track_caller]
    pub fn at(&self, i: usize) -> f32 {
        self.line[i]
    }
    /// The value at the start of this cell. For computing coefficients
    #[inline]
    pub fn now(&self) -> f32 {
        self.knob.now
    }
    /// The value the knob points at
    #[inline]
    pub fn target(&self) -> f32 {
        self.knob.target
    }
    /// Whether it changed since the last `control()`
    #[inline]
    pub fn changed(&self) -> bool {
        self.knob.changed
    }
    #[inline]
    pub(crate) fn flat(&self) -> bool {
        self.knob.flat
    }
    #[inline]
    pub(crate) fn knob(&self) -> &Knob {
        &self.knob
    }
    #[inline]
    pub(crate) fn line(&self) -> &Line {
        &self.line
    }
}

/// A continuous value whose unit is dB. It reads like [`Range`] and also holds the values turned into gains
#[derive(Clone, Debug)]
pub struct Level {
    range: Range,
    gains: Line,
}

impl Level {
    #[doc(hidden)]
    pub const fn new(slot: usize) -> Self {
        Level { range: Range::new(slot), gains: [0.0; GRID] }
    }
    #[doc(hidden)]
    pub fn seat(&mut self) -> Seat<'_> {
        Seat { knob: &mut self.range.knob, line: Some(&mut self.range.line), gains: Some(&mut self.gains) }
    }

    /// The value at `i` in this stretch, turned into a gain. Faster than `volund::gain(p.drive.at(i))`
    #[inline]
    #[track_caller]
    pub fn gain(&self, i: usize) -> f32 {
        self.gains[i]
    }
    #[inline]
    pub(crate) fn gains(&self) -> &Line {
        &self.gains
    }
}

impl std::ops::Deref for Level {
    type Target = Range;
    #[inline]
    fn deref(&self) -> &Range {
        &self.range
    }
}

/// The type of the steps. The enum made from `steps` in `volund.toml` implements it
pub trait Steps: Copy + PartialEq + Send + 'static {
    /// From a number. 0 is the first step
    fn from_index(index: usize) -> Self;
    /// To a number
    fn index(self) -> usize;
}

/// A value with steps. It does not change in the middle of a cell
#[derive(Clone, Debug)]
pub struct Choice<E> {
    knob: Knob,
    step: PhantomData<E>,
}

impl<E: Steps> Choice<E> {
    #[doc(hidden)]
    pub const fn new(slot: usize) -> Self {
        Choice { knob: Knob::new(slot), step: PhantomData }
    }
    #[doc(hidden)]
    pub fn seat(&mut self) -> Seat<'_> {
        Seat { knob: &mut self.knob, line: None, gains: None }
    }

    /// The step now
    #[inline]
    pub fn now(&self) -> E {
        E::from_index(self.knob.index)
    }
    /// Whether it changed since the last `control()`
    #[inline]
    pub fn changed(&self) -> bool {
        self.knob.changed
    }
    #[inline]
    pub(crate) fn knob(&self) -> &Knob {
        &self.knob
    }
}

impl<E: Steps> PartialEq<E> for Choice<E> {
    #[inline]
    fn eq(&self, other: &E) -> bool {
        self.now() == *other
    }
}

/// A value the product measures and shows in the window (`[[readout]]` in `volund.toml`). Give it with [`Context::show`](crate::Context::show)
#[derive(Clone, Copy, Debug)]
pub struct Readout {
    pub(crate) slot: usize,
    pub(crate) deepest: bool, // keeps the largest value within a cell
}

impl Readout {
    #[doc(hidden)]
    pub const fn new(slot: usize, deepest: bool) -> Self {
        Readout { slot, deepest }
    }
}

/// A button in the window (`[[action]]` in `volund.toml`). Ask whether it was pressed with [`Context::pressed`](crate::Context::pressed)
#[derive(Clone, Copy, Debug)]
pub struct Button {
    pub(crate) slot: usize,
    shown: Readout,
}

impl Button {
    #[doc(hidden)]
    pub const fn new(slot: usize, shown: usize) -> Self {
        Button { slot, shown: Readout::new(shown, true) }
    }
}

/// Numbers that are saved with the product and are not knobs, such as a learned profile (`[[saved]]` in `volund.toml`).
/// Change them with [`Context::keep`](crate::Context::keep)
#[derive(Clone, Debug)]
pub struct Saved<const N: usize>(Held);

/// What every length has in common
#[doc(hidden)]
#[derive(Clone, Debug)]
pub struct Held {
    pub(crate) slot: usize,
    pub(crate) now: Box<[f32]>,
    pub(crate) changed: bool,
}

impl<const N: usize> Saved<N> {
    #[doc(hidden)]
    pub fn new(slot: usize, default: f32) -> Self {
        Saved(Held { slot, now: vec![default; N].into(), changed: true })
    }
    #[doc(hidden)]
    pub fn held(&mut self) -> &mut Held {
        &mut self.0
    }
    pub(crate) fn slot(&self) -> usize {
        self.0.slot
    }

    /// The numbers as they are now. They do not change in the middle of a cell
    #[inline]
    pub fn now(&self) -> &[f32; N] {
        self.0.now.first_chunk().expect("new() made N of them")
    }
    /// Whether they changed since the last `control()`: the product kept them, or a project was loaded. Also true the first time after `reset()`
    #[inline]
    pub fn changed(&self) -> bool {
        self.0.changed
    }
}

/// A file the user chooses in the window (`[[file]]` in `volund.toml`)
#[derive(Clone, Debug)]
pub struct File {
    pub(crate) now: Option<Wave>,
    pub(crate) changed: bool,
}

impl File {
    #[doc(hidden)]
    pub fn empty() -> Self {
        File { now: None, changed: true }
    }
    /// The recording in it. None if no file was chosen, if it is still being read, or if it is missing. It does not change in the middle of a cell
    #[inline]
    pub fn now(&self) -> Option<&Wave> {
        self.now.as_ref()
    }
    /// Whether it is another one since the last `control()`. Also true the first time after `reset()`
    #[inline]
    pub fn changed(&self) -> bool {
        self.changed
    }
}

/// An output besides the main one (`[[output]]` in `volund.toml`). Give it sound with [`Block::add_to`](crate::Block::add_to) or [`Block::out`](crate::Block::out)
#[derive(Clone, Copy, Debug)]
pub struct Output {
    pub(crate) port: usize,
}
impl Output {
    #[doc(hidden)]
    pub const fn new(port: usize) -> Self {
        Output { port }
    }
}

/// A side-chain besides the first one (`[[sidechain]]` in `volund.toml`). Read it with [`Block::key`](crate::Block::key) or [`Block::key_both`](crate::Block::key_both)
#[derive(Clone, Copy, Debug)]
pub struct Sidechain {
    pub(crate) port: usize,
}
impl Sidechain {
    #[doc(hidden)]
    pub const fn new(port: usize) -> Self {
        Sidechain { port }
    }
}

/// What can show a value in the window through `show()`
#[diagnostic::on_unimplemented(message = "`{Self}` is not something the window shows a value on", label = "pass the name of a `[[readout]]` or an `[[action]]`, as `&p.id`")]
pub trait Shown {
    #[doc(hidden)]
    fn readout(&self) -> Readout;
}

impl Shown for Readout {
    #[inline]
    fn readout(&self) -> Readout {
        *self
    }
}
impl Shown for Button {
    #[inline]
    fn readout(&self) -> Readout {
        self.shown
    }
}

/// What `Context::write()` can set the value of
pub trait Writable {
    /// The type of the value: `f32` for a continuous one, the enum for steps
    type Value;
    #[doc(hidden)]
    fn request(&self, value: Self::Value) -> (usize, f64);
}

impl Writable for Range {
    type Value = f32;
    fn request(&self, value: f32) -> (usize, f64) {
        (self.knob.slot, f64::from(value))
    }
}
impl Writable for Level {
    type Value = f32;
    fn request(&self, value: f32) -> (usize, f64) {
        self.range.request(value)
    }
}
impl<E: Steps> Writable for Choice<E> {
    type Value = E;
    fn request(&self, value: E) -> (usize, f64) {
        (self.knob.slot, value.index() as f64)
    }
}
