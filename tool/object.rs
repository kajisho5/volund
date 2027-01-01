//! Gives the names in an object file (what a compiler of C makes) a beginning of their own, so that several products fit into one file
//! (docs/spec.md, chapter 13). Reads and changes the forms of Linux (ELF), macOS (Mach-O) and Windows (COFF), all of 64 bits

use std::collections::BTreeSet;

/// One entry in the list of names, which other files can use
struct Entry {
    at: usize, // where the entry is
    name: Vec<u8>,
    here: bool, // is it made in this file, or only used?
}

enum Form {
    Elf { table: usize },                            // where the section with the texts is described
    Mach { command: usize },                         // where the list of names is described
    Coff { first: usize, count: usize, big: bool }, // the list of names, which the texts follow
}

/// An object file whose names can be changed
pub struct Object<'a> {
    data: &'a [u8],
    form: Form,
    texts: &'a [u8],
    entries: Vec<Entry>,
}

fn number(data: &[u8], at: usize, wide: usize) -> Option<usize> {
    let bytes = data.get(at..at.checked_add(wide)?)?;
    bytes.iter().rev().try_fold(0_usize, |sum, byte| sum.checked_mul(256)?.checked_add(usize::from(*byte)))
}
fn part(data: &[u8], from: usize, long: usize) -> Option<&[u8]> {
    data.get(from..from.checked_add(long)?)
}
fn text(texts: &[u8], at: usize) -> Option<Vec<u8>> {
    texts.get(at..)?.split(|byte| *byte == 0).next().map(<[u8]>::to_vec)
}

impl<'a> Object<'a> {
    /// None if it is something else: a library, a program, or what a compiler leaves for the linker to compile
    pub fn read(data: &'a [u8]) -> Option<Self> {
        let start = data.get(..20)?;
        match start {
            [0x7f, b'E', b'L', b'F', 2, 1, .., _, _] if number(data, 16, 2) == Some(1) => Self::elf(data),
            [0xcf, 0xfa, 0xed, 0xfe, ..] if number(data, 12, 4) == Some(1) => Self::mach(data),
            [0x64, 0x86, ..] | [0x64, 0xaa, ..] if number(data, 16, 2) == Some(0) => Self::coff(data, 8, 12, false),
            [0, 0, 0xff, 0xff, 2, 0, 0x64, 0x86 | 0xaa, ..] => Self::coff(data, 48, 52, true),
            _ => None,
        }
    }

    fn elf(data: &'a [u8]) -> Option<Self> {
        let sections = number(data, 40, 8)?;
        let count = match number(data, 60, 2)? {
            0 => number(data, sections.checked_add(32)?, 8)?, // too many for its place
            count => count,
        };
        let head = |i: usize| i.checked_mul(64)?.checked_add(sections);
        let of = |i: usize| (i < count).then(|| head(i)).flatten().and_then(|at| part(data, at, 64));
        let list = (0..count).map_while(of).find(|section| number(section, 4, 4) == Some(2))?;
        let table = number(list, 40, 4)?;
        let whole = |section: &[u8]| part(data, number(section, 24, 8)?, number(section, 32, 8)?);
        let texts = whole(of(table)?)?;
        let start = number(list, 24, 8)?;
        let one = |(i, entry): (usize, &[u8; 24])| {
            let is_shared = matches!(entry[4] >> 4, 1 | 2 | 10); // global, weak, unique
            is_shared.then(|| Some(Entry { at: start + i * 24, name: text(texts, number(entry, 0, 4)?)?, here: entry[6..8] != [0, 0] }))
        };
        let entries = whole(list)?.as_chunks::<24>().0.iter().enumerate().filter_map(one).collect::<Option<_>>()?;
        Some(Object { data, form: Form::Elf { table: head(table)? }, texts, entries })
    }

