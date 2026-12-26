//! Gives every name in a static library the front `volund_` (docs/spec.md, chapter 24).
//!
//! What a static library defines is visible to the whole program it is linked into. VOLUND brings its own `sin`, `pow` and so on, and the standard
//! library of Rust brings hundreds of names more. Left as they are, the program would compute with VOLUND's `sin` from then on, and two libraries
//! written in Rust would be in each other's way. So the names are changed inside the object files. A name that this library only uses but does not have
//! (`malloc` and so on) stays as it is.
//!
//! An archive is a row of object files. In each, the table of names holds places in one block of text, so new names only have to be added
//! at its end. The three forms (ELF for Linux, COFF for Windows, Mach-O for macOS) are read here, so no other tool is needed and any computer will do

use std::collections::{BTreeMap, BTreeSet};

pub const FRONT: &str = "volund_";
const MARK: &[u8] = b"!<arch>\n";

/// Something in the file is not as it should be
type Odd = String;

/// The name that a name gets. macOS puts _ in front of the names of C
fn fronted(name: &str, form: Form) -> String {
    match (form, name.strip_prefix('_')) {
        _ if is_ours(name, form) => name.to_string(),
        (Form::Mach, Some(plain)) => format!("_{FRONT}{plain}"),
        _ => format!("{FRONT}{name}"),
    }
}
fn is_ours(name: &str, form: Form) -> bool {
    let plain = if form == Form::Mach { name.strip_prefix('_').unwrap_or(name) } else { name };
    plain.starts_with(FRONT)
}

/// The static library with only the names that begin with `volund_`, made from the one that rustc made.
/// Files that nothing in it needs are left out
pub fn fronted_library(library: &[u8]) -> Result<Vec<u8>, Odd> {
    let files: Vec<File> = members(library)?.into_iter().map(File::read).collect::<Result<_, _>>()?;
    let form = files.first().ok_or("there is nothing in it")?.form;
    // who has which name
    let mut owner: BTreeMap<&str, usize> = BTreeMap::new();
    for (i, file) in files.iter().enumerate() {
        for name in file.names.iter().filter(|name| name.is_here) {
            owner.entry(&name.text).or_insert(i);
        }
    }
    // start from the functions of the header, and take what they use, and what that uses
    let mut needed: BTreeSet<usize> = BTreeSet::new();
    let mut next: Vec<usize> = owner.iter().filter(|(name, _)| is_ours(name, form)).map(|(_, i)| *i).collect();
    while let Some(i) = next.pop() {
        if needed.insert(i) {
            next.extend(files[i].names.iter().filter_map(|name| owner.get(&*name.text)));
        }
    }
    // the name of a function in a DLL is also what Windows looks for in the DLL
    let new = |name: &str, file: &File| if file.object.is_some() { fronted(name, form) } else { name.to_string() };
    let changed = |name: &str| owner.get(name).map(|i| new(name, &files[*i])).filter(|new| new != name);
    let mut out = Vec::new();
    for file in needed.into_iter().map(|i| &files[i]) {
        let names = file.names.iter().filter(|name| name.is_here).map(|name| new(&name.text, file)).collect();
        out.push((if let Some(object) = &file.object { object.renamed(file, changed)? } else { file.data.to_vec() }, names));
    }
    Ok(written(form, &out))
}

/// The names that a static library shows and does not have, in alphabetical order: (shown, missing)
pub fn names(library: &[u8]) -> Result<(BTreeSet<String>, BTreeSet<String>), Odd> {
    let (mut shown, mut used) = (BTreeSet::new(), BTreeSet::new());
    for member in members(library)? {
        for name in File::read(member)?.names {
            if name.is_here { &mut shown } else { &mut used }.insert(name.text);
        }
    }
    let missing = used.difference(&shown).cloned().collect();
    Ok((shown, missing))
}

// ---- Numbers inside a file ----

