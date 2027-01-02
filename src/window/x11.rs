//! The window on Linux. Talks to the X11 server directly over a socket. No outside parts are used.
//! The forms of requests and events follow the X Window System Protocol, Version 11

pub(crate) mod drag;
pub(crate) mod portal;

use super::brought::{Basket, Brought};
use super::{Beat, Event};
use crate::view::canvas::{TILE, Tile};
use crate::view::piece::Key;
use std::collections::VecDeque;
use std::io::{Error, ErrorKind, Read, Result, Write};
use std::net::TcpStream;
use std::os::fd::{AsRawFd, FromRawFd, IntoRawFd};
use std::os::linux::net::SocketAddrExt;
use std::os::unix::net::{SocketAddr, UnixStream};
use std::time::Duration;

const LITTLE: bool = cfg!(target_endian = "little");

/// Collects what goes to the server and sends it at once
pub(crate) struct Pipe {
    socket: UnixStream, // for TCP too, it is used in the same way for reading and writing
    out: Vec<u8>,
    sequence: u16, // the number of requests sent
    got: Vec<u8>,  // read, but not yet enough for one
    events: VecDeque<[u8; 32]>,
    refused: bool, // a request without a reply was refused
}

/// One window
pub(crate) struct Surface {
    pipe: Pipe,
    pub window: u32,
    gc: u32,
    depth: u8,
    swap: bool, // the server orders the bytes of a pixel the other way round from this machine
    keys: Keys,
    before: u32, // where the keyboard focus was before it was taken
    root: u32,
    drag: Option<drag::Target>,
    asking: Option<portal::Asking>, // the window for choosing a file is open
    basket: Basket,
}

fn bad(text: &str) -> Error {
    Error::new(ErrorKind::InvalidData, text)
}

fn u16_at(from: &[u8], at: usize) -> u16 {
    from.get(at..at + 2).map_or(0, |x| u16::from_ne_bytes([x[0], x[1]]))
}
pub(crate) fn u32_at(from: &[u8], at: usize) -> u32 {
    from.get(at..at + 4).map_or(0, |x| u32::from_ne_bytes([x[0], x[1], x[2], x[3]]))
}
/// Puts two 16-bit numbers side by side
pub(crate) fn pair(a: u32, b: u32) -> u32 {
    if LITTLE { a & 0xffff | b << 16 } else { a << 16 | b & 0xffff }
}
fn padded(len: usize) -> usize {
    len.next_multiple_of(4)
}

// ---- Connecting ---------------------------------------------------------------

/// The contents of DISPLAY. `:0`, `:1.0`, `localhost:10.0`, `unix:0`, `/some/path/X0`
#[derive(Debug, PartialEq)]
struct Display {
    host: String, // this machine if empty
    path: Option<String>,
    number: u32,
    screen: usize,
}

impl Display {
    fn read(text: &str) -> Option<Self> {
        if text.starts_with('/') {
            return Some(Display { host: String::new(), path: Some(text.into()), number: 0, screen: 0 });
        }
        let (host, rest) = text.rsplit_once(':')?;
        let (number, screen) = rest.split_once('.').unwrap_or((rest, "0"));
        let host = if host == "unix" { "" } else { host };
        Some(Display { host: host.into(), path: None, number: number.parse().ok()?, screen: screen.parse().ok()? })
    }

    fn connect(&self) -> Result<UnixStream> {
        if !self.host.is_empty() {
            let port = u16::try_from(6000 + self.number).map_err(|_| bad("the number in DISPLAY is too large"))?;
            let tcp = TcpStream::connect((self.host.as_str(), port))?;
            tcp.set_nodelay(true)?;
            // SAFETY: only the owner changes. All UnixStream does with the descriptor is read, write and close, which work the same on a TCP socket
            return Ok(unsafe { UnixStream::from_raw_fd(tcp.into_raw_fd()) });
        }
        if let Some(path) = &self.path {
            return UnixStream::connect(path);
        }
        let path = format!("/tmp/.X11-unix/X{}", self.number);
        // A socket that is only a name, without a file. It may connect even in a sandbox that cannot see /tmp
        let named = SocketAddr::from_abstract_name(&path).and_then(|address| UnixStream::connect_addr(&address));
        named.or_else(|_| UnixStream::connect(&path))
    }
}

