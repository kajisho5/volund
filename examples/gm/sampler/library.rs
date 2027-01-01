//! The local index is private. Only the sound identity goes into host state.
use super::{
    bank::{Bank, Result},
    hash::sha256,
    map,
    player::Player,
    wave::Wave,
};
use std::{
    env, fs,
    io::Read,
    path::{Path, PathBuf},
};

pub const LIMIT: usize = 256 * 1024 * 1024;
pub const SLOTS: usize = 128;
pub type Id = [u8; 32];
pub enum Sound {
    Sf2(Player),
    Wav(Wave),
}
pub struct Asset {
    pub id: Id,
    pub digest: Id,
    pub mapping: map::Overrides,
    pub sound: Sound,
    pub size: usize,
}

#[cfg_attr(test, allow(dead_code))]
pub fn home() -> Result<PathBuf> {
    if let Some(folder) = env::var_os("VOLUND_LIBRARY") {
        let path = PathBuf::from(folder);
        return path
            .is_absolute()
            .then_some(path)
            .ok_or("VOLUND_LIBRARY must be absolute".into());
    }
    let var = if cfg!(windows) { "USERPROFILE" } else { "HOME" };
    env::var_os(var)
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .map(|p| p.join(".volund").join("library"))
        .ok_or("Set VOLUND_LIBRARY".into())
}
pub fn index(dir: &Path, slot: usize) -> PathBuf {
    dir.join(format!("{slot:03}.slot"))
}
pub fn hex(id: Id) -> String {
    id.iter().map(|b| format!("{b:02x}")).collect()
}
pub fn read(path: &Path, limit: usize) -> Result<Vec<u8>> {
    let meta = fs::metadata(path).map_err(|_| "Missing file")?;
    if !meta.is_file() || meta.len() > limit as u64 {
        return Err("Expected a regular file within the size limit".into());
    }
    let mut out = Vec::with_capacity(meta.len() as usize);
    fs::File::open(path)
        .and_then(|f| f.take(limit as u64 + 1).read_to_end(&mut out))
        .map_err(|_| "Cannot read file")?;
    if out.len() > limit {
        return Err("File is too large".into());
    }
    Ok(out)
}

impl Asset {
    pub fn open(path: &Path, rules: &str, rate: f64, remaining: usize) -> Result<Self> {
        let data = read(path, remaining.min(LIMIT))?;
        let mapping = map::parse(rules)?;
        let (sound, digest, footprint) = match data.get(8..12) {
            Some(b"sfbk") => {
                let bank = Bank::read(&data, None)?;
                if mapping
                    .values()
                    .any(|target| !bank.presets.keys().any(|(b, _)| b == target))
                {
                    return Err("Mapping refers to an absent SF2 bank".into());
                }
                let id = std::array::from_fn(|i| {
                    u8::from_str_radix(&bank.digest[2 * i..2 * i + 2], 16).unwrap()
                });
                let regions: usize = bank.presets.values().map(Vec::len).sum();
                let size =
                    bank.pcm.len() * 2 + regions * std::mem::size_of::<super::bank::Region>();
                (Sound::Sf2(Player::new(bank, rate as f32)), id, size)
            }
            Some(b"WAVE") => {
                if !mapping.is_empty() {
                    return Err("Bank overrides require SF2".into());
                }
                let w = Wave::read(&data)?;
                let size = w.frames.len() * 8;
                (Sound::Wav(w), sha256(&data), size)
            }
            _ => return Err("Expected an SF2 or WAV file".into()),
        };
        let size = footprint.max(data.len());
        if size > remaining {
            return Err("Library exceeds its memory budget".into());
        }
        let mut id = digest;
        if !mapping.is_empty() {
            let mut key = digest.to_vec();
            for (&(mode, bank), &target) in &mapping {
                key.push(mode);
                key.extend(bank.to_le_bytes());
                key.extend(target.to_le_bytes());
            }
            id = sha256(&key);
        }
        Ok(Self {
            id,
            digest,
            mapping,
            sound,
            size,
        })
    }

    pub fn role(&self) -> &'static str {
        match self.sound {
            Sound::Sf2(_) => "sf2",
            Sound::Wav(_) => "wav",
        }
    }

    pub fn load(dir: &Path, slot: usize, rate: f64, remaining: usize) -> Result<Self> {
        let record = entry(dir, slot)?;
        let asset = Self::open(Path::new(&record.path), &record.rules, rate, remaining)?;
        if hex(asset.id) != record.id
            || hex(asset.digest) != record.digest
            || asset.role() != record.role
        {
            return Err("Changed asset or bank mapping".into());
        }
        Ok(asset)
    }
    pub fn reset(&mut self) {
        match &mut self.sound {
            Sound::Sf2(p) => p.reset(),
            Sound::Wav(w) => w.reset(),
        }
    }
}

pub struct Record {
    pub id: String,
    pub role: String,
    pub digest: String,
    pub size: usize,
    pub path: String,
    pub rules: String,
}

pub fn entry(dir: &Path, slot: usize) -> Result<Record> {
    let data = read(&index(dir, slot), 65536)?;
    let text = std::str::from_utf8(&data).map_err(|_| "Invalid index encoding")?;
    let mut fields = text.splitn(3, '\n');
    let header = fields.next().unwrap_or_default();
    let mut h = header.split('\t');
    let (Some("v1"), Some(role @ ("sf2" | "wav")), Some(id), Some(digest), Some(size), None) =
        (h.next(), h.next(), h.next(), h.next(), h.next(), h.next())
    else {
        return Err("Invalid library entry".into());
    };
    let size = size.parse().map_err(|_| "Invalid library entry")?;
    let path = fields.next().ok_or("No local path")?;
    if ![id, digest]
        .iter()
        .all(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit()))
        || !Path::new(path).is_absolute()
    {
        return Err("Invalid library entry".into());
    }
    Ok(Record {
        id: id.into(),
        role: role.into(),
        digest: digest.into(),
        size,
        path: path.into(),
        rules: fields.next().unwrap_or_default().into(),
    })
}

#[derive(Default)]
pub struct Library {
    pub slots: Vec<Option<Asset>>,
}
impl Library {
    pub fn prepare(dir: &Path, rate: f64) -> Self {
        let mut remaining = LIMIT;
        let slots = (1..=SLOTS)
            .map(|slot| {
                let item = Asset::load(dir, slot, rate, remaining).ok()?;
                remaining -= item.size;
                Some(item)
            })
            .collect();
        Self { slots }
    }
    pub fn find(&self, id: Id) -> Option<usize> {
        self.slots
            .iter()
            .position(|s| s.as_ref().is_some_and(|a| a.id == id))
    }
}
