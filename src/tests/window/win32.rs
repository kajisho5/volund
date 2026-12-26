//! What the person touching the window and the host do on Windows

use super::super::Rig;
use super::HIDDEN;
use crate::window::TICKS;
use std::ffi::c_void;
use std::ptr::{null, null_mut};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

type Handle = *mut c_void;
#[repr(C)]
struct Message {
    window: Handle,
    code: u32,
    a: usize,
    b: isize,
    time: u32,
    at: [i32; 2],
}
#[link(name = "user32")]
unsafe extern "system" {
    fn CreateWindowExW(
        extended: u32, class: *const u16, title: *const u16, style: u32, x: i32, y: i32, width: i32, height: i32, parent: Handle, menu: Handle,
        module: Handle, data: *mut c_void,
    ) -> Handle;
    fn DestroyWindow(window: Handle) -> i32;
    fn GetWindow(window: Handle, which: u32) -> Handle;
    fn SendMessageW(window: Handle, message: u32, a: usize, b: isize) -> isize;
    fn PeekMessageW(to: *mut Message, window: Handle, first: u32, last: u32, how: u32) -> i32;
    fn DispatchMessageW(message: *const Message) -> isize;
    fn GetFocus() -> Handle;
    fn SetFocus(window: Handle) -> Handle;
    fn ClientToScreen(window: Handle, point: *mut [i32; 2]) -> i32;
    fn GetDC(window: Handle) -> Handle;
    fn ReleaseDC(window: Handle, dc: Handle) -> i32;
    fn InvalidateRect(window: Handle, area: *const c_void, erase: i32) -> i32;
}
#[link(name = "gdi32")]
unsafe extern "system" {
    fn CreateCompatibleDC(dc: Handle) -> Handle;
    fn CreateDIBSection(dc: Handle, shape: *const [i32; 10], colors: u32, pixels: *mut *mut u32, file: Handle, offset: u32) -> Handle;
    fn SelectObject(dc: Handle, object: Handle) -> Handle;
    fn DeleteObject(object: Handle) -> i32;
    fn DeleteDC(dc: Handle) -> i32;
    fn GetClipBox(dc: Handle, area: *mut [i32; 4]) -> i32;
    fn BitBlt(to: Handle, x: i32, y: i32, width: i32, height: i32, from: Handle, from_x: i32, from_y: i32, how: u32) -> i32;
}

