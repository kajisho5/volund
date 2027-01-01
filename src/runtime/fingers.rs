//! The keys pressed with the mouse in the window, on their way to the sound (`look = "keyboard"`, docs/spec.md 11.2)

use crate::runtime::atom::AtomicU32;
use crate::runtime::keys::{Message, within};
use std::sync::atomic::Ordering;

pub(crate) const KEYS: usize = 128;
/// The part of a number that counts. The upper 8 bits are how hard the key was pressed last, 0 to 255
const COUNT: u32 = (1 << 24) - 1;
/// How hard a key is released
const LIFT: f32 = 0.5;

/// For each key, how often it went down or up. An odd number: it is down. Only the window writes, and only the audio thread reads
pub(crate) struct Fingers(Box<[AtomicU32]>);

/// How far the sound has followed
pub(crate) struct Followed(Box<[u32]>);

/// What the sound does next with one key: how far it has followed then, whether the key goes down or up, and whether something is left for the next block.
/// It goes one way at a time, so that a key that was only touched between two blocks is heard too. What is older than that is left out
pub(crate) const fn next(followed: u32, now: u32) -> (u32, Option<bool>, bool) {
    let behind = now.wrapping_sub(followed) & COUNT;
    if behind == 0 {
        return (followed, None, false);
    }
    let skipped = (behind - 1) & !1; // down and up again, as often as it went
    let to = (followed + skipped + 1) & COUNT;
    (to, Some(to & 1 == 1), behind - skipped == 2)
}

impl Fingers {
    pub(crate) fn new() -> Self {
        Fingers((0..KEYS).map(|_| AtomicU32::new(0)).collect())
    }
    /// The window: pressed this hard (0 to 1), or released
    pub(crate) fn play(&self, key: u8, force: Option<f32>) {
        let cell = &self.0[usize::from(key) % KEYS];
        let now = cell.load(Ordering::Relaxed);
        if (now & 1 == 1) != force.is_some() {
            let force = force.map_or(now >> 24, |force| (within(force) * 255.0).round() as u32);
            cell.store(force << 24 | (now + 1) & COUNT, Ordering::Release);
        }
    }
    /// The audio thread: tells what happened since. Returns whether something is left for the next block
    pub(crate) fn follow(&self, followed: &mut Followed, mut tell: impl FnMut(Message)) -> bool {
        let mut more = false;
        for (key, (cell, seen)) in self.0.iter().zip(&mut followed.0).enumerate() {
            let now = cell.load(Ordering::Acquire);
            let (to, went, left) = next(*seen, now & COUNT);
            (*seen, more) = (to, more | left);
            let key = key as u8;
            match went {
                Some(true) => tell(Message::On { channel: 0, key, force: ((now >> 24) as f32 / 255.0).max(1.0 / 255.0), id: -1 }),
                Some(false) => tell(Message::Off { channel: Some(0), key: Some(key), force: LIFT }),
                None => {}
            }
        }
        more
    }
    /// Before the sound starts: what was played while there was none is not made up for. A key that is down now sounds
    pub(crate) fn skip(&self, followed: &mut Followed) {
        for (cell, seen) in self.0.iter().zip(&mut followed.0) {
            let now = cell.load(Ordering::Acquire) & COUNT;
            *seen = now.wrapping_sub(now & 1) & COUNT;
        }
    }
    /// The instrument forgot every key at once. Those that are still down go down again
    pub(crate) fn again(&self, followed: &mut Followed) {
        for (cell, seen) in self.0.iter().zip(&mut followed.0).filter(|(_, seen)| **seen & 1 == 1) {
            let is_down = cell.load(Ordering::Acquire) & COUNT == *seen;
            *seen = if is_down { *seen - 1 } else { (*seen + 1) & COUNT };
        }
    }
    #[cfg(test)]
    pub(crate) fn spot(&self, key: usize) -> usize {
        self.0[key].place()
    }
}
impl Followed {
    pub(crate) fn new() -> Self {
        Followed([0; KEYS].into())
    }
}
