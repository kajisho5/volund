//! What is in one window. Decided only by the values, time and touches; it has nothing to do with the OS window

use crate::effect::GRID;
use crate::glue::{Curve, PluginInfo, Reading};
use crate::runtime::inspect::Look;
use crate::runtime::sounds;
use crate::view::file::Shown;
use crate::view::bar::{self, Bar, Spot as On, Stand, Want};
use crate::view::button::Button;
use crate::view::canvas::{Canvas, Mark, Said, TILE, Tile};
use crate::view::font;
use crate::view::foot::{self, Column, Foot};
use crate::view::hand::{self, Do, Hand, Spot, Turn};
use crate::view::line::{Area, Point, at};
use crate::view::motion::{Leap, Spring, ease, mix, span};
use crate::view::note::{Note, Topic};
use crate::runtime::taste::{CYCLE, Wave};
use crate::runtime::wire::News;
use crate::view::parts::{Face, Heard, Kind, LINE as ROW, MARGIN, Mood, Paper, Pose, Press, Shows, Typing};
use crate::view::own::Knob;
use crate::view::piece::{Ask, Change, Host, Key, Phase, Piece, Sound, Touch, far};
use crate::view::sheet::{DARK, GROUND, HINT, INK, LIGHT, NAME, Side, THIN, Theme};

#[cfg(any(windows, target_os = "macos", test))]
pub(crate) mod aloud;

const LONG: f64 = 200.0; // dragging this far moves it from end to end
const FINE: f64 = 0.125; // how fine it is while Shift is pressed
const CLICK: f32 = 4.0; // if it moves no more than this, it counts as just a press
const AIRY: f32 = 36.0; // the same, for the few names of a list of the foot
const COLUMN: f32 = 112.0; // the least width of one column in an opened list
const MOST: usize = 24; // how many characters can be typed

/// What the user did. The number is the index in `PluginInfo::params`
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Act {
    Grab(usize),
    /// The host value
    Turn(usize, f64),
    Free(usize),
    /// A button was pressed. The number is the index in `PluginInfo::actions`
    Press(usize),
    /// A key was played in the window, this hard. None: it was released
    Play(u8, Option<f32>),
    /// A sound with numbers of `[[saved]]` was chosen. Comes after its knobs
    Fill,
}

/// What is in the middle of being pressed
#[derive(Clone, Copy, Debug, PartialEq)]
enum Hold {
    /// Being moved by dragging. Holds the value before rounding too, so that fine movements add up
    Drag { part: usize, last: Point, exact: f64 },
    /// Counts on release
    Press(usize),
    /// On the name of a page
    Page(usize),
    /// On a meter
    Meter(usize),
    Button(usize),
    /// On the name of the sound, or beside it
    Bar(On),
    /// On a column of the foot
    Foot(Column),
    /// On an opened list
    Choose,
}
impl Hold {
    fn hand(self) -> Hand {
        match self {
            Hold::Drag { .. } => Hand::Drag,
            Hold::Press(_) | Hold::Page(_) | Hold::Bar(_) | Hold::Foot(_) | Hold::Choose => Hand::Press,
            Hold::Meter(_) | Hold::Button(_) => Hand::Pass,
        }
    }
}

/// What a list belongs to
#[derive(Clone, Copy, Debug, PartialEq)]
enum Whose {
    Part(usize),
    Sounds,
    #[cfg_attr(not(any(test, volund_app)), allow(dead_code, reason = "only a program without a DAW has a foot"))]
    Foot(Column),
}

/// An opened list
struct Open {
    whose: Whose,
    rows: Vec<String>,
    lead: usize, // how many rows at the top are not choices but things to do
    from: Area, // what it opens from
    over: usize, // the marked row
    way: Spring, // the shape is closed at 0 and open at 1
    mark: Spring,
    slide: Spring, // when it does not fit, how many columns it has scrolled
    closing: bool,
}
impl Open {
    fn new(whose: Whose, rows: Vec<String>, lead: usize, from: Area, now: usize) -> Self {
        Open { whose, rows, lead, from, over: now, way: Spring::new(0.0), mark: Spring::new(now as f32), slide: Spring::new(0.0), closing: false }
    }
}

/// Given host values, returns one cycle of the chosen sound. None if it cannot be sounded
pub(crate) type Listen = Box<dyn FnMut(&[f64]) -> Option<Wave> + Send>;

fn sine() -> Wave {
    std::array::from_fn(|i| (std::f32::consts::TAU * i as f32 / CYCLE as f32).sin())
}

pub(crate) struct Screen {
    pub face: Face,
    pub width: usize,
    pub height: usize,
    paper: Paper,
    poses: Vec<Pose>,
    pub meters: Vec<Box<dyn Piece>>, // in the same order as face.meters
    given: Vec<Vec<f32>>, // the values that each meter was given last. Empty for one that moves no knobs
    grabbed: Vec<usize>, // the knobs that a part of the product is moving now
    pub buttons: Vec<Button>, // in the same order as face.buttons
    pressed: Vec<usize>, // buttons that counted and have not been handed over yet
    over: Option<usize>,         // the meter the mouse is over
    page: usize,
    slide: Spring, // what can be seen now. Counted in page numbers
    tab: Leap,     // the line under the current page
    taste: Option<Listen>,
    shown: Vec<f64>, // the values that are drawn now
    turned: bool, // a value was changed on the window's side since the last step()
    stale: Vec<bool>, // parts to draw again for reasons other than their value. The buttons come after them
    hold: Option<Hold>,
    open: Option<Open>,
    called: bool, // a screen reader brought the keys here
    focus: Option<usize>, // what the keys move. If it is larger than the number of parts, the buttons that follow them
    typing: Option<Typing>,
    bar: Option<Bar>, // the name of the sound
    host: Host,
    wants: Vec<Want>, // what was asked about the sounds and has not been handed over yet
    foot: Option<Foot>, // only in a program without a DAW
    note: Note,
    pub canvas: Canvas,
}

/// The size of the window at 100 %: `ui.size`, or what the parts need. The foot is as large as the parts are, and comes below
fn natural(face: &Face, foot: f32) -> (f32, f32) {
    let (width, height) = face.size();
    (width, height + foot * zoom_for(face, 0.0, width, height))
}

/// The size that fits when the ratio of width to height is different
fn zoom_for(face: &Face, foot: f32, width: f32, height: f32) -> f32 {
    (width / face.width).min(height / (face.height + foot))
}

impl Screen {
    /// The first picture is already the shape after moving
    pub(crate) fn new(info: &'static PluginInfo, theme: Theme, zoom: f32, values: &[f64]) -> Self {
        let face = Face::new(info);
        let own = natural(&face, 0.0);
        let size = ((own.0 * zoom).ceil() as usize, (own.1 * zoom).ceil() as usize);
        let zoom = zoom * zoom_for(&face, 0.0, own.0, own.1);
        let poses = face.parts.iter().map(|part| face.pose(part, values, sine)).collect();
        let stale = vec![true; face.parts.len() + face.buttons.len() + 1];
        let bar = face.bar.map(Bar::new);
        let tab = Leap::at(face.tab_line(0));
        let meters: Vec<_> = (0..face.meters.len()).map(|i| face.piece(i)).collect();
        let given = vec![Vec::new(); meters.len()];
        let button = |press: &Press| Button::new(info.actions[press.action].name, info.actions[press.action].look, info.actions[press.action].feel, press.area);
        let buttons = face.buttons.iter().map(button).collect();
        let mut screen = Screen {
            face, width: 0, height: 0, paper: Paper { theme, zoom, shift: at(0.0, 0.0) }, poses, meters, given, grabbed: Vec::new(), buttons, pressed: Vec::new(), over: None, page: 0, slide: Spring::new(0.0), tab, taste: None, shown: values.into(), turned: false, stale, hold: None, open: None,
            called: false, focus: None, typing: None, bar, host: Host { rate: 48_000.0, lit: [0; 4], second: false }, wants: Vec::new(), foot: None, note: Note::new(), canvas: Canvas::new(0, 0, theme.ground),
        };
        for i in 0..screen.meters.len() {
            screen.give(i);
            // A part of the product starts where its parameters are, instead of running there from nothing. One that never rests gets one second
            if !screen.given[i].is_empty() {
                _ = (0..60).find(|_| !screen.meters[i].step(1.0 / 60.0));
            }
        }
        screen.lay(size, zoom);
        screen
    }

