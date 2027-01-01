//! Files dragged onto the window on Linux (XDND, version 5). The place they come from asks at every move, and we answer

use super::{Pipe, pair, u32_at};
use crate::window::brought::{Basket, Brought, from_uri};
use std::io::Result;

/// How far a drag has come
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Drag {
    /// Nothing is over the window
    Away,
    /// Files are over it
    Files,
    /// Something else is over it
    Other,
    /// Dropped. The names of the files are on their way
    Dropped,
}
/// What happens
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Turn {
    EnterFiles,
    EnterOther,
    Move,
    Leave,
    Drop,
    /// The names have arrived
    Names,
}
/// What to do about it
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Do {
    Nothing,
    /// Say that it may be dropped here
    Welcome,
    /// Say that it may not
    Refuse,
    /// Ask for the names
    Fetch,
    /// Say that the drop is over and nothing was taken
    Close,
    /// Take the first file, and say that the drop is over
    Take,
}

pub(crate) const fn next(now: Drag, turn: Turn) -> (Drag, Do) {
    use {Drag::*, Turn::*};
    match (now, turn) {
        // A new drag always begins afresh. The one before may have ended without a word
        (Away | Files | Other | Dropped, EnterFiles) => (Files, Do::Nothing),
        (Away | Files | Other | Dropped, EnterOther) => (Other, Do::Nothing),
        (Files, Move) => (Files, Do::Welcome),
        (Away | Other | Dropped, Move) => (now, Do::Refuse),
        (Away | Files | Other, Leave) => (Away, Do::Nothing),
        (Dropped, Leave) => (Dropped, Do::Nothing), // it was dropped already, and the names still come
        (Files, Drop) => (Dropped, Do::Fetch),
        (Away | Other, Drop) => (Away, Do::Close),
        (Dropped, Drop) => (Dropped, Do::Nothing), // twice. The first one is being answered
        (Dropped, Names) => (Away, Do::Take),
        (Away | Files | Other, Names) => (now, Do::Nothing), // too late
    }
}

/// The names of the protocol, in the order of `Atoms`
const NAMES: [&str; 11] = [
    "XdndAware", "XdndEnter", "XdndPosition", "XdndStatus", "XdndLeave", "XdndDrop", "XdndFinished", "XdndSelection", "XdndActionCopy",
    "XdndTypeList", "text/uri-list",
];
struct Atoms {
    enter: u32,
    position: u32,
    status: u32,
    leave: u32,
    drop: u32,
    finished: u32,
    selection: u32,
    copy: u32,
    types: u32,
    uris: u32,
}

pub(crate) struct Target {
    window: u32,
    root: u32,
    atoms: Atoms,
    now: Drag,
    from: u32, // the window it comes from
    onto: u32, // the window it was told to us for: ours, or the frame around it
    at: (f32, f32),
    pub basket: Basket,
}

const VERSION: u32 = 5;
const MESSAGE: u8 = 33;
const NAMED: u8 = 31; // SelectionNotify
const MOST: u32 = 1 << 14; // of the names, in units of 4 bytes

impl Target {
    /// Tells everybody that files can be dropped on `window`
    pub(crate) fn new(pipe: &mut Pipe, window: u32, root: u32, basket: Basket) -> Result<Self> {
        let mut all = [0; NAMES.len()];
        for (to, name) in all.iter_mut().zip(NAMES) {
            *to = pipe.atom(name)?;
        }
        let [aware, enter, position, status, leave, drop, finished, selection, copy, types, uris] = all;
        const ATOM: u32 = 4;
        pipe.ask(18, 0, &[window, aware, ATOM, u32::from_ne_bytes([32, 0, 0, 0]), 1, VERSION], &[]);
        let atoms = Atoms { enter, position, status, leave, drop, finished, selection, copy, types, uris };
        Ok(Target { window, root, atoms, now: Drag::Away, from: 0, onto: window, at: (0.0, 0.0), basket })
    }

