//! Opens a window on the real OS and touches it. On Linux, each test uses an X11 server of its own (Xvfb)

use super::sounds::Home;
use super::*;
use crate::runtime::sounds::{self, Now};
use crate::view::parts::Face;
use crate::view::screen::Screen;
use crate::view::sheet::{DARK, LIGHT};
use crate::window::{BEAT, KIND, Pace, RESTING};
use std::time::{Duration, Instant};

#[cfg(target_os = "macos")]
mod cocoa;
#[cfg(windows)]
mod uia;
#[cfg(windows)]
mod win32;
#[cfg(target_os = "linux")]
mod x11;
#[cfg(target_os = "macos")]
pub(super) use cocoa::*;
#[cfg(windows)]
use uia::Reader;
#[cfg(windows)]
pub(super) use win32::*;
#[cfg(target_os = "linux")]
pub(crate) use x11::*;

/// A CLAP window. The host has no clock
pub(super) struct Clap<'a> {
    pub rig: &'a mut Rig,
    gui: &'static abi::Gui,
}
impl Clap<'_> {
    pub(super) fn open(rig: &mut Rig, parent: usize) -> Clap<'_> {
        let gui: &'static abi::Gui = rig.find(abi::GUI);
        let plugin = rig.plugin;
        // SAFETY: plugin lives until rig is gone. What is passed lives until the call ends
        unsafe {
            assert!((gui.is_supported)(plugin, KIND.0.as_ptr(), false));
            assert!(!(gui.is_supported)(plugin, KIND.0.as_ptr(), true) && !(gui.is_supported)(plugin, c"other".as_ptr(), false));
            assert!((gui.create)(plugin, KIND.0.as_ptr(), false));
            assert!((gui.set_parent)(plugin, &abi::Window { kind: KIND.0.as_ptr(), handle: std::ptr::without_provenance_mut(parent) }));
            assert!((gui.show)(plugin));
        }
        let clap = Clap { rig, gui };
        clap.beat();
        clap
    }
    pub(super) fn beat(&self) {
        Peer::turn_clock(self.rig);
    }
    /// Until the movement ends
    fn settle(&self) {
        self.wait(900);
    }
    pub(super) fn wait(&self, milliseconds: u64) {
        let start = Instant::now();
        while start.elapsed() < Duration::from_millis(milliseconds) {
            self.beat();
        }
    }
    fn size(&self) -> (u32, u32) {
        let (mut width, mut height) = (0, 0);
        // SAFETY: the same as in open()
        unsafe { assert!((self.gui.size)(self.rig.plugin, &raw mut width, &raw mut height)) };
        (width, height)
    }
    /// Until it notices that the window is gone
    fn lose(self) {
        // On Linux it notices at the next beat of the clock. Elsewhere the clock goes with the window, so that is when the host closes it
        #[cfg(target_os = "linux")]
        (0..2).for_each(|_| self.beat());
        #[cfg(not(target_os = "linux"))]
        self.close();
    }
    pub(super) fn close(self) {
        // SAFETY: the same
        unsafe { (self.gui.destroy)(self.rig.plugin) };
    }
}