    // The order in which the canvas draws, the later ones in front: the title, the names of the pages, meters and parts of the product, knobs, buttons,
    // the opened list, the name of the sound. A name of the sound that was put lower is behind the list, which covers it there
    fn knobs_from(&self) -> usize {
        2 + self.meters.len()
    }
    fn buttons_from(&self) -> usize {
        self.knobs_from() + self.face.parts.len()
    }
    fn list_at(&self) -> usize {
        self.buttons_from() + self.buttons.len() + 1
    }
    fn bar_at(&self) -> usize {
        let is_low = self.face.bar.is_some_and(|area| self.face.bar_lens.real(area).y1 > self.face.list);
        if is_low { self.list_at() - 1 } else { self.list_at() + 1 }
    }

    /// Hands over the way to listen to the product's sound, for the waveform line. Without a waveform line, it is not taken
    pub(crate) fn listen(&mut self, taste: impl FnOnce() -> Listen) {
        if !self.poses.iter().any(|pose| matches!(pose, Pose::Walk { walk, .. } if walk.hears())) {
            return;
        }
        let mut taste = taste();
        // For a product that cannot be sounded, it becomes a straight line
        let first = taste(&self.shown).unwrap_or([0.0; CYCLE]);
        for (pose, stale) in self.poses.iter_mut().zip(&mut self.stale) {
            if let Pose::Walk { wave, .. } = pose {
                (**wave, *stale) = (Heard::new(first), true);
            }
        }
        self.taste = Some(taste);
        self.redraw();
    }

    /// Puts the row for the devices below everything else
    #[cfg(any(test, volund_app))]
    pub(crate) fn stand_alone(&mut self) {
        let info = self.face.info();
        self.foot = Some(Foot::new((self.face.width, self.face.height), !info.instrument, info.notes));
        let (width, height) = self.natural();
        self.resize(width.ceil() as usize, height.ceil() as usize);
    }
    /// Is it the window of a program without a DAW?
    pub(crate) fn is_alone(&self) -> bool {
        self.foot.is_some()
    }
    fn foot_high(&self) -> f32 {
        self.foot.as_ref().map_or(0.0, |foot| foot.high)
    }
    /// The size at 100 %
    pub(crate) fn natural(&self) -> (f32, f32) {
        natural(&self.face, self.foot_high())
    }
    /// Changes the size and draws everything again
    pub(crate) fn resize(&mut self, width: usize, height: usize) {
        self.lay((width, height), zoom_for(&self.face, self.foot_high(), width as f32, height as f32));
    }
    fn lay(&mut self, (width, height): (usize, usize), zoom: f32) {
        (self.width, self.height) = (width, height);
        let high = self.face.height + self.foot_high();
        let spare = |size: usize, own: f32| ((size as f32 / zoom - own) * 0.5).max(0.0);
        let shift = if width as f32 - self.face.width * zoom < 1.0 && height as f32 - high * zoom < 1.0 {
            at(0.0, 0.0) // a remainder of less than one pixel does not shift the lines
        } else {
            at(spare(width, self.face.width), spare(height, high))
        };
        self.paper = Paper { zoom, shift, ..self.paper };
        self.canvas = Canvas::new(width, height, self.paper.theme.ground);
        self.canvas.show(0, self.face.title(&self.paper));
        self.canvas.show(1, self.tabs());
        self.show_meters();
        self.stale.fill(true);
        if let Some(foot) = &mut self.foot {
            foot.stale = true;
        }
        self.explain();
        self.redraw();
    }
    fn tabs(&self) -> Vec<Mark> {
        if self.face.tabs.is_empty() { Vec::new() } else { self.face.tabs(&self.paper, &self.tab) }
    }

    // ---- Measured values ----

    /// Lets the meters hear the sound and values that arrived
    pub(crate) fn hear(&mut self, news: &News) {
        (self.host.rate, self.host.lit) = (news.rate, news.lit);
        for (i, piece) in self.meters.iter_mut().enumerate() {
            let sound = |which: usize| Sound { left: &news.sound[which][0], right: &news.sound[which][1], rate: news.rate };
            piece.told(&self.host);
            let Some(reading) = self.face.reading(i) else { continue };
            let ([left, right], rate) = match reading {
                Reading::Input => (news.sound[0].each_ref(), news.rate),
                Reading::Output => (news.sound[1].each_ref(), news.rate),
                Reading::Change => {
                    if !news.sound[1][0].is_empty() {
                        piece.weigh(&Change { before: sound(0), after: sound(1), late: news.late });
                    }
                    continue;
                }
                Reading::Drop { slot, .. } | Reading::Value { slot, .. } => ([&news.shown[slot]; 2], news.rate / GRID as f32),
            };
            if !left.is_empty() {
                piece.hear(&Sound { left, right, rate });
            }
        }
        for (press, button) in self.face.buttons.iter().zip(&mut self.buttons) {
            button.hear(&news.shown[self.face.info().actions[press.action].slot]);
        }
    }
    /// A or B
    pub(crate) fn side(&mut self, second: bool) {
        if self.host.second != second {
            self.host.second = second;
            self.meters.iter_mut().for_each(|piece| piece.told(&self.host));
        }
    }
    /// The file with this number is another one, or something has happened to it
    pub(crate) fn file(&mut self, which: usize, shown: &Shown) {
        self.meters.iter_mut().filter(|piece| piece.holds() == Some(which)).for_each(|piece| piece.show_file(shown));
    }
    /// Which file something dropped at that place is for. With only one in the window, it may be dropped anywhere
    pub(crate) fn file_at(&self, p: Point) -> Option<usize> {
        let seen = |i: usize| self.face.meters[i].page.is_none_or(|own| own == self.page);
        let all: Vec<_> = (0..self.meters.len()).filter(|&i| seen(i)).filter_map(|i| Some((self.meters[i].holds()?, self.face.meters[i].lens.real(self.face.meters[i].area)))).collect();
        match all[..] {
            [(only, _)] => Some(only),
            _ => all.iter().find(|(_, area)| area.has(p)).map(|found| found.0),
        }
    }
    fn show_meters(&mut self) {
        for (i, piece) in self.meters.iter().enumerate() {
            let focus = self.focus == Some(self.stop_of(i));
            let marks = self.paper_of(self.face.meters[i].page).map_or(Vec::new(), |paper| self.face.meter(i, &paper, &**piece, focus));
            self.canvas.show(2 + i, marks);
        }
    }
    /// Tells a meter that it was touched. Pressing twice in a row puts it back to how it began
    fn touch_meter(&mut self, i: usize, touch: &Touch, acts: &mut Vec<Act>) {
        let (from, lens) = (self.face.meter_from(i), self.face.meters[i].lens);
        let near = |p: Point| {
            let p = lens.near(p);
            at(p.x - from.x, p.y - from.y)
        };
        if touch.phase == Phase::Down && touch.taps == 2 {
            if !self.face.meters[i].moves().is_empty() {
                self.hold = None; // its knobs are at the default now, and stay there while the finger is still down
            }
            let before = self.meters[i].values().to_vec();
            if self.meters[i].twice(near(touch.at)) {
                self.carry(i, &before, acts);
                self.let_go(i, acts);
            } else {
                self.default_of(i, acts);
            }
            self.serve(i, acts);
            return;
        }
        let before = self.meters[i].values().to_vec();
        self.meters[i].touch(&Touch { at: near(touch.at), from: near(touch.from), ..*touch });
        if matches!(touch.phase, Phase::Down | Phase::Move | Phase::Up | Phase::Wheel) {
            self.carry(i, &before, acts);
        }
        if matches!(touch.phase, Phase::Up | Phase::Leave | Phase::Wheel) {
            self.let_go(i, acts);
        }
        self.serve(i, acts);
    }
    /// What a part wants besides moving knobs
    fn serve(&mut self, i: usize, acts: &mut Vec<Act>) {
        while let Some(ask) = self.meters[i].ask() {
            match ask {
                Ask::Play(key, force) => acts.push(Act::Play(key, force)),
                Ask::Side(second) => self.wants.push(Want::Side(second)),
                Ask::Copy => self.wants.push(Want::Copy),
                Ask::File(which, wish) => self.wants.push(Want::File(which, wish)),
            }
        }
    }

    // ---- Parts of the product that move knobs ----

