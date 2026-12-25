//! 製品から見た、つまみの値

use crate::effect::GRID;
use std::marker::PhantomData;

/// dB をゲインにする：10^(db / 20)。-120〜+60 dB で誤差は 1/100 万未満。ループの中でまとめて計算できる
#[inline]
pub fn gain(db: f32) -> f32 {
    let x = db * 0.166_096_4_f32;
    let x = if x < -125.0 { -125.0 } else { x };
    let x = if x > 125.0 { 125.0 } else { x };
    let shifted = x + 12_582_912.0; // 1.5 * 2^23：足すと、いちばん近い整数が下の桁に残る
    let whole = shifted.to_bits().wrapping_sub(0x4B40_0000);
    let f = x - (shifted - 12_582_912.0);
    let mut y = 1.540_353e-4_f32; // 2^f（-0.5 <= f <= 0.5）
    y = y * f + 1.333_355_8e-3;
    y = y * f + 9.618_129e-3;
    y = y * f + 5.550_411e-2;
    y = y * f + 2.402_265e-1;
    y = y * f + std::f32::consts::LN_2;
    y = y * f + 1.0;
    y * f32::from_bits(whole.wrapping_add(127) << 23)
}

/// 格子 1 つぶんの値の並び
pub(crate) type Line = [f32; GRID];

/// どの種類のつまみにも共通の部分
#[doc(hidden)]
#[derive(Clone, Debug)]
pub struct Knob {
    pub(crate) slot: usize,   // 製品のつまみの何番目か
    pub(crate) index: usize,  // 段階の番号
    pub(crate) now: f32,      // この格子の頭での値
    pub(crate) target: f32,   // つまみが指している値
    pub(crate) changed: bool, // 前の格子から変わったか
    pub(crate) flat: bool,    // この格子の間、値が動かない
}

impl Knob {
    const fn new(slot: usize) -> Self {
        Knob { slot, index: 0, now: 0.0, target: 0.0, changed: true, flat: true }
    }
}

/// つまみの部品が値を書き込む所
#[doc(hidden)]
pub struct Seat<'a> {
    pub(crate) knob: &'a mut Knob,
    pub(crate) line: Option<&'a mut Line>,
    pub(crate) gains: Option<&'a mut Line>,
}

/// 連続する値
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

    /// この区切りの `i` 番目の値。なめらかにつないだ途中の値
    #[inline]
    #[track_caller]
    pub fn at(&self, i: usize) -> f32 {
        self.line[i]
    }
    /// この格子の頭での値。係数の計算に使う
    #[inline]
    pub fn now(&self) -> f32 {
        self.knob.now
    }
    /// つまみが指している値
    #[inline]
    pub fn target(&self) -> f32 {
        self.knob.target
    }
    /// 前の `control()` から変わったか
    #[inline]
    pub fn changed(&self) -> bool {
        self.knob.changed
    }
    #[inline]
    pub(crate) fn flat(&self) -> bool {
        self.knob.flat
    }
}

/// 連続する値のうち、単位が dB のもの。[`Range`] と同じように読めて、ゲインに直した値も持つ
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

    /// この区切りの `i` 番目の値を、ゲインに直したもの。`volund::gain(p.drive.at(i))` より速い
    #[inline]
    #[track_caller]
    pub fn gain(&self, i: usize) -> f32 {
        self.gains[i]
    }
}

impl std::ops::Deref for Level {
    type Target = Range;
    #[inline]
    fn deref(&self) -> &Range {
        &self.range
    }
}

/// 段階の型。`volund.toml` の `steps` から作られた enum が実装する
pub trait Steps: Copy + PartialEq + Send + 'static {
    /// 番号から。0 が最初の段階
    fn from_index(index: usize) -> Self;
    /// 番号にする
    fn index(self) -> usize;
}

/// 段階のある値。格子の途中では変わらない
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

    /// 今の段階
    #[inline]
    pub fn now(&self) -> E {
        E::from_index(self.knob.index)
    }
    /// 前の `control()` から変わったか
    #[inline]
    pub fn changed(&self) -> bool {
        self.knob.changed
    }
}

impl<E: Steps> PartialEq<E> for Choice<E> {
    #[inline]
    fn eq(&self, other: &E) -> bool {
        self.now() == *other
    }
}

/// 製品が測って、窓に見せる値（`volund.toml` の `[[readout]]`）。[`Context::show`](crate::Context::show) で渡す
#[derive(Clone, Copy, Debug)]
pub struct Readout {
    pub(crate) slot: usize,
    pub(crate) deepest: bool, // 1 格子の中で、いちばん大きい値を残す
}

impl Readout {
    #[doc(hidden)]
    pub const fn new(slot: usize, deepest: bool) -> Self {
        Readout { slot, deepest }
    }
}

/// 窓のボタン（`volund.toml` の `[[action]]`）。押したかを [`Context::pressed`](crate::Context::pressed) で聞く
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

/// `show()` で、窓に値を見せられるもの
#[diagnostic::on_unimplemented(message = "`{Self}` は、窓に値を見せる所ではない", label = "`[[readout]]` か `[[action]]` の名前を `&p.id` の形で渡す")]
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

/// `Context::write()` で値を決められるもの
pub trait Writable {
    /// 値の型。連続する値は `f32`、段階は enum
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