/// There is only one place on the screen where the mouse and the keys go. Tests that touch a window run one at a time
pub struct Server(#[expect(dead_code, reason = "what matters is that it is held")] MutexGuard<'static, ()>);
impl Server {
    pub fn start() -> Self {
        static ONE: Mutex<()> = Mutex::new(());
        Server(ONE.lock().unwrap_or_else(PoisonError::into_inner))
    }
}

/// The side of the host and the user
pub struct Peer {
    pub parent: usize,
}
fn handle(window: usize) -> Handle {
    std::ptr::without_provenance_mut(window)
}
fn pair(x: f32, y: f32) -> isize {
    (x as i32 & 0xffff | (y as i32) << 16) as isize
}
fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

// SAFETY (from here down): the windows were made on this thread. Everything passed lives until the call is over
impl Peer {
    /// Makes the parent window and shows it
    pub fn new() -> Self {
        const SHOWN: u32 = 0x8000_0000 | 0x1000_0000;
        // SAFETY: as written above
        let parent = unsafe {
            CreateWindowExW(0, wide("STATIC").as_ptr(), null(), SHOWN, 0, 0, 1300, 900, null_mut(), null_mut(), null_mut(), null_mut())
        };
        assert!(!parent.is_null());
        let mut peer = Peer { parent: parent.addr() };
        // As in a DAW that is being used: the keys go to its window
        peer.give_keys(peer.parent);
        peer
    }
    /// The windows inside the parent
    pub fn children(&mut self) -> Vec<usize> {
        const NEXT: u32 = 2;
        const CHILD: u32 = 5;
        // SAFETY: as written above
        let first = unsafe { GetWindow(handle(self.parent), CHILD) };
        // SAFETY: the same
        std::iter::successors(Some(first), |window| Some(unsafe { GetWindow(*window, NEXT) })).take_while(|x| !x.is_null()).map(<*mut c_void>::addr).collect()
    }
    pub fn picture(&mut self, window: usize, width: u32, height: u32) -> Vec<u32> {
        const COPY: u32 = 0x00cc_0020;
        let (width, height) = (width as i32, height as i32);
        // SAFETY: as written above. There are width × height pixels until the picture is thrown away
        unsafe {
            let from = GetDC(handle(window));
            let to = CreateCompatibleDC(from);
            let mut pixels = null_mut();
            let shape = [40, width, -height, 1 | 32 << 16, 0, 0, 0, 0, 0, 0];
            let bitmap = CreateDIBSection(to, &raw const shape, 0, &raw mut pixels, null_mut(), 0);
            let before = SelectObject(to, bitmap);
            assert_ne!(BitBlt(to, 0, 0, width, height, from, 0, 0, COPY), 0);
            // Places off the screen cannot be read
            let mut seen = [0; 4];
            GetClipBox(from, &raw mut seen);
            let [left, top, right, bottom] = seen;
            let points = std::slice::from_raw_parts(pixels, (width * height) as usize).iter().enumerate();
            let is_seen = |i: usize| (left..right).contains(&(i as i32 % width)) && (top..bottom).contains(&(i as i32 / width));
            let picture = points.map(|(i, x)| if is_seen(i) { x & 0xff_ffff } else { HIDDEN }).collect();
            SelectObject(to, before);
            DeleteObject(bitmap);
            DeleteDC(to);
            ReleaseDC(handle(window), from);
            picture
        }
    }
    fn tell(window: usize, message: u32, a: usize, b: isize) {
        // SAFETY: as written above
        unsafe { SendMessageW(handle(window), message, a, b) };
    }
    pub fn press(&mut self, window: usize, x: f32, y: f32) {
        Self::tell(window, 0x201, 1, pair(x, y));
    }
    pub fn drag(&mut self, window: usize, x: f32, y: f32) {
        Self::tell(window, 0x200, 1, pair(x, y));
    }
    pub fn release(&mut self, window: usize, x: f32, y: f32) {
        Self::tell(window, 0x202, 0, pair(x, y));
    }
    pub fn wheel(&mut self, window: usize, x: f32, y: f32, up: bool, fine: bool) {
        let mut at = [x as i32, y as i32];
        // SAFETY: as written above
        unsafe { ClientToScreen(handle(window), &raw mut at) };
        let turn = if up { 120_i16 } else { -120 };
        Self::tell(window, 0x20a, usize::from(turn as u16) << 16 | usize::from(fine) << 2, pair(at[0] as f32, at[1] as f32));
    }
    /// A line break is Enter
    pub fn type_in(&mut self, window: usize, text: &str) {
        for c in text.chars() {
            if c == '\n' {
                Self::tell(window, 0x100, 0x0d, 0);
            }
            Self::tell(window, 0x102, if c == '\n' { 0x0d } else { c as usize }, 0);
        }
    }
    pub fn escape(&mut self, window: usize) {
        Self::tell(window, 0x100, 0x1b, 0);
    }
    /// The keys go to that window from now on, without the window having asked for it
    pub fn give_keys(&mut self, window: usize) {
        // SAFETY: as written above
        unsafe { SetFocus(handle(window)) };
    }
    /// Another window inside the parent, that can have the keys
    pub fn add_field(&mut self) -> usize {
        const SHOWN: u32 = 0x4000_0000 | 0x1000_0000;
        // SAFETY: as written above
        let field = unsafe {
            CreateWindowExW(0, wide("STATIC").as_ptr(), null(), SHOWN, 1200, 0, 90, 20, handle(self.parent), null_mut(), null_mut(), null_mut())
        };
        assert!(!field.is_null());
        field.addr()
    }
    pub fn close_field(&mut self, field: usize) {
        // SAFETY: as written above
        assert_ne!(unsafe { DestroyWindow(handle(field)) }, 0);
    }
    /// Whether the keys have somewhere to go
    pub fn has_focus(&self) -> bool {
        true
    }
    /// Where the keys go
    pub fn focus(&mut self) -> usize {
        // SAFETY: as written above
        unsafe { GetFocus() }.addr()
    }
    /// Asks for it to be drawn again
    pub fn cover(&mut self, window: usize) {
        // SAFETY: as written above
        unsafe { InvalidateRect(handle(window), null(), 1) };
    }
    pub fn close_parent(&mut self) {
        // SAFETY: as written above
        unsafe { DestroyWindow(handle(self.parent)) };
    }
    /// Until the clock of the window has moved once
    pub(in crate::tests) fn turn_clock(_rig: &Rig) {
        wait_for_clock();
    }
}
impl Drop for Peer {
    fn drop(&mut self) {
        self.close_parent();
    }
}

/// Hands out the messages of the OS. Returns once the clock of the window has moved
pub fn wait_for_clock() {
    // The clocks of windows that the OS made on the same thread, such as the one for entering text, arrive too. So this looks at whether VOLUND's clock moved
    let (start, before) = (Instant::now(), TICKS.get());
    // SAFETY: Message is valid with any pattern of bits
    let mut message: Message = unsafe { std::mem::zeroed() };
    while start.elapsed() < Duration::from_secs(5) {
        // SAFETY: as written above
        if unsafe { PeekMessageW(&raw mut message, null_mut(), 0, 0, 1) } == 0 {
            std::thread::sleep(Duration::from_millis(1));
            continue;
        }
        // Messages about where the real mouse is now are not handed out. They would get mixed up with the mouse of the test
        if (0x200..=0x20e).contains(&message.code) || message.code == 0x2a3 {
            continue;
        }
        // SAFETY: the same
        unsafe { DispatchMessageW(&raw const message) };
        if TICKS.get() != before {
            return;
        }
    }
    panic!("the clock does not move");
}

/// On Windows there is no way to make it refuse
pub fn break_system() {}
