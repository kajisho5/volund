//! スレッドをまたぐ変数。中身は標準のもの。単体試験の中だけは、読み書きを書き留められる。
//! 書き留めたものは、手順（src/tests/order.rs）が本物のコードと同じかを確かめるのに使う

#[cfg(not(test))]
pub(crate) use std::sync::atomic::{AtomicBool, AtomicPtr, AtomicU8, AtomicU32, AtomicU64, AtomicUsize, fence};
#[cfg(all(not(test), target_os = "macos"))]
pub(crate) use std::sync::atomic::AtomicI32;
#[cfg(test)]
pub(crate) use watched::{AtomicBool, AtomicI32, AtomicPtr, AtomicU8, AtomicU32, AtomicU64, AtomicUsize, fence};

#[cfg(test)]
pub(crate) mod watched {
    use std::cell::RefCell;
    use std::sync::atomic::{self, Ordering};

    #[derive(Clone, Copy, Debug, PartialEq)]
    pub(crate) enum Act {
        Read,
        Write,
        Swap, // 読んで書くのが、1 つの動きになるもの全部
        Fence,
    }
    /// 1 つの読み書き。場所は、変数のアドレス。フェンスなら 0
    pub(crate) type Seen = (Act, usize, Ordering);

    thread_local! {
        static SEEN: RefCell<Option<Vec<Seen>>> = const { RefCell::new(None) };
    }

    fn note(act: Act, place: usize, order: Ordering) {
        // スレッドの終わりでは、もう書き留める所がない
        let _ = SEEN.try_with(|seen| {
            if let Some(seen) = &mut *seen.borrow_mut() {
                seen.push((act, place, order));
            }
        });
    }
    /// `run` の間に、このスレッドがした読み書き
    pub(crate) fn seen(run: impl FnOnce()) -> Vec<Seen> {
        SEEN.set(Some(Vec::new()));
        run();
        SEEN.take().unwrap()
    }

    pub(crate) fn fence(order: Ordering) {
        note(Act::Fence, 0, order);
        atomic::fence(order);
    }

    macro_rules! watched {
        ($($name:ident $(<$T:ident>)?, $value:ty: $($more:ident)*;)*) => { $(
            #[derive(Default)]
            pub(crate) struct $name $(<$T>)? (atomic::$name $(<$T>)?);

            #[allow(dead_code)] // どの型も、同じ口を持つ
            impl $(<$T>)? $name $(<$T>)? {
                pub(crate) const fn new(x: $value) -> Self {
                    $name(atomic::$name::new(x))
                }
                /// 書き留めるときの場所
                pub(crate) fn place(&self) -> usize {
                    &raw const *self as usize
                }
                pub(crate) fn load(&self, order: Ordering) -> $value {
                    note(Act::Read, self.place(), order);
                    self.0.load(order)
                }
                pub(crate) fn store(&self, x: $value, order: Ordering) {
                    note(Act::Write, self.place(), order);
                    self.0.store(x, order);
                }
                pub(crate) fn swap(&self, x: $value, order: Ordering) -> $value {
                    note(Act::Swap, self.place(), order);
                    self.0.swap(x, order)
                }
                $(pub(crate) fn $more(&self, x: $value, order: Ordering) -> $value {
                    note(Act::Swap, self.place(), order);
                    self.0.$more(x, order)
                })*
            }
        )* };
    }
    watched! {
        AtomicBool, bool: fetch_or fetch_and;
        AtomicU8, u8: fetch_or fetch_and fetch_add fetch_sub;
        AtomicU32, u32: fetch_or fetch_and fetch_add fetch_sub;
        AtomicU64, u64: fetch_or fetch_and fetch_add fetch_sub;
        AtomicI32, i32: fetch_add fetch_sub;
        AtomicUsize, usize: fetch_add fetch_sub;
        AtomicPtr<T>, *mut T:;
    }
}
