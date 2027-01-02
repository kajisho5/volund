//! The sounds that have a name: the file, the folder, and which one it is now (docs/spec.md, chapter 10)

use crate::glue::{ParamInfo, PluginInfo, SavedInfo};
use crate::runtime::state::saved_plain;
use crate::runtime::vault::defaults;
use std::ffi::CStr;
use std::fmt::Write as _;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write as _};
use std::ops::Range;
use std::path::{Path, PathBuf};

/// What comes after the dot in the name of the file
pub const KIND: &str = "vpreset";
const HEAD: &str = "VOLUND-PRESET ";
const FORMAT: &str = "1";
const MOST_BYTES: usize = 256 << 10;
const MOST_LINES: usize = 8192;
const MOST_LINE: usize = 1024;
/// A number of `[[saved]]` that is longer than this is written with an exponent
const LONG_NUMBER: usize = 15;
/// How many characters a name can have
pub const LONGEST: usize = 40;
/// How many files are listed at most, so that a folder with something else in it does not stop the window
const MOST_FILES: usize = 4096;
/// The name for "every knob at its default"
const DEFAULT: &str = "Default";

// ---- What is written in the file. volund check reads the ones in presets/ with this too ----

/// A sound that comes with the product. A pair is a number in `volund.lock` and the value as people read it
#[derive(Clone, Copy, Debug)]
#[allow(missing_docs)]
pub struct SoundInfo {
    pub name: &'static str,
    pub values: &'static [(u32, f64)],
    /// Which row of `[[saved]]`, and its numbers
    pub saved: &'static [(usize, &'static [f32])],
}

/// Why the whole file cannot be used
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// The file cannot be read (what the OS says)
    Unread(String),
    /// Over one of the limits: 256 KB, 8,192 lines, 1,024 bytes in a line
    TooBig,
    /// It does not begin like a preset
    Unknown,
    /// Made by a newer version
    Newer,
    /// It is for the product with this id
    Other(String),
}

/// One line `id=value`
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Line<'a> {
    /// Counted from 1
    pub number: usize,
    /// The id of a parameter
    pub id: &'a str,
    /// Its value, not read yet
    pub value: &'a str,
}

/// The lines after the first two
pub fn lines<'a>(data: &'a [u8], plugin: &str) -> Result<Vec<Line<'a>>, Refusal> {
    if data.len() > MOST_BYTES {
        return Err(Refusal::TooBig);
    }
    let text = std::str::from_utf8(data).map_err(|_| Refusal::Unknown)?;
    let text = text.strip_prefix('\u{feff}').unwrap_or(text); // some editors put it there
    if text.lines().count() > MOST_LINES || text.lines().any(|line| line.len() > MOST_LINE) {
        return Err(Refusal::TooBig);
    }
    let mut all = text.lines().map(str::trim);
    match all.next().and_then(|line| line.strip_prefix(HEAD)) {
        Some(FORMAT) => {}
        Some(newer) if newer.parse::<u32>().is_ok() => return Err(Refusal::Newer),
        _ => return Err(Refusal::Unknown),
    }
    match all.next().and_then(|line| line.strip_prefix("plugin=")) {
        Some(id) if id == plugin => {}
        Some(id) => return Err(Refusal::Other(id.into())),
        None => return Err(Refusal::Unknown),
    }
    let split = |(i, line): (usize, &'a str)| {
        let (id, value) = line.split_once('=').unwrap_or((line, ""));
        Line { number: i + 3, id: id.trim_end(), value: value.trim_start() }
    };
    Ok(all.enumerate().filter(|(_, line)| !line.is_empty()).map(split).collect())
}

/// The value as people read it. For a knob with steps, which step it is
pub fn value_of(text: &str, steps: &[impl AsRef<str>]) -> Option<f64> {
    if steps.is_empty() { text.parse().ok().filter(|value: &f64| value.is_finite()) } else { steps.iter().position(|step| step.as_ref() == text).map(|i| i as f64) }
}

/// The numbers in one line of a row of `[[saved]]`, with spaces in between. None if anything else is in it
pub fn numbers_of(text: &str) -> Option<Vec<f32>> {
    text.split_ascii_whitespace().map(|one| one.parse().ok().filter(|x: &f32| x.is_finite())).collect()
}

/// Bypass and Delta are for listening. They are not part of the sound
pub fn counts(id: &str) -> bool {
    !matches!(id, "volund.bypass" | "volund.delta")
}

