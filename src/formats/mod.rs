//! ホストの形式ごとの口。どれも、同じ `Instance` を動かす

#[cfg(any(test, target_os = "macos"))]
pub(crate) mod au;
pub(crate) mod clap;
pub(crate) mod vst3;

use crate::runtime::inspect::{Inspector, Look, Place};
use crate::runtime::instance::{Instance, Product, Stage, last_panic, shielded};
use crate::runtime::room::Room;
use crate::runtime::text::copy_text;
use crate::view::parts::Face;
use crate::view::screen::still;
use std::ffi::{c_char, c_int, c_void};
use std::ptr::null_mut;

/// プラグイン 1 個の中身。`T` は、その形式の口が音声スレッドで使うもの
pub(crate) struct Unit<T> {
    pub it: Instance,
    pub room: Room<Sound<T>>,
}

/// 音声スレッドが使う部分
pub(crate) struct Sound<T> {
    pub stage: Stage,
    pub own: T,
}

impl<T> Sound<T> {
    #[inline]
    fn both(&mut self) -> (&mut Stage, &mut T) {
        (&mut self.stage, &mut self.own)
    }
}

impl<T> Unit<T> {
    pub(crate) fn new(product: Product, own: impl FnOnce(&Instance) -> T) -> Self {
        let (it, stage) = Instance::new(product);
        let own = own(&it);
        Unit { it, room: Room::new(Sound { stage, own }) }
    }

    /// メインスレッドから、音を止める。音声スレッドの 1 ブロックが終わるのを待つ
    pub(crate) fn stop(&self) {
        if let Some(mut sound) = self.room.enter() {
            self.it.deactivate(&mut sound.stage);
        }
    }

    /// 検査の道具に渡す口
    ///
    /// # Safety
    /// 返したものを使っている間、`this` の場所が動かず、消えないこと
    pub(crate) unsafe fn inspector(this: *const Self) -> Inspector {
        unsafe extern "C" fn force<T>(this: *mut c_void, pace: c_int) {
            // SAFETY: inspector() の約束どおり。ほかの 2 つも同じ
            let unit = unsafe { &*this.cast::<Unit<T>>() };
            unit.it.force(pace.into());
        }
        unsafe extern "C" fn memory<T>(this: *mut c_void) -> f64 {
            // SAFETY: 同じ
            let unit = unsafe { &*this.cast::<Unit<T>>() };
            shielded(|| unit.room.enter().map_or(0.0, |sound| sound.stage.engine().memory())).unwrap_or(0.0)
        }
        unsafe extern "C" fn spared<T>(this: *mut c_void) -> i64 {
            // SAFETY: 同じ
            let unit = unsafe { &*this.cast::<Unit<T>>() };
            let count = || unit.room.enter()?.stage.engine().replay().map(|r| r.spared() as i64);
            shielded(count).ok().flatten().unwrap_or(-1)
        }
        unsafe extern "C" fn trouble(_: *mut c_void, to: *mut c_char, size: usize) {
            let text = shielded(last_panic).unwrap_or_default();
            // SAFETY: to には、size バイトの場所がある
            copy_text(unsafe { std::slice::from_raw_parts_mut(to, size) }, &text);
        }
        unsafe extern "C" fn look<T>(this: *mut c_void, look: *mut Look, to: *mut u32) {
            // SAFETY: 同じ。look は、呼んでいる間、読み書きできる
            let (it, look) = unsafe { (&(*this.cast::<Unit<T>>()).it, &mut *look) };
            let _ = shielded(|| {
                let values: Vec<f64> = (0..it.info().params.len()).map(|i| it.value(i)).collect();
                still(it.info(), look, &values, || it.taste(), |hear| it.play(&values, hear), None);
                if !to.is_null() {
                    // SAFETY: to には、大きさのとおりの場所がある
                    let to = unsafe { std::slice::from_raw_parts_mut(to, look.width as usize * look.height as usize) };
                    still(it.info(), look, &values, || it.taste(), |hear| it.play(&values, hear), Some(to));
                }
            });
        }
        unsafe extern "C" fn part<T>(this: *mut c_void, index: c_int, to: *mut Place) -> c_int {
            // SAFETY: 同じ。to には 1 つ書ける
            let (it, to) = unsafe { (&(*this.cast::<Unit<T>>()).it, &mut *to) };
            let place = shielded(|| Face::standard(it.info()).place(usize::try_from(index).ok()?));
            place.ok().flatten().map(|place| *to = place).is_some().into()
        }
        unsafe extern "C" fn press<T>(this: *mut c_void, index: c_int) {
            // SAFETY: 同じ
            let it = unsafe { &(*this.cast::<Unit<T>>()).it };
            if let Some(i) = usize::try_from(index).ok().filter(|i| *i < it.info().actions.len()) {
                it.press(i);
            }
        }
        unsafe extern "C" fn heeded<T>(this: *mut c_void) -> u32 {
            // SAFETY: 同じ
            let unit = unsafe { &*this.cast::<Unit<T>>() };
            shielded(|| unit.room.enter().map_or(0, |sound| sound.stage.engine().heeded())).unwrap_or(0)
        }
        Inspector {
            this: this.cast_mut().cast(), force: force::<T>, memory: memory::<T>, spared: spared::<T>, trouble, look: look::<T>, part: part::<T>,
            press: press::<T>, heeded: heeded::<T>,
        }
    }
}

/// ホストが渡した、出力の場所。左右が重なっていたら、右はないものとして扱う（同じ場所に、2 つの音は書けない）
fn apart<'a>(list: &'a [*mut f32], frames: usize, left: &'a mut [*mut f32; 2]) -> &'a [*mut f32] {
    match *list {
        [l, r, ..] if !l.is_null() && l.addr().abs_diff(r.addr()) < frames * size_of::<f32>() => {
            *left = [l, null_mut()];
            left
        }
        _ => list,
    }
}

/// 音を出せないときに、出力の場所を無音にする
///
/// # Safety
/// null でないポインターからは、`frames` 個書けること
unsafe fn hush(outputs: &[*mut f32], frames: usize) {
    for &to in outputs.iter().filter(|to| !to.is_null()) {
        // SAFETY: 呼ぶ側の約束どおり
        unsafe { to.write_bytes(0, frames) };
    }
}

/// ホストが渡した並び。null なら空
///
/// # Safety
/// null でなければ、`count` 個読めて、返したものを使っている間は変わらないこと
unsafe fn list<'a, T>(at: *const T, count: usize) -> &'a [T] {
    if at.is_null() || count == 0 {
        return &[];
    }
    // SAFETY: 呼ぶ側の約束どおり
    unsafe { std::slice::from_raw_parts(at, count) }
}

/// 起きた不具合を、標準エラーに出す。出せなくても、かまわない
fn complain(text: &str) {
    let _ = std::io::Write::write_all(&mut std::io::stderr(), format!("{text}\n").as_bytes());
}

/// 構造体の大きさと、項目の位置を確かめる
#[cfg(test)]
macro_rules! layout {
    ($($kind:ident { $size:literal $(, $field:ident $at:literal)* })*) => { $(
        assert_eq!(size_of::<$kind>(), $size, stringify!($kind));
        $( assert_eq!(std::mem::offset_of!($kind, $field), $at, concat!(stringify!($kind), ".", stringify!($field))); )*
    )* };
}
#[cfg(test)]
pub(crate) use layout;
