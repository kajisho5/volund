//! Letters that the typeface of VOLUND lacks, taken from the typefaces of the computer: Japanese, Chinese, Korean, Greek and others.
//! It reads the font files (TrueType and OpenType) by itself, so nothing of the OS is needed but the files, and every OS goes the same way.
//! It reads only the parts it needs. Whatever is wrong in a file, the answer is "not there", and the next file is asked

use crate::view::font::{Contour, Glyph, Knot, Segment};
use std::fs::{self, File};
use std::io::{Cursor, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

/// Letters that fill a square. They are asked of the typefaces for East Asia first, and all others of the ordinary ones,
/// because the typefaces for East Asia have Greek and Russian letters too, but as wide as a square
fn is_square(c: char) -> bool {
    matches!(c as u32, 0x1100..=0x11ff | 0x2e80..=0x9fff | 0xa960..=0xa97f | 0xac00..=0xd7ff | 0xf900..=0xfaff | 0xfe30..=0xfe4f | 0xff00..=0xffef | 0x20000..=0x3ffff)
}

/// Letters whose shape depends on their neighbours, or that run from right to left. Drawn one by one they would be wrong, so they count as not there
fn is_joined(c: char) -> bool {
    matches!(c as u32, 0x0300..=0x036f | 0x0590..=0x109f | 0x1780..=0x18af | 0x1a00..=0x1cff | 0x200b..=0x200f | 0x202a..=0x202e | 0x2060..=0x206f | 0xfb1d..=0xfdff | 0xfe00..=0xfe2f | 0xfe70..=0xfeff)
}

/// Do Windows, macOS and the usual Linux come with a typeface that has this letter? The checks ask this, because they cannot see the computer of a user
pub(crate) fn is_expected(c: char) -> bool {
    !is_joined(c) && (is_square(c) || matches!(c as u32, 0x370..=0x3ff | 0x1f00..=0x1fff | 0x3000..=0x30ff))
}

/// Kana and the mark that makes them voiced, the parts of a syllable of Korean, Greek letters and their accents
pub(crate) fn join(letter: char, mark: char) -> Option<char> {
    const GREEK: &str = "αάεέηήιίοόυύωώΑΆΕΈΗΉΙΊΟΌΥΎΩΏ";
    let (c, m) = (letter as u32, mark as u32);
    let kana = if (0x30a1..=0x30f6).contains(&c) { c - 0x60 } else { c }; // katakana are in the same order as hiragana
    let whole = match m {
        0x301 if GREEK.contains(letter) => return GREEK.chars().skip_while(|&one| one != letter).nth(1).filter(|_| GREEK.chars().position(|one| one == letter).is_some_and(|i| i % 2 == 0)),
        0x308 => return [('ι', 'ϊ'), ('υ', 'ϋ')].iter().find(|pair| pair.0 == letter).map(|pair| pair.1),
        0x3099 if kana == 0x3046 => c + 0x4e, // from u to vu
        // ka to di are in pairs, tsu to do are in pairs after the small tsu, and ha to po are in threes
        0x3099 if ((0x304b..=0x3061).contains(&kana) && kana % 2 == 1) || ((0x3064..=0x3068).contains(&kana) && kana % 2 == 0) || ((0x306f..=0x307b).contains(&kana) && kana % 3 == 0) => c + 1,
        0x309a if (0x306f..=0x307b).contains(&kana) && kana % 3 == 0 => c + 2,
        0x1161..=0x1175 if (0x1100..=0x1112).contains(&c) => 0xac00 + ((c - 0x1100) * 21 + (m - 0x1161)) * 28,
        0x11a8..=0x11c2 if (0xac00..=0xd7a3).contains(&c) && (c - 0xac00).is_multiple_of(28) => c + (m - 0x11a7),
        _ => return None,
    };
    char::from_u32(whole)
}

// ---- The files ----

/// How well a file suits, by its name. Smaller is asked earlier. None is not used
fn rank(name: &str, square: bool) -> Option<usize> {
    const SQUARE: [&str; 22] = [
        "notosanscjkjp-regular", "notosanscjk-regular", "notosansjp-regular", "sourcehansansjp-regular", "sourcehansans-regular", "yugothm", "yugothr", "meiryo.", "ヒラ",
        "ipaexg", "ipagp", "takaopgothic", "vl-pgothic", "msgothic", "hiragino sans gb", "pingfang", "msyh.", "msjh.", "malgun.", "applesdgothicneo", "nanumgothic.", "wqy-",
    ];
    const OTHER: [&str; 12] = [
        "segoeui.", "helveticaneue.", "helvetica.", "notosans-regular", "liberationsans-regular", "dejavusans.", "arial.", "ubuntu-r", "cantarell-regular", "freesans.", "sfns.", "seguisym.",
    ];
    const LAST: [&str; 3] = ["arial unicode", "droidsansfallback", "unifont."];
    let place = |list: &[&str]| list.iter().position(|start| name.starts_with(start));
    let ends = [".ttf", ".otf", ".ttc"].iter().any(|end| name.ends_with(end));
    // The Japanese typeface of macOS has 10 files, from W0 (thin) to W9 (black)
    if !ends || (name.starts_with("ヒラ") && !name.contains("w3")) {
        return None;
    }
    let (first, second) = if square { (place(&SQUARE), place(&OTHER)) } else { (place(&OTHER), place(&SQUARE)) };
    first.or(second.map(|i| 100 + i)).or(place(&LAST).map(|i| 200 + i))
}

/// The folders where the OS and its users put typefaces
pub(crate) fn folders() -> Vec<PathBuf> {
    let var = |name: &str| std::env::var_os(name).filter(|value| !value.is_empty()).map(PathBuf::from);
    if cfg!(windows) {
        let own = var("LOCALAPPDATA").map(|home| home.join("Microsoft").join("Windows").join("Fonts"));
        return [Some(var("WINDIR").unwrap_or(r"C:\Windows".into()).join("Fonts")), own].into_iter().flatten().collect();
    }
    let home = var("HOME");
    if cfg!(target_os = "macos") {
        let own = home.map(|home| home.join("Library/Fonts"));
        return [Some("/System/Library/Fonts".into()), Some("/Library/Fonts".into()), own].into_iter().flatten().collect();
    }
    let data = var("XDG_DATA_HOME").or(home.as_ref().map(|home| home.join(".local/share"))).map(|data| data.join("fonts"));
    [Some("/usr/share/fonts".into()), Some("/usr/local/share/fonts".into()), data, home.map(|home| home.join(".fonts"))].into_iter().flatten().collect()
}

/// The files that can be used, in both orders: for square letters, and for the others
pub(crate) fn files(folders: &[PathBuf]) -> [Vec<PathBuf>; 2] {
    const DEEPEST: usize = 5;
    let mut found: [Vec<(usize, PathBuf)>; 2] = Default::default();
    let mut rest: Vec<(usize, PathBuf)> = folders.iter().map(|folder| (0, folder.clone())).collect();
    while let Some((depth, folder)) = rest.pop() {
        for one in fs::read_dir(folder).into_iter().flatten().flatten() {
            let path = one.path();
            let name = one.file_name().to_string_lossy().to_ascii_lowercase();
            for (list, square) in found.iter_mut().zip([true, false]) {
                if let Some(rank) = rank(&name, square) {
                    let new = (rank, path.clone());
                    list.insert(list.partition_point(|one| *one < new), new);
                }
            }
            // a link to a folder is not followed, so that it cannot go round in circles
            if depth < DEEPEST && one.file_type().is_ok_and(|kind| kind.is_dir()) {
                rest.push((depth + 1, path));
            }
        }
    }
    found.map(|list| list.into_iter().map(|(_, path)| path).collect())
}

/// What has been looked up so far. The files are asked once for each letter, and only the shapes stay in memory, for as long as the plugin is loaded
struct Shelf {
    given: Vec<&'static [u8]>, // by the program that shows the window. Asked before the files, the newest first
    files: Option<[Vec<PathBuf>; 2]>,
    known: Vec<(char, Option<&'static Glyph>)>, // sorted
}
static SHELF: Mutex<Shelf> = Mutex::new(Shelf { given: Vec::new(), files: None, known: Vec::new() });

pub(crate) fn find(c: char) -> Option<&'static Glyph> {
    if is_joined(c) || c.is_control() {
        return None;
    }
    let mut shelf = SHELF.lock().unwrap_or_else(PoisonError::into_inner);
    let place = match shelf.known.binary_search_by_key(&c, |one| one.0) {
        Ok(at) => return shelf.known[at].1,
        Err(at) => at,
    };
    let given = shelf.given.iter().rev().find_map(|data| glyph(Cursor::new(data), c));
    let found = given.or_else(|| {
        let files = shelf.files.get_or_insert_with(|| files(&folders()));
        files[usize::from(!is_square(c))].iter().find_map(|path| read(path, c))
    });
    let found = found.map(|glyph| &*Box::leak(Box::new(glyph)));
    shelf.known.insert(place, (c, found));
    found
}

/// Adds a typeface that the program brings. false if it cannot be used
pub(crate) fn give(data: Vec<u8>) -> bool {
    if !Book::open(Cursor::new(&data)).is_some_and(|mut book| book.is_usable(data.len() as u64)) {
        return false;
    }
    let mut shelf = SHELF.lock().unwrap_or_else(PoisonError::into_inner);
    shelf.given.push(data.leak());
    shelf.known.clear(); // those that were not there may be there now
    true
}
fn read(path: &Path, c: char) -> Option<Glyph> {
    glyph(File::open(path).ok()?, c)
}
pub(crate) fn glyph(file: impl Read + Seek, c: char) -> Option<Glyph> {
    Book::open(file)?.glyph(c)
}

// ---- One file ----

/// A font file. It remembers only where things are
struct Book<R> {
    from: R,
    tables: Vec<([u8; 4], u64, u64)>, // name, place, length
}

/// Numbers in the file are written with the large end first
fn word(data: &[u8], at: usize) -> Option<u16> {
    data.get(at..at.checked_add(2)?).map(|two| u16::from_be_bytes([two[0], two[1]]))
}
fn long(data: &[u8], at: usize) -> Option<u32> {
    data.get(at..at.checked_add(4)?).map(|four| u32::from_be_bytes([four[0], four[1], four[2], four[3]]))
}
fn signed(data: &[u8], at: usize) -> Option<f32> {
    word(data, at).map(|x| f32::from(x as i16))
}

const MOST_BYTES: usize = 1 << 20; // for one read. The largest shapes have a few thousand
const MOST_SEGMENTS: usize = 20_000; // for one letter
const DEEPEST: usize = 10; // parts inside parts

impl<R: Read + Seek> Book<R> {
    /// Of the several typefaces in one file (.ttc), the first
    fn open(from: R) -> Option<Self> {
        let mut book = Book { from, tables: Vec::new() };
        let mut at = 0;
        let mut head = book.bytes(0, 16)?;
        if head.starts_with(b"ttcf") {
            at = long(&head, 12)?.into();
            head = book.bytes(at, 12)?;
        }
        let count = usize::from(word(&head, 4)?);
        let list = book.bytes(at + 12, count * 16)?;
        for one in list.as_chunks::<16>().0 {
            book.tables.push((*one.first_chunk()?, long(one, 8)?.into(), long(one, 12)?.into()));
        }
        Some(book)
    }

    fn bytes(&mut self, at: u64, len: usize) -> Option<Vec<u8>> {
        if len > MOST_BYTES {
            return None;
        }
        self.from.seek(SeekFrom::Start(at)).ok()?;
        let mut data = vec![0; len];
        self.from.read_exact(&mut data).ok()?;
        Some(data)
    }
    /// A part of a table. None if it goes past the end of that table
    fn part(&mut self, name: &[u8; 4], at: u64, len: usize) -> Option<Vec<u8>> {
        let (_, start, size) = *self.tables.iter().find(|table| &table.0 == name)?;
        if at.checked_add(len as u64)? > size {
            return None;
        }
        self.bytes(start.checked_add(at)?, len)
    }
    fn has(&self, name: &[u8; 4]) -> bool {
        self.tables.iter().any(|table| &table.0 == name)
    }

    /// Everything that `glyph` needs is there to the last byte, in a form that is known
    fn is_usable(&mut self, length: u64) -> bool {
        let is_whole = |name: &[u8; 4]| self.tables.iter().any(|(one, start, size)| one == name && *size > 0 && start + size <= length);
        [b"cmap", b"head", b"hhea", b"hmtx"].into_iter().all(is_whole) && (if self.has(b"glyf") { is_whole(b"glyf") && is_whole(b"loca") } else { is_whole(b"CFF ") }) && self.letters().is_some()
    }

    fn glyph(&mut self, c: char) -> Option<Glyph> {
        let id = self.number(c)?;
        let units = word(&self.part(b"head", 18, 2)?, 0).filter(|&units| units > 0)?;
        let mut pen = Pen::new(1000.0 / f32::from(units));
        if self.has(b"glyf") {
            self.curves(id, &mut pen, [1.0, 0.0, 0.0, 1.0, 0.0, 0.0], 0)?;
        } else {
            self.cubic(id, &mut pen)?;
        }
        let count = word(&self.part(b"hhea", 34, 2)?, 0)?.checked_sub(1)?;
        let advance = word(&self.part(b"hmtx", u64::from(id.min(count)) * 4, 2)?, 0)?;
        Some(Glyph::new(f32::from(advance) * pen.scale, pen.done()))
    }

    // ---- From the letter to the number of its shape (cmap) ----

    /// The list of letters to use: its place, and its form, which is 4 or 12
    fn letters(&mut self) -> Option<(u64, u16)> {
        let count = usize::from(word(&self.part(b"cmap", 2, 2)?, 0)?);
        let list = self.part(b"cmap", 4, count * 8)?;
        let mut found = None;
        for one in list.as_chunks::<8>().0 {
            // All of Unicode comes first, then the first 65,536
            let better = match (word(one, 0)?, word(one, 2)?) {
                (3, 10) | (0, 4 | 6) => 2,
                (3, 1) | (0, 0..=3) => 1,
                _ => continue,
            };
            if found.is_none_or(|(old, _)| better > old) {
                found = Some((better, u64::from(long(one, 4)?)));
            }
        }
        let (_, at) = found?;
        let form = word(&self.part(b"cmap", at, 2)?, 0)?;
        matches!(form, 4 | 12).then_some((at, form))
    }
    fn number(&mut self, c: char) -> Option<u16> {
        let id = match self.letters()? {
            (at, 4) => self.number_in_4(at, u16::try_from(c as u32).ok()?)?,
            (at, _) => self.number_in_12(at, c as u32)?,
        };
        (id > 0).then_some(id) // 0 is the shape for "not there"
    }
    fn number_in_4(&mut self, at: u64, c: u16) -> Option<u16> {
        let head = self.part(b"cmap", at, 14)?;
        let (size, twice) = (usize::from(word(&head, 2)?), usize::from(word(&head, 6)?));
        let data = self.part(b"cmap", at, size)?;
        let end = |i: usize| word(&data, 14 + i * 2);
        let i = (0..twice / 2).find(|&i| end(i).is_some_and(|end| end >= c))?;
        let start = word(&data, 16 + twice + i * 2)?;
        if start > c {
            return None;
        }
        let (shift, place) = (word(&data, 16 + twice * 2 + i * 2)?, 16 + twice * 3 + i * 2);
        let far = word(&data, place)?;
        if far == 0 {
            return Some(c.wrapping_add(shift));
        }
        let id = word(&data, place + usize::from(far) + usize::from(c - start) * 2)?;
        Some(if id == 0 { 0 } else { id.wrapping_add(shift) })
    }
    fn number_in_12(&mut self, at: u64, c: u32) -> Option<u16> {
        // It can be large, so only the rows on the way are read
        let (mut low, mut high) = (0, long(&self.part(b"cmap", at + 12, 4)?, 0)?);
        while low < high {
            let middle = low + (high - low) / 2;
            let row = self.part(b"cmap", at + 16 + u64::from(middle) * 12, 12)?;
            let (start, end) = (long(&row, 0)?, long(&row, 4)?);
            if c < start {
                high = middle;
            } else if c > end {
                low = middle + 1;
            } else {
                return u16::try_from(long(&row, 8)?.checked_add(c - start)?).ok();
            }
        }
        None
    }

    // ---- Shapes made of simple curves (glyf) ----

    /// `way` turns the places inside this shape into places in the letter: [xx, xy, yx, yy, dx, dy]
    fn curves(&mut self, id: u16, pen: &mut Pen, way: [f32; 6], depth: usize) -> Option<()> {
        if depth > DEEPEST {
            return None;
        }
        let is_long = word(&self.part(b"head", 50, 2)?, 0)? != 0;
        let (from, to) = if is_long {
            let two = self.part(b"loca", u64::from(id) * 4, 8)?;
            (u64::from(long(&two, 0)?), u64::from(long(&two, 4)?))
        } else {
            let two = self.part(b"loca", u64::from(id) * 2, 4)?;
            (u64::from(word(&two, 0)?) * 2, u64::from(word(&two, 2)?) * 2)
        };
        if from == to {
            return Some(()); // a space
        }
        let data = self.part(b"glyf", from, usize::try_from(to.checked_sub(from)?).ok()?)?;
        let count = word(&data, 0)? as i16;
        match usize::try_from(count) {
            Ok(count) => simple(&data, count, pen, way),
            Err(_) => self.put_together(&data, pen, way, depth),
        }
    }

    /// A shape made of other shapes, such as é
    fn put_together(&mut self, data: &[u8], pen: &mut Pen, way: [f32; 6], depth: usize) -> Option<()> {
        let mut at = 10;
        loop {
            pen.count += 1; // so that parts that hold no line come to an end, too
            if pen.count > MOST_SEGMENTS {
                return None;
            }
            let (flags, id) = (word(data, at)?, word(data, at + 2)?);
            at += 4;
            let is_place = flags & 2 != 0; // otherwise, points that have to meet. No typeface in use does that
            let byte = |at: usize| data.get(at).map(|&x| f32::from(x as i8));
            let (dx, dy) = if flags & 1 != 0 { (signed(data, at)?, signed(data, at + 2)?) } else { (byte(at)?, byte(at + 1)?) };
            at += if flags & 1 != 0 { 4 } else { 2 };
            let mut part = |count: usize| -> Option<[f32; 4]> {
                let mut to = [0.0; 4];
                for one in &mut to[..count] {
                    *one = signed(data, at)? / 16384.0;
                    at += 2;
                }
                Some(to)
            };
            let [xx, xy, yx, yy] = match flags & (0x08 | 0x40 | 0x80) {
                0x08 => part(1).map(|[s, ..]| [s, 0.0, 0.0, s])?,
                0x40 => part(2).map(|[x, y, ..]| [x, 0.0, 0.0, y])?,
                0x80 => part(4)?,
                _ => [1.0, 0.0, 0.0, 1.0],
            };
            let (dx, dy) = if is_place { (dx, dy) } else { (0.0, 0.0) };
            let [a, b, c, d, e, f] = way;
            let inner = [xx * a + xy * c, xx * b + xy * d, yx * a + yy * c, yx * b + yy * d, dx * a + dy * c + e, dx * b + dy * d + f];
            self.curves(id, pen, inner, depth + 1)?;
            if flags & 0x20 == 0 {
                return Some(());
            }
        }
    }

    // ---- Shapes made of cubic curves (CFF) ----

    fn cubic(&mut self, id: u16, pen: &mut Pen) -> Option<()> {
        let head = self.part(b"CFF ", 0, 4)?;
        let names = self.list(u64::from(head[2]))?;
        let tops = self.list(names.end)?;
        let strings = self.list(tops.end)?;
        let shared = self.list(strings.end)?;
        let top = Settings::read(&self.item(&tops, 0)?)?;
        let shapes = self.list(top.place(17)?)?;
        // In a large typeface the letters are divided into groups, each with small programs of its own
        let own = match top.place(1236) {
            Some(groups) => {
                let groups = self.list(groups)?;
                let group = self.group(top.place(1237)?, id)?;
                Settings::read(&self.item(&groups, group.into())?)?
            }
            None => top,
        };
        let own = match own.get(18) {
            Some(&[size, place]) if size > 0.0 && place > 0.0 => {
                let private = Settings::read(&self.part(b"CFF ", place as u64, size as usize)?)?;
                private.place(19).and_then(|inner| self.list(place as u64 + inner))
            }
            _ => None,
        };
        let code = self.item(&shapes, id.into())?;
        let mut run = Run { pen, stack: Vec::new(), at: [0.0; 2], stems: 0, has_width: false, steps: 0 };
        run.go(self, &code, [own.as_ref(), Some(&shared)], 0)?;
        Some(())
    }

    /// Where a list of items is
    fn list(&mut self, at: u64) -> Option<List> {
        let count = u32::from(word(&self.part(b"CFF ", at, 2)?, 0)?);
        if count == 0 {
            return Some(List { count, size: 0, places: at, items: at, end: at + 2 });
        }
        let size = self.part(b"CFF ", at + 2, 1)?[0];
        if !(1..=4).contains(&size) {
            return None;
        }
        let places = at + 3;
        let items = places + (u64::from(count) + 1) * u64::from(size) - 1; // places are counted from 1
        let mut list = List { count, size, places, items, end: 0 };
        list.end = items + self.place_in(&list, count)?;
        Some(list)
    }
    fn place_in(&mut self, list: &List, i: u32) -> Option<u64> {
        let data = self.part(b"CFF ", list.places + u64::from(i) * u64::from(list.size), list.size.into())?;
        Some(data.iter().fold(0, |sum, &x| sum << 8 | u64::from(x)))
    }
    fn item(&mut self, list: &List, i: u32) -> Option<Vec<u8>> {
        if i >= list.count {
            return None;
        }
        let (from, to) = (self.place_in(list, i)?, self.place_in(list, i + 1)?);
        self.part(b"CFF ", list.items + from, usize::try_from(to.checked_sub(from)?).ok()?)
    }
    /// Which group a shape belongs to (FDSelect)
    fn group(&mut self, at: u64, id: u16) -> Option<u8> {
        match self.part(b"CFF ", at, 1)?[0] {
            0 => self.part(b"CFF ", at + 1 + u64::from(id), 1).map(|one| one[0]),
            3 => {
                let count = usize::from(word(&self.part(b"CFF ", at + 1, 2)?, 0)?);
                let rows = self.part(b"CFF ", at + 3, count * 3)?;
                let mut group = None;
                for row in rows.as_chunks::<3>().0 {
                    if word(row, 0)? > id {
                        break;
                    }
                    group = Some(row[2]);
                }
                group
            }
            _ => None,
        }
    }
}

fn simple(data: &[u8], count: usize, pen: &mut Pen, way: [f32; 6]) -> Option<()> {
    if count == 0 {
        return Some(());
    }
    let ends: Vec<usize> = (0..count).map(|i| word(data, 10 + i * 2).map(usize::from)).collect::<Option<_>>()?;
    let points = ends.last()? + 1;
    let mut at = 10 + count * 2;
    at += 2 + usize::from(word(data, at)?); // the instructions for old screens are not used
    let mut flags = Vec::with_capacity(points);
    while flags.len() < points {
        let flag = *data.get(at)?;
        at += 1;
        let more = if flag & 8 != 0 { usize::from(*data.get(at)?) } else { 0 };
        at += usize::from(flag & 8 != 0);
        flags.extend(std::iter::repeat_n(flag, 1 + more));
    }
    let mut line = |short: u8, same: u8| -> Option<Vec<f32>> {
        let mut x = 0.0;
        flags[..points]
            .iter()
            .map(|flag| {
                if flag & short != 0 {
                    let step = f32::from(*data.get(at)?);
                    at += 1;
                    x += if flag & same != 0 { step } else { -step };
                } else if flag & same == 0 {
                    x += signed(data, at)?;
                    at += 2;
                }
                Some(x)
            })
            .collect()
    };
    let (xs, ys) = (line(2, 16)?, line(4, 32)?);
    let [a, b, c, d, e, f] = way;
    let point = |i: usize| ([xs[i] * a + ys[i] * c + e, xs[i] * b + ys[i] * d + f], flags[i] & 1 != 0);
    let half = |p: [f32; 2], q: [f32; 2]| [(p[0] + q[0]) * 0.5, (p[1] + q[1]) * 0.5];
    let mut first = 0;
    for end in ends {
        if end < first || end >= points {
            return None;
        }
        let ring: Vec<_> = (first..=end).map(point).collect();
        first = end + 1;
        // Between two control points there is a point on the line that is not written. It can start with one, too
        let start = ring.iter().position(|one| one.1);
        let from = start.map_or_else(|| half(ring[0].0, ring[ring.len() - 1].0), |i| ring[i].0);
        pen.start(from)?;
        let mut control: Option<[f32; 2]> = None;
        for i in 0..ring.len() {
            let (p, on) = ring[(i + start.map_or(0, |start| start + 1)) % ring.len()];
            match (control, on) {
                (None, true) => pen.line(p)?,
                (None, false) => control = Some(p),
                (Some(c), true) => {
                    pen.curve(c, p)?;
                    control = None;
                }
                (Some(c), false) => {
                    pen.curve(c, half(c, p))?;
                    control = Some(p);
                }
            }
        }
        if let Some(c) = control {
            pen.curve(c, from)?;
        }
    }
    Some(())
}

/// Items one after the other in CFF, with the places written in front of them
struct List {
    count: u32,
    size: u8, // how many bytes one place has
    places: u64,
    items: u64, // the first item is one after this
    end: u64,
}

/// Numbers with the number of their meaning after them (DICT of CFF). Meanings of 2 bytes are 1200 + the second
struct Settings(Vec<(u16, Vec<f64>)>);
impl Settings {
    fn read(data: &[u8]) -> Option<Self> {
        let (mut all, mut numbers, mut at) = (Vec::new(), Vec::new(), 0);
        while let Some(&first) = data.get(at) {
            at += 1;
            let first = f64::from(first);
            match first as u8 {
                12 => {
                    all.push((1200 + u16::from(*data.get(at)?), std::mem::take(&mut numbers)));
                    at += 1;
                }
                key @ 0..=21 => all.push((key.into(), std::mem::take(&mut numbers))),
                28 => {
                    numbers.push(signed(data, at)?.into());
                    at += 2;
                }
                29 => {
                    numbers.push(f64::from(long(data, at)? as i32));
                    at += 4;
                }
                30 => {
                    // A number with fractions, in halves of bytes. None of the items used here is written so
                    while *data.get(at)? & 0xf != 0xf {
                        at += 1;
                    }
                    at += 1;
                    numbers.push(0.0);
                }
                32..=246 => numbers.push(first - 139.0),
                247..=250 => {
                    numbers.push((first - 247.0) * 256.0 + f64::from(*data.get(at)?) + 108.0);
                    at += 1;
                }
                251..=254 => {
                    numbers.push(-(first - 251.0) * 256.0 - f64::from(*data.get(at)?) - 108.0);
                    at += 1;
                }
                _ => return None,
            }
        }
        Some(Settings(all))
    }
    fn get(&self, key: u16) -> Option<&[f64]> {
        self.0.iter().find(|one| one.0 == key).map(|one| &*one.1)
    }
    fn place(&self, key: u16) -> Option<u64> {
        self.get(key)?.last().filter(|&&x| x > 0.0).map(|&x| x as u64)
    }
}

/// Runs the small program that draws a letter (Type 2 charstring)
struct Run<'a> {
    pen: &'a mut Pen,
    stack: Vec<f32>,
    at: [f32; 2],
    stems: usize,
    has_width: bool,
    steps: usize,
}
impl Run<'_> {
    /// true when the letter is finished
    fn go<R: Read + Seek>(&mut self, book: &mut Book<R>, code: &[u8], lists: [Option<&List>; 2], depth: usize) -> Option<bool> {
        if depth > DEEPEST {
            return None;
        }
        let mut at = 0;
        while let Some(&op) = code.get(at) {
            at += 1;
            self.steps += 1;
            if self.steps > MOST_SEGMENTS * 8 || self.stack.len() > 513 {
                return None;
            }
            match op {
                28 => {
                    self.stack.push(signed(code, at)?);
                    at += 2;
                }
                32..=246 => self.stack.push(f32::from(op) - 139.0),
                247..=250 => {
                    self.stack.push((f32::from(op) - 247.0) * 256.0 + f32::from(*code.get(at)?) + 108.0);
                    at += 1;
                }
                251..=254 => {
                    self.stack.push(-(f32::from(op) - 251.0) * 256.0 - f32::from(*code.get(at)?) - 108.0);
                    at += 1;
                }
                255 => {
                    self.stack.push((f64::from(long(code, at)? as i32) / 65536.0) as f32);
                    at += 4;
                }
                1 | 3 | 18 | 23 => self.stem(),
                19 | 20 => {
                    self.stem(); // the last ones may be there without their own order
                    at += self.stems.div_ceil(8);
                }
                21 => self.jump(2, |stack| [stack[0], stack[1]])?,
                22 => self.jump(1, |stack| [stack[0], 0.0])?,
                4 => self.jump(1, |stack| [0.0, stack[0]])?,
                10 | 29 => {
                    let list = lists[usize::from(op == 29)]?;
                    let base = if list.count < 1240 { 107 } else if list.count < 33900 { 1131 } else { 32768 };
                    let i = u32::try_from(self.stack.pop()? as i64 + base).ok()?;
                    let inner = book.item(list, i)?;
                    if self.go(book, &inner, lists, depth + 1)? {
                        return Some(true);
                    }
                }
                11 => return Some(false),
                14 => return Some(true),
                5 | 6 | 7 | 8 | 24..=27 | 30 | 31 => self.draw(op)?,
                12 => {
                    let second = *code.get(at)?;
                    at += 1;
                    self.flex(second)?;
                }
                _ => return None,
            }
        }
        Some(false)
    }

    /// Hints for old screens are not used, but how many there are has to be known
    fn stem(&mut self) {
        self.stems += self.stack.len() / 2;
        self.has_width = true;
        self.stack.clear();
    }
    /// The first order of a letter can have its width in front
    fn jump(&mut self, count: usize, by: impl Fn(&[f32]) -> [f32; 2]) -> Option<()> {
        let extra = self.stack.len().checked_sub(count)?;
        if extra > usize::from(!self.has_width) {
            return None;
        }
        self.has_width = true;
        let [dx, dy] = by(&self.stack[extra..]);
        self.stack.clear();
        self.at = [self.at[0] + dx, self.at[1] + dy];
        self.pen.start(self.at)
    }
    fn line(&mut self, dx: f32, dy: f32) -> Option<()> {
        self.at = [self.at[0] + dx, self.at[1] + dy];
        self.pen.line(self.at)
    }
    fn bend(&mut self, d: [f32; 6]) -> Option<()> {
        let a = [self.at[0] + d[0], self.at[1] + d[1]];
        let b = [a[0] + d[2], a[1] + d[3]];
        let end = [b[0] + d[4], b[1] + d[5]];
        self.pen.cubic(self.at, a, b, end)?;
        self.at = end;
        Some(())
    }

    fn draw(&mut self, op: u8) -> Option<()> {
        let all = std::mem::take(&mut self.stack);
        let lines = |run: &mut Self, all: &[f32]| all.as_chunks::<2>().0.iter().try_for_each(|&[x, y]| run.line(x, y));
        let bends = |run: &mut Self, all: &[f32]| all.as_chunks::<6>().0.iter().try_for_each(|&d| run.bend(d));
        match op {
            5 => lines(self, &all),
            8 => bends(self, &all),
            24 => {
                let (curves, line) = all.split_at(all.len().checked_sub(2)?);
                bends(self, curves)?;
                lines(self, line)
            }
            25 => {
                let (line, curve) = all.split_at(all.len().checked_sub(6)?);
                lines(self, line)?;
                bends(self, curve)
            }
            // Lines that are flat and upright by turns
            6 | 7 => all.iter().enumerate().try_for_each(|(i, &x)| if (i % 2 == 0) == (op == 6) { self.line(x, 0.0) } else { self.line(0.0, x) }),
            // Curves that start and end flat (27) or upright (26). The first may be off by one number
            26 | 27 => {
                let odd = all.len() % 4;
                let mut off = if odd == 1 { all[0] } else { 0.0 };
                all[odd.min(1)..].as_chunks::<4>().0.iter().try_for_each(|&[a, b, c, d]| {
                    let off = std::mem::take(&mut off);
                    self.bend(if op == 27 { [a, off, b, c, d, 0.0] } else { [off, a, b, c, 0.0, d] })
                })
            }
            // Curves that start flat and end upright, and the other way round, by turns. The last may have one more number
            _ => {
                let chunks = all.as_chunks::<4>().0;
                let last = if all.len() % 4 == 1 { all[all.len() - 1] } else { 0.0 };
                chunks.iter().enumerate().try_for_each(|(i, &[a, b, c, d])| {
                    let extra = if i + 1 == chunks.len() { last } else { 0.0 };
                    self.bend(if (i % 2 == 0) == (op == 31) { [a, 0.0, b, c, extra, d] } else { [0.0, a, b, c, d, extra] })
                })
            }
        }
    }
    /// Two curves that are almost a straight line
    fn flex(&mut self, op: u8) -> Option<()> {
        let all = std::mem::take(&mut self.stack);
        match (op, &all[..]) {
            (34, &[a, b, c, d, e, f, g]) => {
                self.bend([a, 0.0, b, c, d, 0.0])?;
                self.bend([e, 0.0, f, -c, g, 0.0])
            }
            (35, &[a, b, c, d, e, f, g, h, i, j, k, l, _]) => {
                self.bend([a, b, c, d, e, f])?;
                self.bend([g, h, i, j, k, l])
            }
            (36, &[a, b, c, d, e, f, g, h, i]) => {
                self.bend([a, b, c, d, e, 0.0])?;
                self.bend([f, 0.0, g, h, i, -(b + d + h)])
            }
            (37, &[a, b, c, d, e, f, g, h, i, j, last]) => {
                let (x, y) = (a + c + e + g + i, b + d + f + h + j);
                self.bend([a, b, c, d, e, f])?;
                self.bend(if x.abs() > y.abs() { [g, h, i, j, last, -y] } else { [g, h, i, j, -x, last] })
            }
            _ => None,
        }
    }
}

