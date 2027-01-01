//! Files that come from the OS: dropped on the window, and chosen in the window of the desktop (docs/spec.md 11.2). The other side is played here

use super::files::{Folder, INFO as BARE, Params, Reader as Sound};
use super::place::{placed, put};
use super::window::{Clap, Peer, Server};
use crate::effect::{Block, Effect};
use crate::glue::{File, Knobs, OwnInfo, PluginInfo, Seat, What};
use crate::runtime::files::State;
use crate::view::file;
use crate::window::brought::{Basket, Brought, from_uri};
use crate::window::x11::drag::{Do, Drag, Turn, next};
use crate::window::x11::portal::{ANSWER, Asking, CALL, Message, Reader, SIGNAL, Words, chosen, message, receive};
use std::io::{Read, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;
use std::sync::LazyLock;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

// ---- Dropped ------------------------------------------------------------------

const DRAGS: [Drag; 4] = [Drag::Away, Drag::Files, Drag::Other, Drag::Dropped];
const TURNS: [Turn; 6] = [Turn::EnterFiles, Turn::EnterOther, Turn::Move, Turn::Leave, Turn::Drop, Turn::Names];

/// Every order of up to 7 events. Whoever drags gets one answer to each move and to each drop, and the files are taken only after a drop of files
#[test]
fn brought_every_order_of_a_drag() {
    fn go(now: Drag, asked: bool, left: u32) {
        assert_eq!(asked, now == Drag::Dropped, "names are on their way exactly after they were asked for");
        for turn in TURNS.into_iter().filter(|_| left > 0) {
            let (then, act) = next(now, turn);
            match act {
                Do::Welcome | Do::Refuse => assert_eq!(turn, Turn::Move),
                Do::Fetch => assert!(turn == Turn::Drop && now == Drag::Files),
                Do::Close => assert!(turn == Turn::Drop && !asked),
                Do::Take => assert!(turn == Turn::Names && asked && then == Drag::Away),
                Do::Nothing => assert!(turn != Turn::Move && (turn != Turn::Drop || asked)),
            }
            assert_eq!(act == Do::Welcome, turn == Turn::Move && now == Drag::Files);
            let asked = match act {
                Do::Fetch => true,
                Do::Take => false,
                _ => asked && !matches!(turn, Turn::EnterFiles | Turn::EnterOther), // a new drag: what comes for the old one is not taken
            };
            go(then, asked, left - 1);
        }
    }
    for now in DRAGS {
        go(now, now == Drag::Dropped, 7);
    }
}

#[test]
fn brought_the_path_in_an_address() {
    let path = |uri| from_uri(uri).map(|path| path.to_str().unwrap().to_owned());
    assert_eq!(path("file:///a/b%20c%23.wav\r"), Some("/a/b c#.wav".into()));
    assert_eq!(path("file://localhost/%E9%9F%B3.wav"), Some("/音.wav".into()));
    for strange in ["", "file://", "file:///a%0", "file:///a%zz", "file:///a%00b", "https://example.com/a.wav", "file://elsewhere.example/a.wav", "/a.wav"] {
        assert_eq!(path(strange), None, "{strange}");
    }
}

/// The product of `files.rs`, with a place for one of its files in the window
static SHOWN: LazyLock<&'static PluginInfo> = LazyLock::new(|| placed(&BARE, vec![put(What::Own(OwnInfo { name: "volund.file", make: |_| file::file(0, 728.0), params: &[], readout: None }), 0.0, 0.0)]));
#[derive(Default)]
struct Shown(Sound);
struct ShownKnobs(Params);
impl Knobs for ShownKnobs {
    const INFO: &'static PluginInfo = &BARE;
    fn new() -> Self {
        ShownKnobs(Params::new())
    }
    fn each(&mut self, visit: &mut dyn FnMut(Seat<'_>)) {
        self.0.each(visit);
    }
    fn files(&mut self, visit: &mut dyn FnMut(&mut File)) {
        self.0.files(visit);
    }
}
impl Effect for Shown {
    type Params = ShownKnobs;
    fn process(&mut self, p: &ShownKnobs, b: &mut Block) {
        self.0.process(&p.0, b);
    }
}

/// From the first touch to the sound: a file manager drags a file over the window and drops it
#[test]
fn brought_a_drop_reaches_the_sound() {
    let _server = Server::start();
    let (folder, mut peer) = (Folder::new(), Peer::new());
    let path = folder.put("a b.wav", 0.25);
    let uris = format!("# from a test\r\nfile://{}\r\nfile:///not/this/one.wav\r\n", path.to_str().unwrap().replace(' ', "%20"));
    let mut rig = super::Rig::new(super::product_of::<Shown>(*SHOWN), &[], 48000.0, 2);
    let clap = Clap::open(&mut rig, peer.parent);
    let window = peer.children()[0];
    let to = peer.taker(window).expect("the window does not say that it takes files");
    peer.own_the_drag();
    let [kind, text, copy, status, finished] = ["text/uri-list", "text/plain", "XdndActionCopy", "XdndStatus", "XdndFinished"].map(|name| peer.atom(name));
    let place = (50 + 100) << 16 | (40 + 60); // from the top left of the screen
    let files = |clap: &Clap| {
        let files = clap.rig.front.it().files().unwrap();
        files.settle();
        (files.state(0), files.places()[0].as_ref().map(|place| place.name().to_owned()))
    };

    // the program it comes from is gone. The window goes on
    let gone = peer.parent as u32 + 0x999;
    peer.say_as(gone, to, "XdndEnter", [5 << 24 | 1, 0, 0, 0]);
    peer.say_as(gone, to, "XdndPosition", [0, place, 0, copy]);
    clap.beat();
    peer.say_as(gone, to, "XdndDrop", [0; 4]);
    clap.beat();
    assert_eq!(peer.heard(), None);

    // something else: refused, also if it is dropped all the same
    peer.say(to, "XdndEnter", [5 << 24, text, 0, 0]);
    peer.say(to, "XdndPosition", [0, place, 0, copy]);
    clap.beat();
    assert_eq!(peer.heard(), Some((status, [0; 4])));
    peer.say(to, "XdndDrop", [0; 4]);
    clap.beat();
    assert_eq!(peer.heard(), Some((finished, [0; 4])));

    // files, among more kinds than fit into the message
    for given in [None, Some("# nothing\r\n"), Some(uris.as_str())] {
        peer.list_kinds(&[text, 1, 2, 3, kind]);
        peer.say(to, "XdndEnter", [5 << 24 | 1, 0, 0, 0]);
        peer.say(to, "XdndPosition", [0, place, 0, copy]);
        clap.beat();
        assert_eq!(peer.heard(), Some((status, [1, 0, 0, copy])));
        peer.say(to, "XdndDrop", [0; 4]);
        clap.beat();
        peer.hand_over(given);
        clap.beat();
        let taken = given == Some(uris.as_str());
        assert_eq!(peer.heard(), Some((finished, if taken { [1, copy, 0, 0] } else { [0; 4] })));
        assert_eq!(files(&clap), if taken { (State::Ready, Some("a b.wav".into())) } else { (State::Empty, None) });
    }
    clap.wait(300);
    let values: Vec<f64> = SHOWN.params.iter().map(|p| clap.rig.value(p.n)).collect();
    let fresh = {
        let mut screen = crate::view::screen::Screen::new(*SHOWN, crate::view::sheet::LIGHT, 1.0, &values);
        clap.rig.front.it().files().unwrap().show(false, |i, shown| screen.file(i, shown));
        screen.step(&values, 0.02);
        let mut to = vec![0; screen.width * screen.height];
        screen.paint_into(&mut to);
        (screen.width as u32, screen.height as u32, to)
    };
    super::window::check(&peer.picture(window, fresh.0, fresh.1), &fresh.2, fresh.0, "the window shows the file");
    assert!(clap.rig.dirty() > 0, "the host does not know that there is something to save");
    clap.close();
    let out = rig.run(&super::Audio::new(512));
    assert_eq!(out.0[0][511], 0.25);
}

// ---- Chosen -------------------------------------------------------------------

/// What the desktop does when it is asked for a file
#[derive(Clone, Copy, PartialEq)]
enum Desk {
    Chooses,
    /// The answer of the user arrives before the answer to the call
    ChoosesEarly,
    Cancels,
    Refuses,
    /// The user does not do anything
    Waits,
    /// It lets nobody in
    Closed,
}

/// A bus with a desktop behind it. Gives back what it was asked
fn bus(folder: &Folder, desk: Desk) -> (String, JoinHandle<Option<Message>>) {
    let path = folder.0.join("bus");
    let _ = std::fs::remove_file(&path);
    let listener = UnixListener::bind(&path).unwrap();
    (format!("tcp:host=example.com;unix:guid=0,path={}", path.display()), std::thread::spawn(move || serve(listener.accept().unwrap().0, desk)))
}
fn serve(mut socket: UnixStream, desk: Desk) -> Option<Message> {
    fn line(socket: &mut UnixStream) -> Option<String> {
        let mut all = Vec::new();
        while !all.ends_with(b"\r\n") {
            let mut one = [0];
            socket.read_exact(&mut one).ok()?;
            all.push(one[0]);
        }
        String::from_utf8(all).ok()
    }
    let hello = line(&mut socket)?;
    assert!(hello.starts_with("\0AUTH EXTERNAL 3"), "{hello:?}");
    socket.write_all(if desk == Desk::Closed { b"REJECTED EXTERNAL\r\n" } else { b"OK 0123456789abcdef0123456789abcdef\r\n" }).ok()?;
    if desk == Desk::Closed {
        return None;
    }
    assert_eq!(line(&mut socket)?, "BEGIN\r\n");
    let text = |text: &str| {
        let mut words = Words::default();
        words.text(text);
        words.0
    };
    let mut asked = None;
    while let Ok(one) = receive(&mut socket) {
        assert_eq!(one.kind, CALL);
        let answer = |body: &[u8]| message(ANSWER, 90, &[], Some(one.serial), body);
        let handle = "/org/freedesktop/portal/desktop/request/1_7/volund";
        let told = |code: u32| {
            let mut words = Words::default();
            words.number(code).list(8, |to| {
                to.member().text("choices").kind("a(ss)").list(8, |to| _ = to.member().text("a").text("b"));
                to.member().text("uris").kind("as").list(4, |to| _ = to.text("file:///a%20b.wav").text("file:///c.wav"));
            });
            message(SIGNAL, 91, &[(1, "o", handle), (2, "s", "org.freedesktop.portal.Request"), (3, "s", "Response")], None, &words.0)
        };
        let reply = match (one.member.as_str(), desk) {
            // a signal for somebody else comes first
            ("Hello", _) => [message(SIGNAL, 1, &[(1, "o", "/"), (3, "s", "NameAcquired")], None, &text(":1.7")), answer(&text(":1.7"))].concat(),
            ("AddMatch", _) => answer(&[]),
            ("OpenFile", Desk::Refuses) => message(3, 90, &[], Some(one.serial), &text("no such thing")),
            ("OpenFile", Desk::ChoosesEarly) => [told(0), answer(&text(handle))].concat(),
            ("OpenFile", Desk::Waits) => answer(&text(handle)),
            ("OpenFile", _) => [answer(&text(handle)), told(u32::from(desk == Desk::Cancels))].concat(),
            (other, _) => panic!("{other}"),
        };
        if one.member == "OpenFile" {
            asked = Some(one);
        }
        socket.write_all(&reply).ok()?;
    }
    asked
}

#[test]
fn brought_the_desktop_is_asked_for_a_file() {
    let folder = Folder::new();
    for desk in [Desk::Chooses, Desk::ChoosesEarly, Desk::Cancels, Desk::Refuses, Desk::Waits, Desk::Closed] {
        let (address, bus) = bus(&folder, desk);
        let basket = Basket::default();
        let asking = Asking::at(&address, 0x1a2b, 3, "Sample", basket.clone()).unwrap();
        let start = Instant::now();
        while desk != Desk::Waits && !asking.is_over() {
            assert!(start.elapsed() < Duration::from_secs(10), "no answer");
            std::thread::sleep(Duration::from_millis(1));
        }
        if desk == Desk::Waits {
            std::thread::sleep(Duration::from_millis(100));
            assert!(!asking.is_over());
        }
        drop(asking); // the window is closed: the thread must be gone, and the bus sees that we left
        let asked = bus.join().unwrap();
        assert!(start.elapsed() < Duration::from_secs(10));
        let want = match desk {
            Desk::Chooses | Desk::ChoosesEarly => vec![Brought::Chosen(3, PathBuf::from("/a b.wav"))],
            Desk::Cancels => vec![],
            Desk::Refuses | Desk::Closed | Desk::Waits => vec![Brought::Failed],
        };
        assert_eq!(basket.empty(), want);
        if let Some(asked) = asked {
            let mut from = Reader::new(&asked.body);
            assert_eq!((from.text(), from.text()), (Some("x11:1a2b"), Some("Sample")));
        }
    }
    assert!(Asking::at("unix:path=/nowhere/at/all", 1, 0, "", Basket::default()).is_err());
}

/// An answer that was cut short or mixed up is not trusted, and never makes it run on
#[test]
fn brought_strange_answers() {
    let mut words = Words::default();
    words.number(0).list(8, |to| {
        to.member().text("other").kind("(a{sv}xy)").member().list(8, |to| _ = to.member().text("k").kind("v").kind("u").number(7));
        to.member().0.extend([0; 9]); // the 8 bytes of x, and y
        to.member().text("uris").kind("as").list(4, |to| _ = to.text("file:///a.wav"));
    });
    assert_eq!(chosen(&words.0), Some(Some(PathBuf::from("/a.wav"))));
    for end in 0..words.0.len() {
        let _ = chosen(&words.0[..end]);
    }
    for at in 0..words.0.len() {
        for byte in [0, 1, 0x7f, 0xff, b'(', b'a', b'v'] {
            let mut odd = words.0.clone();
            odd[at] = byte;
            let _ = chosen(&odd);
        }
    }
    assert_eq!(chosen(&[1, 0, 0, 0]), Some(None));
}