/// Looks up the cookie for that display in `.Xauthority`
fn cookie(data: &[u8], display: &Display, this_host: &str) -> Option<Vec<u8>> {
    const LOCAL: u16 = 256;
    const WILD: u16 = 65535;
    let mut rest = data;
    let mut best: Option<(u8, Vec<u8>)> = None;
    fn part<'a>(rest: &mut &'a [u8]) -> Option<&'a [u8]> {
        let (size, more) = rest.split_first_chunk::<2>()?;
        let (part, more) = more.split_at_checked(u16::from_be_bytes(*size).into())?;
        *rest = more;
        Some(part)
    }
    while let Some((family, more)) = rest.split_first_chunk::<2>() {
        rest = more;
        let (Some(host), Some(number), Some(name), Some(data)) = (part(&mut rest), part(&mut rest), part(&mut rest), part(&mut rest)) else { break };
        let same = number.is_empty() || number == display.number.to_string().as_bytes();
        if name != b"MIT-MAGIC-COOKIE-1" || !same {
            continue;
        }
        let rank = match u16::from_be_bytes(*family) {
            LOCAL if host == this_host.as_bytes() => 3,
            WILD => 2,
            _ => 1,
        };
        if best.as_ref().is_none_or(|(old, _)| rank > *old) {
            best = Some((rank, data.to_vec()));
        }
    }
    best.map(|(_, data)| data)
}

/// Connects to the server in the environment variable DISPLAY
pub(crate) fn connect() -> Result<(Pipe, Setup)> {
    #[cfg(test)]
    let display = crate::tests::window::display();
    #[cfg(not(test))]
    let display = std::env::var("DISPLAY").map_err(|_| bad("there is no DISPLAY"))?;
    Pipe::open(&Display::read(&display).ok_or_else(|| bad("DISPLAY cannot be read"))?)
}

/// Of the reply to connecting, what is used
pub(crate) struct Setup {
    pub base: u32, // our own ids are given in order from here
    first_key: u8,
    last_key: u8,
    swap: bool,
    pub root: u32,
    depth: u8,
    visual: u32,
    colors: u32,
}

impl Pipe {
    fn open(display: &Display) -> Result<(Self, Setup)> {
        let mut socket = display.connect()?;
        // So that the DAW does not hang even if the other side does
        socket.set_read_timeout(Some(Duration::from_secs(2)))?;
        socket.set_write_timeout(Some(Duration::from_secs(2)))?;
        let file = std::env::var_os("XAUTHORITY").map(Into::into).or_else(|| Some(std::env::home_dir()?.join(".Xauthority")));
        let host = std::fs::read_to_string("/proc/sys/kernel/hostname").unwrap_or_default();
        let secret = file.and_then(|file: std::path::PathBuf| cookie(&std::fs::read(file).ok()?, display, host.trim())).unwrap_or_default();
        let name: &[u8] = if secret.is_empty() { b"" } else { b"MIT-MAGIC-COOKIE-1" };
        let mut hello = vec![if LITTLE { b'l' } else { b'B' }, 0];
        for x in [11, 0, name.len() as u16, secret.len() as u16, 0] {
            hello.extend(x.to_ne_bytes());
        }
        for part in [name, &secret] {
            hello.extend(part);
            hello.resize(padded(hello.len()), 0);
        }
        socket.write_all(&hello)?;
        let mut head = [0; 8];
        socket.read_exact(&mut head)?;
        let mut body = vec![0; usize::from(u16_at(&head, 6)) * 4];
        socket.read_exact(&mut body)?;
        if head[0] != 1 {
            let why = body.get(..head[1].into()).unwrap_or_default();
            return Err(bad(&format!("refused by the X11 server ({})", String::from_utf8_lossy(why).trim())));
        }
        let setup = Setup::read(&body, display.screen).ok_or_else(|| bad("cannot draw on this screen (it has no 24-bit color)"))?;
        Ok((Pipe { socket, out: Vec::new(), sequence: 0, got: Vec::new(), events: VecDeque::new(), refused: false }, setup))
    }

