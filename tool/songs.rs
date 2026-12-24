//! 公開したバージョンで保存した曲と、その音の指紋（tests/states/<バージョン>.toml）。決まりは docs/spec.md 15 章

use crate::files;
use crate::hash::sha256;
use crate::text::{pick, say};
use crate::toml;
use crate::value::Value;
use std::fs;
use std::io::ErrorKind;
use std::path::Path;

pub const FOLDER: &str = "tests/states";
const FORMAT: i64 = 1;

/// 1 つのバージョンの記録
pub struct Record {
    pub version: String,
    pub songs: Vec<Song>,
}

pub struct Song {
    pub name: String,
    pub rate: u32,
    pub sidechain: bool,  // サイドチェーンをつないで鳴らすか
    pub state: Vec<u8>,   // そのバージョンが保存したデータ
    pub moves: Vec<Move>, // 時刻の順
    pub print: Print,
}

/// time サンプル目で、番号 n のつまみを value に変える
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Move {
    pub time: usize,
    pub n: u32,
    pub value: f64, // 段階のあるつまみは何番目か、ほかは 0〜1 の位置
}

// ---- 音の指紋 ----

pub const PARTS: usize = 32; // 曲を、同じ長さの区間に分ける
const SUMS: usize = 4; // 1 区間に残す数

/// 音の指紋。音そのものは残さないが、1 ビットでも違うかと、違いのおよその大きさと場所が分かる。
///
/// 区間ごとに、音に決まった ±1 をかけて足す。2 つの音で同じことをすると、和の差の 2 乗は、平均すると、音の差の 2 乗の合計になる
#[derive(Clone, Debug, PartialEq)]
pub struct Print {
    bits: String,   // 全部のサンプルの SHA-256 の、先頭 8 バイト
    sums: Vec<f32>, // 和を、区間のサンプル数の平方根で割ったもの
}

/// 決まった順番の数。変えると、残してある指紋と比べられなくなる（splitmix64）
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
                let x = if x.abs() < 1e-30 { 0.0 } else { *x }; // 0 の符号と、ごく小さい数は、CPU によって違う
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

    /// 区間ごとの、差の平均の大きさの見積もり（0 dBFS = 1.0）
    pub fn gaps(&self, other: &Print) -> Vec<f64> {
        let one = |(a, b): (&[f32], &[f32])| {
            let sum: f64 = a.iter().zip(b).map(|(a, b)| f64::from(*a) - f64::from(*b)).map(|gap| gap * gap).sum();
            (sum / SUMS as f64).sqrt()
        };
        self.sums.chunks(SUMS).zip(other.sums.chunks(SUMS)).map(one).collect()
    }
}

// ---- ファイル ----

impl Record {
    pub fn content(&self) -> String {
        let mut out = format!("# volund temper --record が書く。人は直さず、コミットする\nformat = {FORMAT}\n");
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

/// 1.2.3 の順番
fn order(version: &str) -> Vec<u64> {
    version.split('.').map(|part| part.parse().unwrap_or(0)).collect()
}

/// folder の記録の全部を、古いバージョンから順に。読めなければ、ファイルの場所と理由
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

/// だめなら、行と理由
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

/// 保存データを書いた製品のバージョン。VOLUND の形でなければ None（docs/spec.md 9 章）
pub fn made_by(state: &[u8]) -> Option<String> {
    let info = state.strip_prefix(b"VOLUND")?.get(6..)?.strip_prefix(b"INFO")?;
    let size = u32::from_le_bytes(*info.first_chunk()?) as usize;
    let version = info.get(8..8 + size)?.split(|byte| *byte == 0).nth(1)?;
    String::from_utf8(version.to_vec()).ok()
}

// ---- Base64（RFC 4648） ----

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
