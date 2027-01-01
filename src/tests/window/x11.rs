//! What the person touching the window and the host do on X11

use super::super::Rig;
use crate::window::x11::{Pipe, Setup, connect, pair, u32_at};
use std::cell::RefCell;
use std::io::{BufRead, BufReader};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

const DOWN: u8 = 4;
const UP: u8 = 5;
const MOVE: u8 = 6;
const KEY: u8 = 2;

thread_local! {
    static DISPLAY: RefCell<String> = const { RefCell::new(String::new()) };
}
/// Each test uses a server of its own
pub fn display() -> String {
    DISPLAY.with_borrow(String::clone)
}

pub struct Server(Child);
impl Server {
    pub fn start() -> Self {
        let mut child = Command::new("Xvfb")
            .args(["-displayfd", "1", "-screen", "0", "1400x1000x24", "-nolisten", "tcp", "-ac", "-noreset"])
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .expect("the window tests need Xvfb (on Ubuntu: sudo apt install xvfb)");
        let mut number = String::new();
        BufReader::new(child.stdout.take().unwrap()).read_line(&mut number).unwrap();
        DISPLAY.set(format!(":{}", number.trim()));
        Server(child)
    }
}
impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// The side of the host and the user
pub struct Peer {
    pipe: Pipe,
    setup: Setup,
    pub parent: usize,
}
impl Peer {
    /// Makes the parent window and shows it
    pub fn new() -> Self {
        let (mut pipe, setup) = connect().unwrap();
        let parent = setup.base;
        pipe.ask(1, 0, &[parent, setup.root, pair(50, 40), pair(1300, 900), pair(0, 1), 0, 1 << 1, 0x336699], &[]);
        pipe.ask(8, 0, &[parent], &[]);
        let mut peer = Peer { pipe, setup, parent: parent as usize };
        peer.sync();
        peer
    }
    /// Waits until everything asked for so far is done
    fn sync(&mut self) {
        self.pipe.ask(43, 0, &[], &[]);
        self.pipe.reply().unwrap();
    }
    /// The windows inside the parent
    pub fn children(&mut self) -> Vec<usize> {
        self.pipe.ask(15, 0, &[self.parent as u32], &[]);
        let reply = self.pipe.reply().unwrap();
        (0..(u32_at(&reply, 16) & 0xffff) as usize).map(|i| u32_at(&reply, 32 + 4 * i) as usize).collect()
    }
    pub fn picture(&mut self, window: usize, width: u32, height: u32) -> Vec<u32> {
        self.pipe.ask(73, 2, &[window as u32, 0, pair(width, height), !0], &[]);
        let reply = self.pipe.reply().unwrap();
        reply[32..].as_chunks::<4>().0.iter().take((width * height) as usize).map(|x| u32_at(x, 0) & 0xff_ffff).collect()
    }
    /// Sends an event to the owner of the window
    fn tell(&mut self, window: usize, code: u8, detail: u8, x: f32, y: f32, state: u16) {
        let mut e = vec![code, detail, 0, 0];
        for word in [1000, self.setup.root, window as u32, 0, 0, pair(x as u32, y as u32), pair(state.into(), 1)] {
            e.extend(u32::to_ne_bytes(word));
        }
        let mut words = vec![window as u32, 0];
        words.extend(e.as_chunks::<4>().0.iter().map(|x| u32_at(x, 0)));
        self.pipe.ask(25, 0, &words, &[]);
        self.sync();
    }
    pub fn press(&mut self, window: usize, x: f32, y: f32) {
        self.tell(window, DOWN, 1, x, y, 0);
    }
    pub fn drag(&mut self, window: usize, x: f32, y: f32) {
        self.tell(window, MOVE, 0, x, y, 1 << 8);
    }
    /// The keys went from a window of the DAW to another one of its own, while the mouse was on this window
    pub fn brush(&mut self, window: usize) {
        self.tell(window, 10, 5, 0.0, 0.0, 0);
    }
    pub fn release(&mut self, window: usize, x: f32, y: f32) {
        self.tell(window, UP, 1, x, y, 1 << 8);
    }
    pub fn wheel(&mut self, window: usize, x: f32, y: f32, up: bool, fine: bool) {
        self.tell(window, DOWN, if up { 4 } else { 5 }, x, y, fine.into());
    }
    /// A line break is Enter
    pub fn type_in(&mut self, window: usize, text: &str) {
        // The number of a key is looked up in the mapping of the server
        self.pipe.ask(101, 0, &[u32::from_ne_bytes([8, 248, 0, 0])], &[]);
        let reply = self.pipe.reply().unwrap();
        let wide = usize::from(reply[1]);
        for c in text.chars() {
            let sym = if c == '\n' { 0xff0d } else { c as u32 };
            let code = 8 + reply[32..].chunks_exact(4 * wide).position(|row| u32_at(row, 0) == sym).unwrap();
            self.tell(window, KEY, code as u8, 0.0, 0.0, 0);
        }
    }
    /// Whether the keys have somewhere to go
    pub fn has_focus(&self) -> bool {
        true
    }
    /// Where the keys go
    pub fn focus(&mut self) -> usize {
        self.pipe.ask(43, 0, &[], &[]);
        u32_at(&self.pipe.reply().unwrap(), 8) as usize
    }
    /// Puts another window on top and takes it away
    pub fn cover(&mut self, window: usize) {
        let over = self.setup.base + 9;
        self.pipe.ask(1, 0, &[over, window as u32, pair(20, 20), pair(200, 90), pair(0, 1), 0, 1 << 1, 0], &[]);
        self.pipe.ask(8, 0, &[over], &[]);
        self.pipe.ask(4, 0, &[over], &[]);
        self.sync();
    }
    pub fn close_parent(&mut self) {
        self.pipe.ask(4, 0, &[self.parent as u32], &[]);
        self.sync();
    }
    // ---- Dragging files onto a window (XDND), as a file manager does -------------

