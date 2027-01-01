//! The songs saved with released versions, and the fingerprints of their sound (tests/states/<version>.toml). The rules are in docs/spec.md, chapter 15

use crate::files;
use crate::hash::{hex, sha256};
use crate::text::{pick, say};
use crate::toml;
use crate::value::Value;
use std::fs;
use std::io::ErrorKind;
use std::path::Path;

pub const FOLDER: &str = "tests/states";
const FORMAT: i64 = 1;

/// The record of one version
pub struct Record {
    pub version: String,
    pub songs: Vec<Song>,
}

pub struct Song {
    pub name: String,
    pub rate: u32,
    pub sidechain: bool,  // is it played with a sidechain connected?
    pub state: Vec<u8>,   // the data that version saved
    pub moves: Vec<Move>, // in the order of time
    pub print: Print,
}

/// At sample time, changes the knob with number n to value
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Move {
    pub time: usize,
    pub n: u32,
    pub value: f64, // for a knob with steps, which one it is; for others, the position from 0 to 1
}

// ---- The fingerprint of sound ----

pub const PARTS: usize = 32; // divides a song into parts of the same length
const SUMS: usize = 4; // how many numbers are kept for each part

/// The fingerprint of sound. The sound itself is not kept, but it shows whether even one bit differs, and roughly how large the difference is and where.
///
/// In each part, the sound is multiplied by a fixed row of ±1 and added up. Done the same way for 2 sounds, the square of the difference of the sums is, on average, the sum of the squares of the difference in sound
#[derive(Clone, Debug, PartialEq)]
pub struct Print {
    pub bits: String, // the first 8 bytes of the SHA-256 of all samples
    sums: Vec<f32>,   // the sums, divided by the square root of the number of samples in the part
}