/// Little-endian, `N` bytes
fn number<const N: usize>(data: &[u8], at: usize) -> Result<u64, Odd> {
    Ok(part(data, at, N)?.iter().rev().fold(0, |sum, byte| sum << 8 | u64::from(*byte)))
}
/// A number that says where something is or how much there is of it, so it cannot be larger than the whole
fn place<const N: usize>(data: &[u8], at: usize) -> Result<usize, Odd> {
    let value = usize::try_from(number::<N>(data, at)?).ok().filter(|value| *value <= data.len());
    value.ok_or_else(|| format!("the place at {at} is outside"))
}
fn put<const N: usize>(data: &mut [u8], at: usize, value: usize) -> Result<(), Odd> {
    let bytes = (value as u64).to_le_bytes();
    if bytes[N..].iter().any(|byte| *byte != 0) {
        return Err("the library is too large".to_string());
    }
    data.get_mut(at..at + N).ok_or("it is too short")?.copy_from_slice(&bytes[..N]);
    Ok(())
}
fn part(data: &[u8], at: usize, long: usize) -> Result<&[u8], Odd> {
    data.get(at..at.saturating_add(long)).ok_or_else(|| format!("it ends before {at} + {long}"))
}
/// The text up to the 0
fn text(data: &[u8], at: usize) -> Result<String, Odd> {
    let rest = data.get(at..).ok_or("a name is outside")?;
    let long = rest.iter().position(|byte| *byte == 0).unwrap_or(rest.len());
    String::from_utf8(rest[..long].to_vec()).map_err(|_| "a name is not text".to_string())
}

// ---- Object files ----

#[derive(Clone, Copy, Debug, PartialEq)]
enum Form {
    Elf,
    Coff,
    Mach,
}
/// A name that can be seen from other files
struct Name {
    text: String,
    is_here: bool, // is the thing itself in this file, too?
    at: usize,     // the place of its row in the table
}
struct File<'a> {
    data: &'a [u8],
    names: Vec<Name>,
    form: Form,
    object: Option<Object>, // None for a file that only says in which DLL a function is
}
/// Where the table of names and its block of text are
struct Object {
    table: usize,
    rows: usize,
    each: usize, // the size of one row
    texts: usize,
    texts_long: usize,
    note: usize, // the place that says where the block of text is (in COFF, where the table is, because the text comes right after it)
}

impl<'a> File<'a> {
    fn read(data: &'a [u8]) -> Result<Self, Odd> {
        match data {
            [0x7f, b'E', b'L', b'F', 2, 1, ..] => Self::elf(data),
            [0xcf, 0xfa, 0xed, 0xfe, ..] => Self::mach(data),
            [0x64, 0x86 | 0xaa, ..] => Self::coff(data),
            [0, 0, 0xff, 0xff, 0, 0, ..] => Self::import(data),
            _ => Err("it holds a file that is not an object file".to_string()),
        }
    }

    fn elf(data: &'a [u8]) -> Result<Self, Odd> {
        let (heads, each, count) = (place::<8>(data, 40)?, place::<2>(data, 58)?, place::<2>(data, 60)?);
        let section = |i: usize| heads + i * each;
        for i in 0..count {
            const TABLE: u64 = 2;
            if number::<4>(data, section(i) + 4)? != TABLE {
                continue;
            }
            let (table, long, link) = (place::<8>(data, section(i) + 24)?, place::<8>(data, section(i) + 32)?, place::<4>(data, section(i) + 40)?);
            let (texts, texts_long) = (place::<8>(data, section(link) + 24)?, place::<8>(data, section(link) + 32)?);
            let object = Object { table, rows: long / 24, each: 24, texts, texts_long, note: section(link) };
            let words = part(data, texts, texts_long)?;
            let mut names = Vec::new();
            for at in (table..table + long).step_by(24) {
                let (kind, home) = (number::<1>(data, at + 4)?, number::<2>(data, at + 6)?);
                if kind >> 4 != 0 {
                    names.push(Name { text: text(words, place::<4>(data, at)?)?, is_here: home != 0, at });
                }
            }
            return Ok(File { data, names, form: Form::Elf, object: Some(object) });
        }
        Err("a file has no table of names".to_string())
    }

    fn mach(data: &'a [u8]) -> Result<Self, Odd> {
        let mut at = 32;
        for _ in 0..number::<4>(data, 16)? {
            const TABLE: u64 = 2;
            if number::<4>(data, at)? != TABLE {
                at += place::<4>(data, at + 4)?.max(8);
                continue;
            }
            let [table, rows, texts, texts_long] = [place::<4>(data, at + 8)?, place::<4>(data, at + 12)?, place::<4>(data, at + 16)?, place::<4>(data, at + 20)?];
            let words = part(data, texts, texts_long)?;
            let mut names = Vec::new();
            for row in 0..rows {
                let at = table + 16 * row;
                let kind = number::<1>(data, at + 4)?;
                let (is_debug, is_open, home) = (kind & 0xe0 != 0, kind & 1 != 0, kind & 0x0e);
                if is_open && !is_debug {
                    let is_common = home == 0 && number::<8>(data, at + 8)? != 0;
                    names.push(Name { text: text(words, place::<4>(data, at)?)?, is_here: home != 0 || is_common, at });
                }
            }
            return Ok(File { data, names, form: Form::Mach, object: Some(Object { table, rows, each: 16, texts, texts_long, note: at + 16 }) });
        }
        Err("a file has no table of names".to_string())
    }

