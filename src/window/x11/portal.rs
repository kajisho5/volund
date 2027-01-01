//! The window of the desktop for choosing a file on Linux (XDG Desktop Portal, `org.freedesktop.portal.FileChooser`). Talks to D-Bus directly over its socket

use crate::window::brought::{Basket, Brought, from_uri};
use std::io::{Error, ErrorKind, Read, Result, Write};
use std::net::Shutdown;
use std::os::linux::net::SocketAddrExt;
use std::os::unix::net::{SocketAddr, UnixStream};
use std::path::PathBuf;
use std::thread::JoinHandle;
use std::time::Duration;

/// A question to the user that has not been answered yet. Going away takes the question back
pub(crate) struct Asking {
    socket: UnixStream,
    thread: Option<JoinHandle<()>>,
}

impl Asking {
    /// `window` is the number of the X11 window the question belongs to
    pub(crate) fn new(window: u32, who: usize, title: &str, basket: Basket) -> Result<Self> {
        Self::at(&address().ok_or(ErrorKind::NotFound)?, window, who, title, basket)
    }
    pub(crate) fn at(address: &str, window: u32, who: usize, title: &str, basket: Basket) -> Result<Self> {
        let socket = connect(address)?;
        let (mut bus, title) = (Bus { socket: socket.try_clone()?, serial: 0 }, title.to_owned());
        let work = move || match bus.choose(window, &title) {
            Ok(Some(path)) => basket.put(Brought::Chosen(who, path)),
            Ok(None) => {} // the user thought better of it
            Err(_) => basket.put(Brought::Failed),
        };
        Ok(Asking { socket, thread: Some(std::thread::Builder::new().name("volund choose".into()).spawn(work)?) })
    }
    pub(crate) fn is_over(&self) -> bool {
        self.thread.as_ref().is_none_or(JoinHandle::is_finished)
    }
}
impl Drop for Asking {
    fn drop(&mut self) {
        // The thread stops waiting, and the desktop closes its window, because whoever asked is gone.
        // It must be over before we are: the host may take the plugin out of memory right after
        let _ = self.socket.shutdown(Shutdown::Both);
        self.thread.take().map(JoinHandle::join);
    }
}

/// Where the bus of the user is
fn address() -> Option<String> {
    let told = std::env::var("DBUS_SESSION_BUS_ADDRESS").ok().filter(|all| !all.is_empty());
    told.or_else(|| Some(format!("unix:path={}/bus", std::env::var("XDG_RUNTIME_DIR").ok()?)))
}
/// Of several addresses (divided by `;`), the first one that answers
fn connect(all: &str) -> Result<UnixStream> {
    let one = |address: &str| {
        let parts = address.strip_prefix("unix:")?;
        parts.split(',').find_map(|part| match part.split_once('=')? {
            ("path", path) => UnixStream::connect(path).ok(),
            ("abstract", name) => UnixStream::connect_addr(&SocketAddr::from_abstract_name(name).ok()?).ok(),
            _ => None,
        })
    };
    all.split(';').find_map(one).ok_or_else(|| ErrorKind::NotFound.into())
}

fn strange() -> Error {
    ErrorKind::InvalidData.into()
}

// ---- Messages -----------------------------------------------------------------

/// Writes values one after another, each at a multiple of its own size
#[derive(Default)]
pub(crate) struct Words(pub Vec<u8>);

