//! Voice parts: chords, pressing again, when there are not enough seats, after a reset

use super::*;
use crate::effect::Note;

/// Sounds only while pressed, at a pitch of its own for each key. After the release it is gone in 10 ms
#[derive(Clone, Copy, Default)]
struct Tone {
    rate: f32,
    step: f32,
    wave: Osc,
    size: Envelope,
}
impl Voice for Tone {
    fn prepare(&mut self, s: &Setup) {
        self.rate = s.rate as f32;
        self.size.prepare(s);
        self.size.set(1.0, 1.0, 1.0, 10.0);
    }
    fn start(&mut self, note: &Note) {
        self.step = note.hz() / self.rate;
        self.wave = Osc::default();
        self.size.reset(); // seats are used again, so nothing of the sound before is left
        self.size.start();
    }
    fn release(&mut self) {
        self.size.release();
    }
    fn next(&mut self) -> [f32; 2] {
        [self.wave.sine(self.step, 0.0) * self.size.next() * 0.1; 2]
    }
    fn done(&self) -> bool {
        self.size.done()
    }
}
fn note(key: u8, on: bool) -> Note {
    Note { program: Default::default(), key, on, force: 1.0, channel: 0, bend: 0.0, press: 0.0, slide: 0.0 }
}
fn choir<const N: usize>() -> Voices<Tone, N> {
    let mut voices = Voices::default();
    voices.prepare(&setup(FS));
    voices
}
/// Presses the keys in order, `hold` samples apart, then releases them the same way
fn arpeggio<const N: usize>(voices: &mut Voices<Tone, N>, keys: &[u8], hold: usize) -> Vec<f32> {
    let mut out = Vec::new();
    for on in [true, false] {
        for key in keys {
            voices.play(&note(*key, on));
            out.extend((0..hold).map(|_| voices.next()[0]));
        }
    }
    out
}

#[test]
fn the_same_after_a_reset() {
    let mut voices = choir::<4>();
    let keys = [60, 64, 67, 71, 72];
    let first = arpeggio(&mut voices, &keys, 700);
    voices.reset();
    assert_eq!(voices.next(), [0.0; 2]);
    // unless even the choice of seats is the same, the order of adding changes and the last digit comes out different
    assert!(arpeggio(&mut voices, &keys, 700).iter().zip(&first).all(|(a, b)| a.to_bits() == b.to_bits()));
}

#[test]
fn silent_after_every_key_is_up() {
    let mut voices = choir::<8>();
    arpeggio(&mut voices, &[48, 52, 55, 59, 48], 300);
    (0..4800).for_each(|_| _ = voices.next());
    let mut busy = 0;
    voices.each(|_| busy += 1);
    assert_eq!((busy, voices.next()), (0, [0.0; 2]));
}

/// When there are not enough seats, the oldest voice gives way. There is no jump where one takes over from the other
#[test]
fn stealing_a_seat_does_not_click() {
    let mut voices = choir::<2>();
    let out = arpeggio(&mut voices, &[45, 57, 69, 60, 45], 911);
    let jump = out.windows(2).map(|x| (x[1] - x[0]).abs()).fold(0.0, f32::max);
    // the steepest place of an ordinary wave when 3 of them overlap
    let steepest = 0.1 * std::f32::consts::TAU * (440.0 + 261.7 + 220.0) / 48000.0;
    assert!(jump < 2.5 * steepest, "{jump} {steepest}");
}

#[test]
fn a_key_struck_twice_rings_once() {
    let mut voices = choir::<8>();
    voices.play(&note(60, true));
    (0..2000).for_each(|_| _ = voices.next());
    voices.play(&note(60, true));
    (0..4800).for_each(|_| _ = voices.next());
    let mut busy = 0;
    voices.each(|_| busy += 1);
    assert_eq!(busy, 1);
}

/// The pitch is what the key says
#[test]
fn pitch_follows_the_key() {
    for (key, hz) in [(69, 440.0), (57, 220.0), (72, 523.25)] {
        let mut voices = choir::<1>();
        voices.play(&note(key, true));
        let out: Vec<f32> = (0..48000).map(|_| voices.next()[0]).collect();
        let turns = out.windows(2).filter(|x| x[0] < 0.0 && x[1] >= 0.0).count();
        assert!((turns as f32 - hz).abs() <= 1.0, "{key}: {turns}");
    }
}

/// The rise, the level it settles at, and the time until it is gone
#[test]
fn an_envelope_takes_the_time_it_is_given() {
    let mut size = Envelope::default();
    size.prepare(&setup(FS));
    size.set(10.0, 100.0, 0.5, 200.0);
    size.start();
    let up = (0..48000).position(|_| size.next() >= 1.0).unwrap();
    assert!((432..=528).contains(&up), "{up}");
    (0..48000).for_each(|_| _ = size.next());
    assert!((size.next() - 0.5).abs() < 1e-3);
    size.release();
    let level = (0..9600).map(|_| size.next()).last().unwrap();
    assert!((0.003..0.007).contains(&level), "{level}"); // one hundredth of 0.5
    assert!(!size.done());
    (0..48000).for_each(|_| _ = size.next());
    assert!(size.done());
}
