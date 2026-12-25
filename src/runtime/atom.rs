//! Variables that cross threads. What is inside is the standard ones. Only in the unit tests can the reads and writes be written down.
//! What is written down is used to check that the steps (src/tests/order.rs) are the same as the real code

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
        Swap, // everything that reads and writes in one move
        Fence,
    }
    /// One read or write. The place is the address of the variable, or 0 for a fence
    pub(crate) type Seen = (Act, usize, Ordering);

    thread_local! {
        static SEEN: RefCell<Option<Vec<Seen>>> = const { RefCell::new(None) };
    }

    fn note(act: Act, place: usize, order: Ordering) {
        // At the end of a thread, there is no place left to write it down
        let _ = SEEN.try_with(|seen| {
            if let Some(seen) = &mut *seen.borrow_mut() {
                seen.push((act, place, order));
            }
        });
    }
    /// The reads and writes this thread made during `run`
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

            #[allow(dead_code)] // every type has the same interface
            impl $(<$T>)? $name $(<$T>)? {
                pub(crate) const fn new(x: $value) -> Self {
                    $name(atomic::$name::new(x))
                }
                /// The place under which it is written down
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