/// The middle of the ring in the part of a knob
pub(super) fn middle(param: u32) -> (f32, f32) {
    let face = Face::standard(&INFO);
    let part = face.parts.iter().find(|part| INFO.params[part.param].n == param).unwrap();
    ((part.area.x0 + part.area.x1) * 0.5, part.area.y0 + 49.0)
}
/// A place that cannot be read, because it is off the screen or outside the parent window
#[cfg_attr(not(windows), expect(dead_code, reason = "on the other OSes everything can be read"))]
pub(super) const HIDDEN: u32 = u32::MAX;
/// Is the picture in the window the same as the one expected? If not, says where it differs
pub(super) fn check(shown: &[u32], want: &[u32], width: u32, what: &str) {
    assert_eq!(shown.len(), want.len(), "{what}");
    let seen = shown.iter().filter(|x| **x != u32::MAX).count();
    assert!(seen * 4 > shown.len(), "{what}: too little of it can be seen ({seen} / {})", shown.len());
    let wrong: Vec<usize> = (0..want.len()).filter(|i| shown[*i] != u32::MAX && shown[*i] != want[*i]).collect();
    let Some(first) = wrong.first() else { return };
    let (width, last) = (width as usize, wrong[wrong.len() - 1]);
    let (left, right) = wrong.iter().fold((width, 0), |(left, right), i| (left.min(i % width), right.max(i % width)));
    panic!(
        "{what}: {} pixels differ. Across {left} to {right}, down {} to {}. The first one is {:06x} (should be {:06x})",
        wrong.len(), first / width, last / width, shown[*first], want[*first]
    );
}
/// A picture painted from scratch with the current values
fn fresh(rig: &Rig, width: u32, height: u32) -> Vec<u32> {
    fresh_of(&INFO.params.iter().map(|p| rig.value(p.n)).collect::<Vec<_>>(), width, height)
}
pub(super) fn fresh_of(values: &[f64], width: u32, height: u32) -> Vec<u32> {
    let mut screen = Screen::new(&INFO, LIGHT, 1.0, values);
    screen.name("Default", Now::new(&INFO).is_changed(&INFO, |i| values[i], &[]));
    screen.resize(width as usize, height as usize);
    let mut to = vec![0; (width * height) as usize];
    screen.paint_into(&mut to);
    to
}

#[test]
fn window_heavy_pictures_take_at_most_40_percent_of_the_time() {
    // (time to draw once, fewest and most drawings in 1 second)
    for (cost, least, most) in [(1.0, 62, 63), (6.0, 62, 63), (8.0, 31, 32), (12.0, 31, 32), (20.0, 15, 21), (60.0, 7, 9)] {
        let (start, cost) = (Instant::now(), Duration::from_secs_f32(cost / 1000.0));
        let (mut pace, mut now, mut count) = (Pace::default(), start, 0);
        let end = start + Duration::from_secs(1);
        while now < end {
            if !pace.is_resting(now) {
                pace.drew(now, now + cost);
                count += 1;
                now += cost;
            }
            // Wait until the clock beats next
            let beat = Duration::from_millis(BEAT.into());
            now = start + beat * ((now - start).as_micros() / beat.as_micros() + 1) as u32;
        }
        assert!((least..=most).contains(&count), "drew a picture of {cost:?} {count} times in 1 second");
        // The length of a break has a limit, so only a picture that takes as long as 60 milliseconds goes over half
        assert!(cost > Duration::from_millis(33) || cost * count <= Duration::from_millis(410), "a picture of {cost:?} took {:?}", cost * count);
    }
}

#[test]
fn window_clap_drag_reaches_the_sound_the_host_and_the_picture() {
    let _server = Server::start();
    let mut peer = Peer::new();
    let mut rig = rig::<Scope>(&[]);
    rig.run(&Audio::new(64));
    let clap = Clap::open(&mut rig, peer.parent);
    let window = peer.children()[0];
    let (width, height) = clap.size();
    check(&peer.picture(window, width, height), &fresh(clap.rig, width, height), width, "the first picture");

    // LEVEL is 0 to 1 and starts at 0. Dragging up by 40 pixels gives 0.2
    let (x, y) = middle(LEVEL);
    clap.rig.told.clear();
    peer.press(window, x, y);
    clap.beat();
    clap.rig.run(&Audio::new(64));
    let level = |rig: &Rig| rig.told.iter().filter(|told| told.param == LEVEL).map(|told| told.kind).collect::<Vec<_>>();
    assert_eq!(level(clap.rig), [abi::GESTURE_BEGIN], "only grabbed");
    for i in 1..=10 {
        peer.drag(window, x, y - 4.0 * i as f32);
        clap.beat();
        let out = clap.rig.run(&Audio::new(64));
        assert!((out.0[1][63] - 0.02 * i as f32).abs() < 1e-6, "did not reach the sound: {}", out.0[1][63]);
    }
    peer.release(window, x, y - 40.0);
    clap.beat();
    clap.rig.run(&Audio::new(64));
    let mut wanted = vec![abi::GESTURE_BEGIN];
    wanted.extend([abi::PARAM_VALUE; 10]);
    wanted.push(abi::GESTURE_END);
    assert_eq!(level(clap.rig), wanted);
    assert!((clap.rig.value(LEVEL) - 0.2).abs() < 1e-9);
    clap.settle();
    check(&peer.picture(window, width, height), &fresh(clap.rig, width, height), width, "the picture after the drag");

    // A value moved by the host appears in the picture too
    clap.rig.play(&Audio::new(64), &[(0, LEVEL, 0.9)], 64);
    clap.settle();
    check(&peer.picture(window, width, height), &fresh(clap.rig, width, height), width, "the picture after the host moved it");

    // Even when another window has been on top and is gone again, the picture is back as it was
    peer.cover(window);
    clap.beat();
    check(&peer.picture(window, width, height), &fresh(clap.rig, width, height), width, "the picture after it was covered and came back");
    clap.close();
    assert!(peer.children().is_empty(), "the window is still there after closing");
}