    /// The windows that take files, from the outside in: whom to tell it to, and for which window
    pub fn taker(&mut self, window: usize) -> Option<(u32, u32)> {
        let mut now = window as u32;
        loop {
            if self.property(now, "XdndAware").is_some() {
                return Some((self.property(now, "XdndProxy").unwrap_or(now), now));
            }
            self.pipe.ask(15, 0, &[now], &[]);
            let reply = self.pipe.reply().unwrap();
            now = Some(u32_at(&reply, 12)).filter(|up| *up != 0)?;
        }
    }
    fn property(&mut self, window: u32, name: &str) -> Option<u32> {
        let name = self.pipe.atom(name).unwrap();
        self.pipe.ask(20, 0, &[window, name, 0, 0, 1], &[]);
        let reply = self.pipe.reply().unwrap();
        (u32_at(&reply, 16) != 0).then(|| u32_at(&reply, 32))
    }
    /// One message of the protocol
    pub fn say(&mut self, to: (u32, u32), name: &str, words: [u32; 4]) {
        self.say_as(self.parent as u32, to, name, words);
    }
    /// From this window, which may not be there any more
    pub fn say_as(&mut self, from: u32, (to, window): (u32, u32), name: &str, words: [u32; 4]) {
        let name = self.pipe.atom(name).unwrap();
        let [a, b, c, d] = words;
        self.pipe.ask(25, 0, &[to, 0, u32::from_ne_bytes([33, 32, 0, 0]), window, name, from, a, b, c, d], &[]);
        self.sync();
    }
    pub fn atom(&mut self, name: &str) -> u32 {
        self.pipe.atom(name).unwrap()
    }
    /// Now whoever asks for what is dragged asks us
    pub fn own_the_drag(&mut self) {
        let name = self.pipe.atom("XdndSelection").unwrap();
        self.pipe.ask(22, 0, &[self.parent as u32, name, 0], &[]);
        self.sync();
    }
    /// What kinds of things are dragged, if there are more than 3
    pub fn list_kinds(&mut self, kinds: &[u32]) {
        let name = self.pipe.atom("XdndTypeList").unwrap();
        let data: Vec<u8> = kinds.iter().flat_map(|kind| kind.to_ne_bytes()).collect();
        self.pipe.ask(18, 0, &[self.parent as u32, name, 4, u32::from_ne_bytes([32, 0, 0, 0]), kinds.len() as u32], &data);
        self.sync();
    }
    /// The answer to a message: its name, and the last 4 words
    pub fn heard(&mut self) -> Option<(u32, [u32; 4])> {
        self.sync();
        let e = self.pipe.event().unwrap()?;
        (e[0] & 0x7f == 33).then(|| (u32_at(&e, 8), [16, 20, 24, 28].map(|at| u32_at(&e, at))))
    }
    /// Somebody asks for what is dragged. None: it is not given
    pub fn hand_over(&mut self, what: Option<&str>) {
        self.sync();
        let e = self.pipe.event().unwrap().expect("nobody asked for the files");
        assert_eq!(e[0] & 0x7f, 30);
        let [who, selection, kind, name] = [12, 16, 20, 24].map(|at| u32_at(&e, at));
        if let Some(what) = what {
            self.pipe.ask(18, 0, &[who, name, kind, u32::from_ne_bytes([8, 0, 0, 0]), what.len() as u32], what.as_bytes());
        }
        let name = if what.is_some() { name } else { 0 };
        self.pipe.ask(25, 0, &[who, 0, 31, 0, who, selection, kind, name, 0, 0], &[]);
        self.sync();
    }

    /// Waits until the clock is asked for, and moves it once
    pub(in crate::tests) fn turn_clock(rig: &Rig) {
        let (before, start) = (rig.callbacks(), Instant::now());
        while rig.callbacks() == before {
            assert!(start.elapsed() < Duration::from_secs(5), "the clock does not move");
            std::thread::sleep(Duration::from_millis(1));
        }
        rig.on_main_thread();
    }
}
/// Makes the OS refuse the next time a window is opened
pub fn break_system() {
    DISPLAY.set(":987".into());
}
