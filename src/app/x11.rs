//! The window of the program on Linux: the frame with the title around the window of the product

use super::Program;
use crate::window::x11::{Pipe, connect, pair, u32_at};
use crate::window::{BEAT, Beat, Window};
use std::io::{Error, Result};
use std::time::{Duration, Instant};

/// Until the user closes it
pub(super) fn run(program: &mut Program) -> Result<()> {
    let Some(window) = &mut program.window else { return Ok(()) };
    let info = program.player.it().info();
    let mut frame = Frame::open(info.name.to_bytes(), window.size(), window.fit(1, 1), window.fit(1 << 14, 1 << 14), window.shape())?;
    let beat = Beat { call: |_| {}, to: std::ptr::null() }; // the clock is here
    window.attach(frame.window as usize, beat).map_err(Error::other)?;
    window.show();
    let inner = window.number().unwrap_or(0);
    if !info.files.is_empty() {
        frame.pass_files_to(inner)?;
    }
    frame.show()?;
    let every = Duration::from_millis(BEAT.into());
    loop {
        let start = Instant::now();
        while let Some(event) = frame.pipe.event()? {
            match event[0] & 0x7f {
                CONFIGURE if u32_at(&event, 8) == frame.window => {
                    let size = u32_at(&event, 20).to_ne_bytes();
                    let [width, height] = [[size[0], size[1]], [size[2], size[3]]].map(|x| u32::from(u16::from_ne_bytes(x)));
                    if let Some(window) = &mut program.window {
                        window.resize(program.player.it(), width, height);
                    }
                }
                FOCUS if event[1] != POINTER && program.window.as_mut().is_some_and(Window::framed) => frame.pipe.ask(42, PARENT, &[inner, 0], &[]),
                MESSAGE if u32_at(&event, 12) == frame.close => return Ok(()),
                GONE if u32_at(&event, 8) == frame.window => return Ok(()), // some tools do not ask
                _ => {}
            }
        }
        frame.pipe.send()?;
        program.beat();
        std::thread::sleep(every.saturating_sub(start.elapsed()));
    }
}

const FOCUS: u8 = 9;
const POINTER: u8 = 5; // only because the mouse is there
const PARENT: u8 = 2; // if the window goes away, the keys go to the frame
const GONE: u8 = 17;
const CONFIGURE: u8 = 22;
const MESSAGE: u8 = 33;

struct Frame {
    pipe: Pipe,
    window: u32,
    close: u32, // the atom with which the button for closing is told
}

impl Frame {
    fn open(title: &[u8], (width, height): (u32, u32), least: (u32, u32), most: (u32, u32), shape: (u32, u32)) -> Result<Self> {
        const ATOM: u32 = 4;
        const TEXT: u32 = 31;
        const SIZES: u32 = 41;
        const NAME: u32 = 39;
        const HINTS: u32 = 40;
        const CLASS: u32 = 67;
        const STRUCTURE: u32 = 1 << 17;
        const FOCUSED: u32 = 1 << 21;
        let (mut pipe, setup) = connect()?;
        let window = setup.base;
        // like its parent in everything but the ground, which is black, and it wants to be told of its size
        pipe.ask(1, 0, &[window, setup.root, 0, pair(width, height), pair(0, 1), 0, 1 << 1 | 1 << 11, 0, STRUCTURE | FOCUSED], &[]);
        let [protocols, close, own_name, utf8] = ["WM_PROTOCOLS", "WM_DELETE_WINDOW", "_NET_WM_NAME", "UTF8_STRING"].map(|name| pipe.atom(name));
        let close = close?;
        let mut put = |name: u32, kind: u32, bits: u8, count: usize, data: &[u8]| {
            pipe.ask(18, 0, &[window, name, kind, u32::from_ne_bytes([bits, 0, 0, 0]), count as u32], data);
        };
        put(protocols?, ATOM, 32, 1, &close.to_ne_bytes());
        put(NAME, TEXT, 8, title.len(), title);
        put(own_name?, utf8?, 8, title.len(), title);
        let class = [title, b"\0", title, b"\0"].concat();
        put(CLASS, TEXT, 8, class.len(), &class);
        // it can be made larger and smaller, and keeps its shape
        let flags = 1 << 4 | 1 << 5 | 1 << 7;
        let sizes = [flags, 0, 0, 0, 0, least.0, least.1, most.0, most.1, 0, 0, shape.0, shape.1, shape.0, shape.1, 0, 0, 0];
        put(HINTS, SIZES, 32, sizes.len(), &sizes.map(u32::to_ne_bytes).concat());
        Ok(Frame { pipe, window, close })
    }
    /// Whoever drags files only looks at the frame. It tells them to talk to the window inside (XdndProxy)
    fn pass_files_to(&mut self, inner: u32) -> Result<()> {
        const ATOM: u32 = 4;
        const WINDOW: u32 = 33;
        let (aware, proxy) = (self.pipe.atom("XdndAware")?, self.pipe.atom("XdndProxy")?);
        for (window, name, kind, value) in [(self.window, aware, ATOM, 5), (self.window, proxy, WINDOW, inner), (inner, proxy, WINDOW, inner)] {
            self.pipe.ask(18, 0, &[window, name, kind, u32::from_ne_bytes([32, 0, 0, 0]), 1, value], &[]);
        }
        Ok(())
    }
    fn show(&mut self) -> Result<()> {
        self.pipe.ask(8, 0, &[self.window], &[]);
        self.pipe.send()
    }
}
