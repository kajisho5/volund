//! Where the keys go: the table with all its cells, and all the situations in a system that behaves like a real one (src/window/focus.rs)

use crate::window::focus::{Do, Home, Keys, Turn, next};

pub(super) const KEYS: [Keys; 4] = [Keys::Out, Keys::Early, Keys::Away, Keys::Here];
pub(super) const TURNS: [Turn; 7] = [Turn::Frame, Turn::Show, Turn::Write, Turn::Rest, Turn::Brought, Turn::Gone, Turn::Leave];

#[test]
fn focus_promises_of_the_table() {
    for home in [Home::Daw, Home::Frame] {
        for keys in KEYS {
            for turn in TURNS {
                let (to, act) = next(home, keys, turn);
                let what = format!("{home:?}, {keys:?}, {turn:?} → {to:?}, {act:?}");
                assert_eq!(act == Do::Take, turn != Turn::Brought && to == Keys::Here && (keys != Keys::Here || (home, turn) == (Home::Frame, Turn::Frame)), "it has the keys only after taking them: {what}");
                assert!(!matches!(act, Do::Back | Do::Quit) || keys == Keys::Here, "nobody gives back what it does not have: {what}");
                assert!(turn != Turn::Show || !matches!(to, Keys::Out | Keys::Early), "once it is shown, no keys wait in the frame: {what}");
                assert!(home != Home::Daw || act != Do::Take || turn == Turn::Write, "in a DAW, only typing takes the keys: {what}");
                assert!(!matches!(turn, Turn::Gone | Turn::Leave) || to != Keys::Here, "what is lost or left has no keys: {what}");
            }
        }
    }
}

/// Where the system sends the keys
#[derive(Clone, Copy, PartialEq, Debug)]
enum Place {
    Frame,
    Window,
    Elsewhere,
}
/// A window in a system. It tells the window only later that the keys are gone
#[derive(Clone, Copy, PartialEq, Debug)]
struct System {
    home: Home,
    place: Place,
    before: Place, // where they go when they are given back
    news: bool,    // the window has not been told yet that they are gone
    shown: bool,
    typing: bool,
    asked: bool, // a screen reader asked for something, and the window has not looked yet
    keys: Keys,
}
#[derive(Clone, Copy, Debug, PartialEq)]
enum Event {
    Come, // to the frame, or in a DAW to another window of it
    Go,   // to another program
    Show,
    Leave,
    Ask, // a number or a name is about to be typed
    Done,
    Reader, // a screen reader changes something, and the system brings the keys for it
    Beat,
}
const EVENTS: [Event; 8] = [Event::Come, Event::Go, Event::Show, Event::Leave, Event::Ask, Event::Done, Event::Reader, Event::Beat];

impl System {
    fn moves(&mut self, to: Place) {
        self.news |= self.place == Place::Window && to != Place::Window;
        self.place = to;
        // A frame is told at once, both when a person comes to it and when it gets them back
        if (self.home, to) == (Home::Frame, Place::Frame) {
            self.turn(Turn::Frame);
        }
    }
    fn turn(&mut self, turn: Turn) {
        let (keys, act) = next(self.home, self.keys, turn);
        self.keys = keys;
        self.typing &= !matches!(act, Do::Stop | Do::Quit);
        match act {
            Do::Take => (self.before, self.place) = (self.place, Place::Window),
            Do::Back | Do::Quit if self.place == Place::Window => self.moves(self.before),
            Do::Nothing | Do::Back | Do::Quit | Do::Stop => {}
        }
    }
    fn after(mut self, event: Event) -> Self {
        match event {
            Event::Come => self.moves(Place::Frame),
            Event::Go => self.moves(Place::Elsewhere),
            Event::Show => {
                self.shown = true;
                self.turn(Turn::Show);
            }
            Event::Leave => {
                if self.place == Place::Window {
                    self.turn(Turn::Brought);
                }
                self.turn(Turn::Leave);
                self.shown = false;
            }
            Event::Ask => self.typing |= self.shown,
            Event::Done => self.typing = false,
            Event::Reader if self.shown => {
                // The window is told where the keys were, whoever brings them
                if self.place != Place::Window {
                    (self.before, self.place) = (self.place, Place::Window);
                }
                self.asked = true;
            }
            Event::Reader => {}
            Event::Beat => {
                // The news is looked up, because the keys may have come back since
                if std::mem::take(&mut self.news) && self.place != Place::Window {
                    self.turn(Turn::Gone);
                }
                if std::mem::take(&mut self.asked) && self.place == Place::Window {
                    self.turn(Turn::Brought);
                }
                if self.shown {
                    self.turn(if self.typing { Turn::Write } else { Turn::Rest });
                }
            }
        }
        self
    }
}

/// Whatever a person, the system and a DAW do, in any order and for any length of time, the keys are where they are of use.
/// There are only so many situations, and all of them are visited. If one is wrong, the shortest way to it is shown
#[test]
fn focus_every_situation_in_a_system() {
    for home in [Home::Daw, Home::Frame] {
        let start = System { home, place: Place::Elsewhere, before: Place::Elsewhere, news: false, shown: false, typing: false, asked: false, keys: Keys::Out };
        let mut all = vec![(start, Vec::new())];
        let mut typed = 0;
        for n in 0.. {
            let Some((from, way)) = all.get(n).cloned() else { break };
            for event in EVENTS {
                let it = from.after(event);
                let way = [&way[..], &[event]].concat();
                assert!(home == Home::Daw || !it.shown || it.place != Place::Frame, "the keys go to a frame that has no use for them: {way:?}: {it:?}");
                assert!(it.shown || it.place != Place::Window, "the keys go to a window that nobody sees: {way:?}: {it:?}");
                let lost = event == Event::Beat && from.news && from.place != Place::Window;
                assert!(!lost || (it.place, it.typing) == (from.place, false), "it takes the keys back from where a person went: {way:?}: {it:?}");
                if event == Event::Beat && it.shown && home == Home::Daw {
                    assert_eq!(it.place == Place::Window, it.typing, "in a DAW, exactly while something is typed: {way:?}: {it:?}");
                    typed += usize::from(it.typing);
                }
                if all.iter().all(|(known, _)| *known != it) {
                    all.push((it, way));
                }
            }
        }
        assert!(all.len() > 20 && (home == Home::Frame || typed > 0), "{home:?}: {} situations, {typed}", all.len());
    }
}