    /// Hands what the part moved over to the host. It is told that a knob was grabbed when the knob moves for the first time
    fn carry(&mut self, i: usize, before: &[f32], acts: &mut Vec<Act>) {
        let (after, moves) = (self.meters[i].values().to_vec(), self.face.meters[i].moves().to_vec());
        for (j, (&to, param)) in after.iter().zip(moves).enumerate() {
            let info = &self.face.info().params[param];
            let host = Knob(info).to_host(to);
            if before.get(j) == Some(&to) || !to.is_finite() || info.same_host(self.shown[param], host) {
                continue;
            }
            if !self.grabbed.contains(&param) {
                self.grabbed.push(param);
                acts.push(Act::Grab(param));
            }
            self.turn(param, host, acts);
        }
    }
    fn let_go(&mut self, i: usize, acts: &mut Vec<Act>) {
        acts.extend(self.grabbed.drain(..).map(Act::Free));
        self.given[i].clear(); // it may have left a knob between two steps. It is told where the knob really is
    }
    /// Tells the part where its knobs stand, if that is new to it. Not in the middle of a press on it
    fn give(&mut self, i: usize) {
        let moves = self.face.meters[i].moves();
        if moves.is_empty() || self.hold == Some(Hold::Meter(i)) {
            return;
        }
        let now: Vec<f32> = moves.iter().map(|&param| Knob(&self.face.info().params[param]).to_part(self.shown[param])).collect();
        if now != self.given[i] {
            self.meters[i].set(&now);
            self.given[i] = now;
        }
    }
    /// Puts a part back to how it began, with the knobs it moves
    fn default_of(&mut self, i: usize, acts: &mut Vec<Act>) {
        self.meters[i].reset();
        self.given[i].clear();
        for param in self.face.meters[i].moves().to_vec() {
            self.set(param, self.face.info().params[param].default_host(), acts);
        }
    }
    fn key_to_part(&mut self, i: usize, key: Key, fine: bool, acts: &mut Vec<Act>) -> bool {
        let before = self.meters[i].values().to_vec();
        let used = self.meters[i].key(key, fine);
        self.carry(i, &before, acts);
        self.let_go(i, acts);
        self.serve(i, acts);
        match key {
            _ if used => {}
            Key::Delete | Key::Backspace => self.default_of(i, acts),
            Key::Escape => self.look_at(None),
            _ => return false,
        }
        true
    }

    // ---- Pages ----

    /// Turns the page. The parts slide sideways and change places
    fn leaf(&mut self, page: usize) {
        if page == self.page {
            return;
        }
        self.page = page;
        self.typing = None;
        if self.focus.and_then(|stop| self.page_of(stop)).is_some_and(|own| own != page) {
            self.look_at(None);
        }
    }
    /// Goes to that page without moving
    pub(crate) fn open_at(&mut self, page: usize) {
        self.leaf(page.min(self.face.tabs.len().max(1) - 1));
        (self.slide, self.tab) = (Spring::new(self.page as f32), Leap::at(self.face.tab_line(self.page)));
        self.lay((self.width, self.height), self.paper.zoom);
    }
    /// The paper for what is on that page. While the pages are being turned, it is a little to the side. None if it cannot be seen
    fn paper_of(&self, page: Option<usize>) -> Option<Paper> {
        let off = page.map_or(0.0, |page| page as f32 - self.slide.at);
        let Paper { shift, .. } = self.paper;
        (off.abs() < 0.999).then_some(Paper { shift: at(shift.x + off * self.face.width, shift.y), ..self.paper })
    }
    /// The part at that place, or else one right beside it
    fn hit(&self, p: Point) -> Option<usize> {
        self.face.hit(self.page, p, 0.0).or_else(|| self.face.hit(self.page, p, 8.0))
    }

    // What the keys can move, one after another: knobs, buttons, the name of the sound, parts of the product that move knobs, the columns of the foot

    /// The number of the meter `i` among them
    fn stop_of(&self, i: usize) -> usize {
        self.stale.len() + i
    }
    fn stops(&self) -> Vec<usize> {
        let (bar, moving) = (self.stale.len() - 1, (0..self.meters.len()).filter(|&i| self.face.meters[i].takes_keys()).map(|i| self.stop_of(i)));
        let foot = (0..self.foot.as_ref().map_or(0, |foot| foot.choices().count())).map(|i| self.stop_of(self.meters.len() + i));
        (0..bar).chain(self.bar.as_ref().map(|_| bar)).chain(moving).chain(foot).collect()
    }
    fn page_of(&self, stop: usize) -> Option<usize> {
        let parts = self.face.parts.len();
        if stop >= self.stale.len() {
            return self.face.meters.get(stop - self.stale.len()).and_then(|meter| meter.page); // the foot is the same on every page
        }
        self.face.parts.get(stop).map_or_else(|| self.face.buttons.get(stop - parts).and_then(|press| press.page), |part| part.page)
    }

    /// Turns window pixels into a place at 100 %
    pub(crate) fn place(&self, x: f32, y: f32) -> Point {
        at(x / self.paper.zoom - self.paper.shift.x, y / self.paper.zoom - self.paper.shift.y)
    }

    #[cfg(test)]
    pub(crate) fn theme(&self) -> Theme {
        self.paper.theme
    }
    #[cfg(test)]
    pub(crate) fn stand(&self) -> Stand {
        self.bar.as_ref().map_or(Stand::Shut, |bar| bar.stand)
    }
    /// Is the list of sounds open, and not closing?
    #[cfg(test)]
    pub(crate) fn is_listing(&self) -> bool {
        self.open.as_ref().is_some_and(|open| open.whose == Whose::Sounds && !open.closing)
    }
    /// The same for the list of a column of the foot
    #[cfg(test)]
    pub(crate) fn is_listing_foot(&self) -> bool {
        self.open.as_ref().is_some_and(|open| matches!(open.whose, Whose::Foot(_)) && !open.closing)
    }
    #[cfg(test)]
    pub(crate) fn page(&self) -> usize {
        self.page
    }
    #[cfg(test)]
    pub(crate) fn zoom(&self) -> f32 {
        self.paper.zoom
    }

    /// Is text being typed?
    pub(crate) fn writes(&self) -> bool {
        self.typing.is_some() || self.bar.as_ref().is_some_and(Bar::writes)
    }
    /// Are the keys taken from the host? Only while text is typed, or when a screen reader brought them here
    pub(crate) fn takes_keys(&self) -> bool {
        self.writes() || self.called
    }
    /// The knob that is being moved
    fn held(&self) -> Option<usize> {
        match self.hold {
            Some(Hold::Drag { part, .. }) => Some(self.face.parts[part].param),
            _ => None,
        }
    }
    fn is_held(&self, param: usize) -> bool {
        self.held() == Some(param) || self.grabbed.contains(&param)
    }

    // ---- Time and values ----