/// Characters that some OS cannot have in the name of a file
fn is_unfit(c: char) -> bool {
    c.is_control() || "<>:\"/\\|?*".contains(c)
}
/// Can a character be used in a name?
pub(crate) fn fits(c: char) -> bool {
    !is_unfit(c)
}
/// Can a sound have this name on every OS? The name of the file is the name of the sound
pub fn is_name(name: &str) -> bool {
    let ends = name.starts_with(['.', ' ']) || name.ends_with(['.', ' ']);
    !name.is_empty() && !ends && name.chars().count() <= LONGEST && !name.chars().any(is_unfit) && !is_device(name)
}
/// The names that Windows keeps for itself. Even with something after a dot
fn is_device(name: &str) -> bool {
    let name = name.split('.').next().unwrap_or_default().trim_end().to_ascii_uppercase();
    let numbered = |name: &str| matches!(name.strip_prefix("COM").or(name.strip_prefix("LPT")).map(str::as_bytes), Some([b'1'..=b'9']));
    matches!(name.as_str(), "CON" | "PRN" | "AUX" | "NUL") || numbered(&name)
}

/// The rows of `[[saved]]` that are part of a sound: which one, and where it is among all the numbers
fn rows(info: &'static PluginInfo) -> impl Iterator<Item = (usize, Range<usize>)> {
    let place = |from: &mut usize, one: &SavedInfo| {
        let own = *from..*from + one.count;
        *from = own.end;
        Some((one.preset, own))
    };
    info.saved.iter().scan(0, place).enumerate().filter(|(_, (preset, _))| *preset).map(|(i, (_, own))| (i, own))
}
/// Does a sound of this product have such rows?
pub(crate) fn has_rows(info: &PluginInfo) -> bool {
    info.saved.iter().any(|one| one.preset)
}

/// A row of numbers, in as many lines as it takes
fn write_row(text: &mut String, id: &str, numbers: &[f32]) {
    let mut line = String::new();
    for x in numbers {
        // both come back as the same number. The first is easier to read, and the second is short for very small and very large ones
        let (plain, short) = (format!("{x}"), format!("{x:e}"));
        let one = if plain.len() <= LONG_NUMBER { plain } else { short };
        if id.len() + 1 + line.len() + 1 + one.len() > MOST_LINE {
            let _ = writeln!(text, "{id}={line}");
            line.clear();
        }
        if !line.is_empty() {
            line.push(' ');
        }
        line += &one;
    }
    let _ = writeln!(text, "{id}={line}");
}

/// The text of the file. `value` gives the host values, and `kept` are all the numbers of `[[saved]]`
fn written(info: &'static PluginInfo, value: impl Fn(usize) -> f64, kept: &[f32]) -> String {
    let mut text = format!("{HEAD}{FORMAT}\nplugin={}\n", text_of(info.id));
    for (i, p) in info.params.iter().enumerate().filter(|(_, p)| counts(p.id)) {
        let plain = saved_plain(p, value(i));
        let _ = match p.steps.get(plain as usize) {
            Some(step) => writeln!(text, "{}={step}", p.id),
            None => writeln!(text, "{}={plain}", p.id), // as many digits as it takes to come back as the same value
        };
    }
    rows(info).for_each(|(i, own)| write_row(&mut text, info.saved[i].id, &kept[own]));
    text
}

fn text_of(text: &CStr) -> &str {
    text.to_str().unwrap_or_default()
}

// ---- The folder ----

/// The folder for the user's own sounds. It may not be there yet. None if the OS does not say where the user's files go
pub(crate) fn folder(info: &PluginInfo) -> Option<PathBuf> {
    let mine = place()?.join(own_folder(info));
    Some(if cfg!(target_os = "macos") { mine } else { mine.join("Presets") })
}

/// The maker and the product, as folders with names that are allowed on every OS
pub(crate) fn own_folder(info: &PluginInfo) -> PathBuf {
    let safe = |text: &CStr| {
        let name: String = text_of(text).chars().map(|c| if is_unfit(c) { '_' } else { c }).collect();
        let name = name.trim().trim_end_matches(['.', ' ']);
        if name.is_empty() || name.starts_with('.') || is_device(name) { format!("_{name}") } else { name.into() }
    };
    Path::new(&safe(info.vendor)).join(safe(info.name))
}