    /// Collects one request. `code` and `extra` are the first 2 bytes. The length is written here
    pub(crate) fn ask(&mut self, code: u8, extra: u8, words: &[u32], data: &[u8]) {
        let size = 4 + words.len() * 4 + padded(data.len());
        self.out.extend([code, extra]);
        self.out.extend(((size / 4) as u16).to_ne_bytes());
        for word in words {
            self.out.extend(word.to_ne_bytes());
        }
        self.out.extend(data);
        self.out.resize(self.out.len() + padded(data.len()) - data.len(), 0);
        self.sequence = self.sequence.wrapping_add(1);
    }

    pub(crate) fn send(&mut self) -> Result<()> {
        if !self.out.is_empty() {
            self.socket.write_all(&self.out)?;
            self.out.clear();
        }
        Ok(())
    }

    /// Reads what has arrived. With `wait`, waits until something arrives
    fn receive(&mut self, wait: bool) -> Result<()> {
        unsafe extern "C" {
            fn recv(socket: i32, to: *mut u8, size: usize, flags: i32) -> isize;
        }
        const DONT_WAIT: i32 = 0x40;
        let mut room = [0; 4096];
        loop {
            let flags = if wait { 0 } else { DONT_WAIT };
            // SAFETY: size bytes can be written to room. The socket is our own
            let size = unsafe { recv(self.socket.as_raw_fd(), room.as_mut_ptr(), room.len(), flags) };
            match usize::try_from(size) {
                Ok(0) => return Err(ErrorKind::UnexpectedEof.into()),
                Ok(size) => {
                    self.got.extend(&room[..size]);
                    if wait || size < room.len() {
                        return Ok(());
                    }
                }
                Err(_) => {
                    let why = Error::last_os_error();
                    match why.kind() {
                        ErrorKind::WouldBlock if !wait => return Ok(()),
                        ErrorKind::Interrupted => {}
                        _ => return Err(why),
                    }
                }
            }
        }
    }

    /// Takes one out of what has been collected
    fn next(&mut self) -> Option<Vec<u8>> {
        const REPLY: u8 = 1;
        const GENERIC: u8 = 35;
        let head = self.got.get(..32)?;
        let more = if matches!(head[0] & 0x7f, REPLY | GENERIC) { u32_at(head, 4) as usize * 4 } else { 0 };
        (self.got.len() >= 32 + more).then(|| self.got.drain(..32 + more).collect())
    }

    /// Waits for the reply to the last request. Events that arrive in the meantime are kept
    pub(crate) fn reply(&mut self) -> Result<Vec<u8>> {
        self.reply_or_refusal()?
    }
    /// The same, for a question about a window of somebody else, which may be gone. That the server refused is then no reason to stop
    fn reply_or_refusal(&mut self) -> Result<Result<Vec<u8>>> {
        self.send()?;
        loop {
            while let Some(one) = self.next() {
                let mine = u16_at(&one, 2) == self.sequence;
                match one[0] {
                    1 if mine => return Ok(Ok(one)),
                    0 if mine => return Ok(Err(bad(&format!("the X11 server refused (code {}, request {})", one[1], one[10])))),
                    0 => self.refused = true,
                    1 => {}
                    _ => self.events.push_back(one[..32].try_into().unwrap_or([0; 32])),
                }
            }
            self.receive(true)?;
        }
    }

    /// Takes in what has arrived, without waiting
    fn arrive(&mut self) -> Result<()> {
        self.receive(false)?;
        while let Some(one) = self.next() {
            if one[0] > 1 {
                self.events.push_back(one[..32].try_into().unwrap_or([0; 32]));
            }
        }
        Ok(())
    }
    /// The next event, for a window that is not a plugin's. None if there is none right now
    #[cfg(any(test, volund_app))]
    pub(crate) fn event(&mut self) -> Result<Option<[u8; 32]>> {
        if self.events.is_empty() {
            self.arrive()?;
        }
        Ok(self.events.pop_front())
    }

    pub(crate) fn atom(&mut self, name: &str) -> Result<u32> {
        self.ask(16, 0, &[pair(name.len() as u32, 0)], name.as_bytes());
        Ok(u32_at(&self.reply()?, 8))
    }
}

