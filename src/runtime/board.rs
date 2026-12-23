//! つまみの値の置き場。製品には & で貸し、貸していない間だけ、つまみの部品（knobs.rs）が書き換える

use crate::params::{Knob, Line, Seat};
use std::ptr::NonNull;

/// `P` は、`volund::params!()` が作る `Params` など
pub(crate) struct Board<P> {
    root: NonNull<P>, // Box と同じ持ち方。書き換える側のポインターは、全部ここから作る
}

/// つまみ 1 つぶんの、値を書き込む所
#[derive(Clone, Copy)]
pub(crate) struct Socket {
    knob: NonNull<Knob>,
    line: Option<NonNull<Line>>,
    gains: Option<NonNull<Line>>,
}
// SAFETY: 指す先の Board と同じ持ち主が持っていて、いっしょに別のスレッドへ移る
unsafe impl Send for Socket {}

impl<P> Board<P> {
    /// `each` は、つまみを順に見せる関数。返すのは、その順に並べた書き込み先
    pub(crate) fn new(params: P, each: impl FnOnce(&mut P, &mut dyn FnMut(Seat<'_>))) -> (Self, Vec<Socket>) {
        let root = NonNull::from(Box::leak(Box::new(params)));
        let board = Board { root };
        // つまみが P の何バイト目にあるかだけを覚え、ポインターは root から作り直す。each に渡した &mut が終わったあとも使えるように
        fn within<P, T>(root: NonNull<P>, part: &mut T) -> usize {
            let offset = (std::ptr::from_mut(part) as usize).wrapping_sub(root.as_ptr() as usize);
            assert!(offset <= size_of::<P>() && size_of::<T>() <= size_of::<P>() - offset, "つまみが Params の外にある");
            offset
        }
        let mut offsets = Vec::new();
        // SAFETY: root は今作ったばかりで、ほかからは見えていない
        each(unsafe { &mut *root.as_ptr() }, &mut |seat| {
            offsets.push((within(root, seat.knob), seat.line.map(|x| within(root, x)), seat.gains.map(|x| within(root, x))));
        });
        fn part<P, T>(root: NonNull<P>, offset: usize) -> NonNull<T> {
            // SAFETY: within() で、T が丸ごと P の中に入ることを確かめてある
            unsafe { root.cast::<u8>().add(offset) }.cast()
        }
        let sockets = offsets.into_iter().map(|(knob, line, gains)| Socket { knob: part(root, knob), line: line.map(|x| part(root, x)), gains: gains.map(|x| part(root, x)) });
        (board, sockets.collect())
    }

    #[inline]
    pub(crate) fn get(&self) -> &P {
        // SAFETY: root は生きていて、貸している間はだれも書き換えない（Socket の約束）
        unsafe { self.root.as_ref() }
    }
}

impl<P> Drop for Board<P> {
    fn drop(&mut self) {
        // SAFETY: new() の Box を、1 度だけ元に戻す
        drop(unsafe { Box::from_raw(self.root.as_ptr()) });
    }
}

// SAFETY: 中身を持っているのは自分だけ
unsafe impl<P: Send> Send for Board<P> {}

impl Socket {
    pub(crate) fn is_range(self) -> bool {
        self.line.is_some()
    }
    pub(crate) fn is_level(self) -> bool {
        self.gains.is_some()
    }

    /// 共通の部分を書き換える
    ///
    /// # Safety
    /// 元の [`Board`] が生きていて、返した参照を使っている間は `Board::get()` で貸し出していないこと
    #[inline]
    pub(crate) unsafe fn knob<'a>(self) -> &'a mut Knob {
        // SAFETY: 呼ぶ側の約束どおり
        unsafe { &mut *self.knob.as_ptr() }
    }

    /// 格子 1 つぶんの値を、`from` から `to` への直線にする
    ///
    /// # Safety
    /// [`Socket::knob`] と同じ
    #[inline]
    pub(crate) unsafe fn fill(self, from: f64, to: f64) {
        // SAFETY: 呼ぶ側の約束どおり
        unsafe {
            let knob = &mut *self.knob.as_ptr();
            knob.now = from as f32;
            knob.flat = from == to;
            if let Some(line) = self.line {
                fill(&mut *line.as_ptr(), from, to);
            }
        }
    }

    /// 同じものをゲインに直した値を、`from` から `to` への直線にする
    ///
    /// # Safety
    /// [`Socket::knob`] と同じ
    #[inline]
    pub(crate) unsafe fn fill_gains(self, from: f64, to: f64) {
        if let Some(gains) = self.gains {
            // SAFETY: 呼ぶ側の約束どおり
            fill(unsafe { &mut *gains.as_ptr() }, from, to);
        }
    }

    /// 値の並びを、前へ `by` 個ずらす
    ///
    /// # Safety
    /// [`Socket::knob`] と同じ
    pub(crate) unsafe fn shift(self, by: usize) {
        for line in [self.line, self.gains].into_iter().flatten() {
            // SAFETY: 呼ぶ側の約束どおり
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
