//! Bounded reader for uncompressed, 16-bit SoundFont 2 banks.
use super::hash::sha256;
use std::collections::{BTreeMap, BTreeSet};
use std::io::Read;
use std::path::Path;

pub type Result<T> = std::result::Result<T, String>;
const MAX_BYTES: u64 = 256 * 1024 * 1024;
const MAX_ZONES: usize = 131072;

pub struct Bank {
    #[allow(dead_code)] // read by the project generator
    pub digest: String,
    pub pcm: Vec<i16>,
    pub names: BTreeMap<(u16, u8), String>,
    pub presets: BTreeMap<(u16, u8), Vec<Region>>,
    pub ignored: BTreeSet<u16>,
    /// Zones without an instrument or sample, and presets without a playable region
    pub skipped: usize,
}

#[derive(Clone, Copy, Default)]
pub struct Region {
    pub keys: (u8, u8),
    pub velocity: (u8, u8),
    pub start: usize,
    pub end: usize,
    pub repeat: Option<(usize, usize, bool)>,
    pub rate: f64,
    pub root: i32,
    pub cents: i32,
    pub scale: i32,
    pub level: [f32; 2],
    pub attack: f32,
    pub decay: f32,
    pub sustain: f32,
    pub release: f32,
    pub group: i32,
    pub cutoff: i32,
    pub resonance: i32,
    pub filter: Option<[f32; 3]>,
}

fn word(b: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([b[at], b[at + 1]])
}
fn long(b: &[u8], at: usize) -> usize {
    u32::from_le_bytes(b[at..at + 4].try_into().unwrap()) as usize
}

pub(super) fn chunk<'a>(mut b: &'a [u8], id: &[u8; 4], list: Option<&[u8; 4]>) -> Result<&'a [u8]> {
    let mut found = None;
    while !b.is_empty() {
        if b.len() < 8 {
            return Err("Truncated RIFF header".into());
        }
        let size = long(b, 4);
        let data = b.get(8..8 + size).ok_or("Truncated RIFF chunk")?;
        if &b[..4] == id && list.is_none_or(|kind| data.starts_with(kind)) {
            if found.is_some() {
                return Err("Duplicate RIFF chunk".into());
            }
            found = Some(if list.is_some() { &data[4..] } else { data });
        }
        b = b.get(8 + size + (size & 1)..).ok_or("Missing RIFF padding")?;
    }
    found.ok_or_else(|| format!("Missing SF2 chunk {:?}", String::from_utf8_lossy(id)))
}

fn table<'a>(b: &'a [u8], id: &[u8; 4], size: usize) -> Result<&'a [u8]> {
    let data = chunk(b, id, None)?;
    if !data.len().is_multiple_of(size) || !(1..=65536).contains(&(data.len() / size)) {
        return Err(format!("Invalid SF2 table {:?}", String::from_utf8_lossy(id)));
    }
    Ok(data)
}

type Settings = [Option<i16>; 61];
struct Tables<'a> {
    headers: &'a [u8],
    width: usize,
    bags: &'a [u8],
    gens: &'a [u8],
    link: usize,
}

impl Tables<'_> {
    // The first zone with no link supplies defaults to all the local zones.
    // The format tells readers to ignore a later zone with no link.
    fn zones(
        &self,
        id: usize,
        budget: &mut usize,
        ignored: &mut BTreeSet<u16>,
        skipped: &mut usize,
    ) -> Result<Vec<Settings>> {
        let pair = self
            .headers
            .get(id * self.width..(id + 2) * self.width)
            .ok_or("Missing SF2 header")?;
        let at = if self.width == 38 { 24 } else { 20 };
        let start = word(pair, at) as usize;
        let end = word(pair, self.width + at) as usize;
        if start > end || end >= self.bags.len() / 4 || end - start > 4096 {
            return Err(format!("Invalid SF2 bag range {start}..{end} in {id} of {}", self.width));
        }
        let mut defaults = [None; 61];
        let mut out = Vec::new();
        for i in start..end {
            let first = word(self.bags, i * 4) as usize;
            let last = word(self.bags, (i + 1) * 4) as usize;
            if first > last || last - first > 64 || last > self.gens.len() / 4 {
                return Err("Invalid SF2 generator range".into());
            }
            *budget = budget.checked_sub(1).ok_or("Too many SF2 zones")?;
            let mut zone = defaults;
            for g in self.gens[first * 4..last * 4].as_chunks::<4>().0 {
                let op = word(g, 0);
                match op {
                    0..=4 | 8 | 9 | 12 | 17 | 34 | 36..=38 | 41 | 43..=45 | 48 | 50..=54 | 56..=58 => {
                        zone[op as usize] = Some(word(g, 2) as i16)
                    }
                    _ => {
                        ignored.insert(op);
                    }
                }
            }
            if zone[self.link].is_some() {
                out.push(zone);
            } else if i == start {
                defaults = zone;
            } else {
                *skipped += 1;
            }
        }
        Ok(out)
    }
}