    fn coff(data: &'a [u8]) -> Result<Self, Odd> {
        let (note, each) = (8, 18);
        let (table, rows) = (place::<4>(data, note)?, place::<4>(data, note + 4)?);
        let texts = table + rows * each;
        let texts_long = place::<4>(data, texts)?;
        let words = part(data, texts, texts_long)?;
        let (mut names, mut row) = (Vec::new(), 0);
        while row < rows {
            let at = table + row * each;
            let (home, class) = (number::<2>(data, at + 12)?, number::<1>(data, at + 16)?);
            const OPEN: u64 = 2;
            const WEAK: u64 = 105; // there is another one in this file that takes its place
            if class == OPEN || class == WEAK {
                let name = if number::<4>(data, at)? == 0 { text(words, place::<4>(data, at + 4)?)? } else { text(part(data, at, 8)?, 0)? };
                names.push(Name { text: name, is_here: home != 0 || class == WEAK || number::<4>(data, at + 8)? != 0, at });
            }
            row += 1 + place::<1>(data, at + 17)?;
        }
        Ok(File { data, names, form: Form::Coff, object: Some(Object { table, rows, each, texts, texts_long, note }) })
    }

    /// Windows: the name of a function and the name of the DLL that has it, and nothing else. The standard library of Rust brings one
    fn import(data: &'a [u8]) -> Result<Self, Odd> {
        let name = text(data, 20)?;
        let names = [format!("__imp_{name}"), name].map(|text| Name { text, is_here: true, at: 0 });
        Ok(File { data, names: names.into(), form: Form::Coff, object: None })
    }
}

impl Object {
    /// The file with other names. The new block of text goes to the end: the old one, then the new names
    fn renamed(&self, file: &File, changed: impl Fn(&str) -> Option<String>) -> Result<Vec<u8>, Odd> {
        let mut data = file.data.to_vec();
        let mut words = part(&data, self.texts, self.texts_long)?.to_vec();
        for name in &file.names {
            let Some(new) = changed(&name.text) else { continue };
            if file.form == Form::Coff {
                put::<4>(&mut data, name.at, 0)?;
                put::<4>(&mut data, name.at + 4, words.len())?;
            } else {
                put::<4>(&mut data, name.at, words.len())?;
            }
            words.extend(new.bytes().chain([0]));
        }
        match file.form {
            Form::Coff => {
                // the text always comes right after the table, so the table moves as well
                let table = part(&data, self.table, self.rows * self.each)?.to_vec();
                if self.texts + self.texts_long == data.len() {
                    data.truncate(self.table);
                }
                data.resize(data.len().next_multiple_of(4), 0);
                let at = data.len();
                put::<4>(&mut data, self.note, at)?;
                let long = words.len();
                put::<4>(&mut words, 0, long)?;
                data.extend(table);
            }
            Form::Elf => {
                let at = data.len();
                put::<8>(&mut data, self.note + 24, at)?;
                put::<8>(&mut data, self.note + 32, words.len())?;
            }
            Form::Mach => {
                if self.texts + self.texts_long == data.len() {
                    data.truncate(self.texts);
                }
                let at = data.len();
                words.resize(words.len().next_multiple_of(8), 0);
                put::<4>(&mut data, self.note, at)?;
                put::<4>(&mut data, self.note + 4, words.len())?;
            }
        }
        data.extend(words);
        Ok(data)
    }
}

// ---- The archive ----

