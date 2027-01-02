//! What a screen reader finds in the window, and what it may ask for (docs/spec.md 11.7).
//! The window writes down what is there as texts and numbers, and the OS reads that, on whichever thread it likes. What it asks for waits for the next frame

use super::{Act, Hand, On, Open, Screen, Stand};
use crate::glue::{Curve, ParamInfo};
use crate::view::bar::Bar;
use crate::view::foot::Foot;
use crate::view::line::Area;
use crate::view::look::is_switch;
use crate::view::parts::{Lens, Shows};
use crate::view::piece::Key;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};

/// Which thing it is. The same for as long as the window is there. The numbers are those in the face
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Who {
    Part(usize),
    Button(usize),
    /// The name of the sound
    Sound,
    /// A parameter that a part of the product moves: the part, and which one of its parameters
    Own(usize, usize),
    Meter(usize),
    /// The name of a page
    Page(usize),
    /// A row of the list that is open
    Row(usize),
    /// A column of the row below the window, from the left. Only in a program without a DAW
    Foot(usize),
    /// What is being typed. When it cannot be read, or has to be confirmed, it is another thing, so that the reader reads what changed
    Text(usize),
}
impl Who {
    /// A number of its own for each one. Never 0
    #[cfg(any(windows, test))]
    pub(crate) fn number(self) -> i32 {
        let (kind, i) = match self {
            Who::Part(i) => (1, i),
            Who::Button(i) => (2, i),
            Who::Sound => (3, 0),
            Who::Own(i, j) => (4, i << 8 | j),
            Who::Meter(i) => (5, i),
            Who::Page(i) => (6, i),
            Who::Row(i) => (7, i),
            Who::Text(i) => (8, i),
            Who::Foot(i) => (9, i),
        };
        kind << 24 | i as i32
    }
}

/// What kind of thing it is
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Is {
    /// A value that can be moved, with or without steps
    Value,
    /// Off or On
    Switch,
    Button,
    Page,
    /// One of the rows of a list
    Row,
    /// A field that is being typed into
    Field,
    /// Something measured. It can only be read
    Meter,
}

/// Where a value stands. A continuous one runs from 0 to 100 like the way of a knob, one with steps from 0 to the last step
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) struct Way {
    pub now: f64,
    pub end: f64,
    /// Does it have steps?
    pub is_step: bool,
}
impl Way {
    /// How far a large movement goes
    #[cfg_attr(not(windows), expect(dead_code, reason = "only Windows asks for it"))]
    pub(crate) fn leap(self) -> f64 {
        if self.is_step { 1.0 } else { 10.0 }
    }
}

#[derive(Clone, PartialEq, Debug)]
pub(crate) struct Item {
    pub who: Who,
    pub is: Is,
    pub name: String,
    pub help: String,
    /// The value in words, such as "6.0 dB"
    pub value: String,
    pub way: Option<Way>,
    /// A switch that is on, the page that is shown, the marked row
    pub on: bool,
    /// Can the keys go to it?
    pub keys: bool,
    /// Pixels from the top left of the window: left, top, right, bottom
    pub area: [f32; 4],
}

impl Item {
    /// For a thing that has no value of its own to a reader, its name with what it shows: "Sound: Init"
    pub(crate) fn title(&self) -> String {
        match self.is {
            Is::Button | Is::Meter if self.name.is_empty() => self.value.clone(),
            Is::Button | Is::Meter if !self.value.is_empty() => format!("{}: {}", self.name, self.value),
            _ => self.name.clone(),
        }
    }
}

/// Everything there is now
#[derive(Clone, PartialEq, Debug, Default)]
pub(crate) struct Told {
    pub title: &'static str,
    pub items: Vec<Item>,
    /// Where the keys go
    pub focus: Option<Who>,
}
impl Told {
    pub(crate) fn find(&self, who: Who) -> Option<&Item> {
        self.items.iter().find(|item| item.who == who)
    }
    /// What is at that pixel. The later ones are in front
    pub(crate) fn at(&self, x: f32, y: f32) -> Option<&Item> {
        self.items.iter().rev().find(|item| {
            let [left, top, right, bottom] = item.area;
            (left..right).contains(&x) && (top..bottom).contains(&y)
        })
    }
}