impl Words {
    fn align(&mut self, to: usize) {
        self.0.resize(self.0.len().next_multiple_of(to), 0);
    }
    pub(crate) fn number(&mut self, x: u32) -> &mut Self {
        self.align(4);
        self.0.extend(x.to_ne_bytes());
        self
    }
    /// Text, or the path of an object
    pub(crate) fn text(&mut self, text: &str) -> &mut Self {
        self.number(text.len() as u32);
        self.0.extend(text.as_bytes());
        self.0.push(0);
        self
    }
    /// The types of what follows
    pub(crate) fn kind(&mut self, kind: &str) -> &mut Self {
        self.0.push(kind.len() as u8);
        self.0.extend(kind.as_bytes());
        self.0.push(0);
        self
    }
    /// A list, whose members begin at multiples of `each`
    pub(crate) fn list(&mut self, each: usize, fill: impl FnOnce(&mut Self)) -> &mut Self {
        self.number(0);
        let size = self.0.len() - 4;
        self.align(each);
        let start = self.0.len();
        fill(self);
        let len = (self.0.len() - start) as u32;
        self.0[size..size + 4].copy_from_slice(&len.to_ne_bytes());
        self
    }
    /// The start of a member that has several parts
    pub(crate) fn member(&mut self) -> &mut Self {
        self.align(8);
        self
    }
}

/// Reads them again. None at the end, and for what cannot be
pub(crate) struct Reader<'a> {
    all: &'a [u8],
    at: usize,
}
impl<'a> Reader<'a> {
    pub(crate) fn new(all: &'a [u8]) -> Self {
        Reader { all, at: 0 }
    }
    fn align(&mut self, to: usize) {
        self.at = self.at.next_multiple_of(to);
    }
    fn take(&mut self, size: usize) -> Option<&'a [u8]> {
        let end = self.at.checked_add(size)?;
        let part = self.all.get(self.at..end)?;
        self.at = end;
        Some(part)
    }
    pub(crate) fn number(&mut self) -> Option<u32> {
        self.align(4);
        Some(u32::from_ne_bytes(self.take(4)?.try_into().ok()?))
    }
    pub(crate) fn text(&mut self) -> Option<&'a str> {
        let size = self.number()? as usize;
        let text = self.take(size)?;
        self.take(1)?;
        std::str::from_utf8(text).ok()
    }
    pub(crate) fn kind(&mut self) -> Option<&'a str> {
        let size = self.take(1)?[0].into();
        let kind = self.take(size)?;
        self.take(1)?;
        std::str::from_utf8(kind).ok()
    }
    pub(crate) fn member(&mut self) -> &mut Self {
        self.align(8);
        self
    }
    /// Where the list that starts here ends
    pub(crate) fn list(&mut self, each: usize) -> Option<usize> {
        let size = self.number()? as usize;
        self.align(each);
        self.at.checked_add(size).filter(|end| *end <= self.all.len())
    }
    /// Passes over one value, and returns the types after it. `deep` keeps a strange message from going on forever
    fn skip<'k>(&mut self, kind: &'k str, deep: u32) -> Option<&'k str> {
        if deep > 16 {
            return None;
        }
        let (first, rest) = (kind.bytes().next()?, &kind[1..]);
        match first {
            b'y' => drop(self.take(1)?),
            b'n' | b'q' => {
                self.align(2);
                self.take(2)?;
            }
            b'b' | b'u' | b'i' | b'h' => drop(self.number()?),
            b'x' | b't' | b'd' => drop(self.member().take(8)?),
            b's' | b'o' => drop(self.text()?),
            b'g' => drop(self.kind()?),
            b'v' => {
                let inner = self.kind()?;
                self.skip(inner, deep + 1)?;
            }
            b'a' => {
                let each = match rest.bytes().next()? {
                    b'(' | b'{' | b'x' | b't' | b'd' => 8,
                    b'y' | b'g' | b'v' => 1,
                    b'n' | b'q' => 2,
                    _ => 4,
                };
                self.at = self.list(each)?;
                // The types of a member are passed over by reading one out of nothing
                return after(rest, deep + 1);
            }
            b'(' | b'{' => {
                self.align(8);
                let mut inner = rest;
                while !inner.starts_with([')', '}']) {
                    inner = self.skip(inner, deep + 1)?;
                }
                return Some(&inner[1..]);
            }
            _ => return None,
        }
        Some(rest)
    }
}
/// The types after the first one
fn after(kind: &str, deep: u32) -> Option<&str> {
    if deep > 16 {
        return None;
    }
    match kind.bytes().next()? {
        b'a' => after(&kind[1..], deep + 1),
        b'(' | b'{' => {
            let mut inner = &kind[1..];
            while !inner.starts_with([')', '}']) {
                inner = after(inner, deep + 1)?;
            }
            Some(&inner[1..])
        }
        _ => Some(&kind[1..]),
    }
}

