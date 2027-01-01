//! A recorded sound from a file (docs/spec.md 6.6)

use std::fmt;
use std::sync::Arc;

/// A recorded sound, read from a file the user chose. Copying it costs nothing, so a voice can hold on to the one it began with
#[derive(Clone)]
pub struct Wave(Arc<Recording>);

struct Recording {
    rate: u32,
    sound: Vec<Box<[f32]>>,
}

impl Wave {
    /// Every channel must have the same length. 1 or 2 channels
    pub fn new(rate: u32, sound: Vec<Vec<f32>>) -> Wave {
        assert!((1..=2).contains(&sound.len()) && sound.iter().all(|one| one.len() == sound[0].len()), "1 or 2 channels of the same length");
        Wave(Arc::new(Recording { rate, sound: sound.into_iter().map(Vec::into_boxed_slice).collect() }))
    }
    /// The sample rate of the recording, which may differ from that of the host
    #[inline]
    pub fn rate(&self) -> f64 {
        f64::from(self.0.rate)
    }
    /// 1 or 2
    #[inline]
    pub fn channels(&self) -> usize {
        self.0.sound.len()
    }
    /// The length in samples
    #[inline]
    pub fn len(&self) -> usize {
        self.0.sound[0].len()
    }
    /// Never true for a file that was read: one without sound is refused
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
    /// One channel. For a mono recording, 1 is the same as 0
    #[inline]
    pub fn channel(&self, channel: usize) -> &[f32] {
        &self.0.sound[channel.min(self.channels() - 1)]
    }
    /// Left and right at a place between the samples, in a curve through the 4 around it. Outside the recording it is silent
    #[inline]
    pub fn at(&self, place: f64) -> [f32; 2] {
        if !(0.0..self.len() as f64).contains(&place) {
            return [0.0; 2];
        }
        let (whole, t) = (place as usize, place.fract() as f32);
        let of = |channel: usize| {
            let sound = self.channel(channel);
            let pick = |i: usize| sound.get(i).copied().unwrap_or(0.0);
            let (a, b, c, d) = (if whole == 0 { 0.0 } else { pick(whole - 1) }, pick(whole), pick(whole + 1), pick(whole + 2));
            b + 0.5 * t * (c - a + t * (2.0 * a - 5.0 * b + 4.0 * c - d + t * (3.0 * (b - c) + d - a)))
        };
        let left = of(0);
        [left, if self.channels() == 1 { left } else { of(1) }]
    }
    pub(crate) fn is_same(&self, other: &Wave) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
    /// Nobody else holds it any more
    pub(crate) fn is_last(&self) -> bool {
        Arc::strong_count(&self.0) == 1
    }
}

impl fmt::Debug for Wave {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Wave({} Hz, {} x {})", self.0.rate, self.channels(), self.len())
    }
}

/// Reads a WAV: 1 or 2 channels, whole numbers of 16, 24 and 32 bits, or floating point of 32 and 64 bits. Err is what is wrong with it, in a few words for the window
pub(crate) fn read(data: &[u8]) -> Result<Wave, &'static str> {
    const BROKEN: &str = "not a WAV file";
    if data.get(..4) != Some(b"RIFF") || data.get(8..12) != Some(b"WAVE") {
        return Err(BROKEN);
    }
    let (mut rest, mut form) = (&data[12..], None);
    loop {
        let (head, after) = rest.split_first_chunk::<8>().ok_or(BROKEN)?;
        let long = u32::from_le_bytes([head[4], head[5], head[6], head[7]]) as usize;
        match &head[..4] {
            b"fmt " => {
                let of = |at: usize| after.get(at..at + 2).map(|two| u16::from_le_bytes([two[0], two[1]])).ok_or(BROKEN);
                // The longer form has the real kind further back
                let kind = if of(0)? == 0xfffe { of(24)? } else { of(0)? };
                form = Some((kind, usize::from(of(2)?), u32::from(of(4)?) | u32::from(of(6)?) << 16, of(14)?));
            }
            b"data" => {
                let (kind, channels, rate, bits) = form.ok_or(BROKEN)?;
                // A program that was stopped while writing, or that writes into a pipe, leaves 0 or a length that is too large
                return samples(if long == 0 { after } else { &after[..long.min(after.len())] }, kind, channels, rate, bits);
            }
            _ => {}
        }
        rest = after.get(long + long % 2..).ok_or(BROKEN)?;
    }
}

fn samples(data: &[u8], kind: u16, channels: usize, rate: u32, bits: u16) -> Result<Wave, &'static str> {
    type Make = fn(&[u8]) -> f32;
    let (wide, make): (_, Make) = match (kind, bits) {
        (1, 16) => (2, |b| f32::from(i16::from_le_bytes([b[0], b[1]])) / 32768.0),
        (1, 24) => (3, |b| (i32::from_le_bytes([0, b[0], b[1], b[2]]) >> 8) as f32 / 8_388_608.0),
        (1, 32) => (4, |b| (f64::from(i32::from_le_bytes([b[0], b[1], b[2], b[3]])) / 2_147_483_648.0) as f32),
        (3, 32) => (4, |b| f32::from_le_bytes([b[0], b[1], b[2], b[3]])),
        (3, 64) => (8, |b| f64::from_le_bytes([b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7]]) as f32),
        _ => return Err("a kind of WAV that cannot be read"),
    };
    if !(1..=2).contains(&channels) {
        return Err("more than 2 channels");
    }
    if !(1000..=768_000).contains(&rate) {
        return Err("an impossible sample rate");
    }
    let mut sound = vec![Vec::with_capacity(data.len() / (wide * channels)); channels];
    for frame in data.chunks_exact(wide * channels) {
        for (channel, bytes) in sound.iter_mut().zip(frame.chunks_exact(wide)) {
            let x = make(bytes);
            channel.push(if x.is_finite() { x } else { 0.0 });
        }
    }
    if sound[0].is_empty() { Err("no sound in it") } else { Ok(Wave::new(rate, sound)) }
}