/// Numbers in a fixed order. If this changes, the fingerprints that were kept can no longer be compared (splitmix64)
struct Dice(u64);
impl Dice {
    fn roll(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let z = (self.0 ^ (self.0 >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        let z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
}

impl Print {
    pub fn of(sound: &[Vec<f32>]) -> Print {
        let (mut sums, mut counts) = ([[0.0_f64; SUMS]; PARTS], [0_usize; PARTS]);
        let (mut data, mut dice) = (Vec::new(), Dice(0));
        for channel in sound {
            for (i, x) in channel.iter().enumerate() {
                let x = if x.abs() < 1e-30 { 0.0 } else { *x }; // the sign of 0 and very small numbers differ between CPUs
                let (part, roll) = (i * PARTS / channel.len(), dice.roll());
                for (k, sum) in sums[part].iter_mut().enumerate() {
                    *sum += if roll >> k & 1 == 0 { f64::from(x) } else { -f64::from(x) };
                }
                counts[part] += 1;
                data.extend(x.to_le_bytes());
            }
        }
        let sums = sums.iter().zip(counts).flat_map(|(sums, count)| sums.map(|sum| (sum / (count.max(1) as f64).sqrt()) as f32));
        Print { bits: sha256(&data)[..8].iter().map(|byte| format!("{byte:02x}")).collect(), sums: sums.collect() }
    }

    /// An estimate of the average size of the difference in each part (0 dBFS = 1.0)
    pub fn gaps(&self, other: &Print) -> Vec<f64> {
        let one = |(a, b): (&[f32], &[f32])| {
            let sum: f64 = a.iter().zip(b).map(|(a, b)| f64::from(*a) - f64::from(*b)).map(|gap| gap * gap).sum();
            (sum / SUMS as f64).sqrt()
        };
        self.sums.chunks(SUMS).zip(other.sums.chunks(SUMS)).map(one).collect()
    }
}

// ---- The files ----

impl Record {
    pub fn content(&self) -> String {
        let mut out = format!("# Written by volund temper --record. Do not edit it; commit it\nformat = {FORMAT}\n");
        for Song { name, rate, sidechain, state, moves, print } in &self.songs {
            out += &format!("\n[[song]]\nname  = {}\nrate  = {rate}\n", Value::from(name.as_str()));
            if *sidechain {
                out += "sidechain = true\n";
            }
            out += &format!("state = \"{}\"\n", encode(state));
            if !moves.is_empty() {
                let one = |one: &Move| format!("[{}, {}, {}]", one.time, one.n, one.value);
                out += &format!("moves = [{}]\n", moves.iter().map(one).collect::<Vec<_>>().join(", "));
            }
            let sums: Vec<u8> = print.sums.iter().flat_map(|sum| sum.to_le_bytes()).collect();
            out += &format!("bits  = \"{}\"\nsound = \"{}\"\n", print.bits, encode(&sums));
        }
        out
    }
}

/// The order of 1.2.3
fn order(version: &str) -> Vec<u64> {
    version.split('.').map(|part| part.parse().unwrap_or(0)).collect()
}

/// All the records in folder, from the oldest version on. If one cannot be read, the place of the file and the reason
pub fn read(folder: &Path) -> Result<Vec<Record>, String> {
    let mut records = Vec::new();
    let all = match files::list(folder) {
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(records),
        all => all.map_err(|e| format!("{}: {e}", folder.display()))?,
    };
    for path in all {
        let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let Some(version) = name.strip_suffix(".toml") else { continue };
        let text = fs::read_to_string(&path).map_err(|e| format!("{name}: {e}"))?;
        let songs = songs(&text).map_err(|(line, why)| format!("{name}:{line}: {why}"))?;
        records.push(Record { version: version.to_string(), songs });
    }
    records.sort_by_key(|record| order(&record.version));
    Ok(records)
}

/// One number for all the records in folder, so that results from several computers can be compared. None if there is no record, or if one cannot be read
pub fn digest(folder: &Path) -> Option<String> {
    let mut all = Vec::new();
    for path in files::list(folder).ok()?.into_iter().filter(|path| path.extension().is_some_and(|end| end == "toml")) {
        for part in [path.file_name()?.to_string_lossy().into_owned(), fs::read_to_string(&path).ok()?.replace("\r\n", "\n")] {
            all.extend((part.len() as u64).to_le_bytes());
            all.extend(part.into_bytes());
        }
    }
    (!all.is_empty()).then(|| hex(&sha256(&all)))
}

/// If it is no good, the line and the reason
fn songs(text: &str) -> Result<Vec<Song>, (usize, String)> {
    let top = toml::read(&text.replace("\r\n", "\n")).map_err(|wrong| (wrong.line, pick(wrong.why.0, wrong.why.1).to_string()))?;
    if top.get("format").and_then(Value::whole).is_some_and(|format| format > FORMAT) {
        let line = top.line_of("format").unwrap_or(1);
        return Err((line, say!("新しい VOLUND が書いた形", "written by a newer VOLUND")));
    }
    let mut songs = Vec::new();
    for one in top.get("song").map(Value::list).unwrap_or_default() {
        let line = if let Value::Table(table) = one { table.line } else { 1 };
        let name = one.at("name").text().unwrap_or("?");
        songs.push(song(one).ok_or_else(|| (line, say!("{name} の中身が足りないか、形が違う", "{name} is incomplete or malformed")))?);
    }
    if songs.is_empty() { Err((1, say!("曲がない", "there are no songs"))) } else { Ok(songs) }
}

fn song(from: &Value) -> Option<Song> {
    let whole = |value: &Value| u32::try_from(value.whole()?).ok();
    let one = |one: &Value| {
        let [time, n, value] = one.list() else { return None };
        Some(Move { time: whole(time)? as usize, n: whole(n)?, value: value.number()? }).filter(|one| one.time > 0)
    };
    let sums = decode(from.at("sound").text()?)?;
    let sums: Vec<f32> = sums.as_chunks().0.iter().map(|bytes| f32::from_le_bytes(*bytes)).collect();
    Some(Song {
        name: from.at("name").text()?.to_string(),
        rate: whole(from.at("rate")).filter(|rate| (8000..=768_000).contains(rate))?,
        sidechain: from.at("sidechain").flag().unwrap_or(false),
        state: decode(from.at("state").text()?)?,
        moves: from.at("moves").list().iter().map(one).collect::<Option<_>>()?,
        print: Print { bits: from.at("bits").text()?.to_string(), sums: Some(sums).filter(|sums| sums.len() == PARTS * SUMS)? },
    })
}

/// The id and the version of the product that wrote the saved data. None if it is not in the form of VOLUND (docs/spec.md, chapter 9)
pub fn made_by(state: &[u8]) -> Option<(String, String)> {
    let info = state.strip_prefix(b"VOLUND")?.get(6..)?.strip_prefix(b"INFO")?;
    let size = u32::from_le_bytes(*info.first_chunk()?) as usize;
    let mut texts = info.get(8..8 + size)?.split(|byte| *byte == 0).map(|text| String::from_utf8(text.to_vec()).ok());
    Some((texts.next()??, texts.next()??))
}

// ---- Base64 (RFC 4648) ----

const LETTERS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

pub fn encode(data: &[u8]) -> String {
    let four = |three: &[u8]| {
        let all = (0..3).fold(0, |all, i| all << 8 | u32::from(three.get(i).copied().unwrap_or(0)));
        std::array::from_fn::<_, 4, _>(|i| if i <= three.len() { LETTERS[(all >> (18 - 6 * i) & 63) as usize] } else { b'=' })
    };
    data.chunks(3).flat_map(four).map(char::from).collect()
}

pub fn decode(text: &str) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    let (fours, []) = text.as_bytes().as_chunks::<4>() else { return None };
    for (i, four) in fours.iter().enumerate() {
        let used = four.iter().position(|letter| *letter == b'=').unwrap_or(4);
        let is_last = i + 1 == fours.len();
        if used < 2 || (used < 4 && !is_last) || four[used..].iter().any(|letter| *letter != b'=') {
            return None;
        }
        let mut all = 0;
        for letter in &four[..used] {
            all = all << 6 | LETTERS.iter().position(|one| one == letter)? as u32;
        }
        out.extend(&(all << (6 * (4 - used))).to_be_bytes()[1..used]);
    }
    Some(out)
}