    /// Brings in the host's values and moves time on by `seconds`. true if anything is still moving. Meters do not count, since they depend on the sound
    pub(crate) fn step(&mut self, values: &[f64], seconds: f32) -> bool {
        let held = self.held();
        let mut changed = false;
        for (k, &value) in values.iter().enumerate() {
            // While the window itself is moving it, the old values that come back late from the host are not used
            if value == self.shown[k] || self.is_held(k) {
                continue;
            }
            (self.shown[k], changed) = (value, true);
            self.face.parts.iter().zip(&mut self.stale).for_each(|(part, stale)| *stale |= part.param == k);
        }
        (0..self.meters.len()).for_each(|i| self.give(i));
        changed |= std::mem::take(&mut self.turned);
        let mut moving = false;
        for (i, part) in self.face.parts.iter().enumerate() {
            let went = match &mut self.poses[i] {
                Pose::Leap(leap) => leap.step(self.face.goal(part, &self.shown), part.kind == Kind::Pick, seconds),
                Pose::Walk { walk, wave } => {
                    walk.pick(self.shown[part.param] as usize);
                    let walked = walk.step(seconds);
                    let mut heard = wave.step(seconds);
                    if let Some(taste) = self.taste.as_mut().filter(|_| walk.hears()) {
                        wave.due |= changed;
                        if wave.due && wave.wait == 0.0 {
                            // If it cannot be heard, it stays in the current shape
                            wave.hear(taste(&self.shown).unwrap_or(wave.goal()));
                        }
                        heard |= wave.due || wave.is_moving();
                    }
                    walked || heard
                }
                Pose::Dial { dial, turn } => {
                    turn.hold(held == Some(part.param));
                    dial.go(turn, self.shown[part.param] as f32);
                    dial.step(turn, seconds)
                }
                Pose::Latch { latch, flip } => {
                    (flip.on, flip.down) = (self.shown[part.param] >= 0.5, self.hold == Some(Hold::Press(i)));
                    latch.step(flip, seconds)
                }
            };
            if went {
                self.stale[i] = true;
                moving = true;
            }
        }
        for (i, button) in self.buttons.iter_mut().enumerate() {
            let (went, done) = button.step(seconds);
            if done {
                self.pressed.push(i);
            }
            self.stale[self.face.parts.len() + i] |= went;
            moving |= went;
        }
        if !self.face.tabs.is_empty() {
            if self.slide.go(self.page as f32, 0.05, 0.0008, seconds) {
                let pages = self.face.parts.iter().map(|part| part.page).chain(self.face.buttons.iter().map(|press| press.page));
                pages.zip(&mut self.stale).for_each(|(page, stale)| *stale |= page.is_some());
                moving = true;
            }
            if self.tab.step(self.face.tab_line(self.page), true, seconds) {
                self.canvas.show(1, self.tabs());
                moving = true;
            }
        }
        let (went, opens) = self.note.step(seconds);
        if let Some((help, from)) = opens.and_then(|topic| self.help(topic)) {
            self.note.tell(help, from, (self.face.width, self.face.height));
        }
        if went {
            self.explain();
            moving = true;
        }
        if let Some(bar) = &mut self.bar {
            let (waits, gone) = bar.step(seconds);
            *self.stale.last_mut().unwrap_or(&mut false) |= gone;
            moving |= waits;
        }
        if let Some(foot) = &mut self.foot {
            moving |= foot.step(seconds);
        }
        if let Some(open) = &mut self.open {
            let Grid { columns, rows, fit, .. } = Grid::of(&self.face, open);
            let column = open.over / rows;
            let slide = (column as f32 - fit as f32 + 1.0).max(0.0).min((columns.max(fit) - fit) as f32);
            let mut went = open.way.go(f32::from(!open.closing), 0.05, 0.002, seconds);
            went |= open.mark.go(open.over as f32, 0.03, 0.004, seconds);
            went |= open.slide.go(slide, 0.06, 0.002, seconds);
            let gone = open.closing && !went;
            if let (Some(foot), Whose::Foot(_)) = (&mut self.foot, open.whose) {
                foot.stale |= went || gone;
            }
            if gone {
                self.open = None;
            }
            self.unroll();
            moving |= went;
        }
        if !self.meters.is_empty() {
            self.meters.iter_mut().for_each(|piece| {
                piece.step(seconds);
            });
            self.show_meters();
        }
        self.redraw();
        moving
    }

    fn redraw(&mut self) {
        for i in 0..self.face.parts.len() {
            if std::mem::take(&mut self.stale[i]) {
                let mood = Mood { focus: self.focus == Some(i), typing: self.typing.as_ref().filter(|typing| typing.part == i) };
                let paper = self.paper_of(self.face.parts[i].page);
                let marks = paper.map_or(Vec::new(), |paper| self.face.shapes(i, &paper, &self.shown, &self.poses[i], mood));
                self.canvas.show(self.knobs_from() + i, marks);
            }
        }
        let from = self.face.parts.len();
        for (i, button) in self.buttons.iter().enumerate() {
            if std::mem::take(&mut self.stale[from + i]) {
                let Press { page, lens, .. } = self.face.buttons[i];
                let marks = self.paper_of(page).map_or(Vec::new(), |paper| lens.paper(&paper).draw(|to| button.draw(to, self.focus == Some(from + i))));
                self.canvas.show(self.buttons_from() + i, marks);
            }
        }
        if let (true, Some(bar)) = (self.stale.last_mut().is_some_and(std::mem::take), &self.bar) {
            let marks = self.face.bar_lens.paper(&self.paper).draw(|to| bar.draw(to, self.focus == Some(from + self.buttons.len())));
            self.canvas.show(self.bar_at(), marks);
        }
        let focus = self.focus.and_then(|i| self.foot_at(i));
        if let Some(foot) = &mut self.foot
            && std::mem::take(&mut foot.stale)
        {
            let open = self.open.as_ref().and_then(|open| if let Whose::Foot(column) = open.whose { Some((column, open.way.at)) } else { None });
            let marks = self.paper.draw(|to| foot.draw(to, open, focus));
            self.canvas.show(self.list_at() + 2, marks);
        }
    }

    /// The help of a part, and where the part is
    fn help(&self, topic: Topic) -> Option<(&'static str, Area)> {
        let (help, area) = match topic {
            Topic::Part(i) => (self.face.param(i).help, self.face.parts[i].lens.real(self.face.parts[i].area)),
            Topic::Button(i) => (self.face.info().actions[self.face.buttons[i].action].help, self.face.buttons[i].lens.real(self.face.buttons[i].area)),
        };
        (!help.is_empty()).then_some((help, area))
    }
    /// Draws the help again
    fn explain(&mut self) {
        let marks = if self.note.is_seen() { self.paper.draw(|to| self.note.draw(to, (self.face.width, self.face.height))) } else { Vec::new() };
        self.canvas.show(self.list_at() + 3, marks);
    }

    /// Draws the opened list again
    fn unroll(&mut self) {
        let marks = self.open.as_ref().map_or(Vec::new(), |open| self.list(open));
        self.canvas.show(self.list_at(), marks);
    }

    // ---- Drawing ----

    /// Paints what has to be painted again and hands over the tiles one by one. Returns how many were painted
    pub(crate) fn paint(&mut self, give: impl FnMut(&Tile)) -> usize {
        self.canvas.paint(give)
    }
    /// Paints what has to be painted again and puts it in a place the size of one window
    pub(crate) fn paint_into(&mut self, to: &mut [u32]) -> usize {
        let width = self.width;
        self.paint(|tile| {
            for y in 0..tile.height {
                let from = (tile.y + y) * width + tile.x;
                to[from..from + tile.width].copy_from_slice(&tile.pixels[y * TILE..][..tile.width]);
            }
        })
    }

    /// The list. The line under the name grows to the width of the window, and the names line up below it.
    /// The list of a column of the foot comes up from there, and the line stays under the column
    fn list(&self, open: &Open) -> Vec<Mark> {
        let grid @ Grid { high, rows, wide, edge, .. } = Grid::of(&self.face, open);
        let t = open.way.at.clamp(0.0, 1.0);
        let from_below = matches!(open.whose, Whose::Foot(_));
        let (width, height) = (self.face.width, self.face.height);
        self.paper.draw(|to| {
            let top = self.face.list - 8.0;
            to.faded(span(t, 0.0, 0.45), |to| to.block(Area { x0: 0.0, y0: top - 6.0, x1: width, y1: height }, GROUND));
            if !from_below {
                let y = mix(open.from.y0 + 32.0, top, ease(t));
                let (x0, x1) = (mix(open.from.x0, MARGIN, ease(t)), mix(open.from.x1, width - MARGIN, ease(t)));
                to.line(at(x0, y), at(x1, y), mix(THIN, 4.0, t), INK.times(mix(0.5, 1.0, t)));
            }
            if edge {
                let (x, y) = (-self.paper.shift.x, self.face.list + high * (open.mark.at + 0.5));
                to.line(at(x + 3.5, y - 10.0 * t), at(x + 3.5, y + 10.0 * t), 7.0, INK.times(t));
            }
            to.within(Area { x0: MARGIN - 14.0, y0: top, x1: width - MARGIN + 14.0, y1: height }, |to| {
                for (i, step) in open.rows.iter().enumerate() {
                    let (column, row) = (i / rows, i % rows);
                    let come = span(t, 0.2 + 0.05 * row as f32, 0.6 + 0.05 * row as f32);
                    let on = (1.0 - (open.mark.at - i as f32).abs()).clamp(0.0, 1.0);
                    let x = MARGIN + (column as f32 - open.slide.at) * wide;
                    let y = self.face.list + high * (row as f32 + 0.5) + 4.0;
                    if !grid.visible(column as f32, open.slide.at) {
                        continue;
                    }
                    let (aside, away) = (if edge { 0.0 } else { 13.0 * on }, if from_below { 8.0 } else { -8.0 });
                    to.fitted(step, at(x + aside, y + away * (1.0 - ease(come))), NAME, INK.times((0.6 + 0.4 * on) * come), Side::Left, wide - 18.0);
                    if !edge {
                        to.line(at(x, y - 4.5 - 7.0 * on), at(x, y - 4.5 + 7.0 * on), 4.0, INK.times(on * come));
                    }
                    if i + 1 == open.lead {
                        to.line(at(x, y + 8.5), at(x + wide - 18.0, y + 8.5), THIN, HINT.times(come)); // what can be done, and below it the choices
                    }
                }
            });
        })
    }