#[test]
fn window_clap_works_without_sound_with_double_press_and_wheel() {
    let _server = Server::start();
    let mut peer = Peer::new();
    let mut rig = rig::<Scope>(&[(LEVEL, 0.5)]);
    rig.stop();
    let clap = Clap::open(&mut rig, peer.parent);
    let window = peer.children()[0];
    let (x, y) = middle(LEVEL);
    for _ in 0..3 {
        peer.wheel(window, x, y, true, false);
    }
    clap.beat();
    assert!((clap.rig.value(LEVEL) - 0.53).abs() < 1e-9, "{}", clap.rig.value(LEVEL));
    peer.wheel(window, x, y, false, true); // with Shift, in fine steps
    clap.beat();
    assert!((clap.rig.value(LEVEL) - 0.529).abs() < 1e-9, "{}", clap.rig.value(LEVEL));
    for _ in 0..2 {
        peer.press(window, x, y);
        peer.release(window, x, y);
    }
    clap.beat();
    assert_eq!(clap.rig.value(LEVEL), 0.0);
    // It starts to sound with the value set while it was stopped
    peer.wheel(window, x, y, true, false);
    clap.beat();
    assert!(clap.rig.start(48000.0));
    let out = clap.rig.run(&Audio::new(64));
    assert!((out.0[1][63] - 0.01).abs() < 1e-6);
    clap.close();
}

#[test]
fn window_clap_resizing() {
    let _server = Server::start();
    let mut peer = Peer::new();
    let mut rig = rig::<Scope>(&[]);
    let clap = Clap::open(&mut rig, peer.parent);
    let window = peer.children()[0];
    let (width, height) = clap.size();
    // SAFETY: the same as in Clap::open()
    unsafe {
        let plugin = clap.rig.plugin;
        assert!((clap.gui.can_resize)(plugin));
        let mut hints = abi::ResizeHints { across: false, down: false, keep_shape: false, width: 0, height: 0 };
        assert!((clap.gui.resize_hints)(plugin, &raw mut hints) && hints.keep_shape && (hints.width, hints.height) == (width, height));
        // Corrects to a size that keeps the proportions, also when it is too small or too large
        for (w, h) in [(width * 2, height), (width, height * 2), (1, 1), (90000, 90000), (width * 3 / 2, height * 3 / 2)] {
            let (mut a, mut b) = (w, h);
            assert!((clap.gui.adjust_size)(plugin, &raw mut a, &raw mut b));
            assert!((a as f32 / b as f32 / (width as f32 / height as f32) - 1.0).abs() < 0.01, "{w}×{h} → {a}×{b}");
            assert!(a >= width / 2 && a <= width * 3 + 1);
        }
        // Even if given a size of other proportions, it draws at the size that fits
        for (w, h) in [(width * 3 / 2, height * 3 / 2), (width + 211, height), (width, height + 100), (width / 2, height / 3), (width, height)] {
            assert!((clap.gui.set_size)(plugin, w, h));
            clap.beat();
            assert_eq!(clap.size(), (w, h));
            check(&peer.picture(window, w, h), &fresh(clap.rig, w, h), w, &format!("{w}×{h}"));
        }
    }
    clap.close();
}

