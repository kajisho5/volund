//! Strict, bounded RIFF/WAVE input for the keyboard sampler.
use super::bank::{Result, chunk};

pub struct Wave {
    pub rate: u32,
    pub root: u8,
    pub frames: Vec<[f32; 2]>,
    voices: Vec<Voice>,
}
struct Voice {
    key: u8,
    channel: u8,
    at: f64,
    step: f64,
    gain: f32,
    release: f32,
}

impl Wave {
    pub fn read(bytes: &[u8]) -> Result<Self> {
        let data = chunk(bytes, b"RIFF", Some(b"WAVE"))?;
        let fmt = chunk(data, b"fmt ", None)?;
        let pcm = chunk(data, b"data", None)?;
        if fmt.len() < 16 {
            return Err("Truncated WAV format".into());
        }
        let word = |i: usize| u16::from_le_bytes([fmt[i], fmt[i + 1]]);
        let rate = u32::from_le_bytes(fmt[4..8].try_into().unwrap());
        let (mut kind, channels, bits) = (word(0), word(2) as usize, word(14));
        if kind == 0xfffe {
            if fmt.len() < 40
                || word(16) < 22
                || word(18) != bits
                || fmt[26..40] != [0, 0, 0, 0, 16, 0, 128, 0, 0, 170, 0, 56, 155, 113]
            {
                return Err("Unsupported extensible WAV format".into());
            }
            kind = word(24);
        }
        let width = usize::from(bits / 8);
        let block = width * channels;
        if !(1..=2).contains(&channels)
            || !(8000..=384000).contains(&rate)
            || !matches!((kind, bits), (1, 8 | 16 | 24 | 32) | (3, 32 | 64))
            || usize::from(word(12)) != block
            || pcm.is_empty()
            || !pcm.len().is_multiple_of(block)
            || pcm.len() / block > 16_777_216
        {
            return Err("Unsupported or broken WAV format or length".into());
        }
        let decode = |b: &[u8]| -> Result<f32> {
            let x = match (kind, bits) {
                (1, 8) => (f32::from(b[0]) - 128.0) / 128.0,
                (1, 16) => f32::from(i16::from_le_bytes(b.try_into().unwrap())) / 32768.0,
                (1, 24) => i32::from_le_bytes([0, b[0], b[1], b[2]]) as f32 / 2147483648.0,
                (1, 32) => i32::from_le_bytes(b.try_into().unwrap()) as f32 / 2147483648.0,
                (3, 32) => f32::from_le_bytes(b.try_into().unwrap()),
                (3, 64) => f64::from_le_bytes(b.try_into().unwrap()) as f32,
                _ => unreachable!(),
            };
            if !x.is_finite() {
                return Err("Non-finite WAV sample".into());
            }
            Ok(x.clamp(-1.0, 1.0))
        };
        let mut frames = Vec::with_capacity(pcm.len() / block);
        for frame in pcm.chunks_exact(block) {
            let left = decode(&frame[..width])?;
            frames.push([
                left,
                if channels == 1 {
                    left
                } else {
                    decode(&frame[width..])?
                },
            ]);
        }
        let root = chunk(data, b"smpl", None)
            .ok()
            .and_then(|b| b.get(12..16))
            .map(|b| u32::from_le_bytes(b.try_into().unwrap()))
            .filter(|&n| n <= 127)
            .unwrap_or(60) as u8;
        Ok(Self {
            rate,
            root,
            frames,
            voices: Vec::with_capacity(128),
        })
    }

    pub fn reset(&mut self) {
        self.voices.clear();
    }
    pub fn press(&mut self, channel: u8, key: u8, velocity: u8, root: u8, rate: f64) {
        if self.voices.len() == 128 {
            self.voices.remove(0);
        }
        let semitones = f64::from(key) - f64::from(root);
        let step = f64::from(self.rate) / rate * 2.0_f64.powf(semitones / 12.0);
        self.voices.push(Voice {
            channel,
            key,
            at: 0.0,
            step,
            gain: f32::from(velocity) / 127.0,
            release: 0.0,
        });
    }
    pub fn release(&mut self, channel: u8, key: u8, rate: f64) {
        for v in &mut self.voices {
            if v.channel == channel && v.key == key && v.release == 0.0 {
                v.release = v.gain / (rate as f32 * 0.01).max(1.0);
            }
        }
    }
    pub fn next(&mut self, bend: f32) -> [f32; 2] {
        let mut out = [0.0; 2];
        let ratio = if bend == 0.0 {
            1.0
        } else {
            2.0_f64.powf(f64::from(bend) / 12.0)
        };
        self.voices.retain_mut(|v| {
            let i = v.at as usize;
            let Some(&a) = self.frames.get(i) else {
                return false;
            };
            let b = self.frames.get(i + 1).copied().unwrap_or(a);
            for c in 0..2 {
                out[c] += (a[c] + (b[c] - a[c]) * (v.at - i as f64) as f32) * v.gain;
            }
            v.at += v.step * ratio;
            v.gain -= v.release;
            v.gain > 0.0 && v.at < self.frames.len() as f64
        });
        out.map(|x| x.clamp(-1.0, 1.0))
    }
}