    // ---- Touching ----

    /// The finger or the mouse. Adds to `acts` what to tell the host. What to do in which situation is in the table of [`hand::next`]
    pub(crate) fn touch(&mut self, touch: &Touch, acts: &mut Vec<Act>) {
        let mut aim = None;
        let turn = match touch.phase {
            Phase::Down => {
                if self.hold.is_none() {
                    self.settle_keys(touch.at, acts);
                }
                aim = self.aim(touch.at);
                Turn::Down(match aim.map(Hold::hand) {
                    None | Some(Hand::Idle) => Spot::Empty,
                    Some(Hand::Drag) if touch.taps == 2 => Spot::Twice,
                    Some(Hand::Drag) => Spot::Knob,
                    Some(Hand::Press) => Spot::Press,
                    Some(Hand::Pass) => Spot::Pass,
                })
            }
            Phase::Move | Phase::Over => Turn::Move,
            Phase::Up => Turn::Up,
            Phase::Leave => Turn::Lost,
            Phase::Wheel => Turn::Wheel,
        };
        let (to, act) = hand::next(self.hand(), turn);
        let own = self.hold.or(aim);
        self.hold = own.filter(|_| to != Hand::Idle);
        match (act, own) {
            (Do::Nothing | Do::Keys, _) => {}
            (Do::Again, _) => {
                self.hold = own;
                self.touch(&Touch { phase: Phase::Leave, ..*touch }, acts);
                self.touch(touch, acts);
            }
            (Do::Grab, Some(Hold::Drag { part, exact, .. })) => self.grab(part, exact, touch, acts),
            (Do::Default, Some(Hold::Drag { part, .. })) => self.set(self.face.parts[part].param, self.face.param(part).default_host(), acts),
            (Do::Pull, Some(Hold::Drag { part, last, exact })) => self.pull(part, last, exact, touch, acts),
            (Do::Free, Some(Hold::Drag { part, .. })) => acts.push(Act::Free(self.face.parts[part].param)),
            (Do::Follow, _) => self.follow(touch.at),
            (Do::Decide, Some(hold)) => self.decide(hold, touch, acts),
            (Do::Pass, Some(Hold::Meter(i))) => self.touch_meter(i, touch, acts),
            (Do::Pass, Some(Hold::Button(i))) => self.touch_button(i, touch),
            (Do::Hover, _) => self.hover(touch, acts),
            (Do::Nudge, _) => self.wheel(touch, acts),
            (Do::Grab | Do::Default | Do::Pull | Do::Free | Do::Decide | Do::Pass, _) => unreachable!("what is pressed and the table disagree"),
        }
        match touch.phase {
            Phase::Down | Phase::Wheel => self.note.used(),
            Phase::Leave => self.note.point(None),
            Phase::Over | Phase::Move | Phase::Up => {}
        }
        if touch.phase == Phase::Leave
            && let Some(i) = self.over.take()
        {
            self.touch_meter(i, touch, acts);
        }
        self.redraw();
    }
    pub(crate) fn hand(&self) -> Hand {
        self.hold.map_or(Hand::Idle, Hold::hand)
    }

    /// Something else was touched. Settles the number that was being typed, and the keys no longer go to the part
    fn settle_keys(&mut self, p: Point, acts: &mut Vec<Act>) {
        if self.is_covered() {
            return;
        }
        if !self.finish_typing(acts) {
            self.typing = None; // something else was touched while it still could not be read
        }
        if self.bar.as_ref().is_some_and(Bar::writes) && self.bar_spot(p).is_none() {
            self.turn_bar(bar::Turn::Away);
        }
        self.look_at(None);
    }
    /// Does a list lie over the parts, or has one been asked for that is about to come?
    fn is_covered(&self) -> bool {
        let is_coming = self.bar.as_ref().is_some_and(|bar| bar.stand == Stand::Open) || self.foot.as_ref().is_some_and(Foot::is_open);
        is_coming || self.open.as_ref().is_some_and(|open| !open.closing)
    }
    fn bar_spot(&self, p: Point) -> Option<On> {
        self.bar.as_ref()?.spot(self.face.bar_lens.near(p))
    }
    /// What would be pressed by pressing here
    fn aim(&self, p: Point) -> Option<Hold> {
        let column = self.foot.as_ref().and_then(|foot| foot.spot(p)).map(Hold::Foot);
        if self.is_covered() {
            // From the list of one column straight to that of another
            return column.filter(|_| self.foot.as_ref().is_some_and(Foot::is_open)).or(Some(Hold::Choose));
        }
        if column.is_some() {
            return column;
        }
        if let Some(on) = self.bar_spot(p) {
            return Some(Hold::Bar(on));
        }
        // From the front to the back
        if let Some(button) = self.face.button(self.page, p, 0.0) {
            return Some(Hold::Button(button));
        }
        let over = || self.face.over(self.page, p).map(Hold::Meter);
        let other = || over().or_else(|| self.face.tab(p).map(Hold::Page)).or_else(|| self.face.button(self.page, p, 6.0).map(Hold::Button));
        let exact = self.face.hit(self.page, p, 0.0);
        exact.is_none().then(other).flatten().or_else(|| {
            let part = exact.or_else(|| self.hit(p))?;
            if !matches!(self.face.parts[part].kind, Kind::Knob | Kind::Turn) || self.face.is_label(part, p) {
                return Some(Hold::Press(part));
            }
            Some(Hold::Drag { part, last: p, exact: self.shown[self.face.parts[part].param] / self.face.param(part).host_max() })
        })
    }
    /// Marks the row under the finger in the opened list
    /// In the margin beside the columns it is a row of the next hidden column, so the list slides on. It can be chosen only once it is shown
    fn follow(&mut self, p: Point) {
        if let (Some((i, _)), Some(open)) = (self.spot(p), &mut self.open) {
            open.over = i;
        }
    }
    /// Passed over it without pressing
    fn hover(&mut self, touch: &Touch, acts: &mut Vec<Act>) {
        self.follow(touch.at);
        let topic = self.aim(touch.at).filter(|_| self.typing.is_none()).and_then(|hold| match hold {
            Hold::Drag { part, .. } | Hold::Press(part) => Some(Topic::Part(part)),
            Hold::Button(i) => Some(Topic::Button(i)),
            Hold::Page(_) | Hold::Meter(_) | Hold::Bar(_) | Hold::Foot(_) | Hold::Choose => None,
        });
        self.note.point(topic.filter(|&topic| self.help(topic).is_some()));
        let touch = &Touch { phase: Phase::Over, ..*touch };
        let over = self.face.over(self.page, touch.at).filter(|_| self.open.is_none());
        if let Some(before) = self.over.filter(|_| self.over != over) {
            self.touch_meter(before, &Touch { phase: Phase::Leave, ..*touch }, acts);
        }
        self.over = over;
        if let Some(i) = over {
            self.touch_meter(i, touch, acts);
        }
    }

    fn grab(&mut self, part: usize, mut exact: f64, touch: &Touch, acts: &mut Vec<Act>) {
        let param = self.face.parts[part].param;
        acts.push(Act::Grab(param));
        // Some looks jump to where they are pressed
        if let Pose::Dial { dial, turn } = &mut self.poses[part] {
            let ((fit, from), p) = (self.face.fit(part, dial), self.face.parts[part].lens.near(touch.at));
            if let Some(to) = dial.press(turn, &fit, at(p.x - from.x, p.y - from.y)) {
                exact = to;
                let to = dial.snapped(turn, exact);
                self.turn_to(param, to, acts);
            }
        }
        self.hold = Some(Hold::Drag { part, last: touch.at, exact });
    }

