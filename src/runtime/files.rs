//! The files the user chose: reading them behind the sound, finding them again, and handing them over (docs/spec.md 6.6).
//! The audio thread never opens one, waits for one, or frees one

use crate::glue::FileInfo;
use crate::runtime::atom::AtomicBool;
use crate::runtime::hash::{Print, sha256};
use crate::runtime::instance::{lock, shielded};
use crate::runtime::room::Room;
use crate::view::file::Shown;
use crate::wave::{self, Wave};
use std::fs::File;
use std::io::Read as _;
use std::ops::Deref;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering}; // the audio thread has no part in news
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;

/// What goes into the project: where the file was, and how to tell that it is the same one
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Place {
    pub path: PathBuf, // and not text: a name on Linux can be any bytes
    pub size: u64,
    pub print: Option<Print>, // None if the project was saved before it had been read
}
impl Place {
    fn new(path: &Path) -> Self {
        Place { path: path.into(), size: 0, print: None }
    }
    /// The last part. The project may come from another OS
    pub(crate) fn name(&self) -> String {
        self.path.to_string_lossy().rsplit(['/', '\\']).next().unwrap_or_default().into()
    }
}

/// How it is with a file now
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum State {
    /// None was chosen
    Empty,
    Reading,
    Ready,
    /// It is not there, or cannot be opened
    Missing,
    /// There is one with this name, but not with the contents the project was saved with. It is not played until the user says so
    Changed,
    /// It cannot be played, and why
    Broken(&'static str),
}

/// The list of a product without `[[file]]`
pub(crate) const NONE: &str = "{\"files\":[]}";

/// Text in JSON. Names of files can hold anything
fn quoted(text: &str) -> String {
    let mut out = String::from('"');
    for c in text.chars() {
        match c {
            '"' | '\\' => out.extend(['\\', c]),
            '\0'..=' ' if c != ' ' => out += &format!("\\u{:04x}", u32::from(c)),
            _ => out.push(c),
        }
    }
    out + "\""
}

/// What reading came to
enum Found {
    Sound(Wave, u64, Print),
    Other, // the contents are not those that were asked for
    Nothing,
    Broken(&'static str),
}

struct Seat {
    place: Option<Place>,
    state: State,
    turn: u32, // goes up with every wish, so that an answer that comes late is told from the one that is wanted
    reading: Vec<JoinHandle<()>>, // also those whose answer is not wanted any more
}

/// The owner. When it goes away, it waits for what is being read: the host may take the plugin out of memory right after
pub(crate) struct Owner(pub Arc<Files>);
impl Drop for Owner {
    fn drop(&mut self) {
        self.0.settle();
    }
}
impl Deref for Owner {
    type Target = Arc<Files>;
    fn deref(&self) -> &Arc<Files> {
        &self.0
    }
}

/// What the audio thread takes
struct Tray {
    now: Vec<Option<Wave>>,
    fresh: u32, // which of them it has not taken yet, one bit each
    unsaved: bool, // the print of one has become known, so the project is no longer the one that was saved
}

pub(crate) struct Files {
    info: &'static [FileInfo],
    seats: Mutex<Vec<Seat>>,
    lent: Mutex<Vec<Wave>>, // everything that was ever handed over and is still in use. So the last one to let go is never the audio thread
    tray: Room<Tray>,
    handed: Arc<AtomicBool>, // the same as in the Instance
    news: AtomicU32, // goes up whenever there is something new to show
}

impl Files {
    /// None for a product without `[[file]]`
    pub(crate) fn of(info: &'static [FileInfo], handed: &Arc<AtomicBool>) -> Option<Owner> {
        let seat = |_| Seat { place: None, state: State::Empty, turn: 0, reading: Vec::new() };
        (!info.is_empty()).then(|| {
            Owner(Arc::new(Files { info, seats: Mutex::new(info.iter().map(seat).collect()), lent: Mutex::default(), tray: Room::new(Tray { now: vec![None; info.len()], fresh: 0, unsaved: false }), handed: Arc::clone(handed), news: AtomicU32::new(0) }))
        })
    }

    // ---- main thread ----

    /// The user chose this one. If one is missing and this has the contents it had, it is that one, only moved
    pub(crate) fn choose(self: &Arc<Self>, i: usize, path: &Path) {
        self.want(i, Some(Place::new(path)), true);
    }
    /// The user wants the one that is there, although it is not the one the project was saved with
    pub(crate) fn accept(self: &Arc<Self>, i: usize) {
        let place = {
            let seat = &lock(&self.seats)[i];
            seat.place.clone().filter(|_| seat.state == State::Changed)
        };
        if let Some(place) = place {
            self.want(i, Some(Place { print: None, ..place }), true);
        }
    }
    pub(crate) fn clear(self: &Arc<Self>, i: usize) {
        self.want(i, None, false);
    }
    /// What a project holds. Those it does not mention become empty. The recording of the project before is not played any more, unless it is the same one
    pub(crate) fn open(self: &Arc<Self>, all: Vec<Option<Place>>) {
        let mut all = all.into_iter();
        for i in 0..self.info.len() {
            let place = all.next().flatten();
            let same = place.is_some() && lock(&self.seats)[i].place == place;
            self.want(i, place, same);
        }
    }
    pub(crate) fn places(&self) -> Vec<Option<Place>> {
        lock(&self.seats).iter().map(|seat| seat.place.clone()).collect()
    }
    pub(crate) fn news(&self) -> u32 {
        self.news.load(Ordering::Acquire)
    }
    pub(crate) fn state(&self, i: usize) -> State {
        lock(&self.seats)[i].state.clone()
    }
    /// For the picture in the window
    pub(crate) fn wave(&self, i: usize) -> Option<Wave> {
        self.tray.enter().and_then(|tray| tray.now[i].clone())
    }
    /// Waits for everything that is being read. Before the sound starts, so that a bounce has it from the first sample
    pub(crate) fn settle(&self) {
        loop {
            let reading: Vec<_> = lock(&self.seats).iter_mut().flat_map(|seat| seat.reading.drain(..)).collect();
            if reading.is_empty() {
                return;
            }
            reading.into_iter().for_each(|one| drop(one.join()));
        }
    }
    /// How it is with each of them, for the window
    pub(crate) fn show(&self, no_window: bool, mut to: impl FnMut(usize, &Shown)) {
        for (i, place) in self.places().iter().enumerate() {
            let (state, wave) = (self.state(i), self.wave(i));
            let name = place.as_ref().map_or(String::new(), Place::name);
            to(i, &Shown { state, name, wave: wave.as_ref(), no_window });
        }
    }
    /// For the checks (`Inspector::lend`): these bytes as the contents of every file, or only of those that were chosen
    pub(crate) fn lend(&self, data: &[u8], all: bool) {
        for i in 0..self.info.len() {
            let turn = {
                let seat = &mut lock(&self.seats)[i];
                if !all && seat.place.is_none() {
                    continue;
                }
                seat.turn = seat.turn.wrapping_add(1);
                seat.place = Some(Place { path: "volund-test.wav".into(), size: 0, print: None });
                seat.turn
            };
            self.arrive(i, turn, understood(data));
        }
    }
    /// Whether the project has to be saved again, because the print of a file has become known. Says so once
    pub(crate) fn unsaved(&self) -> bool {
        self.tray.enter().is_some_and(|mut tray| std::mem::take(&mut tray.unsaved))
    }
    /// Which files the sound needs and how it is with each, as JSON (docs/spec.md 16.5). Never where they are: that can hold the name of a person
    pub(crate) fn list(&self) -> String {
        let one = |(info, seat): (&FileInfo, &Seat)| {
            let (state, why) = match seat.state {
                State::Empty => ("empty", None),
                State::Reading => ("reading", None),
                State::Ready => ("same", None),
                State::Missing => ("missing", None),
                State::Changed => ("changed", None),
                State::Broken(why) => ("unreadable", Some(why)),
            };
            let mut all = vec![("id", quoted(info.id)), ("name", quoted(info.name)), ("source", quoted("external")), ("state", quoted(state)), ("without", quoted("silent"))];
            all.extend(why.map(|why| ("why", quoted(why))));
            if let Some(place) = &seat.place {
                all.push(("file", quoted(&place.name())));
                if let Some(print) = place.print {
                    all.extend([("size", place.size.to_string()), ("sha256", quoted(&print.iter().map(|byte| format!("{byte:02x}")).collect::<String>()))]);
                }
            }
            format!("{{{}}}", all.iter().map(|(key, value)| format!("\"{key}\":{value}")).collect::<Vec<_>>().join(","))
        };
        format!("{{\"files\":[{}]}}", self.info.iter().zip(&*lock(&self.seats)).map(one).collect::<Vec<_>>().join(","))
    }
    /// Frees what nobody plays any more
    pub(crate) fn tidy(&self) {
        lock(&self.lent).retain(|wave| !wave.is_last());
    }

    #[cfg(test)]
    pub(crate) fn lent(&self) -> usize {
        lock(&self.lent).len()
    }

    /// With `goes_on`, what plays now goes on until the new one has been read
    fn want(self: &Arc<Self>, i: usize, place: Option<Place>, goes_on: bool) {
        let turn = {
            let seat = &mut lock(&self.seats)[i];
            seat.turn = seat.turn.wrapping_add(1);
            seat.state = if place.is_some() { State::Reading } else { State::Empty };
            seat.place.clone_from(&place);
            seat.turn
        };
        self.news.fetch_add(1, Ordering::Release);
        if !goes_on {
            self.hand(i, turn, None, false);
        }
        let Some(place) = place else { return };
        let most = u64::from(self.info[i].max_mb) << 20;
        let work = {
            let (all, place) = (Arc::clone(self), place.clone());
            move || all.arrive(i, turn, shielded(|| look(&place, most)).unwrap_or(Found::Broken("it could not be read")))
        };
        match std::thread::Builder::new().name("volund file".into()).spawn(work) {
            Ok(thread) => {
                let reading = &mut lock(&self.seats)[i].reading;
                reading.retain(|one| !one.is_finished());
                reading.push(thread);
            }
            Err(_) => self.arrive(i, turn, look(&place, most)),
        }
    }

    // ---- behind the sound ----

    fn arrive(&self, i: usize, turn: u32, found: Found) {
        let mut is_new = false;
        let wave = {
            let seat = &mut lock(&self.seats)[i];
            if seat.turn != turn {
                return; // the user has chosen another one since
            }
            let (state, wave) = match found {
                Found::Sound(wave, size, print) => {
                    if let Some(place) = &mut seat.place {
                        is_new = place.print != Some(print);
                        (place.size, place.print) = (size, Some(print));
                    }
                    (State::Ready, Some(wave))
                }
                Found::Other => (State::Changed, None),
                Found::Nothing => (State::Missing, None),
                Found::Broken(why) => (State::Broken(why), None),
            };
            seat.state = state;
            wave
        };
        self.hand(i, turn, wave, is_new);
    }
    fn hand(&self, i: usize, turn: u32, wave: Option<Wave>, is_new: bool) {
        self.tidy();
        lock(&self.lent).extend(wave.clone());
        if let Some(mut tray) = self.tray.enter() {
            // An older answer must not lie over a newer one
            if lock(&self.seats)[i].turn == turn {
                tray.now[i] = wave;
                tray.fresh |= 1 << i;
                tray.unsaved |= is_new;
            }
        }
        self.handed.store(true, Ordering::Release);
        self.news.fetch_add(1, Ordering::Release);
    }

    // ---- audio thread ----

    /// Hands over what is new, or with `all` everything. Whether the project has to be saved again. None if it has to come again, because somebody is at the tray
    pub(crate) fn take(&self, all: bool, mut give: impl FnMut(usize, Option<Wave>)) -> Option<bool> {
        let mut tray = self.tray.try_enter()?;
        let fresh = std::mem::take(&mut tray.fresh);
        for (i, wave) in tray.now.iter().enumerate() {
            if all || fresh >> i & 1 != 0 {
                give(i, wave.clone());
            }
        }
        Some(std::mem::take(&mut tray.unsaved))
    }
}

fn look(place: &Place, most: u64) -> Found {
    let Ok(file) = File::open(&place.path) else { return Found::Nothing };
    let mut data = Vec::new();
    // One more than allowed shows that it is too long, whatever the OS says about its size
    match file.take(most + 1).read_to_end(&mut data) {
        Ok(_) if data.len() as u64 > most => return Found::Broken("too large"),
        Ok(_) => {}
        Err(_) => return Found::Nothing,
    }
    if place.print.is_some_and(|wanted| wanted != sha256(&data)) {
        return Found::Other;
    }
    understood(&data)
}
fn understood(data: &[u8]) -> Found {
    match wave::read(data) {
        Ok(wave) => Found::Sound(wave, data.len() as u64, sha256(data)),
        Err(why) => Found::Broken(why),
    }
}
