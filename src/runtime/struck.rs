//! Hands notes to the audio thread when they come from any thread: in AU, and in a program that runs without a DAW

use crate::runtime::atom::AtomicBool;
use crate::runtime::keys::Message;
use crate::runtime::room::Room;
use std::sync::atomic::Ordering;

/// The notes that arrived: time counted from the start of the block, order of arrival, contents
pub(crate) type Played = Vec<(u32, u32, Message)>;
const MOST_NOTES: usize = 1024;

/// The notes that were played. They come from the thread that computes the sound, and from others too: an on-screen keyboard, or a MIDI device
pub(crate) struct Struck {
    list: Room<Played>, // the place is taken at the start and does not grow
    /// Something could not be received. It may have been a release, so everything is released and the pedals go back too.
    /// Cleared only inside the room, where the list is emptied. Done apart, a press alone can remain and ring on (src/tests/order.rs)
    lost: AtomicBool,
}

impl Struck {
    pub(crate) fn new(notes: bool) -> Self {
        Struck { list: Room::new(Self::list(notes)), lost: AtomicBool::new(false) }
    }
    pub(crate) fn list(notes: bool) -> Played {
        Vec::with_capacity(if notes { MOST_NOTES } else { 0 })
    }
    /// For tests, to tell apart the places that are read and written. In the order of the numbers in the steps (src/tests/order.rs)
    #[cfg(test)]
    pub(crate) fn spots(&self) -> Vec<usize> {
        vec![self.lost.place(), self.list.spots()[0]]
    }
    pub(crate) fn push(&self, time: u32, message: Message) {
        // whoever is inside only adds one or swaps the list, so they leave soon
        for _ in 0..10_000 {
            let Some(mut list) = self.list.try_enter() else {
                std::hint::spin_loop();
                continue;
            };
            if list.len() == list.capacity() {
                self.lost.swap(true, Ordering::Relaxed);
                return;
            }
            let order = list.len() as u32;
            return list.push((time, order, message));
        }
        self.lost.swap(true, Ordering::Relaxed);
    }
    pub(crate) fn clear(&self) {
        if let Some(mut list) = self.list.enter() {
            list.clear();
            self.lost.swap(false, Ordering::Relaxed);
        }
    }
    /// Received on the audio thread. `played` must be empty
    pub(crate) fn take(&self, played: &mut Played) {
        let Some(mut list) = self.list.try_enter() else { return }; // taken in the next block, and the mark is looked at then
        std::mem::swap(&mut *list, played);
        let lost = self.lost.load(Ordering::Relaxed) && self.lost.swap(false, Ordering::Relaxed);
        drop(list);
        played.sort_unstable_by_key(|x| (x.0, x.1));
        if lost {
            played.clear();
            played.push((0, 0, Message::Cut { channel: None, key: None }));
            played.extend((0..16).map(|channel| (0, 0, Message::Calm { channel })));
        }
    }
}