/// What a screen reader asks for
#[derive(Clone, PartialEq, Debug)]
pub(crate) enum Wish {
    Focus,
    Press,
    /// One step up or down
    #[cfg_attr(all(windows, not(test)), expect(dead_code, reason = "on Windows a reader puts the number of the next step"))]
    Step(i8),
    /// In the numbers of [`Way`]
    Put(f64),
    /// The value in words, as if typed
    Write(String),
}

/// What a reader has to be told
#[derive(Clone, PartialEq, Debug, Default)]
pub(crate) struct News {
    /// Other things are there than before
    pub changed: bool,
    pub focus: Option<Who>,
    pub values: Vec<Who>,
}
impl News {
    pub(crate) fn is_empty(&self) -> bool {
        *self == News::default()
    }
}

/// What lies between the window and the screen reader. Both sides hold it for a moment only, so neither waits for the other
#[derive(Default)]
pub(crate) struct Aloud {
    told: Mutex<Told>,
    wishes: Mutex<Vec<(Who, Wish)>>,
    news: Mutex<News>,
    last: Mutex<Option<Who>>, // what the reader asked about last. It waits to hear what became of it, once
    heard: AtomicBool,
    fresh: AtomicBool, // what is written down has been kept up to date since the reader first asked
    closed: AtomicBool,
}
fn lock<T>(what: &Mutex<T>) -> MutexGuard<'_, T> {
    what.lock().unwrap_or_else(PoisonError::into_inner)
}
impl Aloud {
    // ---- The side of the reader ----

    /// What is there now. From now on the window keeps it up to date
    pub(crate) fn told(&self) -> MutexGuard<'_, Told> {
        self.heard.store(true, Ordering::Relaxed);
        lock(&self.told)
    }
    pub(crate) fn find(&self, who: Who) -> Option<Item> {
        self.told().find(who).cloned()
    }
    pub(crate) fn wish(&self, who: Who, wish: Wish) {
        *lock(&self.last) = Some(who);
        lock(&self.wishes).push((who, wish));
    }
    #[cfg(any(windows, test))]
    pub(crate) fn is_closed(&self) -> bool {
        self.closed.load(Ordering::Acquire)
    }
    /// What has to be told to the reader. Once only
    pub(crate) fn news(&self) -> News {
        std::mem::take(&mut lock(&self.news))
    }

    // ---- The side of the window ----

    /// Has a reader ever asked? Until then, nothing has to be written down
    pub(crate) fn is_heard(&self) -> bool {
        self.heard.load(Ordering::Relaxed)
    }
    pub(crate) fn wishes(&self) -> Vec<(Who, Wish)> {
        std::mem::take(&mut lock(&self.wishes))
    }
    /// Writes down what is there now, and keeps what has to be told
    pub(crate) fn tell(&self, now: Told) {
        let before = std::mem::replace(&mut *lock(&self.told), now.clone());
        // What the reader was told first is from when the window opened. It has to hear of all that changed since
        let is_first = self.is_heard() && !self.fresh.swap(true, Ordering::Relaxed);
        let mut last = lock(&self.last);
        let mut news = lock(&self.news);
        news.changed |= !before.items.iter().map(|item| item.who).eq(now.items.iter().map(|item| item.who));
        if now.focus != before.focus {
            news.focus = now.focus;
        }
        // Of the others, a reader does not want to hear every movement: with automation there are 60 a second
        for item in now.items.iter().filter(|item| is_first || Some(item.who) == now.focus || Some(item.who) == *last) {
            let is_new = before.find(item.who).is_some_and(|old| old.value != item.value || old.way != item.way || old.on != item.on);
            if is_new && !news.values.contains(&item.who) {
                news.values.push(item.who);
            }
        }
        last.take_if(|last| news.values.contains(last));
    }
    /// The window goes away. Whoever still holds something of it finds nothing any more
    pub(crate) fn close(&self) {
        self.closed.store(true, Ordering::Release);
        *lock(&self.told) = Told::default();
        lock(&self.wishes).clear();
        *lock(&self.news) = News::default();
    }
}

