//! Resolve incoming MIDI bank addresses to SF2 preset numbers.
//! Explicit overrides describe the conventions used by one particular file.
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Map {
    Gm,
    Gm2,
    Gs,
    Xg,
    Raw,
}

impl Map {
    pub const ALL: [Self; 5] = [Self::Gm, Self::Gm2, Self::Gs, Self::Xg, Self::Raw];

    pub const fn bank(self, channel: u8, address: u16) -> Option<u16> {
        let (msb, lsb) = (address >> 7, address & 127);
        match self {
            Self::Raw => Some(address),
            Self::Gm => Some(if channel == 9 && address == 0 {
                128
            } else {
                address
            }),
            Self::Gm2 => match msb {
                121 => Some(lsb),
                120 => Some(128 + lsb),
                0 if lsb == 0 => Self::Gm.bank(channel, address),
                _ => None,
            },
            Self::Gs => {
                if lsb != 0 {
                    return None;
                }
                Some(if channel == 9 { 128 + msb } else { msb })
            }
            Self::Xg => match msb {
                0 if channel == 9 && lsb == 0 => Some(128),
                0 => Some(lsb),
                127 => Some(128 + lsb),
                126 if lsb == 0 => Some(126),
                64 if lsb == 0 => Some(64),
                _ => None,
            },
        }
    }
}

// Map a manufacturer's non-standard bank numbering without guessing a substitute.
pub type Overrides = BTreeMap<(u8, u16), u16>;

pub fn parse(text: &str) -> Result<Overrides, String> {
    let mut out = Overrides::new();
    for line in text.lines() {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let mut fields = line.split_ascii_whitespace();
        let id = match fields.next() {
            Some("GM2") => 1,
            Some("GS") => 2,
            Some("XG") => 3,
            _ => return Err("Expected GM2, GS or XG".into()),
        };
        let mut number = |max| {
            fields
                .next()
                .and_then(|s| s.parse::<u16>().ok())
                .filter(|&n| n <= max)
                .ok_or("Invalid bank number")
        };
        let address = (number(127)? << 7) | number(127)?;
        let target = number(16383)?;
        if fields.next().is_some() || out.insert((id, address), target).is_some() {
            return Err("Duplicate or malformed bank mapping".into());
        }
    }
    Ok(out)
}

pub fn resolve(overrides: &Overrides, mode: usize, channel: u8, address: u16) -> Option<u16> {
    let map = *Map::ALL.get(mode)?;
    overrides
        .get(&(mode as u8, address))
        .copied()
        .or_else(|| map.bank(channel, address))
}