fn region(p: Settings, z: Settings, samples: &[u8], count: usize) -> Result<Option<Region>> {
    let sample = z[53].unwrap() as u16 as usize;
    if sample + 1 >= samples.len() / 46 {
        return Err("Sample index out of range".into());
    }
    let h = &samples[sample * 46..][..46];
    if !matches!(word(h, 44), 1 | 2 | 4 | 8) {
        return Err("Unsupported sample type (ROM or compressed)".into());
    }
    let value = |op: usize, default: i32| z[op].map_or(default, i32::from) + i32::from(p[op].unwrap_or(0));
    let span = |op: usize| {
        let [a, b] = z[op].unwrap_or(0x7f00).to_le_bytes();
        let [c, d] = p[op].unwrap_or(0x7f00).to_le_bytes();
        (a.max(c), b.min(d))
    };
    let (keys, velocity) = (span(43), span(44));
    if keys.0 > keys.1 || velocity.0 > velocity.1 {
        return Ok(None);
    }
    let index = |at, fine, coarse| -> Result<usize> {
        let ix = long(h, at) as i64 + i64::from(value(fine, 0)) + 32768 * i64::from(value(coarse, 0));
        if !(0..=count as i64).contains(&ix) {
            return Err(format!("Invalid sample position in sample {sample}"));
        }
        Ok(ix as usize)
    };
    let (start, end) = (index(20, 0, 4)?, index(24, 1, 12)?);
    let rate = long(h, 36);
    if start >= end || !(400..=384000).contains(&rate) {
        return Err("Invalid sample extent or rate".into());
    }
    let repeat = match value(54, 0) & 3 {
        mode @ (1 | 3) => {
            let (a, b) = (index(28, 2, 45)?, index(32, 3, 50)?);
            // The first pass may skip the attack and start partway through the loop.
            if a < start.min(long(h, 20)) || b <= start || a >= b || b > end {
                return Err(format!("Invalid loop in sample {sample}"));
            }
            Some((a, b, mode == 3))
        }
        _ => None,
    };
    // -1 in the zone means the key of the sample. The format reads the invalid keys 128 to 254 as 60.
    let root = match (z[58], h[40]) {
        (Some(key), _) if key != -1 => i32::from(key),
        (_, 128..=254) => 60,
        (_, key) => i32::from(key),
    };
    let base = i32::from(z[56].unwrap_or(100));
    let adjust = i32::from(p[56].unwrap_or(0));
    let scale = (base + adjust).clamp(0, 1200);
    let cents = value(51, 0) * 100 + value(52, 0) + i32::from(h[41] as i8);
    if !(0..=127).contains(&root) && root != 255 || !(0..=1200).contains(&base) || !(-1200..=1200).contains(&adjust) || cents.abs() > 13000 {
        return Err(format!("Unsupported tuning in sample {sample}"));
    }
    let seconds = |op| 2.0_f32.powf(value(op, -12000).clamp(-12000, 8000) as f32 / 1200.0);
    let gain = |op| 10.0_f32.powf(-value(op, 0).clamp(0, 1440) as f32 / 200.0);
    let pan = value(17, 0).clamp(-500, 500) as f32 / 1000.0 + 0.5;
    let level = [(1.0 - pan).sqrt() * gain(48), pan.sqrt() * gain(48)];
    Ok(Some(Region {
        keys,
        velocity,
        start,
        end,
        repeat,
        rate: rate as f64,
        root,
        cents,
        scale,
        level,
        attack: seconds(34),
        decay: seconds(36),
        sustain: gain(37),
        release: seconds(38).min(10.0),
        group: value(57, 0),
        cutoff: value(8, 13500).clamp(1500, 13500),
        resonance: value(9, 0).clamp(0, 960),
        filter: None,
    }))
}

