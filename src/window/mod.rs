//! The plugin window. Opens a window of the OS, passes what was touched to the contents (view/screen.rs), and draws only what changed.
//! Whichever format's interface it is used from, only the main thread uses it

#[cfg(target_os = "macos")]
pub(crate) mod cocoa;
#[cfg(windows)]
pub(crate) mod uia;
#[cfg(windows)]
mod win32;
#[cfg(target_os = "linux")]
pub(crate) mod x11;

use crate::runtime::instance::Instance;
use crate::runtime::sounds::{Now, Refusal, Sound, Values};
use crate::runtime::wire::Watch;
use crate::view::bar::Want;
use crate::view::line::at;
use crate::view::piece::{Key, Phase, Touch};
#[cfg(any(windows, target_os = "macos", test))]
use crate::view::screen::aloud::{Aloud, Told};
use crate::view::screen::{Act, Screen, natural};
use crate::view::sheet::{DARK, LIGHT};
#[cfg(target_os = "macos")]
use cocoa::Surface;
use std::ffi::{CStr, c_void};
#[cfg(any(windows, target_os = "macos", test))]
use std::sync::Arc;
use std::time::{Duration, Instant};
#[cfg(windows)]
use win32::Surface;
#[cfg(target_os = "linux")]
use x11::Surface;