/// What a value of the window is to a reader
fn way(info: &ParamInfo, host: f64) -> Way {
    let (is_step, end) = (info.curve == Curve::Step, info.host_max());
    if is_step { Way { now: host, end, is_step } } else { Way { now: host / end * 100.0, end: 100.0, is_step } }
}

impl Screen {
    /// Writes down everything that can be seen now
    pub(crate) fn aloud(&self) -> Told {
        let (title, whole) = (self.face.info().name.to_str().unwrap_or_default(), Area { x0: 0.0, y0: 0.0, x1: self.face.width, y1: self.face.height });
        if let Some(open) = self.open.as_ref().filter(|open| !open.closing) {
            return Told { title, items: self.rows_aloud(open), focus: Some(Who::Row(open.over)) };
        }
        if let Some(item) = self.field_aloud() {
            return Told { title, focus: Some(item.who), items: vec![item] };
        }
        let seen = |page: Option<usize>| page.is_none_or(|page| page == self.page);
        let mut items = Vec::new();
        for (i, &(name, ..)) in self.face.tabs.iter().enumerate() {
            let area = self.face.tab_area(i).unwrap_or(whole);
            items.push(Item { name: name.into(), on: i == self.page, area: self.pixels(area), ..blank(Who::Page(i), Is::Page) });
        }
        for (i, part) in self.face.parts.iter().enumerate().filter(|(_, part)| seen(part.page)) {
            items.push(Item { area: self.on_paper(part.lens, part.area), ..self.value_aloud(Who::Part(i), part.param) });
        }
        for (i, press) in self.face.buttons.iter().enumerate().filter(|(_, press)| seen(press.page)) {
            let info = &self.face.info().actions[press.action];
            let area = self.on_paper(press.lens, press.area);
            items.push(Item { name: info.name.into(), help: info.help.into(), keys: true, area, ..blank(Who::Button(i), Is::Button) });
        }
        if let Some(bar) = &self.bar {
            let help = "Press to choose or save a sound. Up and down go to the previous and the next one".into();
            let area = self.on_paper(self.face.bar_lens, bar.area);
            items.push(Item { name: "Sound".into(), value: bar.says(), help, keys: true, area, ..blank(Who::Sound, Is::Button) });
        }
        for (i, meter) in self.face.meters.iter().enumerate().filter(|(_, meter)| seen(meter.page)) {
            let area = self.on_paper(meter.lens, meter.area);
            for (j, &param) in meter.moves().iter().enumerate() {
                items.push(Item { area, keys: j == 0, ..self.value_aloud(Who::Own(i, j), param) });
            }
            let says = self.meters[i].says();
            if let Shows::Readout(readout) = &meter.shows {
                items.push(Item { name: self.face.info().readouts[*readout].name.into(), value: says, area, ..blank(Who::Meter(i), Is::Meter) });
            } else if let Some(which) = self.meters[i].holds() {
                let help = "Press to choose a file. Delete takes it away. U uses a file that has changed since the project was saved".into();
                items.push(Item { name: self.face.info().files[which].name.into(), help, value: says, keys: true, area, ..blank(Who::Meter(i), Is::Button) });
            } else if meter.moves().is_empty() && meter.takes_keys() {
                let help = "Press to hear the other one. C makes the other one the same as this one".into();
                items.push(Item { name: "A or B".into(), help, value: says, keys: true, area, ..blank(Who::Meter(i), Is::Button) });
            } else if meter.moves().is_empty() && !says.is_empty() {
                items.push(Item { value: says, area, ..blank(Who::Meter(i), Is::Meter) });
            }
        }
        for (i, (title, value, is_choice, area)) in self.foot.iter().flat_map(Foot::says).enumerate() {
            let is = if is_choice { Is::Button } else { Is::Meter };
            items.push(Item { name: title.into(), value, keys: is_choice, area: self.pixels(area), ..blank(Who::Foot(i), is) });
        }
        let focus = self.focus.map(|stop| self.who_at(stop)).filter(|&who| items.iter().any(|item| item.who == who));
        Told { title, items, focus }
    }

