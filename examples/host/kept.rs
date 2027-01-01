//! Reads the folder that `volund repeat --record` makes (docs/spec.md 16.3). Your own host keeps its projects in its own way and does not need this

use crate::{Result, clap::Transport};
use std::collections::HashMap;
use std::fs;
use std::path::Path;

/// The sound of a WAV file, one list for each channel
pub struct Wave {
    pub channels: Vec<Vec<f32>>,
}

pub struct Kept {
    pub id: String,
    pub state: Vec<u8>,
    pub rate: f64,
    pub blocks: Vec<usize>,
    pub moves: Vec<[f64; 3]>, // sample, knob, value
    pub notes: Vec<[f64; 3]>, // sample, key, force
    pub input: Option<Wave>,
    pub side: Option<Wave>,
    pub output: Wave,
    pub lead: usize,  // that many samples at the start are not compared
    pub total: usize, // the length of what comes out
    from: f64,        // where in the song it starts, in samples
    tempo: f64,
    meter: [u16; 2],
}

impl Kept {
    pub fn read(folder: &Path) -> Result<Kept> {
        let text = fs::read_to_string(folder.join("repeat.toml")).map_err(|e| format!("repeat.toml: {e}"))?;
        // The tool writes one key in each line, and no text in it has a quotation mark inside
        let lines: HashMap<&str, &str> = text.lines().filter_map(|line| line.split_once(" = ")).collect();
        let word = |key: &str| lines.get(key).map(|x| x.trim_matches('"'));
        let numbers = |key: &str| -> Result<Vec<f64>> {
            let parts = lines.get(key).copied().unwrap_or("").split(['[', ']', ',', ' ']).filter(|x| !x.is_empty());
            parts.map(|x| x.parse().map_err(|_| format!("{key}: {x} is not a number"))).collect()
        };
        let number = |key: &str, otherwise: f64| numbers(key).map(|all| all.first().copied().unwrap_or(otherwise));
        let threes = |key: &str| numbers(key).map(|all| all.as_chunks::<3>().0.to_vec());
        if word("format") != Some("1") {
            return Err("repeat.toml: not format 1".into());
        }
        let rate = number("rate", 48000.0)?;
        let sound = |key: &str| match word(key) {
            Some(name) if name.contains(['/', '\\', ':']) => Err(format!("{key}: {name} is not a file in this folder")),
            Some(name) => wave(&folder.join(name), rate).map(Some).map_err(|why| format!("{name}: {why}")),
            None => Ok(None),
        };
        let output = sound("output")?.ok_or("there is no output to compare with")?;
        let blocks: Vec<usize> = numbers("blocks")?.into_iter().map(|x| x as usize).filter(|x| *x > 0).collect();
        let meter = numbers("meter")?;
        Ok(Kept {
            id: word("id").ok_or("repeat.toml: there is no id")?.into(),
            state: base64(word("state").unwrap_or_default()).ok_or("state: not Base64")?,
            rate,
            blocks: if blocks.is_empty() { vec![512] } else { blocks },
            moves: threes("moves")?,
            notes: threes("notes")?,
            input: sound("input")?,
            side: sound("side")?,
            lead: number("lead", 0.0)? as usize,
            total: output.frames(),
            output,
            from: number("from", 0.0)?,
            tempo: number("tempo", 120.0)?,
            meter: if let [a, b] = meter[..] { [a as u16, b as u16] } else { [4, 4] },
        })
    }
    /// Where in the song sample `at` is
    pub fn transport(&self, at: usize) -> Transport {
        Transport::at((self.from + at as f64) / self.rate, self.tempo, self.meter)
    }
}

impl Wave {
    pub fn frames(&self) -> usize {
        self.channels[0].len()
    }
    /// Silence after the end. One channel goes to both sides
    pub fn at(&self, channel: usize, i: usize) -> f32 {
        self.channels[channel.min(self.channels.len() - 1)].get(i).copied().unwrap_or(0.0)
    }
}

/// Whole numbers with 16, 24 or 32 bits, and floating point with 32
fn wave(path: &Path, rate: f64) -> Result<Wave> {
    let data = fs::read(path).map_err(|e| e.to_string())?;
    let short = |at: usize| data.get(at..at + 2).map(|x| u16::from_le_bytes([x[0], x[1]]));
    let long = |at: usize| data.get(at..at + 4).map(|x| u32::from_le_bytes([x[0], x[1], x[2], x[3]]) as usize);
    let (mut at, mut form, mut sound) = (12, None, None);
    while let (Some(name), Some(size)) = (data.get(at..at + 4), long(at + 4)) {
        match name {
            b"fmt " => form = Some(at + 8),
            b"data" => sound = data.get(at + 8..(at + 8 + size).min(data.len())),
            _ => {}
        }
        at += 8 + size + size % 2;
    }
    let (Some(form), Some(sound)) = (form, sound) else { return Err("not a WAV file".into()) };
    let (Some(kind), Some(channels), Some(own_rate), Some(bits)) = (short(form), short(form + 2), long(form + 4), short(form + 14)) else { return Err("the header is cut off".into()) };
    let kind = if kind == 0xfffe { short(form + 24).unwrap_or(0) } else { kind }; // the long form of the header says it there
    if own_rate as f64 != rate || channels == 0 {
        return Err(format!("{own_rate} Hz and {channels} channels"));
    }
    let read: fn(&[u8]) -> f32 = match (kind, bits) {
        (1, 16) => |x| f32::from(i16::from_le_bytes([x[0], x[1]])) / 32768.0,
        (1, 24) => |x| (i32::from_le_bytes([0, x[0], x[1], x[2]]) >> 8) as f32 / 8_388_608.0,
        (1, 32) => |x| (f64::from(i32::from_le_bytes([x[0], x[1], x[2], x[3]])) / 2_147_483_648.0) as f32,
        (3, 32) => |x| f32::from_le_bytes([x[0], x[1], x[2], x[3]]),
        _ => return Err(format!("format {kind} with {bits} bits")),
    };
    let (bytes, channels) = (usize::from(bits / 8), usize::from(channels));
    let one = |c: usize| sound.chunks_exact(bytes * channels).map(|frame| read(&frame[c * bytes..])).collect();
    Ok(Wave { channels: (0..channels).map(one).collect() })
}

fn base64(text: &str) -> Option<Vec<u8>> {
    let (mut out, mut bits, mut count) = (Vec::new(), 0_u32, 0);
    for c in text.trim_end_matches('=').bytes() {
        let x = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/".iter().position(|x| *x == c)?;
        (bits, count) = (bits << 6 | x as u32, count + 6);
        if count >= 8 {
            count -= 8;
            out.push((bits >> count) as u8);
        }
    }
    Some(out)
}
