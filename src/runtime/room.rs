//! A room that only one thread can enter at a time.
//! If the host keeps to the rules about threads, nobody ever waits. Even with a host that does not, two threads never touch it at once and damage memory

use crate::runtime::atom::AtomicBool;
use std::cell::UnsafeCell;
use std::ops::{Deref, DerefMut};
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

pub(crate) struct Room<T> {
    busy: AtomicBool,
    inside: UnsafeCell<T>,
}

/// While in the room. When it goes away, the room is free
pub(crate) struct Guest<'a, T>(&'a Room<T>);

impl<T> Room<T> {
    pub(crate) fn new(inside: T) -> Self {
        Room { busy: AtomicBool::new(false), inside: UnsafeCell::new(inside) }
    }

    /// In tests, tells the places of the reads and writes apart. In the order of the numbers in the steps (src/tests/order.rs)
    #[cfg(test)]
    pub(crate) fn spots(&self) -> Vec<usize> {
        vec![self.busy.place()]
    }

    /// From the audio thread. If somebody is inside, returns None without waiting
    #[inline]
    pub(crate) fn try_enter(&self) -> Option<Guest<'_, T>> {
        // with then_some, a Guest would be made even when it could not enter, and dropping it would free the room for the one inside too
        (!self.busy.swap(true, Ordering::Acquire)).then(|| Guest(self))
    }

    /// From the main thread. Waits until the audio thread finishes one block. None if the room is not free after 2 seconds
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
        // SAFETY: only one Guest at a time can be made for the room
        unsafe { &*self.0.inside.get() }
    }
}

impl<T> DerefMut for Guest<'_, T> {
    #[inline]
    fn deref_mut(&mut self) -> &mut T {
        // SAFETY: only one Guest at a time can be made for the room
        unsafe { &mut *self.0.inside.get() }
    }
}

impl<T> Drop for Guest<'_, T> {
    #[inline]
    fn drop(&mut self) {
        self.0.busy.store(false, Ordering::Release);
    }
}

// SAFETY: only one thread at a time touches what is inside. What is inside may be handed to another thread
unsafe impl<T: Send> Sync for Room<T> {}