impl Setup {
    fn read(body: &[u8], screen: usize) -> Option<Self> {
        let (vendor, screens, formats) = (usize::from(u16_at(body, 16)), body.get(20)?, usize::from(*body.get(21)?));
        let (first_key, last_key, order) = (*body.get(26)?, *body.get(27)?, *body.get(22)?);
        let mut at = 32 + padded(vendor);
        // 24-bit color must be sendable as 4 bytes per pixel
        let wide = (0..formats).any(|i| body.get(at + i * 8..at + i * 8 + 2) == Some(&[24, 32]));
        at += formats * 8;
        for i in 0..usize::from(*screens) {
            let head = body.get(at..at + 40)?;
            let (root, colors, visual) = (u32_at(head, 0), u32_at(head, 4), u32_at(head, 32));
            let (mut chosen, mut next) = (None, at + 40);
            for _ in 0..head[39] {
                let depth = *body.get(next)?;
                let count = usize::from(u16_at(body, next + 2));
                for k in 0..count {
                    let v = body.get(next + 8 + k * 24..next + 32 + k * 24)?;
                    // Red, green and blue in the usual order
                    let usual = (u32_at(v, 8), u32_at(v, 12), u32_at(v, 16)) == (0xff0000, 0xff00, 0xff);
                    if depth == 24 && u32_at(v, 0) == visual && usual {
                        chosen = Some(depth);
                    }
                }
                next += 8 + count * 24;
            }
            if i == screen || (i + 1 == usize::from(*screens) && screen > i) {
                let depth = chosen.filter(|_| wide)?;
                return Some(Setup { base: u32_at(body, 4), first_key, last_key, swap: (order == 0) != LITTLE, root, depth, visual, colors });
            }
            at = next;
        }
        None
    }
}

// ---- Keys ---------------------------------------------------------------------

/// The table for looking up a character from the number of a key
struct Keys {
    first: u8,
    wide: usize, // the number of characters on one key
    table: Vec<u32>,
}

const SHIFT: u16 = 1;
const LOCK: u16 = 1 << 1;
const CONTROL: u16 = 1 << 2;
const ALT: u16 = 1 << 3;
const NUMBER: u16 = 1 << 4; // NumLock in the usual mapping
const COMMAND: u16 = 1 << 6;

impl Keys {
    fn load(pipe: &mut Pipe, first: u8, last: u8) -> Result<Self> {
        pipe.ask(101, 0, &[u32::from_ne_bytes([first, last - first + 1, 0, 0])], &[]);
        let reply = pipe.reply()?;
        Ok(Keys { first, wide: reply[1].into(), table: reply[32..].as_chunks::<4>().0.iter().map(|x| u32_at(x, 0)).collect() })
    }

    fn find(&self, code: u8, state: u16) -> Option<Key> {
        if state & (CONTROL | ALT | COMMAND) != 0 {
            return None; // a command of the DAW
        }
        let at = usize::from(code.checked_sub(self.first)?) * self.wide;
        let row = self.table.get(at..at + self.wide)?;
        let group = usize::from(state >> 13 & 3) * 2;
        let base = if row.get(group).is_some_and(|x| *x != 0) { group } else { 0 };
        let pick = |shift: bool| row.get(base + usize::from(shift)).copied().filter(|x| *x != 0).or(row.get(base).copied());
        let shift = state & SHIFT != 0;
        let number = pick(true).filter(|x| (0xff80..=0xffbd).contains(x) && state & NUMBER != 0 && !shift);
        let sym = number.or_else(|| pick(shift))?;
        Some(match sym {
            0xff50 | 0xff95 => Key::Home,
            0xff51 | 0xff96 => Key::Left,
            0xff52 | 0xff97 => Key::Up,
            0xff53 | 0xff98 => Key::Right,
            0xff54 | 0xff99 => Key::Down,
            0xff57 | 0xff9c => Key::End,
            0xff0d | 0xff8d => Key::Enter,
            0xff1b => Key::Escape,
            0xff08 => Key::Backspace,
            0xffff | 0xff9f => Key::Delete,
            0xff09 | 0xfe20 => Key::Tab,
            0xffaa..=0xffb9 => Key::Char(char::from((sym - 0xff80) as u8)), // the keys of the number pad
            0x20..=0xff => {
                let c = char::from(sym as u8);
                Key::Char(if state & LOCK != 0 && !shift { c.to_ascii_uppercase() } else { c })
            }
            0x0100_0000..=0x0110_ffff => Key::Char(char::from_u32(sym - 0x0100_0000)?),
            _ => return None,
        })
    }
}