/// The size the user chose comes back when the window opens again, and with the project
#[test]
fn window_clap_opens_at_the_size_it_was_left() {
    let _server = Server::start();
    let peer = Peer::new();
    let mut rig = rig::<Scope>(&[]);
    let untouched = rig.save();
    let resize = |rig: &mut Rig, wanted: fn(u32) -> u32| {
        let clap = Clap::open(rig, peer.parent);
        let was = clap.size();
        let size = (wanted(was.0), wanted(was.1));
        // SAFETY: the same as in Clap::open()
        assert!(unsafe { (clap.gui.set_size)(clap.rig.plugin, size.0, size.1) });
        clap.close();
        (was, size)
    };
    let (own, _) = resize(&mut rig, |x| x);
    assert!(rig.save() == untouched, "opening it is not choosing a size");
    let (was, larger) = resize(&mut rig, |x| x * 2);
    assert_eq!((was, resize(&mut rig, |x| x).0), (own, larger));
    let saved = rig.save();
    assert!(saved.len() == untouched.len() + 16);

    let mut other = self::rig::<Scope>(&[]);
    assert!(other.load(&saved));
    let clap = Clap::open(&mut other, peer.parent);
    assert_eq!(clap.size(), larger);
    // the scale of the screen comes on top of it
    // SAFETY: the same as in Clap::open()
    let scaled = unsafe { (clap.gui.set_scale)(clap.rig.plugin, 1.5) };
    assert_eq!(clap.size(), if scaled { (own.0 * 3, own.1 * 3) } else { larger });
    clap.close();
    assert!(other.save() == saved, "the scale of the screen is not what the user chose");
    // a state without a size leaves it as it is
    assert!(other.load(&untouched) && other.save() == saved);
}