    fn mach(data: &'a [u8]) -> Option<Self> {
        let mut command = 32;
        for _ in 0..number(data, 16, 4)? {
            if number(data, command, 4)? == 2 {
                break;
            }
            command = command.checked_add(number(data, command + 4, 4)?.max(8))?;
        }
        if number(data, command, 4)? != 2 {
            return None;
        }
        let [start, count, from, long] = [8, 12, 16, 20].map(|at| number(data, command + at, 4));
        let (start, texts) = (start?, part(data, from?, long?)?);
        let one = |(i, entry): (usize, &[u8; 16])| {
            let is_shared = entry[4] & 0xe0 == 0 && entry[4] & 1 == 1; // not for the debugger, and seen from outside
            let here = entry[4] & 0x0e != 0 || entry[8..] != [0; 8]; // a size without a place: room that the linker makes
            is_shared.then(|| Some(Entry { at: start + i * 16, name: text(texts, number(entry, 0, 4)?)?, here }))
        };
        let entries = part(data, start, count?.checked_mul(16)?)?.as_chunks::<16>().0.iter().enumerate().filter_map(one).collect::<Option<_>>()?;
        Some(Object { data, form: Form::Mach { command }, texts, entries })
    }

    fn coff(data: &'a [u8], at: usize, count_at: usize, big: bool) -> Option<Self> {
        let (first, count, long) = (number(data, at, 4)?, number(data, count_at, 4)?, if big { 20 } else { 18 });
        let list = part(data, first, count.checked_mul(long)?)?;
        let after = first + list.len();
        let texts = part(data, after, number(data, after, 4)?.max(4))?; // its length counts itself
        let (mut entries, mut i) = (Vec::new(), 0);
        while i < count {
            let entry = part(list, i * long, long)?;
            let (section, rest) = entry[12..].split_at(if big { 4 } else { 2 });
            let (kind, more) = (rest[2], rest[3]); // after the type, and how many entries belong to this one
            if matches!(kind, 2 | 105) {
                let name = if entry[..4] == [0; 4] { text(texts, number(entry, 4, 4)?)? } else { text(&entry[..8], 0)? };
                // a weak one has its body under another name. Without a section, a value is the size of room that the linker makes
                let here = kind == 105 || section.iter().any(|byte| *byte != 0) || entry[8..12] != [0; 4];
                entries.push(Entry { at: first + i * long, name, here });
            }
            i += 1 + usize::from(more);
        }
        Some(Object { data, form: Form::Coff { first, count, big }, texts, entries })
    }

    /// The names that are made here
    pub fn names(&self) -> impl Iterator<Item = &[u8]> {
        self.entries.iter().filter(|entry| entry.here).map(|entry| &*entry.name)
    }

    /// How C writes this name here
    pub fn plain<'b>(&self, name: &'b [u8]) -> &'b [u8] {
        if matches!(self.form, Form::Mach { .. }) { name.strip_prefix(b"_").unwrap_or(name) } else { name }
    }

    /// The same file with `front` before each of these names, whether they are made or used here. None if it gets too large for its form
    pub fn renamed(&self, names: &BTreeSet<Vec<u8>>, front: &str) -> Option<Vec<u8>> {
        let (mut data, mut texts) = (self.data.to_vec(), self.texts.to_vec());
        for entry in self.entries.iter().filter(|entry| names.contains(&entry.name)) {
            let place = u32::try_from(texts.len()).ok()?.to_le_bytes();
            let plain = self.plain(&entry.name);
            texts.extend(&entry.name[..entry.name.len() - plain.len()]);
            texts.extend(front.bytes().chain(plain.iter().copied()).chain([0]));
            match self.form {
                Form::Coff { .. } => data[entry.at..][..8].copy_from_slice(&[[0; 4], place].concat()),
                _ => data[entry.at..][..4].copy_from_slice(&place),
            }
        }
        let long = u32::try_from(texts.len()).ok()?;
        match self.form {
            Form::Elf { table } => {
                let place = data.len() as u64;
                data[table + 24..][..8].copy_from_slice(&place.to_le_bytes());
                data[table + 32..][..8].copy_from_slice(&u64::from(long).to_le_bytes());
            }
            Form::Mach { command } => {
                data.resize(data.len().next_multiple_of(8), 0);
                let place = u32::try_from(data.len()).ok()?;
                data[command + 16..][..8].copy_from_slice(&[place.to_le_bytes(), long.to_le_bytes()].concat());
            }
            // the texts have to come right after the list, so both move to the end
            Form::Coff { first, count, big } => {
                texts[..4].copy_from_slice(&long.to_le_bytes());
                let list = data[first..][..count * if big { 20 } else { 18 }].to_vec();
                let place = u32::try_from(data.len()).ok()?;
                data[if big { 48 } else { 8 }..][..4].copy_from_slice(&place.to_le_bytes());
                data.extend(list);
            }
        }
        data.extend(texts);
        Some(data)
    }
}