    fn pull(&mut self, part: usize, last: Point, mut exact: f64, touch: &Touch, acts: &mut Vec<Act>) {
        let (param, info) = (self.face.parts[part].param, self.face.param(part));
        // For those with steps, one step takes 36 pixels, or fewer when there are many
        let long = if info.curve == Curve::Step { LONG.min(36.0 * info.host_max()) } else { LONG };
        let to = if let Pose::Dial { dial, turn } = &mut self.poses[part] {
            let ((fit, from), lens) = (self.face.fit(part, dial), self.face.parts[part].lens);
            let near = |p: Point| {
                let p = lens.near(p);
                at(p.x - from.x, p.y - from.y)
            };
            exact = dial.pull(turn, &fit, (near(last), near(touch.at)), exact, long as f32 / lens.scale(), touch.fine); // as far for a large part as for a small one
            dial.snapped(turn, exact)
        } else {
            let moved = f64::from(touch.at.x - last.x - (touch.at.y - last.y));
            exact = (exact + moved / long * if touch.fine { FINE } else { 1.0 }).clamp(0.0, 1.0);
            exact
        };
        self.hold = Some(Hold::Drag { part, last: touch.at, exact });
        self.turn_to(param, to, acts);
    }

    /// Something that counts on release was released
    fn decide(&mut self, hold: Hold, touch: &Touch, acts: &mut Vec<Act>) {
        match hold {
            Hold::Page(page) if self.face.tab(touch.at) == Some(page) => self.leaf(page),
            Hold::Bar(on) if self.bar_spot(touch.at) == Some(on) => self.press_bar(on),
            Hold::Foot(column) if self.foot.as_ref().and_then(|foot| foot.spot(touch.at)) == Some(column) => self.press_foot(column),
            Hold::Press(part) if self.hit(touch.at) == Some(part) => {
                let param = self.face.parts[part].param;
                match self.face.parts[part].kind {
                    Kind::Knob if far(touch.at, touch.from) < CLICK => self.type_into(part, ""),
                    Kind::Knob | Kind::Turn => {}
                    Kind::Switch => self.set(param, 1.0 - self.shown[param], acts),
                    Kind::Pick => self.set(param, self.face.word(part, touch.at) as f64, acts),
                    Kind::List => self.unfold(part),
                }
            }
            Hold::Choose => {
                // Releasing in the same single press that opened it does not close it. Pressing outside closes it without choosing
                if let Some(i) = self.row(touch.at) {
                    self.choose(i, acts);
                } else if !self.on_list(touch.at) {
                    self.shut();
                }
            }
            _ => {}
        }
    }

    fn wheel(&mut self, touch: &Touch, acts: &mut Vec<Act>) {
        let turn = touch.turn.x - touch.turn.y;
        if let Some(open) = self.open.as_mut().filter(|open| !open.closing) {
            let last = open.rows.len() - 1;
            open.over = if turn < 0.0 { (open.over + 1).min(last) } else { open.over.saturating_sub(1) };
            return;
        }
        if let Some(i) = self.face.over(self.page, touch.at).filter(|&i| matches!(self.face.meters[i].shows, Shows::Own(..))) {
            return self.touch_meter(i, touch, acts);
        }
        if let Some(part) = self.hit(touch.at) {
            // For choices, turning up goes to the previous one, turning down to the next one
            let way = if matches!(self.face.parts[part].kind, Kind::Pick | Kind::List) { -turn } else { turn };
            self.nudge(part, f64::from(way), touch.fine, acts);
        }
    }

    // ---- Keys ----

    /// true if it was used. What was not used goes back to the host
    pub(crate) fn key(&mut self, key: Key, fine: bool, acts: &mut Vec<Act>) -> bool {
        let used = self.pass(key, fine, acts);
        if used && key == Key::Tab {
            let parts = self.face.parts.len();
            let topic = self.focus.and_then(|i| if i < parts { Some(Topic::Part(i)) } else { (i < parts + self.buttons.len()).then_some(Topic::Button(i - parts)) });
            self.note.point(topic.filter(|&topic| self.help(topic).is_some()));
        } else if used {
            self.note.used();
        }
        self.redraw();
        used
    }
    fn pass(&mut self, key: Key, fine: bool, acts: &mut Vec<Act>) -> bool {
        if hand::next(self.hand(), Turn::Key).1 != Do::Keys {
            return false;
        }
        // For those who work with a screen reader, Space presses. For the others it belongs to the host: play and stop
        let key = if self.called && !self.writes() && key == Key::Char(' ') { Key::Enter } else { key };
        if self.typing.is_some() {
            return self.write(key, fine, acts);
        }
        if self.bar.as_ref().is_some_and(Bar::writes) {
            self.write_name(key);
            return true;
        }
        if let Some(open) = self.open.as_mut().filter(|open| !open.closing) {
            let (last, rows) = (open.rows.len() - 1, Grid::of(&self.face, open).rows);
            match key {
                Key::Up => open.over = open.over.saturating_sub(1),
                Key::Down => open.over = (open.over + 1).min(last),
                Key::Left => open.over = open.over.saturating_sub(rows),
                Key::Right => open.over = (open.over + rows).min(last),
                Key::Home => open.over = 0,
                Key::End => open.over = last,
                Key::Enter => {
                    let over = open.over;
                    self.choose(over, acts);
                }
                Key::Escape => self.shut(),
                _ => return false,
            }
            return true;
        }
        if self.is_covered() {
            // The list comes with the next frame. Until then, no key is meant for what is below it
            if key == Key::Escape {
                self.shut();
            }
            return true;
        }
        if key == Key::Tab {
            let stops = self.stops();
            let count = stops.len();
            if count == 0 {
                return false;
            }
            let now = self.focus.and_then(|focus| stops.iter().position(|stop| *stop == focus));
            let next = stops[now.map_or(if fine { count - 1 } else { 0 }, |i| (i + if fine { count - 1 } else { 1 }) % count)];
            let called = self.called; // turning the page lets go of the part, but the keys go on to the next one
            if let Some(page) = self.page_of(next) {
                self.leaf(page);
            }
            self.look_at(Some(next));
            self.called = called;
            return true;
        }
        let Some(part) = self.focus else { return false };
        if let Some(column) = self.foot_at(part) {
            match key {
                Key::Enter => self.press_foot(column),
                Key::Escape => self.look_at(None),
                _ => return false,
            }
            return true;
        }
        if let Some(i) = part.checked_sub(self.stale.len()) {
            return self.key_to_part(i, key, fine, acts);
        }
        if let Some(i) = part.checked_sub(self.face.parts.len()) {
            if i == self.buttons.len() {
                match key {
                    Key::Up | Key::Left => self.press_bar(On::Previous),
                    Key::Down | Key::Right => self.press_bar(On::Next),
                    Key::Enter => self.press_bar(On::Name),
                    Key::Escape => self.look_at(None),
                    _ => return false,
                }
                return true;
            }
            match key {
                Key::Enter if self.buttons[i].enter() => self.pressed.push(i),
                Key::Enter => {}
                Key::Escape => self.look_at(None),
                _ => return false,
            }
            return true;
        }
        let (param, info, kind) = (self.face.parts[part].param, self.face.param(part), self.face.parts[part].kind);
        match key {
            Key::Up | Key::Right => self.nudge(part, 1.0, fine, acts),
            Key::Down | Key::Left => self.nudge(part, -1.0, fine, acts),
            Key::Home => self.set(param, 0.0, acts),
            Key::End => self.set(param, info.host_max(), acts),
            Key::Delete | Key::Backspace => self.set(param, info.default_host(), acts),
            Key::Escape => self.look_at(None),
            Key::Enter => match kind {
                Kind::Knob => self.type_into(part, ""),
                Kind::Switch => self.set(param, 1.0 - self.shown[param], acts),
                Kind::Turn | Kind::Pick => self.set(param, (self.shown[param] + 1.0) % (info.host_max() + 1.0), acts),
                Kind::List => self.unfold(part),
            },
            Key::Char(c) if kind == Kind::Knob && (c.is_ascii_digit() || "+-.,".contains(c)) => self.type_into(part, c.encode_utf8(&mut [0; 4])),
            _ => return false,
        }
        true
    }

    fn look_at(&mut self, part: Option<usize>) {
        self.called &= part.is_some();
        if part.is_none() && self.focus.is_some() {
            self.note.point(None); // the help that the keys brought up goes with them
        }
        for i in [std::mem::replace(&mut self.focus, part), part].into_iter().flatten() {
            if let (Some(_), Some(foot)) = (self.foot_at(i), &mut self.foot) {
                foot.stale = true;
                continue;
            }
            if let Some(stale) = self.stale.get_mut(i) {
                *stale = true;
            }
            if let Some(button) = i.checked_sub(self.face.parts.len()).and_then(|i| self.buttons.get_mut(i)) {
                button.leave(); // a hold that was started with Enter
            }
        }
    }