    fn value_aloud(&self, who: Who, param: usize) -> Item {
        let (info, host) = (&self.face.info().params[param], self.shown[param]);
        let is_switch = is_switch(info.steps);
        Item {
            name: info.name.into(), help: info.help.into(), value: info.format(host), way: Some(way(info, host)), on: is_switch && host >= 0.5, keys: true,
            ..blank(who, if is_switch { Is::Switch } else { Is::Value })
        }
    }
    fn rows_aloud(&self, open: &Open) -> Vec<Item> {
        let row = |(i, name): (usize, &String)| {
            let area = self.pixels(self.row_area(open, i));
            Item { name: name.clone(), on: i == open.over, keys: true, area, ..blank(Who::Row(i), Is::Row) }
        };
        open.rows.iter().enumerate().map(row).collect()
    }
    /// What is being typed: a number, or a name to save the sound under
    fn field_aloud(&self) -> Option<Item> {
        if let Some(typing) = &self.typing {
            let (info, part) = (self.face.param(typing.part), &self.face.parts[typing.part]);
            let name = if typing.wrong { format!("{}: this cannot be read", info.name) } else { info.name.into() };
            let help = format!("It is {} now. Enter sets it, Escape leaves it as it is", info.format(self.shown[part.param]));
            let area = self.on_paper(part.lens, part.area);
            return Some(Item { name, help, value: typing.text.clone(), keys: true, area, ..blank(Who::Text(usize::from(typing.wrong)), Is::Field) });
        }
        let bar = self.bar.as_ref().filter(|bar| bar.writes())?;
        let (number, name, help) = bar.asks();
        Some(Item { name, help, value: bar.text().into(), keys: true, area: self.on_paper(self.face.bar_lens, bar.area), ..blank(Who::Text(number), Is::Field) })
    }

    /// Which thing the keys go to
    fn who_at(&self, stop: usize) -> Who {
        let (parts, bar) = (self.face.parts.len(), self.stale.len() - 1);
        match stop {
            _ if stop < parts => Who::Part(stop),
            _ if stop < bar => Who::Button(stop - parts),
            _ if stop == bar => Who::Sound,
            _ if stop - bar > self.meters.len() => Who::Foot(stop - bar - 1 - self.meters.len()),
            _ if self.face.meters[stop - bar - 1].moves().is_empty() => Who::Meter(stop - bar - 1),
            _ => Who::Own(stop - bar - 1, 0),
        }
    }
    /// The number of a thing among those that the keys can go to
    fn stop_at(&self, who: Who) -> Option<usize> {
        match who {
            Who::Part(i) => Some(i),
            Who::Button(i) => Some(self.face.parts.len() + i),
            Who::Sound => Some(self.stale.len() - 1),
            Who::Own(i, _) => Some(self.stop_of(i)),
            Who::Meter(i) => self.face.meters[i].takes_keys().then(|| self.stop_of(i)),
            Who::Foot(i) => Some(self.stop_of(self.meters.len() + i)),
            Who::Page(_) | Who::Row(_) | Who::Text(_) => None,
        }
    }
    fn on_paper(&self, lens: Lens, area: Area) -> [f32; 4] {
        self.pixels(lens.real(area))
    }
    fn pixels(&self, area: Area) -> [f32; 4] {
        let (zoom, shift) = (self.paper.zoom, self.paper.shift);
        [(area.x0 + shift.x) * zoom, (area.y0 + shift.y) * zoom, (area.x1 + shift.x) * zoom, (area.y1 + shift.y) * zoom]
    }

    // ---- What a reader asks for ----