// ---- The outline ----

/// Collects the outline in thousandths of the size of the text
struct Pen {
    scale: f32,
    contours: Vec<Contour>,
    first: [f32; 2],
    last: [f32; 2],
    count: usize,
}
impl Pen {
    fn new(scale: f32) -> Self {
        Pen { scale, contours: Vec::new(), first: [0.0; 2], last: [0.0; 2], count: 0 }
    }
    fn knot(&self, p: [f32; 2]) -> Option<Knot> {
        let [x, y] = p.map(|x| x * self.scale);
        // no letter is larger than this. It keeps a broken file from asking for a picture as large as the sky
        (x.abs() < 1.0e4 && y.abs() < 1.0e4).then_some(Knot { x, y, dx: 0.0, dy: 0.0 })
    }
    fn close(&mut self) -> Option<()> {
        if self.first != self.last { self.line(self.first) } else { Some(()) }
    }
    fn start(&mut self, p: [f32; 2]) -> Option<()> {
        self.close()?;
        let start = self.knot(p)?;
        (self.first, self.last) = (p, p);
        self.contours.push(Contour { start, segments: Vec::new() });
        Some(())
    }
    fn put(&mut self, segment: Segment, end: [f32; 2]) -> Option<()> {
        self.count += 1;
        if self.count > MOST_SEGMENTS {
            return None;
        }
        self.contours.last_mut()?.segments.push(segment);
        self.last = end;
        Some(())
    }
    fn line(&mut self, p: [f32; 2]) -> Option<()> {
        self.put(Segment::Straight(self.knot(p)?), p)
    }
    fn curve(&mut self, c: [f32; 2], p: [f32; 2]) -> Option<()> {
        self.put(Segment::Curve(self.knot(c)?, self.knot(p)?), p)
    }
    /// Splits a cubic curve into as many simple ones as it takes to be less than a thousandth of the size away
    fn cubic(&mut self, p: [f32; 2], a: [f32; 2], b: [f32; 2], q: [f32; 2]) -> Option<()> {
        let far = (q[0] - 3.0 * b[0] + 3.0 * a[0] - p[0]).hypot(q[1] - 3.0 * b[1] + 3.0 * a[1] - p[1]) * self.scale * 0.0482;
        let pieces = far.cbrt().ceil().clamp(1.0, 8.0);
        let on = |t: f32, i: usize| {
            let u = 1.0 - t;
            u * u * u * p[i] + 3.0 * u * u * t * a[i] + 3.0 * u * t * t * b[i] + t * t * t * q[i]
        };
        let slope = |t: f32, i: usize| {
            let u = 1.0 - t;
            3.0 * (u * u * (a[i] - p[i]) + 2.0 * u * t * (b[i] - a[i]) + t * t * (q[i] - b[i]))
        };
        for piece in 0..pieces as u32 {
            let (s, t) = (piece as f32 / pieces, (piece as f32 + 1.0) / pieces);
            let end = if t == 1.0 { q } else { [on(t, 0), on(t, 1)] };
            // the control point that has the slopes of both ends on average
            let c = [0, 1].map(|i| (on(s, i) + end[i]) * 0.5 + (slope(s, i) - slope(t, i)) * (t - s) * 0.25);
            self.curve(c, end)?;
        }
        Some(())
    }
    fn done(mut self) -> Vec<Contour> {
        let _ = self.close();
        self.contours.retain(|contour| !contour.segments.is_empty());
        self.contours
    }
}
