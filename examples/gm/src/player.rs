//! A fixed voice pool. Only preparation reads the bank and allocates storage.
use super::bank::{Bank, Region};

#[derive(Default, Clone, Copy)]
struct Voice {
    region: Region,
    preset: (u16, u8),
    channel: u8,
    key: u8,
    position: f64,
    step: f64,
    volume: f32,
    age: u32,
    release: Option<f32>,
    level: f32,
    memory: [f32; 2],
}

impl Voice {
    fn next(&mut self, bank: &Bank, rate: f32, bend: f64) -> Option<[f32; 2]> {
        let r = &self.region;
        let looping = r
            .repeat
            .filter(|&(_, _, until_release)| !until_release || self.release.is_none());
        if let Some((from, to, _)) = looping
            && self.position >= to as f64
        {
            self.position = from as f64 + (self.position - from as f64) % (to - from) as f64;
        }
        let i = self.position as usize;
        if i >= r.end {
            return None;
        }
        let j = match looping {
            Some((from, to, _)) if i + 1 == to => from,
            _ => (i + 1).min(r.end - 1),
        };
        let a = f32::from(bank.pcm[i]);
        let sample = a + (f32::from(bank.pcm[j]) - a) * (self.position - i as f64) as f32;
        self.position += self.step * bend;
        if let Some(fall) = self.release {
            self.level -= fall;
            if self.level <= 0.0 {
                return None;
            }
        } else {
            self.age = self.age.saturating_add(1);
            let seconds = self.age as f32 / rate;
            self.level = if seconds < r.attack {
                seconds / r.attack
            } else {
                1.0 - (1.0 - r.sustain) * ((seconds - r.attack) / r.decay).min(1.0)
            };
        }
        let sample = if let Some([gain, a1, a2]) = r.filter {
            let x = gain * sample;
            let y = x + self.memory[0];
            self.memory = [2.0 * x - a1 * y + self.memory[1], x - a2 * y];
            y
        } else {
            sample
        };
        let out = sample * self.volume * self.level;
        Some(r.level.map(|x| x * out))
    }
}

pub struct Player {
    pub bank: Bank,
    rate: f32,
    voices: Vec<Voice>,
}

impl Player {
    pub fn new(mut bank: Bank, rate: f32) -> Self {
        // Precompute each low-pass biquad once. The default open filter needs no work.
        for r in bank.presets.values_mut().flatten() {
            if r.cutoff == 13500 && r.resonance == 0 {
                continue;
            }
            let hz = 440.0 * 2.0_f64.powf(f64::from(r.cutoff - 6900) / 1200.0);
            let k = (std::f64::consts::PI * (hz / f64::from(rate)).min(0.45)).tan();
            let resonance = 10.0_f64.powf(f64::from(r.resonance) / 200.0);
            let damping = k * std::f64::consts::SQRT_2 / resonance;
            let norm = 1.0 / (1.0 + damping + k * k);
            r.filter = Some([
                (k * k * norm / resonance.sqrt()) as f32,
                (2.0 * (k * k - 1.0) * norm) as f32,
                ((1.0 - damping + k * k) * norm) as f32,
            ]);
        }
        Self {
            bank,
            rate,
            voices: Vec::with_capacity(128),
        }
    }
    pub fn reset(&mut self) {
        self.voices.clear();
    }

    pub fn release(&mut self, channel: u8, key: u8) {
        for v in &mut self.voices {
            if v.key == key && v.channel == channel && v.release.is_none() {
                v.release = Some(v.level / (v.region.release * self.rate).max(1.0));
            }
        }
    }

    pub fn press(&mut self, channel: u8, key: u8, velocity: u8, bank: u16, number: u8) -> bool {
        let preset = if channel == 9 && bank == 0 {
            (128, number)
        } else {
            (bank, number)
        };
        self.press_preset(channel, key, velocity, preset)
    }

    pub fn press_preset(&mut self, channel: u8, key: u8, velocity: u8, preset: (u16, u8)) -> bool {
        let Some(zones) = self.bank.presets.get(&preset) else {
            return false;
        };
        // A repeated key damps the old string. Do not accumulate long release tails.
        for v in &mut self.voices {
            if v.key == key
                && v.channel == channel
                && let Some(fall) = &mut v.release
            {
                *fall = fall.max(v.level / (0.005 * self.rate));
            }
        }
        let sounds = |r: &&Region| {
            (r.keys.0..=r.keys.1).contains(&key) && (r.velocity.0..=r.velocity.1).contains(&velocity)
        };
        // Stop each group before adding anything, so the layers of this press stay together
        // and an earlier press stops even if it came at the same sample. A group belongs to its preset.
        for r in zones.iter().filter(sounds).filter(|r| r.group != 0) {
            self.voices
                .retain(|v| (v.channel, v.preset, v.region.group) != (channel, preset, r.group));
        }
        let mut played = false;
        for &r in zones.iter().filter(sounds) {
            if self.voices.len() == 128 {
                self.voices.remove(0);
            }
            let cents = if r.root == 255 {
                0
            } else {
                (i32::from(key) - r.root) * r.scale + r.cents
            };
            let step = r.rate / f64::from(self.rate) * 2.0_f64.powf(f64::from(cents) / 1200.0);
            let volume = (f32::from(velocity) / 127.0).powi(2) / 65536.0;
            self.voices.push(Voice {
                region: r,
                preset,
                channel,
                key,
                position: r.start as f64,
                step,
                volume,
                ..Voice::default()
            });
            played = true;
        }
        played
    }

    pub fn next(&mut self, bend: f32) -> [f32; 2] {
        let mut out = [0.0; 2];
        let ratio = if bend == 0.0 {
            1.0
        } else {
            2.0_f64.powf(f64::from(bend) / 12.0)
        };
        self.voices.retain_mut(|v| {
            if let Some([l, r]) = v.next(&self.bank, self.rate, ratio) {
                out[0] += l;
                out[1] += r;
                true
            } else {
                false
            }
        });
        out.map(|x| x.clamp(-1.0, 1.0))
    }
}