/// `[ui]`: the size at 100 %, how far it can be resized, and dark
static WIDE: PluginInfo = PluginInfo { ui: UiInfo { size: Some((700, 300)), zoom: (1.0, 1.5), dark: Some(true), ..UiInfo::STANDARD }, ..info(false) };
struct WideKnobs(Params);
impl Knobs for WideKnobs {
    const INFO: &'static PluginInfo = &WIDE;
    fn new() -> Self {
        WideKnobs(Params::new())
    }
    fn each(&mut self, visit: &mut dyn FnMut(Seat<'_>)) {
        self.0.each(visit);
    }
}
#[derive(Default)]
struct Wide;
impl Effect for Wide {
    type Params = WideKnobs;
    fn process(&mut self, _: &WideKnobs, _: &mut Block) {}
}

#[test]
fn window_opens_as_the_settings_say() {
    let _server = Server::start();
    let mut peer = Peer::new();
    let mut rig = rig::<Wide>(&[]);
    // a size out of the limits, from a time when they were wider
    let body = 9.0_f32.to_le_bytes();
    let clap = Clap::open(&mut rig, peer.parent);
    let window = peer.children()[0];
    let values: Vec<f64> = WIDE.params.iter().map(|p| clap.rig.value(p.n)).collect();
    let fresh = |width: u32, height: u32| {
        let mut screen = Screen::new(&WIDE, DARK, 1.0, &values);
        screen.resize(width as usize, height as usize);
        let mut to = vec![0; (width * height) as usize];
        screen.paint_into(&mut to);
        to
    };
    assert_eq!(clap.size(), (700, 300));
    let picture = fresh(700, 300);
    check(&peer.picture(window, 700, 300), &picture, 700, "at 100 %");
    // the parts are in the middle: as much room on the left as on the right
    let ground = picture[0];
    let empty = |x: usize| (0..300).all(|y| picture[y * 700 + x] == ground);
    let (left, right) = ((0..700).take_while(|x| empty(*x)).count(), (0..700).rev().take_while(|x| empty(*x)).count());
    assert!(left > 30 && left.abs_diff(right) < 40, "{left} {right}");
    for (wanted, given) in [((100, 100), (700, 300)), ((1000, 9000), (1000, 429)), ((9000, 9000), (1050, 450))] {
        let (mut width, mut height) = wanted;
        // SAFETY: the same as in Clap::open()
        assert!(unsafe { (clap.gui.adjust_size)(clap.rig.plugin, &raw mut width, &raw mut height) });
        assert_eq!((width, height), given);
    }
    clap.close();

    let mut saved = rig.save();
    let chunk = super::state::chunk(b"VIEW", &body);
    let size = u32::from_le_bytes(saved[8..12].try_into().unwrap()) + chunk.len() as u32;
    saved[8..12].copy_from_slice(&size.to_le_bytes());
    saved.extend(chunk);
    assert!(rig.load(&saved));
    let clap = Clap::open(&mut rig, peer.parent);
    assert_eq!(clap.size(), (1050, 450));
    clap.close();
}

#[test]
fn window_clap_takes_the_keys_only_while_a_number_is_typed() {
    let _server = Server::start();
    let mut peer = Peer::new();
    let mut rig = rig::<Scope>(&[]);
    let clap = Clap::open(&mut rig, peer.parent);
    let window = peer.children()[0];
    let before = peer.focus();
    let (x, y) = middle(LEVEL);
    // Press the line with the name, and you can type
    peer.press(window, x, y + 56.0);
    peer.release(window, x, y + 56.0);
    // It takes them at once, even at a beat where drawing takes a break because the picture is heavy
    RESTING.set(true);
    clap.beat();
    RESTING.set(false);
    assert!(!peer.has_focus() || peer.focus() == window);
    peer.type_in(window, "0.72\n");
    clap.beat();
    clap.beat();
    assert!((clap.rig.value(LEVEL) - 0.72).abs() < 1e-9, "{}", clap.rig.value(LEVEL));
    assert_eq!(peer.focus(), before, "gives the keys back once the typing is done");
    // In many countries the decimal mark is a comma
    peer.press(window, x, y + 56.0);
    peer.release(window, x, y + 56.0);
    clap.beat();
    peer.type_in(window, ",25\n");
    clap.beat();
    clap.beat();
    assert!((clap.rig.value(LEVEL) - 0.25).abs() < 1e-9, "{}", clap.rig.value(LEVEL));
    clap.close();
}

/// The host moves the window to another parent, or hides it and shows it again, in the middle of typing a number. What was typed is given up, and
/// the next time the keys come again
#[test]
fn window_clap_takes_the_keys_again_after_it_was_moved_while_typing() {
    let _server = Server::start();
    let mut peer = Peer::new();
    let (x, y) = middle(LEVEL);
    let mut rig = rig::<Scope>(&[]);
    for moved in [false, true] {
        let clap = Clap::open(&mut rig, peer.parent);
        let start = clap.rig.value(LEVEL);
        let window = peer.children()[0];
        let ask = |peer: &mut Peer, window: usize| {
            peer.press(window, x, y + 56.0);
            peer.release(window, x, y + 56.0);
            clap.beat();
            assert!(!peer.has_focus() || peer.focus() == window, "moved: {moved}");
        };
        ask(&mut peer, window);
        peer.type_in(window, "0.7");
        clap.beat();
        // SAFETY: the same as in Clap::open()
        unsafe {
            if moved {
                assert!((clap.gui.set_parent)(clap.rig.plugin, &abi::Window { kind: KIND.0.as_ptr(), handle: std::ptr::without_provenance_mut(peer.parent) }));
            } else {
                assert!((clap.gui.hide)(clap.rig.plugin));
            }
            assert!((clap.gui.show)(clap.rig.plugin));
        }
        let window = peer.children()[0];
        clap.beat();
        assert!((clap.rig.value(LEVEL) - start).abs() < 1e-9, "a number that was not finished counts for nothing: {}", clap.rig.value(LEVEL));
        ask(&mut peer, window);
        peer.type_in(window, "0.25\n");
        clap.beat();
        clap.beat();
        assert!((clap.rig.value(LEVEL) - 0.25).abs() < 1e-9, "moved: {moved}: {}", clap.rig.value(LEVEL));
        clap.close();
    }
}

/// Windows itself can bring the keys here, before the window asks for them (UI Automation does, whenever a reader moves something). They still go back to
/// where they were, and if that window is gone, to the parent
#[cfg(windows)]
#[test]
fn window_clap_gives_the_keys_back_however_they_came() {
    let _server = Server::start();
    let mut peer = Peer::new();
    let mut rig = rig::<Scope>(&[]);
    let clap = Clap::open(&mut rig, peer.parent);
    let window = peer.children()[0];
    let (x, y) = middle(LEVEL);
    let type_something = |peer: &mut Peer| {
        peer.press(window, x, y + 56.0);
        peer.release(window, x, y + 56.0);
        clap.beat();
        peer.type_in(window, "0.5\n");
        clap.beat();
        clap.beat();
        peer.focus()
    };
    let field = peer.add_field(); // such as the name of a track
    for from in [peer.parent, field] {
        peer.give_keys(from);
        peer.give_keys(window);
        assert_eq!(peer.focus(), window);
        assert_eq!(type_something(&mut peer), from);
    }
    peer.give_keys(field);
    peer.give_keys(window);
    peer.close_field(field);
    assert_eq!(type_something(&mut peer), peer.parent);
    clap.close();
}

/// One thing that a screen reader found in the window. Its place is in pixels from the top left of the window
#[cfg(any(windows, target_os = "macos"))]
#[derive(Clone, Debug, PartialEq)]
struct Found {
    name: String,
    help: String,
    value: Option<String>,
    number: Option<(f64, f64)>, // now, and the most. The least is 0
    on: Option<bool>,
    area: [f32; 4],
}

/// Through the interface of the OS, a screen reader finds the same things that are drawn, moves them, and hears what changed
#[cfg(any(windows, target_os = "macos"))]
#[test]
fn window_a_screen_reader_finds_moves_and_hears() {
    use crate::view::screen::aloud::Is;
    let _server = Server::start();
    let mut peer = Peer::new();
    let mut rig = rig::<Scope>(&[]);
    let clap = Clap::open(&mut rig, peer.parent);
    clap.settle();
    let window = peer.children()[0];
    let (reader, (width, height)) = (Reader::new(window), clap.size());
    let want = |clap: &Clap, is_changed: bool| -> Vec<Found> {
        let mut screen = Screen::new(&INFO, LIGHT, 1.0, &(0..INFO.params.len()).map(|i| clap.rig.value(INFO.params[i].n)).collect::<Vec<_>>());
        screen.resize(width as usize, height as usize);
        screen.name("Default", is_changed);
        let one = |item: &crate::view::screen::aloud::Item| Found {
            name: item.title(),
            help: item.help.clone(),
            value: (item.is == Is::Value).then(|| item.value.clone()),
            number: item.way.filter(|_| item.is == Is::Value).map(|way| (way.now, way.end)),
            on: (item.is == Is::Switch).then_some(item.on),
            area: item.area.map(f32::round),
        };
        screen.aloud().items.iter().map(one).collect()
    };
    let near = |found: &[Found], want: &[Found]| {
        assert_eq!(found.iter().map(|x| &x.name).collect::<Vec<_>>(), want.iter().map(|x| &x.name).collect::<Vec<_>>());
        for (x, y) in found.iter().zip(want) {
            assert!(x.area.iter().zip(y.area).all(|(a, b)| (a - b).abs() <= 1.0), "{x:?} is not at {:?}", y.area);
            assert_eq!(x, &Found { area: x.area, ..y.clone() });
        }
    };
    reader.all(); // from here on it is kept up to date
    clap.beat();
    assert_eq!(reader.title(), "Unit");
    near(&reader.all(), &want(&clap, false));
    let level = INFO.params.iter().find(|p| p.n == LEVEL).unwrap().name;
    let before = peer.focus();
    // None of this was about the keys, so they are where they were
    assert_eq!((peer.focus(), reader.focused()), (before, None));

    // By number, in words, and by pressing
    reader.put(level, 25.0);
    clap.beat();
    assert!((clap.rig.value(LEVEL) - 0.25).abs() < 1e-9, "{}", clap.rig.value(LEVEL));
    reader.write(level, "0.72");
    clap.beat();
    assert!((clap.rig.value(LEVEL) - 0.72).abs() < 1e-9, "{}", clap.rig.value(LEVEL));
    reader.press("Bypass");
    clap.beat();
    assert_eq!(clap.rig.value(BYPASS).to_bits(), 1.0_f64.to_bits());
    clap.beat();
    near(&reader.all(), &want(&clap, true)); // the values are not those of the sound any more
    let place = want(&clap, true).iter().find(|x| x.name == level).unwrap().area;
    if let Some(found) = reader.at((place[0] + place[2]) * 0.5, (place[1] + place[3]) * 0.5) {
        assert_eq!(found, level);
    }

    // The keys go to what the reader is at, and back to the host with Escape. Windows asks for them by itself before it moves or presses something
    let escape = |peer: &mut Peer| {
        peer.escape(window);
        clap.beat();
        clap.beat();
        assert_eq!((peer.focus(), reader.focused()), (before, None));
    };
    if reader.focused().is_some() {
        escape(&mut peer);
    }
    let heard = reader.hears(|| {
        reader.focus(level);
        clap.beat();
        reader.put(level, 50.0);
        clap.beat();
    });
    if let Some(heard) = heard {
        assert!(heard.contains(&format!("focus {level}")), "{heard:?}");
        let value = want(&clap, true).into_iter().find(|x| x.name == level).unwrap().value.unwrap();
        assert!(heard.contains(&format!("{level} number 50.0")) && heard.contains(&format!("{level} value {value}")), "{heard:?}");
    }
    assert!(!peer.has_focus() || peer.focus() == window);
    assert_eq!(reader.focused().as_deref(), Some(level));
    escape(&mut peer);

    // Automation does not make it speak
    clap.rig.flush(&[(LEVEL, 0.1)]);
    let heard = reader.hears(|| clap.wait(100));
    assert!(heard.is_none_or(|heard| heard.is_empty()));
    clap.close();
}

/// While a knob is held, the host hides the window or moves it to another parent. No release will come, so it lets go by itself
#[test]
fn window_clap_hidden_or_moved_does_not_leave_a_knob_held() {
    let _server = Server::start();
    let mut peer = Peer::new();
    let (x, y) = middle(LEVEL);
    let mut rig = rig::<Scope>(&[]);
    for moved in [false, true] {
        let clap = Clap::open(&mut rig, peer.parent);
        let window = peer.children()[0];
        peer.press(window, x, y);
        clap.beat();
        clap.rig.run(&Audio::new(64));
        assert_eq!(clap.rig.told.last().map(|told| told.kind), Some(abi::GESTURE_BEGIN));
        // SAFETY: the same as in Clap::open()
        unsafe {
            if moved {
                assert!((clap.gui.set_parent)(clap.rig.plugin, &abi::Window { kind: KIND.0.as_ptr(), handle: std::ptr::without_provenance_mut(peer.parent) }));
            } else {
                assert!((clap.gui.hide)(clap.rig.plugin));
            }
        }
        clap.rig.run(&Audio::new(64));
        assert_eq!(clap.rig.told.last().map(|told| told.kind), Some(abi::GESTURE_END), "moved: {moved}");
        let window = peer.children()[0];
        peer.release(window, x, y);
        clap.close();
    }
}

/// The host destroys the parent window first, throws it away without closing, closes it while a knob is held, and so on
#[test]
fn window_clap_strange_ends_do_not_crash_or_leave_a_knob_held() {
    let _server = Server::start();
    let mut peer = Peer::new();
    let (x, y) = middle(LEVEL);
    let mut rig = rig::<Scope>(&[]);
    for destroyed in [false, true] {
        let clap = Clap::open(&mut rig, peer.parent);
        let window = peer.children()[0];
        peer.press(window, x, y);
        clap.beat();
        clap.rig.told.clear();
        clap.rig.run(&Audio::new(64));
        assert_eq!(clap.rig.told.iter().map(|told| told.kind).collect::<Vec<_>>(), [abi::GESTURE_BEGIN]);
        if destroyed {
            peer.close_parent();
            clap.lose();
        } else {
            clap.close();
        }
        rig.run(&Audio::new(64));
        assert_eq!(rig.told.last().map(|told| told.kind), Some(abi::GESTURE_END));
    }
    drop(rig); // thrown away without closing the window

    // No parent, no server
    let mut rig = super::rig::<Scope>(&[]);
    let gui: &abi::Gui = rig.find(abi::GUI);
    let window = |handle: usize| abi::Window { kind: KIND.0.as_ptr(), handle: std::ptr::without_provenance_mut(handle) };
    // SAFETY: the same as in Clap::open()
    unsafe {
        assert!((gui.create)(rig.plugin, KIND.0.as_ptr(), false));
        assert!(!(gui.set_parent)(rig.plugin, &window(0)));
        #[cfg(not(target_os = "macos"))] // there is no way to check whether it is an NSView
        assert!(!(gui.set_parent)(rig.plugin, &window(0xdead)));
        break_system();
        assert!(!(gui.set_parent)(rig.plugin, &window(peer.parent)));
        (gui.destroy)(rig.plugin);
    }
    rig.run(&Audio::new(64));
}

/// From the first press to the file, and from the list back to the knobs, in a real window
#[test]
fn window_keeps_a_sound_and_brings_it_back() {
    let _server = Server::start();
    let _home = Home::new();
    let mut peer = Peer::new();
    let mut rig = rig::<Scope>(&[(LEVEL, 0.25)]);
    let clap = Clap::open(&mut rig, peer.parent);
    let window = peer.children()[0];
    let values: Vec<f64> = INFO.params.iter().map(|p| clap.rig.value(p.n)).collect();
    let bar = Screen::new(&INFO, LIGHT, 1.0, &values).face.bar.unwrap();
    let click = |peer: &mut Peer, x: f32, y: f32| {
        #[cfg(target_os = "linux")]
        peer.brush(window);
        peer.press(window, x, y);
        peer.release(window, x, y);
        clap.wait(200);
    };
    let (name, y) = (0.5 * (bar.x0 + bar.x1), 0.5 * (bar.y0 + bar.y1));
    let row = |n: usize| 70.0 + 26.0 * n as f32;
    click(&mut peer, name, y);
    click(&mut peer, 60.0, row(0)); // Save as…
    #[cfg(target_os = "linux")]
    peer.brush(window);
    peer.type_in(window, "a 1\n");
    clap.wait(200);
    let file = sounds::folder(&INFO).unwrap().join("a 1.vpreset");
    assert!(std::fs::read_to_string(&file).is_ok_and(|text| text.contains("\nlevel=0.25\n")), "{file:?}");

    click(&mut peer, bar.x0 + 6.0, y); // the one before it is Default
    assert_eq!(clap.rig.value(LEVEL), INFO.params[LEVEL as usize - 1].default_host());
    click(&mut peer, name, y);
    click(&mut peer, 60.0, row(3)); // Save as…, Back to a 1, Default, a 1
    assert_eq!(clap.rig.value(LEVEL), 0.25);
    clap.close();
    assert!(rig.save().windows(5).any(|five| five == b"\x02\x00a 1"), "the project knows its name");
}