impl Bank {
    pub fn open(path: &Path, expected: Option<&str>) -> Result<Self> {
        let mut data = Vec::new();
        std::fs::File::open(path)
            .and_then(|file| file.take(MAX_BYTES + 1).read_to_end(&mut data))
            .map_err(|e| format!("Cannot read the selected SoundFont: {e}"))?;
        if data.len() as u64 > MAX_BYTES {
            return Err("SoundFont exceeds 256 MiB".into());
        }
        Self::read(&data, expected)
    }
    pub fn read(data: &[u8], expected: Option<&str>) -> Result<Self> {
        let digest: String = sha256(data).iter().map(|b| format!("{b:02x}")).collect();
        if expected.is_some_and(|s| s != digest) {
            return Err("SoundFont has changed. Restore the original file.".into());
        }
        let body = chunk(data, b"RIFF", Some(b"sfbk"))?;
        let smpl = chunk(chunk(body, b"LIST", Some(b"sdta"))?, b"smpl", None)?;
        if smpl.len() % 2 != 0 || smpl.starts_with(b"OggS") {
            return Err("Expected 16-bit PCM, not SF3".into());
        }
        let pd = chunk(body, b"LIST", Some(b"pdta"))?;
        let presets = Tables {
            headers: table(pd, b"phdr", 38)?,
            width: 38,
            bags: table(pd, b"pbag", 4)?,
            gens: table(pd, b"pgen", 4)?,
            link: 41,
        };
        let instruments = Tables {
            headers: table(pd, b"inst", 22)?,
            width: 22,
            bags: table(pd, b"ibag", 4)?,
            gens: table(pd, b"igen", 4)?,
            link: 53,
        };
        let samples = table(pd, b"shdr", 46)?;
        let mut bank = Bank {
            digest,
            pcm: smpl.as_chunks::<2>().0.iter().map(|x| word(x, 0) as i16).collect(),
            presets: BTreeMap::new(),
            names: BTreeMap::new(),
            ignored: BTreeSet::new(),
            skipped: 0,
        };
        let mut budget = MAX_ZONES;
        for i in 0..presets.headers.len() / 38 - 1 {
            let h = &presets.headers[i * 38..];
            let (number, bank_id) = (word(h, 20), word(h, 22));
            if number > 127 || bank_id > 16383 {
                return Err("Invalid bank or program".into());
            }
            // Only safe label characters can reach generated TOML and Rust.
            let name: String = h[..20]
                .iter()
                .take_while(|&&b| b != 0)
                .map(|&b| if b.is_ascii_alphanumeric() { char::from(b) } else { ' ' })
                .collect();
            let mut zones = Vec::new();
            for p in presets.zones(i, &mut budget, &mut bank.ignored, &mut bank.skipped)? {
                let id = p[41].unwrap() as u16 as usize;
                for z in instruments.zones(id, &mut budget, &mut bank.ignored, &mut bank.skipped)? {
                    if let Some(r) = region(p, z, samples, bank.pcm.len())? {
                        zones.push(r);
                    }
                    if zones.len() > 4096 {
                        return Err("Too many regions in one program".into());
                    }
                }
            }
            if zones.is_empty() {
                bank.skipped += 1;
                continue;
            }
            bank.names
                .insert((bank_id, number as u8), name.split_whitespace().collect::<Vec<_>>().join(" "));
            if bank.presets.insert((bank_id, number as u8), zones).is_some() {
                return Err(format!("Duplicate preset {bank_id}/{number}"));
            }
        }
        if bank.presets.is_empty() {
            return Err("No presets".into());
        }
        Ok(bank)
    }
}