#[cfg(test)]
thread_local! {
    /// The tests do not touch the user's files
    pub(crate) static PLACE: std::cell::RefCell<Option<PathBuf>> = const { std::cell::RefCell::new(None) };
}
#[cfg(test)]
fn place() -> Option<PathBuf> {
    PLACE.with_borrow(Clone::clone)
}
#[cfg(all(not(test), windows))]
fn place() -> Option<PathBuf> {
    crate::window::documents()
}
#[cfg(all(not(test), target_os = "macos"))]
fn place() -> Option<PathBuf> {
    from_home("Library/Audio/Presets")
}
#[cfg(all(not(test), target_os = "linux"))]
fn place() -> Option<PathBuf> {
    std::env::var_os("XDG_DATA_HOME").map(PathBuf::from).filter(|path| path.is_absolute()).or_else(|| from_home(".local/share"))
}
#[cfg(all(not(test), not(windows)))]
fn from_home(rest: &str) -> Option<PathBuf> {
    std::env::var_os("HOME").map(PathBuf::from).filter(|home| home.is_absolute()).map(|home| home.join(rest))
}

fn file(folder: &Path, name: &str) -> PathBuf {
    folder.join(format!("{name}.{KIND}"))
}

/// The names of the user's own sounds, in order
fn own(folder: &Path) -> Vec<String> {
    let Ok(entries) = fs::read_dir(folder) else { return Vec::new() };
    let name = |entry: io::Result<fs::DirEntry>| {
        let path = entry.ok()?.path();
        let is_mine = path.extension().is_some_and(|kind| kind == KIND);
        path.file_stem().filter(|_| is_mine)?.to_str().filter(|name| !name.starts_with('.')).map(str::to_owned)
    };
    let mut names: Vec<String> = entries.filter_map(name).take(MOST_FILES).collect();
    names.sort_by_cached_key(|name| (name.to_lowercase(), name.clone()));
    names
}

fn read(path: &Path) -> Result<Vec<u8>, Refusal> {
    let mut data = Vec::new();
    // One byte over the limit is enough to know that it is too big
    let read = File::open(path).and_then(|file| file.take(MOST_BYTES as u64 + 1).read_to_end(&mut data));
    read.map(|_| data).map_err(|why| Refusal::Unread(why.to_string()))
}

/// Writes all of it to another file first, so that the old one is there until the new one is complete
pub(crate) fn write(folder: &Path, file: &str, data: &[u8]) -> io::Result<()> {
    fs::create_dir_all(folder)?;
    let new = folder.join(format!(".{file}.{}.new", std::process::id()));
    let done = OpenOptions::new().write(true).create(true).truncate(true).open(&new);
    let done = done.and_then(|mut file| file.write_all(data).and_then(|()| file.sync_all()));
    let done = done.and_then(|()| fs::rename(&new, folder.join(file)));
    if done.is_err() {
        let _ = fs::remove_file(&new);
    }
    done
}