// ---- Window -------------------------------------------------------------------

const POINTER: u32 = 1 << 2 | 1 << 3 | 1 << 4 | 1 << 5 | 1 << 6; // press, release, enter, leave, move
const KEYS: u32 = 1;
const EXPOSURE: u32 = 1 << 15;
const STRUCTURE: u32 = 1 << 17;
const FOCUS: u32 = 1 << 21;

const DESTROY_WINDOW: u8 = 4;
const PUT_IMAGE: u8 = 72;
const AS_PIXELS: u8 = 2;

impl Surface {
    /// Makes it inside the parent window. Not visible yet
    pub(crate) fn open(parent: usize, width: u32, height: u32, _beat: Beat) -> Result<Self> {
        let (mut pipe, setup) = connect()?;
        let parent = u32::try_from(parent).ok().filter(|parent| *parent != 0).ok_or_else(|| bad("there is no parent window"))?;
        let (window, gc) = (setup.base, setup.base + 1);
        // No background pixmap (the server does not paint, so repainting does not flicker), border color, top left kept on resizing, events to receive, colormap
        let mask = 1 | 1 << 3 | 1 << 4 | 1 << 11 | 1 << 13;
        let values = [0, 0, 1, POINTER | KEYS | EXPOSURE | STRUCTURE | FOCUS, setup.colors];
        let mut words = vec![window, parent, 0, pair(width, height), pair(0, 1), setup.visual, mask];
        words.extend(values);
        pipe.ask(1, setup.depth, &words, &[]);
        // The graphics context. There is no need to be told that a place was hidden
        pipe.ask(55, 0, &[gc, window, 1 << 16, 0], &[]);
        let info = pipe.atom("_XEMBED_INFO")?;
        if pipe.refused {
            return Err(bad("cannot be made inside the parent window"));
        }
        // If the parent is a host that embeds by this protocol, it handles the window by looking at this. [version of the protocol, may be shown]
        pipe.ask(18, 0, &[window, info, info, u32::from_ne_bytes([32, 0, 0, 0]), 2, 0, 1], &[]);
        let keys = Keys::load(&mut pipe, setup.first_key, setup.last_key)?;
        Ok(Surface { pipe, window, gc, depth: setup.depth, swap: setup.swap, keys, before: 1, root: setup.root, drag: None, asking: None, basket: Basket::default() })
    }

    /// The scale of the screen the user chose. 1 is 96 dpi
    pub(crate) fn scale() -> Option<f32> {
        let (mut pipe, setup) = connect().ok()?;
        // Reads RESOURCE_MANAGER (23) as text (31)
        pipe.ask(20, 0, &[setup.root, 23, 31, 0, 1 << 14], &[]);
        let reply = pipe.reply().ok()?;
        let text = String::from_utf8_lossy(reply.get(32..32 + u32_at(&reply, 16) as usize)?);
        let dpi = text.lines().find_map(|line| line.strip_prefix("Xft.dpi:"))?.trim().parse::<f32>().ok()?;
        (48.0..=768.0).contains(&dpi).then(|| dpi / 96.0)
    }

    /// Are apps set to dark? There is no one place where every desktop says so
    pub(crate) fn dark() -> bool {
        false
    }

    pub(crate) fn show(&mut self, on: bool) {
        self.pipe.ask(if on { 8 } else { 10 }, 0, &[self.window], &[]);
    }
    pub(crate) fn resize(&mut self, width: u32, height: u32) {
        self.pipe.ask(12, 0, &[self.window, pair(4 | 8, 0), width, height], &[]);
    }
    /// Brings the keys to this window. When done, gives them back to where they went before (a window of the DAW)
    /// The window that the keys go to now
    fn focus(&mut self) -> Option<u32> {
        self.pipe.ask(43, 0, &[], &[]);
        self.pipe.reply().ok().map(|reply| u32_at(&reply, 8))
    }
    /// Whether the keys go to this window now
    pub(crate) fn has_keys(&mut self) -> bool {
        self.focus() == Some(self.window)
    }
    pub(crate) fn take_keys(&mut self, on: bool) {
        const PARENT: u8 = 2; // if the window with the focus goes away, to its parent
        if on {
            self.before = self.focus().unwrap_or(1);
        }
        let to = if on { self.window } else { self.before };
        self.pipe.ask(42, PARENT, &[to, 0], &[]);
    }