/// The files in it, without the tables of the archive itself
fn members(library: &[u8]) -> Result<Vec<&[u8]>, Odd> {
    let mut files = Vec::new();
    let mut at = MARK.len();
    if !library.starts_with(MARK) {
        return Err("it is not a static library".to_string());
    }
    while at < library.len() {
        let head = part(library, at, 60)?;
        let word = |from: usize, to: usize| std::str::from_utf8(&head[from..to]).unwrap_or_default().trim_end();
        let long: usize = word(48, 58).parse().map_err(|_| format!("the length at {at} is not a number"))?;
        let mut data = part(library, at + 60, long)?;
        let mut name = word(0, 16).to_string();
        // macOS writes a long name in front of the contents
        if let Some(count) = name.strip_prefix("#1/") {
            let count = count.parse().map_err(|_| format!("the name at {at} has no length"))?;
            name = text(part(data, 0, count)?, 0)?;
            data = &data[count..];
        }
        if !matches!(&*name, "/" | "//" | "/SYM64/") && !name.starts_with("__.SYMDEF") {
            files.push(data);
        }
        at += 60 + long.next_multiple_of(2);
    }
    Ok(files)
}

/// One entry. In the form for macOS, the contents begin at a multiple of 8
fn entry(name: &str, data: &[u8], form: Form) -> Vec<u8> {
    let is_mach = form == Form::Mach;
    let (long, name, more) = if is_mach { (12 + data.len().next_multiple_of(8), "#1/12".to_string(), name) } else { (data.len(), name.to_string(), "") };
    let mut all = format!("{name:<16}{:<12}{:<6}{:<6}{:<8}{long:<10}`\n", 0, 0, 0, 644).into_bytes();
    if is_mach {
        let mut name = more.as_bytes().to_vec();
        name.resize(12, 0);
        all.extend(name);
    }
    all.extend(data);
    let fill = if is_mach { all.len().next_multiple_of(4) + if all.len().next_multiple_of(4) % 8 == 0 { 0 } else { 4 } } else { all.len().next_multiple_of(2) };
    all.resize(fill, if is_mach { 0 } else { b'\n' });
    all
}

/// An archive of these files, each with the names it shows. In front is the table for finding a file by a name
fn written(form: Form, files: &[(Vec<u8>, Vec<String>)]) -> Vec<u8> {
    let bodies: Vec<Vec<u8>> = files.iter().enumerate().map(|(i, (data, _))| entry(&if form == Form::Mach { format!("volund{i:04}.o") } else { format!("volund-{i}.o/") }, data, form)).collect();
    // (name, which file)
    let mut names: Vec<(&str, usize)> = files.iter().enumerate().flat_map(|(i, (_, names))| names.iter().map(move |name| (name.as_str(), i))).collect();
    // the places depend on the length of the tables, but the length of the tables does not depend on the places
    let long = tables(form, &names, &vec![0; files.len()]).len();
    let starts: Vec<usize> = bodies.iter().scan(MARK.len() + long, |at, body| Some(std::mem::replace(at, *at + body.len()))).collect();
    names.sort_by_key(|name| name.1);
    [MARK.to_vec(), tables(form, &names, &starts)].into_iter().chain(bodies).collect::<Vec<_>>().concat()
}

fn tables(form: Form, names: &[(&str, usize)], starts: &[usize]) -> Vec<u8> {
    let joined = |names: &[(&str, usize)]| names.iter().flat_map(|(name, _)| name.bytes().chain([0])).collect::<Vec<u8>>();
    if form == Form::Mach {
        let mut table = (8 * names.len() as u32).to_le_bytes().to_vec();
        let mut at = 0_u32;
        for (name, file) in names {
            table.extend([at, starts[*file] as u32].into_iter().flat_map(u32::to_le_bytes));
            at += name.len() as u32 + 1;
        }
        let mut words = joined(names);
        words.resize(words.len().next_multiple_of(8), 0);
        table.extend((words.len() as u32).to_le_bytes());
        table.extend(words);
        return entry("__.SYMDEF", &table, form);
    }
    let places = names.iter().map(|(_, file)| starts[*file] as u32);
    let mut first: Vec<u8> = [names.len() as u32].into_iter().chain(places).flat_map(u32::to_be_bytes).collect();
    first.extend(joined(names));
    let mut all = entry("/", &first, form);
    if form == Form::Coff {
        // Windows wants a second one, in the order of the alphabet
        let mut sorted = names.to_vec();
        sorted.sort_unstable();
        let counted = |count: usize| (count as u32).to_le_bytes();
        let mut second = counted(starts.len()).to_vec();
        second.extend(starts.iter().flat_map(|at| counted(*at)));
        second.extend(counted(sorted.len()));
        second.extend(sorted.iter().flat_map(|(_, file)| (*file as u16 + 1).to_le_bytes()));
        second.extend(joined(&sorted));
        all.extend(entry("/", &second, form));
    }
    all
}