    // ---- Buttons ----

    fn touch_button(&mut self, i: usize, touch: &Touch) {
        let lens = self.face.buttons[i].lens;
        if self.buttons[i].touch(&Touch { at: lens.near(touch.at), from: lens.near(touch.from), ..*touch }) {
            self.pressed.push(i);
        }
    }
    /// Hands over the buttons that counted, in order. A hold counts while nothing is touched, so this is called after `step`
    pub(crate) fn presses(&mut self) -> impl Iterator<Item = usize> {
        std::mem::take(&mut self.pressed).into_iter().map(|i| self.face.buttons[i].action)
    }

    /// The host took the keys away from this window
    pub(crate) fn leave(&mut self) {
        if let Some(typing) = self.typing.take() {
            self.stale[typing.part] = true;
        }
        if self.bar.as_ref().is_some_and(Bar::writes) {
            self.turn_bar(bar::Turn::Away);
        }
        self.look_at(None);
        self.redraw();
    }

    // ---- The name of the sound ----

    /// Hands over what was asked about the sounds, in order
    pub(crate) fn wants(&mut self) -> Vec<Want> {
        std::mem::take(&mut self.wants)
    }
    /// Which sound it is now, and whether a knob has moved since
    pub(crate) fn name(&mut self, name: &str, changed: bool) {
        self.refresh_bar(|bar| bar.show(name, changed));
    }
    /// Something about the sounds that the user has to know
    pub(crate) fn say(&mut self, message: String) {
        self.refresh_bar(|bar| {
            bar.say(message);
            true
        });
    }
    /// The answer to [`Want::Names`]: opens the list. `back` is the name of the sound it can go back to
    pub(crate) fn unfold_sounds(&mut self, all: Vec<sounds::Sound>, now: Option<usize>, back: Option<String>) {
        let Some(bar) = self.bar.as_mut().filter(|bar| bar.stand == Stand::Open) else { return };
        (bar.all, bar.back) = (all, back);
        let (rows, lead, from) = (bar.rows(), bar.lead(), self.face.bar_lens.real(bar.area));
        self.open = Some(Open::new(Whose::Sounds, rows, lead, from, now.map_or(0, |now| lead + now)));
    }
    fn refresh_bar(&mut self, change: impl FnOnce(&mut Bar) -> bool) {
        if let (Some(bar), Some(stale)) = (&mut self.bar, self.stale.last_mut()) {
            *stale |= change(bar);
        }
    }
    fn press_bar(&mut self, on: On) {
        match on {
            On::Previous => self.want_after(bar::Turn::Arrow, Want::Step(-1)),
            On::Next => self.want_after(bar::Turn::Arrow, Want::Step(1)),
            On::Name => self.want_after(bar::Turn::Name, Want::Names),
            On::Finish => self.finish_name(),
        }
    }
    /// What to do in which situation is in the table of [`bar::next`]. Returns what is left to do
    fn turn_bar(&mut self, turn: bar::Turn) -> bar::Do {
        let Some(bar) = &mut self.bar else { return bar::Do::Nothing };
        let (stand, act) = bar::next(bar.stand, turn);
        bar.stand = stand;
        match act {
            bar::Do::Refuse => bar.refuse(),
            bar::Do::Fold => self.fold(),
            _ => {}
        }
        self.refresh_bar(|_| true);
        act
    }
    fn want_after(&mut self, turn: bar::Turn, want: Want) {
        if matches!(self.turn_bar(turn), bar::Do::Step | bar::Do::Unfold | bar::Do::Load | bar::Do::Back | bar::Do::Save) {
            self.wants.push(want);
        }
    }
    fn finish_name(&mut self) {
        if let Some((turn, name)) = self.bar.as_ref().map(|bar| (bar.finished(), bar.to_save())) {
            self.want_after(turn, Want::Save(name));
        }
    }
    fn write_name(&mut self, key: Key) {
        let c = match key {
            Key::Char(c) => Some(c),
            Key::Backspace | Key::Delete => None,
            Key::Enter => return self.finish_name(),
            Key::Escape => {
                self.turn_bar(bar::Turn::Escape);
                return;
            }
            _ => return,
        };
        if self.turn_bar(bar::Turn::Type) == bar::Do::Edit {
            self.refresh_bar(|bar| {
                bar.edit(c);
                true
            });
        }
    }
    /// A row of the list of sounds was chosen
    fn choose_sound(&mut self, row: usize) {
        let Some(bar) = &self.bar else { return };
        let (turn, sound) = (bar.chosen(row), row.checked_sub(bar.lead()).and_then(|i| bar.all.get(i)).cloned());
        match (turn, sound) {
            (bar::Turn::Sound, Some(sound)) => self.want_after(turn, Want::Load(sound)),
            (bar::Turn::Back, _) => self.want_after(turn, Want::Back),
            _ if self.turn_bar(turn) == bar::Do::Begin => self.refresh_bar(|bar| {
                bar.begin();
                true
            }),
            _ => {}
        }
    }

    // ---- The foot ----

    /// The column that is meant by a number for the keys
    fn foot_at(&self, focus: usize) -> Option<Column> {
        self.foot.as_ref()?.choices().nth(focus.checked_sub(self.stale.len() + self.meters.len())?)
    }
    fn press_foot(&mut self, column: Column) {
        if self.foot.as_mut().is_some_and(|foot| foot.press(column) == foot::Do::Fold) {
            self.fold();
        }
    }
    #[cfg(any(test, volund_app))]
    pub(crate) fn foot(&mut self) -> Option<&mut Foot> {
        self.foot.as_mut()
    }
    /// The answer to [`foot::Want::Rows`]: opens the list
    #[cfg(any(test, volund_app))]
    pub(crate) fn unfold_foot(&mut self, column: Column, rows: Vec<String>, now: usize) {
        const COVERED: f32 = 0.45; // from here on, nothing can be seen through the list
        let Some(foot) = self.foot.as_mut().filter(|foot| foot.waits_for(column)) else { return };
        let Some(from) = foot.area(column) else { return };
        foot.stale = true;
        let before = self.open.take().filter(|open| matches!(open.whose, Whose::Foot(_)));
        let open = self.open.insert(Open::new(Whose::Foot(column), rows, 0, from, now));
        open.way = Spring::new(before.map_or(0.0, |before| before.way.at.min(COVERED))); // from one to another, the parts do not come into view
    }

    // ---- Typing numbers ----

    fn type_into(&mut self, part: usize, text: &str) {
        self.look_at(Some(part));
        self.typing = Some(Typing { part, text: text.into(), wrong: false });
        self.stale[part] = true;
    }
    fn write(&mut self, key: Key, fine: bool, acts: &mut Vec<Act>) -> bool {
        let Some(typing) = &mut self.typing else { return false };
        self.stale[typing.part] = true;
        match key {
            Key::Char(c) => {
                if typing.text.chars().count() < MOST && !c.is_control() {
                    typing.text.push(c);
                }
                typing.wrong = false;
            }
            Key::Backspace | Key::Delete => {
                typing.text.pop();
                typing.wrong = false;
            }
            Key::Escape => self.typing = None,
            Key::Tab if self.finish_typing(acts) => return self.pass(Key::Tab, fine, acts),
            Key::Enter => {
                self.finish_typing(acts);
            }
            _ => {}
        }
        true
    }
    /// Sets it to the typed number. If empty, ends without changing it. If it cannot be read, leaves it so that it can be corrected, and returns false
    fn finish_typing(&mut self, acts: &mut Vec<Act>) -> bool {
        let Some(typing) = &mut self.typing else { return true };
        let (part, text) = (typing.part, typing.text.trim().to_owned());
        self.stale[part] = true;
        if !text.is_empty() {
            let Some(x) = self.face.param(part).parse(&text) else {
                typing.wrong = true;
                return false;
            };
            self.set(self.face.parts[part].param, x, acts);
        }
        self.typing = None;
        true
    }

    // ---- List ----