    pub(crate) fn put(&mut self, tile: &Tile) {
        let mut data = [0; TILE * TILE * 4];
        let size = tile.width * tile.height * 4;
        for (row, to) in data[..size].chunks_exact_mut(tile.width * 4).enumerate() {
            for (to, &pixel) in to.as_chunks_mut::<4>().0.iter_mut().zip(&tile.pixels[row * TILE..]) {
                *to = (if self.swap { pixel.swap_bytes() } else { pixel }).to_ne_bytes();
            }
        }
        let kind = u32::from_ne_bytes([0, self.depth, 0, 0]);
        let (size_of, place) = (pair(tile.width as u32, tile.height as u32), pair(tile.x as u32, tile.y as u32));
        self.pipe.ask(PUT_IMAGE, AS_PIXELS, &[self.window, self.gc, size_of, place, kind], &data[..size]);
    }

    pub(crate) fn flush(&mut self) -> Result<()> {
        self.pipe.send()
    }

    /// From now on, files can be dropped on it
    pub(crate) fn welcome_files(&mut self) -> Result<()> {
        self.drag = Some(drag::Target::new(&mut self.pipe, self.window, self.root, self.basket.clone())?);
        Ok(())
    }
    /// Opens the window of the desktop for choosing a file. Does nothing while one is open
    pub(crate) fn choose_file(&mut self, who: usize, title: &str) {
        if self.asking.as_ref().is_none_or(portal::Asking::is_over) {
            match portal::Asking::new(self.window, who, title, self.basket.clone()) {
                Ok(asking) => self.asking = Some(asking),
                Err(_) => self.basket.put(Brought::Failed),
            }
        }
    }
    pub(crate) fn brought(&mut self) -> Vec<Brought> {
        self.basket.empty()
    }

    /// Takes out the events that have arrived, in order. Err if the connection is broken
    pub(crate) fn poll(&mut self, mut give: impl FnMut(Event)) -> Result<()> {
        self.pipe.arrive()?;
        while let Some(e) = self.pipe.events.pop_front() {
            self.tell(&e, &mut give)?;
        }
        Ok(())
    }

    fn tell(&mut self, e: &[u8; 32], give: &mut impl FnMut(Event)) -> Result<()> {
        let signed = |at| f32::from(u16_at(e, at) as i16);
        let (x, y, state) = (signed(24), signed(26), u16_at(e, 28));
        let (code, detail, fine) = (e[0] & 0x7f, e[1], state & SHIFT != 0);
        match code {
            2 => {
                if let Some(key) = self.keys.find(detail, state) {
                    give(Event::Key { key, fine });
                }
            }
            4 => match detail {
                1 => give(Event::Down { x, y, fine, time: u32_at(e, 4) }),
                4 => give(Event::Wheel { x, y, right: 0.0, down: -1.0, fine }),
                5 => give(Event::Wheel { x, y, right: 0.0, down: 1.0, fine }),
                6 => give(Event::Wheel { x, y, right: -1.0, down: 0.0, fine }),
                7 => give(Event::Wheel { x, y, right: 1.0, down: 0.0, fine }),
                _ => {}
            },
            5 if detail == 1 => give(Event::Up { x, y, fine }),
            6 => give(Event::Move { x, y, fine }),
            // 5 to 7 only say that they went away from around the mouse. Windows of the DAW do that at every press
            10 if detail < 5 => give(Event::KeysGone),
            12 => give(Event::Expose),
            17 => return Err(bad("the host destroyed the window")),
            34 => self.keys = Keys::load(&mut self.pipe, self.keys.first, (self.keys.table.len() / self.keys.wide.max(1) + usize::from(self.keys.first) - 1).min(255) as u8)?,
            31 | 33 => {
                if let Some(drag) = &mut self.drag {
                    drag.hear(&mut self.pipe, e)?;
                    self.pipe.send()?; // whoever drags it waits for the answer
                }
            }
            _ => {}
        }
        Ok(())
    }
}