/// One message that arrived
pub(crate) struct Message {
    pub kind: u8,
    #[cfg(test)]
    pub serial: u32, // the bus in the tests answers with it
    pub path: String,
    pub member: String,
    pub answers: u32, // the serial of the call it answers
    pub body: Vec<u8>,
}
pub(crate) const CALL: u8 = 1;
pub(crate) const ANSWER: u8 = 2;
const REFUSED: u8 = 3;
pub(crate) const SIGNAL: u8 = 4;

const ORDER: u8 = if cfg!(target_endian = "little") { b'l' } else { b'B' };

/// `fields` are the number of each field of the head, its type and its contents
pub(crate) fn message(kind: u8, serial: u32, fields: &[(u8, &str, &str)], answers: Option<u32>, body: &[u8]) -> Vec<u8> {
    let mut to = Words(vec![ORDER, kind, 0, 1]);
    to.number(body.len() as u32).number(serial).list(8, |to| {
        for (id, kind, text) in fields {
            to.member().0.push(*id);
            to.kind(kind);
            if *kind == "g" { to.kind(text) } else { to.text(text) };
        }
        if let Some(serial) = answers {
            to.member().0.push(5);
            to.kind("u").number(serial);
        }
    });
    to.align(8);
    to.0.extend(body);
    to.0
}