    fn unfold(&mut self, part: usize) {
        let now = self.shown[self.face.parts[part].param] as usize;
        let rows = self.face.param(part).steps.iter().map(|step| step.to_string()).collect();
        self.open = Some(Open::new(Whose::Part(part), rows, 0, self.face.parts[part].lens.real(self.face.parts[part].area), now));
    }
    /// Closes it without choosing
    fn shut(&mut self) {
        if self.bar.as_ref().is_some_and(|bar| bar.stand == Stand::Open) {
            self.turn_bar(bar::Turn::Away);
        } else {
            _ = self.foot.as_mut().map(|foot| foot.turn(foot::Turn::Away));
            self.fold();
        }
    }
    fn fold(&mut self) {
        if let Some(open) = &mut self.open {
            open.closing = true;
        }
    }
    fn choose(&mut self, row: usize, acts: &mut Vec<Act>) {
        if let Some(open) = &mut self.open {
            open.over = row;
            match open.whose {
                Whose::Part(part) => self.set(self.face.parts[part].param, row as f64, acts),
                Whose::Sounds => self.choose_sound(row),
                Whose::Foot(_) => _ = self.foot.as_mut().map(|foot| foot.choose(row)),
            }
        }
        self.fold();
    }
    fn on_list(&self, p: Point) -> bool {
        p.y > self.face.list - 8.0 && (self.foot.is_none() || p.y < self.face.height)
    }
    #[cfg(any(windows, target_os = "macos", test))]
    fn row_area(&self, open: &Open, i: usize) -> Area {
        let Grid { high, rows, wide, .. } = Grid::of(&self.face, open);
        let (x, y) = (MARGIN - 6.0 + ((i / rows) as f32 - open.slide.at) * wide, self.face.list + (i % rows) as f32 * high);
        Area { x0: x, y0: y, x1: x + wide, y1: y + high }
    }
    /// The row at that place in the opened list, if its whole column is shown
    fn row(&self, p: Point) -> Option<usize> {
        self.spot(p).filter(|(_, shown)| *shown).map(|(i, _)| i)
    }
    /// The row at that place, and whether its whole column is shown
    fn spot(&self, p: Point) -> Option<(usize, bool)> {
        let open = self.open.as_ref().filter(|open| !open.closing)?;
        let grid @ Grid { high, rows, wide, .. } = Grid::of(&self.face, open);
        let (column, row) = (((p.x - MARGIN + 6.0) / wide + open.slide.at).floor(), ((p.y - self.face.list) / high).floor());
        if column < 0.0 || !(0.0..rows as f32).contains(&row) || !(0.0..self.face.width).contains(&p.x) {
            return None;
        }
        Some(column as usize * rows + row as usize).filter(|i| *i < open.rows.len()).map(|i| (i, grid.whole(column, open.slide.at)))
    }

    // ---- Values ----

    /// Moves notch by notch. One step for those with steps, 1 % for the others (0.1 % when fine)
    fn nudge(&mut self, part: usize, by: f64, fine: bool, acts: &mut Vec<Act>) {
        let (param, info) = (self.face.parts[part].param, self.face.param(part));
        let to = if info.curve == Curve::Step { self.shown[param] + by.signum() * by.abs().ceil() } else { self.shown[param] + by * if fine { 0.001 } else { 0.01 } };
        self.set(param, to, acts);
    }
    /// Presses, sets the value, and releases
    fn set(&mut self, param: usize, to: f64, acts: &mut Vec<Act>) {
        let from = acts.len();
        acts.push(Act::Grab(param));
        if self.turn(param, to, acts) { acts.push(Act::Free(param)) } else { acts.truncate(from) }
    }
    /// To a place from 0 to 1. For those with steps, the nearest step
    fn turn_to(&mut self, param: usize, to: f64, acts: &mut Vec<Act>) {
        let info = &self.face.info().params[param];
        let to = if info.curve == Curve::Step { (to * info.host_max()).round() } else { to };
        self.turn(param, to, acts);
    }
    /// true if the value changed
    fn turn(&mut self, param: usize, to: f64, acts: &mut Vec<Act>) -> bool {
        let info = &self.face.info().params[param];
        let to = info.clean_host(to.clamp(0.0, info.host_max()));
        if info.same_host(self.shown[param], to) {
            return false;
        }
        self.shown[param] = to;
        self.turned = true;
        for (i, part) in self.face.parts.iter().enumerate() {
            self.stale[i] |= part.param == param;
        }
        acts.push(Act::Turn(param, to));
        true
    }
}

/// How the rows of an opened list are laid out
struct Grid {
    high: f32,      // the height of one row
    rows: usize,    // in one column
    columns: usize,
    fit: usize,     // how many columns can be seen at once
    wide: f32,      // the width of one column
    edge: bool,     // the mark is at the edge of the window, not beside the name
}
impl Grid {
    // Only a column moving across an edge can be partly visible.
    fn visible(&self, column: f32, slide: f32) -> bool {
        column > slide - 1.0 && column < slide + self.fit as f32
    }
    // A column that is still coming in was hidden when the finger went down, so it cannot be chosen yet.
    fn whole(&self, column: f32, slide: f32) -> bool {
        column >= slide && column + 1.0 <= slide + self.fit as f32
    }

    /// As many rows as fit in the height of the window, then the next column. If the names are long, the columns get wider.
    /// If there is only one column, it may use up to the width of the window. The few names of a list of the foot have more room around them
    fn of(face: &Face, open: &Open) -> Grid {
        let (names, is_foot) = (&open.rows, matches!(open.whose, Whose::Foot(_)));
        let room = face.height - face.list - 6.0;
        let high = if is_foot && names.len() as f32 * AIRY <= room { AIRY } else { ROW };
        let rows = ((room / high) as usize).max(1);
        let (columns, fit) = (names.len().div_ceil(rows), (((face.width - MARGIN * 2.0) / COLUMN) as usize).max(1));
        let most = (face.width - MARGIN * 2.0) / columns.min(fit) as f32;
        let edge = is_foot && columns == 1;
        let need = names.iter().map(|step| font::width(step, NAME)).fold(0.0, f32::max) + 34.0;
        Grid { high, rows, columns, fit, wide: if edge { most } else { need.clamp(COLUMN.min(most), most) }, edge }
    }
}

/// Drawing without opening a window
impl Screen {
    pub(crate) fn of(info: &'static PluginInfo, look: &Look, values: &[f64]) -> Self {
        let zoom = if look.zoom.is_finite() { look.zoom.clamp(0.5, 4.0) } else { 1.0 };
        Screen::new(info, if look.dark == 0 { LIGHT } else { DARK }, zoom, values)
    }

    /// Opens the requested page and list, in the shape after moving
    pub(crate) fn settle(&mut self, look: &Look, values: &[f64], taste: impl FnOnce() -> Listen, play: impl FnOnce(&mut dyn FnMut(&News, f32))) {
        self.open_at(usize::try_from(look.page).unwrap_or(0));
        self.listen(taste);
        if !self.meters.is_empty() {
            // A picture of a meter without sound tells nothing, so it is drawn while playing sample sound
            play(&mut |news, seconds| {
                self.hear(news);
                self.step(values, seconds);
            });
        }
        let part = usize::try_from(look.open).ok().and_then(|open| open.checked_sub(1));
        if let Some(part) = part.filter(|&part| self.face.parts.get(part).is_some_and(|part| part.kind == Kind::List)) {
            self.unfold(part);
            (0..120).for_each(|_| _ = self.step(values, 1.0 / 60.0));
        }
    }

    /// Reads back all the text drawn now with its place (pixels at 100 %). The first number is that of Face::place(), or None for the names of the product, the sound and the pages
    pub(crate) fn words(&self) -> Vec<(Option<usize>, Said)> {
        let (knobs, buttons, list) = (self.knobs_from(), self.buttons_from(), self.list_at());
        let of = |group: usize| match group {
            0 | 1 => None,
            _ if group < knobs => Some(self.face.parts.len() + group - 2),
            _ if group < buttons => Some(group - knobs),
            _ if group < list - 1 => Some(group - 2),
            _ => self.open.as_ref().filter(|_| group == list).and_then(|open| if let Whose::Part(part) = open.whose { Some(part) } else { None }),
        };
        self.canvas.words().map(|(group, said)| (of(group), Said { area: self.near(said.area), ..said })).collect()
    }
    fn near(&self, area: Area) -> Area {
        let scale = self.face.fitted().0 / self.paper.zoom;
        Area { x0: area.x0 * scale, y0: area.y0 * scale, x1: area.x1 * scale, y1: area.y1 * scale }
    }
}