#[cfg(test)]
thread_local! {
    /// How many times the window has moved on. The tests use it to wait for the clock
    pub(crate) static TICKS: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
    /// Pauses the drawing, just as after drawing a heavy picture
    pub(crate) static RESTING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Looks at how things stand 60 times a second. Only what changed is drawn
pub(crate) const BEAT: u32 = 16; // milliseconds

/// Keeps the time spent drawing within 40 % of the whole. The window runs on the same thread as the host's screen, so the rest is left for the host.
/// Up to 6.4 ms at a time, every frame is drawn. A window heavier than that is drawn fewer times a second. The speed of movement does not change
#[derive(Default)]
pub(crate) struct Pace(Option<Instant>);

impl Pace {
    /// After drawing, how many times as long as the drawing took it pauses
    const REST: f32 = 1.5;
    /// However heavy it is, it never pauses longer than this
    const MOST: Duration = Duration::from_millis(50);

    pub(crate) fn is_resting(&self, now: Instant) -> bool {
        self.0.is_some_and(|until| now < until)
    }
    pub(crate) fn drew(&mut self, start: Instant, end: Instant) {
        self.0 = Some(end + (end - start).mul_f32(Self::REST).min(Self::MOST));
    }
}

/// The names of the kind of OS window. For CLAP and VST3
#[cfg(target_os = "linux")]
pub(crate) const KIND: (&CStr, &CStr) = (c"x11", c"X11EmbedWindowID");
#[cfg(windows)]
pub(crate) const KIND: (&CStr, &CStr) = (c"win32", c"HWND");
#[cfg(all(windows, not(test)))]
pub(crate) use win32::documents;
#[cfg(target_os = "macos")]
pub(crate) const KIND: (&CStr, &CStr) = (c"cocoa", c"NSView");

/// What to call to move on by one frame. Except on Linux, the OS window has the clock. On Linux, the host's clock is borrowed
#[derive(Clone, Copy)]
#[cfg_attr(target_os = "linux", expect(dead_code, reason = "not used on Linux"))]
pub(crate) struct Beat {
    pub call: unsafe fn(*const c_void),
    pub to: *const c_void, // lives longer than the window
}

/// What arrived at the OS window. Places are pixels from the top left of the window
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Event {
    Down { x: f32, y: f32, fine: bool, time: u32 },
    Move { x: f32, y: f32, fine: bool },
    Up { x: f32, y: f32, fine: bool },
    /// One notch is 1. Down and right are positive
    Wheel { x: f32, y: f32, right: f32, down: f32, fine: bool },
    Key { key: Key, fine: bool },
    /// While pressing, the mouse was handed over to another window
    #[cfg_attr(not(windows), expect(dead_code, reason = "on other systems the release always arrives"))]
    Taken,
    /// The keyboard focus moved to another window
    KeysGone,
    /// A hidden place came into view. The OS does not keep the picture, so it is drawn again
    #[cfg_attr(target_os = "macos", expect(dead_code, reason = "on macOS the picture is remembered and handed over whenever asked for"))]
    Expose,
}

/// How long apart (ms) and how far apart (pixels) two presses may be to count as one after the other
const AGAIN: (u32, f32) = (400, 5.0);

/// One window
pub(crate) struct Window {
    screen: Screen,
    own: (f32, f32), // the size at 100 %
    zoom: f32,       // the scale of the screen
    chosen: f32,     // the size the user chose, on top of it. 1 is 100 %
    size: (u32, u32), // as the host counts it. Points on macOS, pixels elsewhere
    dots: f32,        // the number of pixels in one of those. Always 1 except on macOS
    surface: Option<Surface>,
    values: Vec<f64>,
    watch: Option<Watch>, // receives sound and values only while open
    last: Option<Instant>,
    pace: Pace,
    pressed: Option<Event>, // the previous press
    taps: u32,
    whole: bool, // draw everything again
    keys: bool,  // holds the keyboard focus
    #[cfg(any(windows, target_os = "macos", test))]
    pub aloud: Arc<Aloud>, // what a screen reader finds
}

impl Window {
    /// Does not open the OS window yet
    pub(crate) fn new(it: &Instance) -> Self {
        let (values, ui) = (values_of(it), it.info().ui);
        let theme = if ui.dark.unwrap_or_else(Surface::dark) { DARK } else { LIGHT };
        let mut screen = Screen::new(it.info(), theme, 1.0, &values);
        screen.listen(|| it.taste());
        let now = it.sounds();
        screen.name(&now.sound.name, now.is_changed(it.info(), |i| values[i]));
        drop(now);
        let own = natural(&screen.face);
        let chosen = it.zoom().unwrap_or(1.0).clamp(ui.zoom.0, ui.zoom.1);
        let size = (screen.width as u32, screen.height as u32);
        let mut window = Window { screen, own, zoom: 1.0, chosen, size, dots: 1.0, surface: None, values, watch: None, last: None, pace: Pace::default(), pressed: None, taps: 0, whole: true, keys: false, #[cfg(any(windows, target_os = "macos", test))] aloud: Arc::default() };
        // Until the host tells it, the scale the user chose in the OS
        if !window.scale(Surface::scale().unwrap_or(1.0)) {
            window.lay_out();
        }
        window
    }

    // ---- Size ----

    pub(crate) fn size(&self) -> (u32, u32) {
        self.size
    }
    /// The ratio of width to height at 100 %
    pub(crate) fn shape(&self) -> (u32, u32) {
        (self.own.0.ceil() as u32, self.own.1.ceil() as u32)
    }
    /// The scale of the screen. 1 is 100 %
    pub(crate) fn scale(&mut self, zoom: f32) -> bool {
        // On macOS, the OS takes care of the scale
        if cfg!(target_os = "macos") || !zoom.is_finite() || !(0.5..=8.0).contains(&zoom) {
            return false;
        }
        self.zoom = zoom;
        self.lay_out();
        true
    }
    /// The size for the scale of the screen and what the user chose
    fn lay_out(&mut self) {
        let zoom = self.zoom * self.chosen;
        self.set((self.own.0 * zoom).ceil() as u32, (self.own.1 * zoom).ceil() as u32);
    }
    /// The size with the right proportions that fits in the wanted size
    pub(crate) fn fit(&self, width: u32, height: u32) -> (u32, u32) {
        let (own, high) = self.own;
        let (low, top) = self.screen.face.info().ui.zoom;
        let zoom = (width as f32 / own).min(height as f32 / high).clamp(low * self.zoom, top * self.zoom);
        ((own * zoom).round() as u32, (high * zoom).round() as u32)
    }
    /// The host changed the size. It is remembered, so that the window opens like this the next time.
    /// Even if the proportions do not match, it is drawn in the middle at a size that fits
    pub(crate) fn resize(&mut self, it: &Instance, width: u32, height: u32) {
        if self.set(width, height) {
            let (low, top) = it.info().ui.zoom;
            let fitting = (self.size.0 as f32 / self.own.0).min(self.size.1 as f32 / self.own.1);
            self.chosen = (fitting / self.zoom).clamp(low, top);
            it.keep_zoom(self.chosen);
        }
    }
    /// false if it is this size already
    fn set(&mut self, width: u32, height: u32) -> bool {
        let (width, height) = (width.clamp(1, 16384), height.clamp(1, 16384));
        if (width, height) == self.size {
            return false;
        }
        self.size = (width, height);
        self.fill();
        if let Some(surface) = &mut self.surface {
            surface.resize(width, height);
        }
        true
    }

    /// Draws everything at the current size again
    fn fill(&mut self) {
        let (width, height) = pixels(self.size, self.dots);
        self.screen.resize(width, height);
        self.whole = true;
    }

    // ---- Opening and closing ----

    /// Opens inside the host's window `parent`. Not visible yet
    pub(crate) fn attach(&mut self, parent: usize, beat: Beat) -> Result<(), String> {
        let surface = Surface::open(parent, self.size.0, self.size.1, beat).map_err(|why| why.to_string())?;
        #[cfg(any(windows, target_os = "macos"))]
        {
            self.aloud = Arc::default();
            self.aloud.tell(self.screen.aloud());
            self.aloud.news();
            surface.lend(self.aloud.clone());
        }
        self.surface = Some(surface);
        Ok(())
    }
    pub(crate) fn is_open(&self) -> bool {
        self.surface.is_some()
    }
    pub(crate) fn show(&mut self) {
        self.reveal(true);
        self.whole = true;
    }
    /// Hides it. Returns what to tell the host
    pub(crate) fn hide(&mut self) -> Vec<Act> {
        self.reveal(false);
        self.lost()
    }
    fn reveal(&mut self, on: bool) {
        if let Some(surface) = &mut self.surface {
            surface.show(on);
            let _ = surface.flush();
        }
        self.last = None;
    }
    /// Closes only the OS window
    pub(crate) fn detach(&mut self) {
        self.surface = None;
        self.watch = None;
    }

    // ---- Moving on ----

    /// Receives what arrived, moves time on, and draws what changed. Returns what to tell the host
    pub(crate) fn tick(&mut self, it: &Instance) -> Vec<Act> {
        #[cfg(test)]
        TICKS.set(TICKS.get() + 1);
        let now = Instant::now();
        let Some(mut surface) = self.surface.take() else { return Vec::new() };
        #[cfg(target_os = "macos")]
        if surface.dots() != self.dots {
            self.dots = surface.dots();
            self.fill();
        }
        let mut events = Vec::new();
        if surface.poll(|e| events.push(e)).is_err() {
            return self.lost();
        }
        let mut acts = Vec::new();
        for (i, e) in events.iter().enumerate() {
            // Of movements in a row, only the last one is looked at
            if !matches!((e, events.get(i + 1)), (Event::Move { .. }, Some(Event::Move { .. }))) {
                self.receive(*e, &mut acts);
            }
        }
        #[cfg(any(windows, target_os = "macos", test))]
        self.aloud.wishes().into_iter().for_each(|(who, wish)| self.screen.grant(who, wish, &mut acts));
        if self.keys != self.screen.takes_keys() {
            self.keys = !self.keys;
            surface.take_keys(self.keys);
            // Even in a frame that skips drawing, so that keys arrive from the next one typed
            if surface.flush().is_err() {
                acts.extend(self.lost());
                return acts;
            }
        }
        // Touches are told at once even while pausing. The drawing is left to the next frame
        let resting = self.pace.is_resting(now);
        #[cfg(test)]
        let resting = resting || RESTING.get();
        if !self.whole && resting {
            self.surface = Some(surface);
            return acts;
        }
        // Time spent stopped is not made up all at once
        let seconds = self.last.replace(now).map_or(0.0, |last| (now - last).as_secs_f32().min(0.1));
        for (i, to) in self.values.iter_mut().enumerate() {
            *to = it.value(i);
        }
        // What was moved in this frame is not in the host's values yet
        for act in &acts {
            if let Act::Turn(i, x) = act {
                self.values[*i] = *x;
            }
        }
        self.sounds(it, &mut acts);
        if let Some(watch) = &mut self.watch {
            self.screen.hear(watch.read(seconds));
        } else {
            self.watch = it.watch();
        }
        self.screen.step(&self.values, seconds);
        acts.extend(self.screen.presses().map(Act::Press));
        #[cfg(any(windows, target_os = "macos", test))]
        if self.aloud.is_heard() {
            let told = self.screen.aloud();
            // While the keys go to the host, none of these has them
            self.aloud.tell(Told { focus: told.focus.filter(|_| self.keys), ..told });
        }
        if std::mem::take(&mut self.whole) {
            self.screen.canvas.spoil_all();
        }
        self.screen.paint(|tile| surface.put(tile));
        if surface.flush().is_err() {
            acts.extend(self.lost());
            return acts;
        }
        self.surface = Some(surface);
        self.pace.drew(now, Instant::now());
        acts
    }

    // ---- The sounds with names ----

    /// Does what was asked about the sounds, and shows which one it is now
    fn sounds(&mut self, it: &Instance, acts: &mut Vec<Act>) {
        let info = it.info();
        for want in self.screen.wants() {
            match want {
                Want::Names => {
                    let (all, now) = (Now::all(info), it.sounds());
                    let place = all.iter().position(|sound| *sound == now.sound);
                    let back = now.way_back(info).map(|(name, changed)| if changed { format!("{name} •") } else { name.into() });
                    self.screen.unfold_sounds(all, place, back);
                }
                Want::Step(by) => {
                    let to = it.sounds().next(&Now::all(info), by);
                    to.into_iter().for_each(|sound| self.load(it, sound, acts));
                }
                Want::Load(sound) => self.load(it, sound, acts),
                Want::Back => {
                    let values = it.sounds().back(info);
                    values.into_iter().for_each(|values| self.turn_to(it, &values, acts));
                }
                Want::Save(name) => {
                    if let Err(why) = it.sounds().save(info, &name, &self.values) {
                        self.screen.say(format!("Not saved: {why}"));
                    }
                }
            }
        }
        let now = it.sounds();
        self.screen.name(&now.sound.name, now.is_changed(info, |i| self.values[i]));
    }
    fn load(&mut self, it: &Instance, sound: Sound, acts: &mut Vec<Act>) {
        match Now::read(it.info(), &sound) {
            Ok((values, skipped)) => {
                let old = self.values.clone();
                self.turn_to(it, &values, acts);
                it.sounds().became(it.info(), sound, &old, self.values.clone());
                if skipped > 0 {
                    self.screen.say(format!("{skipped} not used"));
                }
            }
            Err(why) => self.screen.say(match why {
                Refusal::Unread(why) => format!("Not loaded: {why}"),
                Refusal::TooBig => "Not loaded: too big".into(),
                Refusal::Unknown => "Not loaded: not a preset".into(),
                Refusal::Newer => "Not loaded: made by a newer version".into(),
                Refusal::Other(id) => format!("Not loaded: for {id}"),
            }),
        }
    }
    /// Moves every knob that differs, one after the other, as if by hand. So every host is told in the way it knows
    fn turn_to(&mut self, it: &Instance, values: &Values, acts: &mut Vec<Act>) {
        for (i, (to, now)) in values.iter().zip(&mut self.values).enumerate() {
            if let Some(x) = to.filter(|x| !it.info().params[i].same_host(*x, *now)) {
                *now = x;
                acts.extend([Act::Grab(i), Act::Turn(i, x), Act::Free(i)]);
            }
        }
    }

    /// The window is gone. Lets go of the knob that was held
    pub(crate) fn lost(&mut self) -> Vec<Act> {
        self.watch = None;
        let mut acts = Vec::new();
        self.screen.touch(&Touch { phase: Phase::Leave, at: at(0.0, 0.0), from: at(0.0, 0.0), turn: at(0.0, 0.0), taps: 0, fine: false }, &mut acts);
        acts
    }

    fn receive(&mut self, e: Event, acts: &mut Vec<Act>) {
        let (phase, x, y, turn, fine) = match e {
            Event::Down { x, y, fine, time } => {
                let again = matches!(self.pressed, Some(Event::Down { x: a, y: b, time: before, .. })
                    if time.wrapping_sub(before) < AGAIN.0 && (a - x).abs() < AGAIN.1 && (b - y).abs() < AGAIN.1);
                self.taps = if again { self.taps % 2 + 1 } else { 1 };
                self.pressed = Some(e);
                (Phase::Down, x, y, at(0.0, 0.0), fine)
            }
            Event::Move { x, y, fine } => (Phase::Move, x, y, at(0.0, 0.0), fine),
            Event::Up { x, y, fine } => (Phase::Up, x, y, at(0.0, 0.0), fine),
            Event::Wheel { x, y, right, down, fine } => (Phase::Wheel, x, y, at(right, down), fine),
            Event::Key { key, fine } => {
                self.screen.key(key, fine, acts);
                return;
            }
            Event::Taken => (Phase::Leave, 0.0, 0.0, at(0.0, 0.0), false),
            Event::KeysGone => {
                self.keys = false;
                return self.screen.leave();
            }
            Event::Expose => {
                self.whole = true;
                return;
            }
        };
        let from = match self.pressed {
            Some(Event::Down { x, y, .. }) => self.screen.place(x, y),
            _ => self.screen.place(x, y),
        };
        self.screen.touch(&Touch { phase, at: self.screen.place(x, y), from, turn, taps: self.taps, fine }, acts);
    }
}

/// The size counted in pixels
fn pixels((width, height): (u32, u32), dots: f32) -> (usize, usize) {
    let of = |x: u32| (x as f32 * dots).round() as usize;
    (of(width), of(height))
}

pub(crate) fn values_of(it: &Instance) -> Vec<f64> {
    (0..it.info().params.len()).map(|i| it.value(i)).collect()
}