// ---- Which one it is now ----

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Origin {
    /// Every knob at its default
    Default,
    /// Comes with the product
    Product,
    /// The user saved it
    User,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Sound {
    pub from: Origin,
    pub name: String,
}
impl Sound {
    pub(crate) fn start() -> Self {
        Sound { from: Origin::Default, name: DEFAULT.into() }
    }

    /// As it is saved in the project: where it is from, whether a knob has moved since, and the name
    pub(crate) fn to_bytes(&self, changed: bool) -> Vec<u8> {
        [&[self.from as u8, u8::from(changed)], self.name.as_bytes()].concat()
    }
    pub(crate) fn from_bytes(data: &[u8]) -> Option<(Self, bool)> {
        let (&[from, changed], name) = data.split_first_chunk()?;
        let from = [Origin::Default, Origin::Product, Origin::User].into_iter().find(|one| *one as u8 == from)?;
        let name = std::str::from_utf8(name).ok().filter(|name| !name.is_empty() && name.len() <= MOST_LINE)?;
        Some((Sound { from, name: name.into() }, changed != 0))
    }
}

/// The host values of a sound. None for a knob that is not part of it
pub(crate) type Values = Vec<Option<f64>>;

/// All the host values, and all the numbers of `[[saved]]` in a row
pub(crate) type Whole = (Vec<f64>, Vec<f32>);

/// The sound it is now, and the one it was before
#[derive(Debug)]
pub(crate) struct Now {
    pub sound: Sound,
    base: Option<Whole>, // what it was as it was loaded. None if that is not known, because something had changed when the project was saved
    before: Option<Before>,
    /// The numbers of a sound that was just chosen, until [`Instance::fill`](crate::runtime::instance::Instance::fill) takes them
    pub fill: Option<Vec<f32>>,
    /// Is B heard, and not A? Lives as long as the plugin, and is not in the project
    pub second: bool,
    other: Option<Side>, // the one that is not heard. None until there is a difference to speak of
}
/// The sound, what it was as it was loaded, and what it was in the end
type Before = (Sound, Option<Whole>, Whole);
/// A or B, while the other one is heard
#[derive(Debug)]
struct Side {
    sound: Sound,
    base: Option<Whole>,
    before: Option<Before>,
    whole: Whole,
}

impl Now {
    pub(crate) fn new(info: &PluginInfo) -> Self {
        Now { sound: Sound::start(), base: Some((info.params.iter().map(ParamInfo::default_host).collect(), defaults(info.saved))), before: None, fill: None, second: false, other: None }
    }

    /// Has a knob moved since it was loaded, or a number of it changed? `kept` is only read if the product has such rows
    pub(crate) fn is_changed(&self, info: &'static PluginInfo, value: impl Fn(usize) -> f64, kept: &[f32]) -> bool {
        let turned = |base: &[f64]| info.params.iter().zip(base).enumerate().any(|(i, (p, x))| counts(p.id) && !p.same_host(*x, value(i)));
        let moved = |(values, numbers): &Whole| turned(values) || rows(info).any(|(_, own)| numbers[own.clone()] != kept[own]);
        self.base.as_ref().is_none_or(moved)
    }

    /// The project was loaded with these values and numbers
    pub(crate) fn opened(&mut self, info: &PluginInfo, sound: Option<(Sound, bool)>, values: &[f64], kept: &[f32]) {
        *self = Now { second: self.second, other: self.other.take(), ..Now::new(info) };
        if let Some((sound, changed)) = sound {
            (self.sound, self.base) = (sound, (!changed).then(|| (values.to_vec(), kept.to_vec())));
        }
    }

    /// Everything that can be chosen, in the order of the list
    pub(crate) fn all(info: &PluginInfo) -> Vec<Sound> {
        let of = |from: Origin| move |name: String| Sound { from, name };
        let mut all: Vec<Sound> = info.sounds.iter().map(|sound| sound.name.to_owned()).map(of(Origin::Product)).collect();
        if !all.iter().any(|sound| sound.name == DEFAULT) {
            all.insert(0, Sound::start());
        }
        all.extend(folder(info).map_or(Vec::new(), |folder| own(&folder)).into_iter().map(of(Origin::User)));
        all
    }

    /// The one `by` places after the one it is now. From the last on to the first
    pub(crate) fn next(&self, all: &[Sound], by: isize) -> Option<Sound> {
        let count = all.len() as isize;
        let to = match all.iter().position(|sound| *sound == self.sound) {
            Some(i) => i as isize + by,
            None if by > 0 => 0, // it is gone, or comes from another computer
            None => -1,
        };
        all.get(to.rem_euclid(count.max(1)) as usize).cloned()
    }

    /// The values of a sound, its numbers among all those of `[[saved]]`, and how many lines could not be used
    pub(crate) fn read(info: &'static PluginInfo, sound: &Sound) -> Result<(Values, Vec<f32>, usize), Refusal> {
        let mut values: Values = info.params.iter().map(|p| counts(p.id).then(|| p.default_host())).collect();
        let mut numbers = defaults(info.saved);
        let mut skipped = 0;
        match sound.from {
            Origin::Default => {}
            Origin::Product => {
                let own = info.sounds.iter().find(|one| one.name == sound.name).ok_or(Refusal::Unread("it is no longer in the product".into()))?;
                for (i, p) in info.params.iter().enumerate() {
                    if let (Some(to), Some((_, plain))) = (&mut values[i], own.values.iter().find(|(n, _)| *n == p.n)) {
                        *to = p.to_host(*plain);
                    }
                }
                for (i, place) in rows(info) {
                    own.saved.iter().filter(|(row, own)| *row == i && own.len() == place.len()).for_each(|(_, own)| numbers[place.clone()].copy_from_slice(own));
                }
            }
            Origin::User => {
                let folder = folder(info).ok_or(Refusal::Unread("there is no folder for it".into()))?;
                let data = read(&file(&folder, &sound.name))?;
                let mut found: Vec<_> = rows(info).map(|(i, place)| (info.saved[i].id, place, Some(Vec::new()), 0)).collect();
                for line in lines(&data, text_of(info.id))? {
                    if let Some((_, _, all, count)) = found.iter_mut().find(|row| row.0 == line.id) {
                        *count += 1;
                        *all = all.take().zip(numbers_of(line.value)).map(|(mut all, more): (Vec<f32>, _)| {
                            all.extend(more);
                            all
                        });
                        continue;
                    }
                    let known = info.params.iter().position(|p| p.id == line.id);
                    match known.and_then(|i| Some((i, info.params[i].to_host(value_of(line.value, info.params[i].steps)?)))) {
                        Some((i, x)) => values[i] = values[i].map(|_| x),
                        None => skipped += 1,
                    }
                }
                // a row is used as a whole or not at all
                for (_, place, all, count) in found {
                    match all.filter(|all| all.len() == place.len()) {
                        Some(all) => numbers[place].copy_from_slice(&all),
                        None => skipped += count,
                    }
                }
            }
        }
        Ok((values, numbers, skipped))
    }

    /// It is that sound from now on. `old` is what it was before, and `new` what it is after
    pub(crate) fn became(&mut self, info: &'static PluginInfo, sound: Sound, old: Whole, new: Whole) {
        // Going through several sounds one after the other, what comes back is the one it was before all of them
        if self.before.is_none() || self.is_changed(info, |i| old.0[i], &old.1) {
            self.before = Some((self.sound.clone(), self.base.take(), old));
        }
        (self.sound, self.base) = (sound, Some(new));
    }

    /// What it would go back to: the name, and whether a knob had moved
    pub(crate) fn way_back(&self, info: &'static PluginInfo) -> Option<(&str, bool)> {
        let (sound, base, (values, numbers)) = self.before.as_ref()?;
        let then = Now { base: base.clone(), ..Now::new(info) };
        Some((&sound.name, then.is_changed(info, |i| values[i], numbers)))
    }
    /// Goes back. Returns the values and the numbers it had
    pub(crate) fn back(&mut self, info: &PluginInfo) -> Option<(Values, Vec<f32>)> {
        let (sound, base, (values, numbers)) = self.before.take()?;
        (self.sound, self.base) = (sound, base);
        Some((info.params.iter().zip(values).map(|(p, x)| counts(p.id).then_some(x)).collect(), numbers))
    }

    /// Goes over to A or B. `whole` is how it stands now. Returns the values and the numbers of the other one, None if there is nothing to change:
    /// at first, B is the same as A
    pub(crate) fn switch(&mut self, info: &PluginInfo, second: bool, whole: Whole) -> Option<(Values, Vec<f32>)> {
        if self.second == second {
            return None;
        }
        self.second = second;
        let now = self.side(whole);
        let other = self.other.replace(now)?;
        (self.sound, self.base, self.before) = (other.sound, other.base, other.before);
        let (values, numbers) = other.whole;
        Some((info.params.iter().zip(values).map(|(p, x)| counts(p.id).then_some(x)).collect(), numbers))
    }
    /// Makes the one that is not heard the same as the one that is
    pub(crate) fn copy(&mut self, whole: Whole) {
        self.other = Some(self.side(whole));
    }
    fn side(&self, whole: Whole) -> Side {
        Side { sound: self.sound.clone(), base: self.base.clone(), before: self.before.clone(), whole }
    }

    /// Saves it under this name. From now on it is that sound
    pub(crate) fn save(&mut self, info: &'static PluginInfo, name: &str, values: &[f64], kept: &[f32]) -> io::Result<()> {
        if !is_name(name) {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let folder = folder(info).ok_or(io::ErrorKind::NotFound)?;
        write(&folder, &format!("{name}.{KIND}"), written(info, |i| values[i], kept).as_bytes())?;
        // What was before it is done with. From the next sound, this one is what to go back to
        *self = Now { sound: Sound { from: Origin::User, name: name.into() }, base: Some((values.to_vec(), kept.to_vec())), before: None, fill: None, second: self.second, other: self.other.take() };
        Ok(())
    }
}
