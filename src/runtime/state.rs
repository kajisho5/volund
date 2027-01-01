//! The saved format (docs/spec.md, chapter 9)

use crate::glue::{ParamInfo, PluginInfo};
use crate::runtime::files::Place;
use crate::runtime::sounds::Sound;
use crate::runtime::vault::defaults;
use std::path::{Path, PathBuf};

const HEAD: usize = 12;
const CHUNK_HEAD: usize = 12;
const LIMIT: usize = 64 << 20;
/// The version of the saved format
pub const FORMAT: u16 = 1;
const MARK: &[u8; 6] = b"VOLUND";

const TABLE: [u32; 256] = {
    let (mut table, mut i) = ([0; 256], 0);
    while i < 256 {
        let (mut c, mut k) = (i as u32, 0);
        while k < 8 {
            c = if c & 1 != 0 { 0xEDB8_8320 ^ (c >> 1) } else { c >> 1 };
            k += 1;
        }
        table[i] = c;
        i += 1;
    }
    table
};

fn crc32(parts: &[&[u8]]) -> u32 {
    let step = |c: u32, byte: &u8| TABLE[((c ^ u32::from(*byte)) & 0xFF) as usize] ^ (c >> 8);
    !parts.iter().copied().flatten().fold(!0, step)
}

fn chunk(out: &mut Vec<u8>, kind: &[u8; 4], body: &[u8]) {
    let len = (body.len() as u32).to_le_bytes();
    out.extend_from_slice(kind);
    out.extend_from_slice(&len);
    out.extend_from_slice(&crc32(&[kind, &len, body]).to_le_bytes()); // the kind and the length are checked too
    out.extend_from_slice(body);
}

/// Returns the whole length from the first 12 bytes. None if it was not saved by VOLUND
fn size_of_state(head: &[u8; HEAD]) -> Option<usize> {
    let rest = head.strip_prefix(MARK)?;
    let (format, len) = rest.split_first_chunk()?;
    (u16::from_le_bytes(*format) == FORMAT).then(|| HEAD + u32::from_le_bytes(len.try_into().unwrap_or_default()) as usize)
}

/// `read(place)` returns the length it could read. Some(0) at the end, None on failure.
/// Reads only its own part, so the host may have other data after it
pub(crate) fn read_state(mut read: impl FnMut(&mut [u8]) -> Option<usize>) -> Option<Vec<u8>> {
    let mut fill = |data: &mut [u8]| {
        let mut have = 0;
        while have < data.len() {
            let room = data.len() - have;
            have += read(&mut data[have..]).filter(|n| (1..=room).contains(n))?;
        }
        Some(())
    };
    let mut head = [0; HEAD];
    fill(&mut head)?;
    let size = size_of_state(&head).filter(|size| (HEAD + 1..=LIMIT).contains(size))?;
    let mut data = head.to_vec();
    data.resize(size, 0);
    fill(&mut data[HEAD..])?;
    Some(data)
}

/// The value to save, as people read it. Of the numbers that load back to the same host value, picks one without a long fraction (-12.5, not -12.500000000016)
pub(crate) fn saved_plain(info: &ParamInfo, host_value: f64) -> f64 {
    let x = info.tidy_host(host_value);
    let plain = info.to_plain(x);
    if plain == 0.0 {
        return plain;
    }
    let scale = 10_f64.powf(12.0 - plain.abs().log10().ceil()); // 12 digits
    let round = (plain * scale).round() / scale;
    if info.to_host(round) == x { round } else { plain }
}

/// What is saved besides the values
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Extra {
    /// The size of the window, if the user changed it
    pub zoom: Option<f32>,
    /// Which sound it is, and whether a knob has moved since. None for the default
    pub sound: Option<(Sound, bool)>,
    /// All numbers of [[saved]] in a row, if the product has any
    pub saved: Option<Vec<f32>>,
    /// What is in each [[file]]. Empty if the product has none
    pub files: Vec<Option<Place>>,
}

/// One after the other, without those where no file was chosen: the id and the place, each ending in 0, the size, and the fingerprint (only zeros if it is not known)
fn places_to_bytes(info: &PluginInfo, all: &[Option<Place>]) -> Vec<u8> {
    let mut out = Vec::new();
    for (one, place) in info.files.iter().zip(all).filter_map(|(one, place)| Some((one, place.as_ref()?))) {
        for text in [one.id.as_bytes(), &path_to_bytes(&place.path)] {
            out.extend(text.iter().filter(|byte| **byte != 0));
            out.push(0);
        }
        out.extend_from_slice(&place.size.to_le_bytes());
        out.extend_from_slice(&place.print.unwrap_or_default());
    }
    out
}
/// On Linux a name can be any bytes, and they come back as they were
fn path_to_bytes(path: &Path) -> Vec<u8> {
    #[cfg(unix)]
    return std::os::unix::ffi::OsStrExt::as_bytes(path.as_os_str()).to_vec();
    #[cfg(not(unix))]
    path.to_string_lossy().into_owned().into_bytes()
}
fn path_from_bytes(bytes: &[u8]) -> PathBuf {
    #[cfg(unix)]
    return PathBuf::from(<std::ffi::OsStr as std::os::unix::ffi::OsStrExt>::from_bytes(bytes));
    #[cfg(not(unix))]
    PathBuf::from(String::from_utf8_lossy(bytes).into_owned())
}
/// Those the product does not have are skipped. None if it is cut short
fn places_from_bytes(info: &PluginInfo, mut body: &[u8]) -> Option<Vec<Option<Place>>> {
    let mut all = vec![None; info.files.len()];
    fn text<'a>(body: &mut &'a [u8]) -> Option<&'a [u8]> {
        let (text, rest) = body.split_at_checked(body.iter().position(|byte| *byte == 0)?)?;
        *body = &rest[1..];
        Some(text)
    }
    while !body.is_empty() {
        let (id, path) = (text(&mut body)?, text(&mut body)?);
        let (size, rest) = body.split_first_chunk()?;
        let (print, rest) = rest.split_first_chunk::<32>()?;
        if let Some(i) = info.files.iter().position(|one| one.id.as_bytes() == id) {
            all[i] = Some(Place { path: path_from_bytes(path), size: u64::from_le_bytes(*size), print: Some(*print).filter(|print| *print != [0; 32]) });
        }
        body = rest;
    }
    Some(all)
}