    /// An event of the window that may belong to a drag
    pub(crate) fn hear(&mut self, pipe: &mut Pipe, e: &[u8; 32]) -> Result<()> {
        let (kind, word) = (u32_at(e, 8), |i: usize| u32_at(e, 12 + i * 4));
        let turn = match e[0] & 0x7f {
            NAMED if u32_at(e, 12) == self.atoms.selection => Turn::Names,
            MESSAGE if kind == self.atoms.enter => {
                let types = if word(1) & 1 == 0 { vec![word(2), word(3), word(4)] } else { list(pipe, word(0), self.atoms.types)? };
                if types.contains(&self.atoms.uris) { Turn::EnterFiles } else { Turn::EnterOther }
            }
            MESSAGE if kind == self.atoms.position => Turn::Move,
            MESSAGE if kind == self.atoms.leave => Turn::Leave,
            MESSAGE if kind == self.atoms.drop => Turn::Drop,
            _ => return Ok(()),
        };
        if turn == Turn::Move {
            // Told from the top left of the screen
            pipe.ask(40, 0, &[self.root, self.window, pair(word(2) >> 16, word(2) & 0xffff)], &[]);
            let here = pipe.reply()?;
            let signed = |at: usize| f32::from(i16::from_ne_bytes([here[at], here[at + 1]]));
            self.at = (signed(12), signed(14));
        }
        let (now, act) = next(self.now, turn);
        self.now = now;
        if turn != Turn::Names && act != Do::Nothing {
            (self.from, self.onto) = (word(0), u32_at(e, 4));
        }
        match act {
            Do::Nothing => {}
            Do::Welcome => self.answer(pipe, self.atoms.status, [1, 0, 0, self.atoms.copy]),
            Do::Refuse => self.answer(pipe, self.atoms.status, [0; 4]),
            Do::Close => self.answer(pipe, self.atoms.finished, [0; 4]),
            // The names are put into a property of our window, under the name of the selection
            Do::Fetch => pipe.ask(24, 0, &[self.window, self.atoms.selection, self.atoms.uris, self.atoms.selection, word(2)], &[]),
            Do::Take => {
                let names = if u32_at(e, 20) == 0 { Vec::new() } else { bytes(pipe, self.window, self.atoms.selection)? };
                let path = String::from_utf8_lossy(&names).lines().filter(|line| !line.starts_with('#')).find_map(from_uri);
                let taken = u32::from(path.is_some());
                self.answer(pipe, self.atoms.finished, [taken, if taken == 1 { self.atoms.copy } else { 0 }, 0, 0]);
                let (x, y) = self.at;
                path.into_iter().for_each(|path| self.basket.put(Brought::Dropped { x, y, path }));
            }
        }
        Ok(())
    }

    fn answer(&self, pipe: &mut Pipe, kind: u32, [a, b, c, d]: [u32; 4]) {
        let head = u32::from_ne_bytes([MESSAGE, 32, 0, 0]);
        pipe.ask(25, 0, &[self.from, 0, head, self.from, kind, self.onto, a, b, c, d], &[]);
    }
}

/// What is in a property, which is then taken away
fn bytes(pipe: &mut Pipe, window: u32, name: u32) -> Result<Vec<u8>> {
    pipe.ask(20, 1, &[window, name, 0, 0, MOST], &[]);
    let reply = pipe.reply()?;
    let size = u32_at(&reply, 16) as usize * usize::from(reply[1] / 8);
    Ok(reply.get(32..32 + size).unwrap_or_default().into())
}
/// The kinds of things that are dragged, if they are more than fit into the event. Empty if the program they come from is gone
fn list(pipe: &mut Pipe, window: u32, name: u32) -> Result<Vec<u32>> {
    pipe.ask(20, 0, &[window, name, 0, 0, MOST], &[]);
    let Ok(reply) = pipe.reply_or_refusal()? else { return Ok(Vec::new()) };
    Ok(reply[32..].as_chunks::<4>().0.iter().map(|x| u32_at(x, 0)).collect())
}