    /// Does what a reader asked for. The same happens as with the keys. What is not there any more, or anything during a press of the mouse, is passed over
    pub(crate) fn grant(&mut self, who: Who, wish: Wish, acts: &mut Vec<Act>) {
        if self.hand() != Hand::Idle || self.aloud().find(who).is_none() {
            return;
        }
        match (who, wish) {
            (Who::Row(i), Wish::Press) => self.choose(i, acts),
            (Who::Row(i), Wish::Focus) => _ = self.open.as_mut().map(|open| open.over = i),
            (Who::Page(i), Wish::Press) => {
                let called = self.called;
                self.leaf(i);
                // The keys of the reader stay in the window, and go to the first thing on the new page
                if called && self.focus.is_none() {
                    let first = self.stops().into_iter().find(|&stop| self.page_of(stop).is_none_or(|page| page == i));
                    self.look_at(first);
                    self.called = first.is_some();
                }
            }
            (Who::Text(_), Wish::Press) => _ = self.key(Key::Enter, false, acts),
            (Who::Text(_), Wish::Write(text)) => self.rewrite(&text, acts),
            (Who::Row(_) | Who::Page(_) | Who::Text(_), _) => {}
            (Who::Meter(_), _) if self.stop_at(who).is_none() => {}

            // How long the sound waits can only be read
            (Who::Foot(_), _) if self.stop_at(who).and_then(|stop| self.foot_at(stop)).is_none() => {}

            (_, Wish::Focus) => self.go_to(who),
            // Enter belongs to the whole part, and does not say which of its parameters is meant
            (Who::Own(i, j), Wish::Press) if is_switch(self.face.info().params[self.face.meters[i].moves()[j]].steps) => {
                let param = self.face.meters[i].moves()[j];
                self.go_to(who);
                self.set(param, 1.0 - self.shown[param], acts);
            }
            (_, Wish::Press) => {
                self.go_to(who);
                self.key(Key::Enter, false, acts);
            }
            (Who::Sound, Wish::Step(by)) => self.press_bar(if by > 0 { On::Next } else { On::Previous }),
            (Who::Button(_) | Who::Sound | Who::Foot(_) | Who::Meter(_), _) => {}
            (Who::Part(_) | Who::Own(..), wish) => {
                let param = if let Who::Own(i, j) = who { self.face.meters[i].moves()[j] } else { self.stop_at(who).map_or(0, |i| self.face.parts[i].param) };
                let info = &self.face.info().params[param];
                let (now, is_step) = (self.shown[param], info.curve == Curve::Step);
                let to = match wish {
                    Wish::Step(by) => Some(now + f64::from(by) * if is_step { 1.0 } else { 0.01 }),
                    Wish::Put(x) if x.is_finite() => Some(if is_step { x.round() } else { x / 100.0 * info.host_max() }),
                    Wish::Write(text) if is_step => info.steps.iter().position(|step| step.eq_ignore_ascii_case(text.trim())).map(|i| i as f64),
                    Wish::Write(text) => info.parse(text.trim()),
                    Wish::Put(_) | Wish::Focus | Wish::Press => None,
                };
                if let Some(to) = to {
                    self.set(param, to, acts);
                }
            }
        }
        self.redraw();
    }
    /// The keys go there, and stay in this window until Escape or a press of the mouse
    fn go_to(&mut self, who: Who) {
        self.look_at(self.stop_at(who));
        self.called = true;
    }
    /// The whole text that is being typed is replaced
    fn rewrite(&mut self, text: &str, acts: &mut Vec<Act>) {
        let count = self.field_aloud().map_or(0, |item| item.value.chars().count());
        for _ in 0..count {
            self.key(Key::Backspace, false, acts);
        }
        for c in text.chars().filter(|c| !c.is_control()) {
            self.key(Key::Char(c), false, acts);
        }
    }
}

fn blank(who: Who, is: Is) -> Item {
    Item { who, is, name: String::new(), help: String::new(), value: String::new(), way: None, on: false, keys: false, area: [0.0; 4] }
}

impl Bar {
    /// The name of the sound in words, or what the user has to know just now
    fn says(&self) -> String {
        match self.message() {
            Some(message) => message.into(),
            None if self.is_changed() => format!("{}, changed", self.name()),
            None => self.name().into(),
        }
    }
    /// What it asks for while a name is written: a number of its own for each question, the question, and the help
    fn asks(&self) -> (usize, String, String) {
        let help = "Enter saves it, Escape does not".into();
        match self.stand {
            Stand::Ask => (4, format!("There is already a sound named {}. Replace it?", self.to_save()), "Enter replaces it, Escape goes back to the name".into()),
            _ if self.is_wrong() => (3, "This cannot be a name. Name of the sound".into(), help),
            _ => (2, "Name of the sound".into(), help),
        }
    }
}