/// One after the other: the id, ending in 0, the count, and the numbers
fn shelves_to_bytes(info: &PluginInfo, mut all: &[f32]) -> Vec<u8> {
    let mut out = Vec::new();
    for one in info.saved {
        let (own, rest) = all.split_at(one.count);
        out.extend_from_slice(one.id.as_bytes());
        out.push(0);
        out.extend_from_slice(&(one.count as u32).to_le_bytes());
        own.iter().for_each(|x| out.extend_from_slice(&x.to_le_bytes()));
        all = rest;
    }
    out
}
/// Rows the product does not have, or of another length, are skipped, and what is missing gets its default. None if it is cut short
fn shelves_from_bytes(info: &PluginInfo, mut body: &[u8]) -> Option<Vec<f32>> {
    let mut all = defaults(info.saved);
    while !body.is_empty() {
        let end = body.iter().position(|byte| *byte == 0)?;
        let (count, rest) = body[end + 1..].split_first_chunk()?;
        let (numbers, rest) = rest.split_at_checked((u32::from_le_bytes(*count) as usize).checked_mul(4)?)?;
        let (id, mut at) = (&body[..end], 0);
        for one in info.saved {
            if one.id.as_bytes() == id && one.count * 4 == numbers.len() {
                for (to, x) in all[at..].iter_mut().zip(numbers.as_chunks().0) {
                    *to = Some(f32::from_le_bytes(*x)).filter(|x| x.is_finite()).unwrap_or(one.default);
                }
            }
            at += one.count;
        }
        body = rest;
    }
    Some(all)
}

pub(crate) fn save_state(info: &PluginInfo, host_values: impl Fn(usize) -> f64, extra: &Extra) -> Vec<u8> {
    let mut chunks = Vec::new();
    chunk(&mut chunks, b"INFO", &[info.id.to_bytes_with_nul(), info.version.to_bytes_with_nul()].concat());
    let mut params = (info.params.len() as u32).to_le_bytes().to_vec();
    for (i, p) in info.params.iter().enumerate() {
        params.extend_from_slice(&p.n.to_le_bytes());
        params.extend_from_slice(&saved_plain(p, host_values(i)).to_le_bytes());
    }
    chunk(&mut chunks, b"PARM", &params);
    if let Some(zoom) = extra.zoom {
        chunk(&mut chunks, b"VIEW", &zoom.to_le_bytes());
    }
    if let Some((sound, changed)) = &extra.sound {
        chunk(&mut chunks, b"NAME", &sound.to_bytes(*changed));
    }
    if let Some(all) = &extra.saved {
        chunk(&mut chunks, b"SAVE", &shelves_to_bytes(info, all));
    }
    if !info.files.is_empty() {
        chunk(&mut chunks, b"FILE", &places_to_bytes(info, &extra.files));
    }
    [&MARK[..], &FORMAT.to_le_bytes(), &(chunks.len() as u32).to_le_bytes(), &chunks].concat()
}

/// Checks everything and returns the row of host values and the rest. None if anything is wrong
pub(crate) fn load_state(info: &PluginInfo, data: &[u8]) -> Option<(Vec<f64>, Extra)> {
    let (head, mut rest) = data.split_first_chunk()?;
    if size_of_state(head)? != data.len() {
        return None;
    }
    let mut values: Vec<f64> = info.params.iter().map(ParamInfo::default_host).collect();
    let (mut found, mut extra) = (false, Extra::default());
    while !rest.is_empty() {
        let (head, after) = rest.split_first_chunk::<CHUNK_HEAD>()?;
        let (kind, len, sum) = (&head[..4], &head[4..8], &head[8..]);
        let (body, next) = after.split_at_checked(u32::from_le_bytes(len.try_into().ok()?) as usize)?;
        if crc32(&[kind, len, body]).to_le_bytes() != sum {
            return None;
        }
        match kind {
            // does not read data saved by other products
            b"INFO" if !body.starts_with(info.id.to_bytes_with_nul()) => return None,
            b"PARM" => {
                let (count, body) = body.split_first_chunk()?;
                let (params, []) = body.as_chunks::<12>() else { return None };
                if params.len() != u32::from_le_bytes(*count) as usize {
                    return None;
                }
                found = true;
                for param in params {
                    let (n, plain) = param.split_first_chunk()?;
                    let n = u32::from_le_bytes(*n);
                    let plain = f64::from_le_bytes(plain.try_into().ok()?);
                    if let Some(i) = info.params.iter().position(|p| p.n == n) {
                        values[i] = info.params[i].to_host(plain);
                    }
                }
            }
            b"VIEW" => extra.zoom = Some(f32::from_le_bytes(body.try_into().ok()?)).filter(|zoom| zoom.is_finite() && *zoom > 0.0),
            b"NAME" => extra.sound = Sound::from_bytes(body),
            b"SAVE" => extra.saved = Some(shelves_from_bytes(info, body)?),
            b"FILE" => extra.files = places_from_bytes(info, body)?,
            _ => {}
        }
        rest = next;
    }
    found.then_some((values, extra))
}