/// Reads one message
pub(crate) fn receive(socket: &mut UnixStream) -> Result<Message> {
    const MOST: usize = 1 << 20;
    let mut head = [0; 16];
    socket.read_exact(&mut head)?;
    let number = |at: usize| u32::from_ne_bytes([head[at], head[at + 1], head[at + 2], head[at + 3]]);
    let (body, fields) = (number(4) as usize, number(12) as usize);
    if head[0] != ORDER || fields > MOST || body > MOST {
        return Err(strange());
    }
    let mut rest = vec![0; fields.next_multiple_of(8) + body];
    socket.read_exact(&mut rest)?;
    let mut to = Message { kind: head[1], #[cfg(test)] serial: number(8), path: String::new(), member: String::new(), answers: 0, body: rest.split_off(fields.next_multiple_of(8)) };
    let mut from = Reader::new(&rest[..fields]);
    while from.member().at < fields {
        let mut field = || {
            let id = from.take(1)?[0];
            let kind = from.kind()?;
            match (id, kind) {
                (1, "o") => to.path = from.text()?.into(),
                (3, "s") => to.member = from.text()?.into(),
                (5, "u") => to.answers = from.number()?,
                _ => drop(from.skip(kind, 0)?),
            }
            Some(())
        };
        field().ok_or_else(strange)?;
    }
    Ok(to)
}

// ---- Asking -------------------------------------------------------------------

struct Bus {
    socket: UnixStream,
    serial: u32,
}

const DESKTOP: [&str; 3] = ["org.freedesktop.portal.Desktop", "/org/freedesktop/portal/desktop", "org.freedesktop.portal.FileChooser"];
const ITSELF: [&str; 3] = ["org.freedesktop.DBus", "/org/freedesktop/DBus", "org.freedesktop.DBus"];

impl Bus {
    fn call(&mut self, [to, path, of]: [&str; 3], name: &str, kind: &str, body: &[u8]) -> Result<u32> {
        self.serial += 1;
        let mut fields = vec![(1, "o", path), (2, "s", of), (3, "s", name), (6, "s", to)];
        if !kind.is_empty() {
            fields.push((8, "g", kind));
        }
        self.socket.write_all(&message(CALL, self.serial, &fields, None, body))?;
        Ok(self.serial)
    }
    /// Waits for the answer to that call. Signals that come first go to `aside`
    fn answer(&mut self, serial: u32, mut aside: impl FnMut(Message)) -> Result<Message> {
        loop {
            let one = receive(&mut self.socket)?;
            match one.kind {
                ANSWER if one.answers == serial => return Ok(one),
                REFUSED if one.answers == serial => return Err(ErrorKind::Unsupported.into()),
                SIGNAL => aside(one),
                _ => {}
            }
        }
    }

    /// Shows who we are: the number of the user, which the other side can check
    fn greet(&mut self) -> Result<()> {
        unsafe extern "C" {
            safe fn getuid() -> u32;
        }
        let who: String = getuid().to_string().bytes().map(|digit| format!("{digit:02x}")).collect();
        self.socket.write_all(format!("\0AUTH EXTERNAL {who}\r\n").as_bytes())?;
        let mut line = Vec::new();
        while !line.ends_with(b"\r\n") {
            let mut one = [0];
            self.socket.read_exact(&mut one)?;
            line.push(one[0]);
            if line.len() > 512 {
                return Err(strange());
            }
        }
        if !line.starts_with(b"OK") {
            return Err(ErrorKind::PermissionDenied.into());
        }
        self.socket.write_all(b"BEGIN\r\n")
    }

    /// Asks the user. None if they closed the window without choosing
    fn choose(&mut self, window: u32, title: &str) -> Result<Option<PathBuf>> {
        const TOKEN: &str = "volund";
        // The desktop may have to start the program behind it first
        self.socket.set_read_timeout(Some(Duration::from_secs(30)))?;
        self.greet()?;
        let hello = self.call(ITSELF, "Hello", "", &[])?;
        let hello = self.answer(hello, drop)?;
        let me = Reader::new(&hello.body).text().ok_or_else(strange)?.trim_start_matches(':').replace('.', "_");
        let mut rule = Words::default();
        rule.text("type='signal',interface='org.freedesktop.portal.Request',member='Response'");
        let rule = self.call(ITSELF, "AddMatch", "s", &rule.0)?;
        self.answer(rule, drop)?;

        let mut body = Words::default();
        body.text(&format!("x11:{window:x}")).text(title).list(8, |to| {
            to.member().text("handle_token").kind("s").text(TOKEN);
            to.member().text("filters").kind("a(sa(us))").list(8, |to| {
                to.member().text("WAV").list(8, |to| {
                    // 0: a pattern, 1: a type
                    to.member().number(0).text("*.[wW][aA][vV]");
                    to.member().number(1).text("audio/x-wav");
                });
            });
        });
        let asked = self.call(DESKTOP, "OpenFile", "ssa{sv}", &body.0)?;
        let mut early = Vec::new();
        let handle = self.answer(asked, |one| early.push(one))?;
        let handle = Reader::new(&handle.body).text().ok_or_else(strange)?.to_owned();
        let guess = format!("/org/freedesktop/portal/desktop/request/{me}/{TOKEN}");
        let is_it = |one: &Message| one.kind == SIGNAL && one.member == "Response" && (one.path == handle || one.path == guess);
        // From here on it takes as long as the user does
        self.socket.set_read_timeout(None)?;
        let told = match early.into_iter().find(is_it) {
            Some(one) => one,
            None => loop {
                let one = receive(&mut self.socket)?;
                if is_it(&one) {
                    break one;
                }
            },
        };
        chosen(&told.body).ok_or_else(strange)
    }
}

/// The first file in the answer of the desktop. `Some(None)` if there is none
pub(crate) fn chosen(body: &[u8]) -> Option<Option<PathBuf>> {
    let mut from = Reader::new(body);
    if from.number()? != 0 {
        return Some(None);
    }
    let end = from.list(8)?;
    while from.member().at < end {
        let (name, kind) = (from.text()?, from.kind()?);
        if (name, kind) == ("uris", "as") {
            let end = from.list(4)?;
            return Some(if from.at < end { from_uri(from.text()?) } else { None });
        }
        from.skip(kind, 0)?;
    }
    Some(None)
}