impl Drop for Surface {
    fn drop(&mut self) {
        self.pipe.ask(DESTROY_WINDOW, 0, &[self.window], &[]);
        // Closing removes everything on the server's side too, so it does not matter if this cannot be sent
        let _ = self.pipe.send();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn window_reads_the_name_of_the_display() {
        let of = |host: &str, number, screen| Some(Display { host: host.into(), path: None, number, screen });
        assert_eq!(Display::read(":0"), of("", 0, 0));
        assert_eq!(Display::read(":12.1"), of("", 12, 1));
        assert_eq!(Display::read("unix:3"), of("", 3, 0));
        assert_eq!(Display::read("localhost:10.0"), of("localhost", 10, 0));
        assert_eq!(Display::read("/run/x/X5").and_then(|d| d.path).as_deref(), Some("/run/x/X5"));
        for wrong in ["", "0", ":", ":x", ":1.y"] {
            assert_eq!(Display::read(wrong), None, "{wrong}");
        }
    }

    #[test]
    fn window_picks_the_cookie() {
        let entry = |family: u16, host: &str, number: &str, name: &str, data: &[u8]| {
            let mut to = family.to_be_bytes().to_vec();
            for part in [host.as_bytes(), number.as_bytes(), name.as_bytes(), data] {
                to.extend((part.len() as u16).to_be_bytes());
                to.extend(part);
            }
            to
        };
        const NAME: &str = "MIT-MAGIC-COOKIE-1";
        let display = Display::read(":7").unwrap();
        let file = [
            entry(256, "box", "3", NAME, b"three"), entry(256, "box", "7", "OTHER", b"other"), entry(256, "far", "7", NAME, b"far"),
            entry(256, "box", "7", NAME, b"right"), entry(65535, "", "", NAME, b"any"),
        ]
        .concat();
        assert_eq!(cookie(&file, &display, "box").as_deref(), Some(&b"right"[..]));
        assert_eq!(cookie(&file, &display, "elsewhere").as_deref(), Some(&b"any"[..]));
        // Even for a file cut off halfway, the answer comes from what can be read
        for size in 0..file.len() {
            let _ = cookie(&file[..size], &display, "box");
        }
        assert_eq!(cookie(&file[..entry(256, "box", "3", NAME, b"three").len()], &display, "box"), None);
    }

    #[test]
    fn window_reads_the_keys() {
        // 4 per key. a, 1 (as in the French layout, the digits are on the Shift side), 7 on the number pad, Tab
        let table = vec![0x61, 0x41, 0, 0, 0x26, 0x31, 0, 0, 0xff95, 0xffb7, 0, 0, 0xff09, 0xfe20, 0, 0];
        let keys = Keys { first: 8, wide: 4, table };
        assert_eq!(keys.find(8, 0), Some(Key::Char('a')));
        assert_eq!(keys.find(8, SHIFT), Some(Key::Char('A')));
        assert_eq!(keys.find(8, LOCK), Some(Key::Char('A')));
        assert_eq!(keys.find(8, CONTROL), None);
        assert_eq!(keys.find(9, SHIFT), Some(Key::Char('1')));
        assert_eq!(keys.find(10, 0), Some(Key::Home));
        assert_eq!(keys.find(10, NUMBER), Some(Key::Char('7')));
        assert_eq!(keys.find(11, SHIFT), Some(Key::Tab));
        assert_eq!((keys.find(7, 0), keys.find(200, 0)), (None, None));
    }

    /// It does not crash even on a strange reply
    #[test]
    fn window_survives_broken_replies() {
        let mut seed = 5_u32;
        for size in 0..400 {
            let body: Vec<u8> = (0..size)
                .map(|_| {
                    seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                    (seed >> 24) as u8
                })
                .collect();
            assert!(Setup::read(&body, 0).is_none_or(|setup| setup.depth == 24));
        }
    }
}
