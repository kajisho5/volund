//! Reads and writes WAV files. What can be read: 1 or 2 channels, whole numbers of 16, 24 and 32 bits, floating point of 32 and 64 bits (docs/spec.md 16.1)

use crate::text::{pick, say};

/// A sound. Every channel has the same length
#[derive(Clone, Debug)]
pub struct Wave {
    pub rate: u32,
    pub sound: Vec<Vec<f32>>,
    pub format: &'static str,
    pub said: Option<usize>, // how many samples the header promises. None if it does not say
    pub rest: usize,         // bytes at the end that are not a whole sample
}
impl Wave {
    pub fn new(rate: u32, sound: Vec<Vec<f32>>) -> Wave {
        let said = sound.first().map(Vec::len);
        Wave { rate, sound, format: "", said, rest: 0 }
    }
    /// In samples
    pub fn len(&self) -> usize {
        self.sound.first().map_or(0, Vec::len)
    }
}

/// 32 bits floating point
pub fn write(wave: &Wave) -> Vec<u8> {
    let channels = wave.sound.len() as u16;
    let long = (wave.len() * wave.sound.len() * 4) as u32;
    let mut out = Vec::with_capacity(long as usize + 44);
    out.extend(b"RIFF");
    out.extend((36 + long).to_le_bytes());
    out.extend(b"WAVEfmt \x10\x00\x00\x00\x03\x00");
    out.extend(channels.to_le_bytes());
    out.extend(wave.rate.to_le_bytes());
    out.extend((wave.rate * u32::from(channels) * 4).to_le_bytes());
    out.extend((channels * 4).to_le_bytes());
    out.extend(32_u16.to_le_bytes());
    out.extend(b"data");
    out.extend(long.to_le_bytes());
    for i in 0..wave.len() {
        wave.sound.iter().for_each(|x| out.extend(x[i].to_le_bytes()));
    }
    out
}

fn whole<const N: usize>(data: &[u8], at: usize) -> Option<u64> {
    let bytes: [u8; N] = data.get(at..at + N)?.try_into().ok()?;
    Some(bytes.iter().rev().fold(0, |sum, byte| sum << 8 | u64::from(*byte)))
}

/// Err is what is wrong with it
pub fn read(data: &[u8]) -> Result<Wave, String> {
    let broken = || pick("WAV として読めない", "it cannot be read as WAV").to_string();
    if data.get(..4) != Some(b"RIFF") || data.get(8..12) != Some(b"WAVE") {
        return Err(broken());
    }
    let (mut at, mut form) = (12, None);
    loop {
        let (name, long) = (data.get(at..at + 4).ok_or_else(broken)?, whole::<4>(data, at + 4).ok_or_else(broken)? as usize);
        let from = at + 8;
        if name == b"fmt " {
            let kind = whole::<2>(data, from).ok_or_else(broken)?;
            // The longer form has the real kind further back
            let kind = if kind == 0xfffe { whole::<2>(data, from + 24).ok_or_else(broken)? } else { kind };
            let [channels, bits] = [2, 14].map(|place| whole::<2>(data, from + place));
            form = Some((kind, channels.ok_or_else(broken)? as usize, whole::<4>(data, from + 4).ok_or_else(broken)? as u32, bits.ok_or_else(broken)?));
        } else if name == b"data" {
            let (kind, channels, rate, bits) = form.ok_or_else(broken)?;
            // A program that was stopped while writing leaves 0 or a length that is too large. One that writes into a pipe leaves 0 or about the largest there is: just below 2 or 4 GiB
            let there = data.len() - from;
            let is_largest = long > there && [1_u64 << 31, 1 << 32].iter().any(|most| (most - 0x1_0000..=*most).contains(&(long as u64)));
            let is_known = !is_largest && (long > 0 || there == 0);
            let data = &data[from..][..if long == 0 { there } else { long.min(there) }];
            return samples(data, is_known.then_some(long), kind, channels, rate, bits);
        }
        at = from + long + long % 2;
    }
}

fn samples(data: &[u8], long: Option<usize>, kind: u64, channels: usize, rate: u32, bits: u64) -> Result<Wave, String> {
    type Make = fn(&[u8]) -> f32;
    let (format, wide, make): (_, _, Make) = match (kind, bits) {
        (1, 16) => ("16-bit", 2, |b| f32::from(i16::from_le_bytes([b[0], b[1]])) / 32768.0),
        (1, 24) => ("24-bit", 3, |b| (i32::from_le_bytes([0, b[0], b[1], b[2]]) >> 8) as f32 / 8_388_608.0),
        (1, 32) => ("32-bit", 4, |b| (f64::from(i32::from_le_bytes([b[0], b[1], b[2], b[3]])) / 2_147_483_648.0) as f32),
        (3, 32) => ("32-bit float", 4, |b| f32::from_le_bytes([b[0], b[1], b[2], b[3]])),
        (3, 64) => ("64-bit float", 8, |b| f64::from_le_bytes([b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7]]) as f32),
        _ => return Err(say!("読めない形の WAV（種類 {kind}、{bits} ビット）", "a kind of WAV that cannot be read (kind {kind}, {bits} bits)")),
    };
    if !(1..=2).contains(&channels) {
        return Err(say!("{channels} チャンネルある。測れるのは 1 か 2", "it has {channels} channels; 1 or 2 can be measured"));
    }
    if !(8000..=768_000).contains(&rate) {
        return Err(say!("サンプルレートが {rate} Hz。測れるのは 8,000〜768,000 Hz", "its sample rate is {rate} Hz; from 8,000 to 768,000 Hz can be measured"));
    }
    let one = wide * channels;
    let mut sound = vec![Vec::with_capacity(data.len() / one); channels];
    for frame in data.chunks_exact(one) {
        for (channel, bytes) in sound.iter_mut().zip(frame.chunks_exact(wide)) {
            channel.push(make(bytes));
        }
    }
    Ok(Wave { rate, sound, format, said: long.map(|long| long / one), rest: data.len() % one })
}
