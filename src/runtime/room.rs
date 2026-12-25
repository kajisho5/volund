//! 1 度に 1 本のスレッドだけが入れる部屋。
//! ホストがスレッドの使い分けを守っていれば、待つことはない。守らないホストでも、2 本が同時に触ってメモリを壊すことはない

use crate::runtime::atom::AtomicBool;
use std::cell::UnsafeCell;
use std::ops::{Deref, DerefMut};
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

pub(crate) struct Room<T> {
    busy: AtomicBool,
    inside: UnsafeCell<T>,
}

/// 部屋に入っている間。なくなると、部屋が空く
pub(crate) struct Guest<'a, T>(&'a Room<T>);

impl<T> Room<T> {
    pub(crate) fn new(inside: T) -> Self {
        Room { busy: AtomicBool::new(false), inside: UnsafeCell::new(inside) }
    }

    /// 試験で、読み書きの場所を見分ける。手順（src/tests/order.rs）の番号の順
    #[cfg(test)]
    pub(crate) fn spots(&self) -> Vec<usize> {
        vec![self.busy.place()]
    }

    /// 音声スレッドから。だれかがいれば、待たずに None
    #[inline]
    pub(crate) fn try_enter(&self) -> Option<Guest<'_, T>> {
        // then_some だと、入れなかったときも Guest ができて、捨てるときに、中にいる人の分まで空けてしまう
        (!self.busy.swap(true, Ordering::Acquire)).then(|| Guest(self))
    }

    /// メインスレッドから。音声スレッドの 1 ブロックが終わるのを待つ。2 秒待っても空かなければ None
    pub(crate) fn enter(&self) -> Option<Guest<'_, T>> {
        let start = Instant::now();
        loop {
            if let Some(guest) = self.try_enter() {
                return Some(guest);
            }
            if start.elapsed() > Duration::from_secs(2) {
                return None;
            }
            std::thread::sleep(Duration::from_micros(200));
        }
    }
}

impl<T> Deref for Guest<'_, T> {
    type Target = T;
    #[inline]
    fn deref(&self) -> &T {
        // SAFETY: Guest は、部屋に 1 人しか作れない
        unsafe { &*self.0.inside.get() }
    }
}

impl<T> DerefMut for Guest<'_, T> {
    #[inline]
    fn deref_mut(&mut self) -> &mut T {
        // SAFETY: Guest は、部屋に 1 人しか作れない
        unsafe { &mut *self.0.inside.get() }
    }
}

impl<T> Drop for Guest<'_, T> {
    #[inline]
    fn drop(&mut self) {
        self.0.busy.store(false, Ordering::Release);
    }
}

// SAFETY: 中身に触れるのは、いつも 1 本のスレッドだけ。中身は、別のスレッドへ渡してよいもの
unsafe impl<T: Send> Sync for Room<T> {}
