//! The window on Windows. Messages from the OS are received with the clock the window has, collected, and handed over in `poll()`

mod pick;

use super::brought::{Basket, Brought};
use super::uia::{ROOT, Reader};
use super::{BEAT, Beat, Event};
use crate::runtime::instance::shielded;
use crate::view::canvas::{TILE, Tile};
use crate::view::piece::Key;
use crate::view::screen::aloud::Aloud;
use std::cell::{Cell, OnceCell, RefCell};
use std::ffi::{OsString, c_void};
use std::io::{Error, Result};
use std::os::windows::ffi::OsStringExt;
use std::path::PathBuf;
use std::ptr::{null, null_mut};
use std::sync::Arc;
use std::thread::JoinHandle;

type Handle = *mut c_void;

/// A GUID as it lies in memory: the name of an interface or a class of COM
pub(crate) type Guid = [u32; 4];
pub(crate) const fn guid(a: u32, b: u16, c: u16, d: [u8; 8]) -> Guid {
    let [d0, d1, d2, d3, d4, d5, d6, d7] = d;
    [a, (c as u32) << 16 | b as u32, u32::from_le_bytes([d0, d1, d2, d3]), u32::from_le_bytes([d4, d5, d6, d7])]
}

#[link(name = "user32")]
unsafe extern "system" {
    pub(crate) fn RegisterClassExW(class: *const Class) -> u16;
    fn UnregisterClassW(name: *const u16, module: Handle) -> i32;
    pub(crate) fn CreateWindowExW(
        extended: u32, class: *const u16, title: *const u16, style: u32, x: i32, y: i32, width: i32, height: i32, parent: Handle, menu: Handle,
        module: Handle, data: *mut c_void,
    ) -> Handle;
    pub(crate) fn DestroyWindow(window: Handle) -> i32;
    fn IsWindow(window: Handle) -> i32;
    pub(crate) fn DefWindowProcW(window: Handle, message: u32, a: usize, b: isize) -> isize;
    pub(crate) fn GetWindowLongPtrW(window: Handle, place: i32) -> isize;
    pub(crate) fn SetWindowLongPtrW(window: Handle, place: i32, value: isize) -> isize;
    pub(crate) fn SetWindowPos(window: Handle, after: Handle, x: i32, y: i32, width: i32, height: i32, flags: u32) -> i32;
    pub(crate) fn ShowWindow(window: Handle, how: i32) -> i32;
    fn GetDC(window: Handle) -> Handle;
    fn ReleaseDC(window: Handle, dc: Handle) -> i32;
    fn ValidateRect(window: Handle, area: *const c_void) -> i32;
    fn SetTimer(window: Handle, id: usize, period_ms: u32, call: *const c_void) -> usize;
    fn SetCapture(window: Handle) -> Handle;
    fn ReleaseCapture() -> i32;
    fn GetFocus() -> Handle;
    fn GetParent(window: Handle) -> Handle;
    fn SetFocus(window: Handle) -> Handle;
    fn GetKeyState(key: i32) -> i16;
    fn GetMessageTime() -> i32;
    fn ScreenToClient(window: Handle, point: *mut [i32; 2]) -> i32;
    pub(crate) fn LoadCursorW(module: Handle, name: *const u16) -> Handle;
}
#[link(name = "gdi32")]
unsafe extern "system" {
    fn GetDeviceCaps(dc: Handle, what: i32) -> i32;
    fn SetDIBitsToDevice(
        dc: Handle, x: i32, y: i32, width: u32, height: u32, from_x: i32, from_y: i32, first: u32, lines: u32, pixels: *const u32, shape: *const Shape,
        colors: u32,
    ) -> i32;
}
#[link(name = "advapi32")]
unsafe extern "system" {
    fn RegGetValueW(root: isize, key: *const u16, name: *const u16, flags: u32, kind: *mut u32, data: *mut c_void, size: *mut u32) -> i32;
}
#[link(name = "shell32")]
unsafe extern "system" {
    fn SHGetKnownFolderPath(id: *const [u32; 4], flags: u32, user: Handle, path: *mut *mut u16) -> i32;
}
#[link(name = "ole32")]
unsafe extern "system" {
    fn CoTaskMemFree(at: *const c_void);
}
#[link(name = "kernel32")]
unsafe extern "system" {
    pub(crate) fn GetModuleHandleExW(flags: u32, name: *const c_void, module: *mut Handle) -> i32;
}

/// The folder that the user calls Documents. It may have been moved, to another drive or into a cloud folder
#[cfg_attr(test, expect(dead_code, reason = "the tests do not touch the user's files"))]
pub(crate) fn documents() -> Option<PathBuf> {
    // FOLDERID_Documents: FDD39AD0-238F-46AF-ADB4-6C85480369C7, as it lies in memory
    const DOCUMENTS: [u32; 4] = [0xFDD3_9AD0, 0x46AF_238F, 0x856C_B4AD, 0xC769_0348];
    let mut path = null_mut();
    // SAFETY: the id has the 16 bytes of a GUID, and path is where the address of the text goes
    let failed = unsafe { SHGetKnownFolderPath(&DOCUMENTS, 0, null_mut(), &raw mut path) };
    let found = (failed == 0 && !path.is_null()).then(|| {
        // SAFETY: when it succeeds, there is a text that ends in 0
        let text = unsafe { std::slice::from_raw_parts(path, (0..).take_while(|&i| *path.add(i) != 0).count()) };
        PathBuf::from(OsString::from_wide(text))
    });
    // SAFETY: the text has been copied. It is to be given back whether it succeeded or not, and it may be null
    unsafe { CoTaskMemFree(path.cast()) };
    found
}

/// WNDCLASSEXW
#[repr(C)]
pub(crate) struct Class {
    pub size: u32,
    pub style: u32,
    pub receive: unsafe extern "system" fn(Handle, u32, usize, isize) -> isize,
    pub class_extra: i32,
    pub window_extra: i32,
    pub module: Handle,
    pub icon: Handle,
    pub cursor: Handle,
    pub ground: Handle,
    pub menu: *const u16,
    pub name: *const u16,
    pub small_icon: Handle,
}
/// BITMAPINFOHEADER
#[repr(C)]
struct Shape {
    size: u32,
    width: i32,
    height: i32, // if negative, the rows run from the top
    planes: u16,
    bits: u16,
    compression: u32,
    bytes: u32,
    across: i32,
    down: i32,
    used: u32,
    important: u32,
}
const _: () = assert!(size_of::<Class>() == 80 && size_of::<Shape>() == 40);

pub(crate) const USER_DATA: i32 = -21;

pub(crate) struct Surface {
    window: Handle,
    inside: Box<Inside>,
    dc: Handle, // only while drawing
    class: Vec<u16>,
    module: Handle,
    asking: Option<JoinHandle<()>>, // the window for choosing a file is open
}
// SAFETY: only the thread that opened the window (the host's main thread) uses it. Every format has the window interface called on the main thread
unsafe impl Send for Surface {}

/// What the window procedure (receive) uses. Its place does not change until the window goes away
struct Inside {
    events: RefCell<Vec<Event>>,
    held: Cell<bool>, // the button is pressed
    gone: Cell<bool>, // the window is gone
    before: Cell<Handle>, // where the keys were before they came here. null if the OS does not say
    reader: OnceCell<Reader>,
    beat: Beat,
    basket: Basket,
}

impl Surface {
    /// Makes it inside the parent window. Not visible yet
    pub(crate) fn open(parent: usize, width: u32, height: u32, beat: Beat) -> Result<Self> {
        const CHILD: u32 = 0x4000_0000 | 0x0400_0000 | 0x0200_0000; // placed inside the parent. Does not draw over other windows
        const ARROW: *const u16 = std::ptr::without_provenance(32512);
        const BY_ADDRESS: u32 = 4 | 2; // looks it up by address. Does not raise the count
        let parent: Handle = std::ptr::without_provenance_mut(parent);
        // SAFETY: any value may be passed
        if unsafe { IsWindow(parent) } == 0 {
            return Err(Error::other("there is no parent window"));
        }
        // The name does not clash with any other file in the same DAW
        let class: Vec<u16> = format!("volund {:x}", receive as *const () as usize).encode_utf16().chain([0]).collect();
        let mut module = null_mut();
        let inside = Box::new(Inside { events: RefCell::default(), held: Cell::new(false), gone: Cell::new(false), before: Cell::new(null_mut()),
            reader: OnceCell::new(), beat, basket: Basket::default() });
        // SAFETY: everything that is passed lives until the call ends. inside lives longer than the window
        unsafe {
            GetModuleHandleExW(BY_ADDRESS, receive as *const c_void, &raw mut module);
            // From the second window on, this is refused with "already exists". That is fine
            RegisterClassExW(&Class {
                size: size_of::<Class>() as u32, style: 0, receive, class_extra: 0, window_extra: 0, module, icon: null_mut(),
                cursor: LoadCursorW(null_mut(), ARROW), ground: null_mut(), menu: null(), name: class.as_ptr(), small_icon: null_mut(),
            });
            let window =
                CreateWindowExW(0, class.as_ptr(), null(), CHILD, 0, 0, width as i32, height as i32, parent, null_mut(), module, null_mut());
            if window.is_null() {
                return Err(Error::last_os_error());
            }
            let surface = Surface { window, inside, dc: null_mut(), class, module, asking: None };
            SetWindowLongPtrW(window, USER_DATA, (&raw const *surface.inside).expose_provenance() as isize);
            if SetTimer(window, 1, BEAT, null()) == 0 {
                return Err(Error::last_os_error());
            }
            Ok(surface)
        }
    }

    /// The scale of the screen the user chose. 1 is 96 dpi. In hosts that say they do not know about the scale, the OS stretches the picture, so it is 1
    pub(crate) fn scale() -> Option<f32> {
        const DOTS: i32 = 88; // the number of pixels per inch
        // SAFETY: null is the whole screen. What was borrowed is given back
        let dots = unsafe {
            let dc = GetDC(null_mut());
            let dots = GetDeviceCaps(dc, DOTS);
            ReleaseDC(null_mut(), dc);
            dots
        };
        (48..=768).contains(&dots).then(|| dots as f32 / 96.0)
    }

    /// Are apps set to dark? (Settings > Personalization > Colors)
    pub(crate) fn dark() -> bool {
        const USER: isize = 0x8000_0001_u32 as i32 as isize; // HKEY_CURRENT_USER
        const NUMBER: u32 = 0x10; // only a value of 32 bits
        let text = |text: &str| text.encode_utf16().chain([0]).collect::<Vec<_>>();
        let (key, name) = (text(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize"), text("AppsUseLightTheme"));
        let (mut light, mut size) = (1_u32, 4_u32);
        // SAFETY: both texts end in 0, and light has the size that is told. If there is no such value, it is not written
        let failed = unsafe { RegGetValueW(USER, key.as_ptr(), name.as_ptr(), NUMBER, null_mut(), (&raw mut light).cast(), &raw mut size) };
        failed == 0 && light == 0
    }

    /// What a screen reader is to find in this window
    pub(crate) fn lend(&self, aloud: Arc<Aloud>) {
        let _ = self.inside.reader.set(Reader::new(aloud, self.window));
    }
    pub(crate) fn show(&mut self, on: bool) {
        const SHOW: i32 = 8; // does not take the keyboard focus from the previous window
        // SAFETY: even for a window that is gone, it is just refused. The same below
        unsafe { ShowWindow(self.window, if on { SHOW } else { 0 }) };
    }
    pub(crate) fn resize(&mut self, width: u32, height: u32) {
        const SIZE_ONLY: u32 = 2 | 4 | 0x10;
        // SAFETY: the same
        unsafe { SetWindowPos(self.window, null_mut(), 0, 0, width as i32, height as i32, SIZE_ONLY) };
    }
    /// Brings the keys to this window. When done, gives them back to where they went before (a window of the DAW)
    /// Whether the keys go to this window now
    pub(crate) fn has_keys(&mut self) -> bool {
        // SAFETY: the same
        unsafe { GetFocus() == self.window }
    }
    pub(crate) fn take_keys(&mut self, on: bool) {
        // SAFETY: the same
        unsafe {
            if on {
                SetFocus(self.window);
            } else if GetFocus() == self.window {
                let before = self.inside.before.get();
                SetFocus(if IsWindow(before) == 0 { GetParent(self.window) } else { before });
            }
        }
    }

    pub(crate) fn put(&mut self, tile: &Tile) {
        if self.dc.is_null() {
            // SAFETY: the same. Given back in flush()
            self.dc = unsafe { GetDC(self.window) };
        }
        let (width, height) = (tile.width as u32, tile.height as u32);
        let shape = Shape {
            size: size_of::<Shape>() as u32, width: TILE as i32, height: -(height as i32), planes: 1, bits: 32, compression: 0, bytes: 0, across: 0,
            down: 0, used: 0, important: 0,
        };
        // SAFETY: pixels is not shorter than the size written in shape
        unsafe { SetDIBitsToDevice(self.dc, tile.x as i32, tile.y as i32, width, height, 0, 0, 0, height, tile.pixels.as_ptr(), &raw const shape, 0) };
    }
    pub(crate) fn flush(&mut self) -> Result<()> {
        if !self.dc.is_null() {
            // SAFETY: borrowed in put()
            unsafe { ReleaseDC(self.window, std::mem::replace(&mut self.dc, null_mut())) };
        }
        Ok(())
    }

    /// From now on, files can be dropped on it
    #[expect(clippy::unnecessary_wraps, reason = "keeps the same form as on other systems")]
    pub(crate) fn welcome_files(&mut self) -> Result<()> {
        pick::welcome(self.window);
        Ok(())
    }
    /// Opens the window of Windows for choosing a file. Does nothing while one is open
    pub(crate) fn choose_file(&mut self, who: usize, title: &str) {
        if self.asking.as_ref().is_none_or(JoinHandle::is_finished) {
            self.asking = pick::choose(self.window, who, title, self.inside.basket.clone());
            if self.asking.is_none() {
                self.inside.basket.put(Brought::Failed);
            }
        }
    }
    pub(crate) fn brought(&mut self) -> Vec<Brought> {
        self.inside.basket.empty()
    }

    /// Hands over what arrived. Err if the window is gone
    pub(crate) fn poll(&mut self, give: impl FnMut(Event)) -> Result<()> {
        if self.inside.gone.get() {
            return Err(Error::other("the host destroyed the window"));
        }
        self.inside.events.take().into_iter().for_each(give);
        Ok(())
    }
}

impl Drop for Surface {
    fn drop(&mut self) {
        let _ = self.flush();
        // SAFETY: the window procedure is first kept from looking at inside, then the window is destroyed. If it is already gone, it is just refused
        unsafe {
            if !self.inside.gone.get() {
                self.inside.reader.get().inspect(|reader| reader.close());
                SetWindowLongPtrW(self.window, USER_DATA, 0);
                DestroyWindow(self.window);
            }
            // Refused while there are other windows. It goes away with the last one
            UnregisterClassW(self.class.as_ptr(), self.module);
        }
    }
}

/// The window procedure. The OS calls it on the host's main thread
unsafe extern "system" fn receive(window: Handle, message: u32, a: usize, b: isize) -> isize {
    // SAFETY: an Inside that open() put there and is alive, or 0
    let inside = unsafe { std::ptr::with_exposed_provenance::<Inside>(GetWindowLongPtrW(window, USER_DATA) as usize).as_ref() };
    let answer = inside.and_then(|inside| shielded(|| tell(inside, window, message, a, b)).unwrap_or_default());
    // SAFETY: what was received is passed on as it is
    answer.unwrap_or_else(|| unsafe { DefWindowProcW(window, message, a, b) })
}

/// Returns the answer to the OS. With None, it is left to the default behavior of the OS
fn tell(inside: &Inside, window: Handle, message: u32, a: usize, b: isize) -> Option<isize> {
    const SHIFT: usize = 4;
    const ALL_KEYS: isize = 4 | 0x80;
    let give = |e| {
        inside.events.borrow_mut().push(e);
        Some(0)
    };
    let (x, y, fine) = (f32::from(b as i16), f32::from((b >> 16) as i16), a & SHIFT != 0);
    match message {
        // The keys come here. Not only after take_keys(): UI Automation brings them by itself before a reader moves something
        0x07 => {
            inside.before.set(std::ptr::without_provenance_mut(a));
            None
        }
        0x3d if b as i32 == ROOT => inside.reader.get()?.answer(a, b),
        0x113 => {
            inside.reader.get().inspect(|reader| reader.tell());
            // inside is not used after this. The window may close in what is called
            // SAFETY: whoever opened the window passed something that lives longer than the window
            unsafe { (inside.beat.call)(inside.beat.to) };
            Some(0)
        }
        0x200 => give(Event::Move { x, y, fine }),
        0x201 => {
            inside.held.set(true);
            // SAFETY: the window is alive. The same below
            let time = unsafe {
                SetCapture(window); // so that it arrives even when dragged outside the window
                GetMessageTime()
            };
            give(Event::Down { x, y, fine, time: time as u32 })
        }
        0x202 => {
            if inside.held.replace(false) {
                // SAFETY: the same
                unsafe { ReleaseCapture() };
            }
            give(Event::Up { x, y, fine })
        }
        // Another window took the mouse away while the button was pressed
        0x215 if inside.held.replace(false) => give(Event::Taken),
        0x20a | 0x20e => {
            let mut place = [x as i32, y as i32]; // from the top left of the screen
            // SAFETY: place can be written
            unsafe { ScreenToClient(window, &raw mut place) };
            let turn = f32::from((a >> 16) as i16) / 120.0;
            let (right, down) = if message == 0x20a { (0.0, -turn) } else { (turn, 0.0) };
            give(Event::Wheel { x: place[0] as f32, y: place[1] as f32, right, down, fine })
        }
        0x87 => Some(ALL_KEYS),
        0x100 => {
            // SAFETY: it may be called at any time
            let fine = unsafe { GetKeyState(0x10) } < 0;
            give(Event::Key { key: key_of(a)?, fine })
        }
        // Emoji and others that split one character into two do not appear in the values of knobs
        0x102 => match char::from_u32(a as u32).filter(|c| !c.is_control()) {
            Some(c) => give(Event::Key { key: Key::Char(c), fine: false }),
            None => Some(0),
        },
        0x08 => give(Event::KeysGone),
        0x233 => {
            pick::dropped(std::ptr::with_exposed_provenance_mut(a)).into_iter().for_each(|one| inside.basket.put(one));
            Some(0)
        }
        0x0f => {
            // SAFETY: the window is alive. null is the whole window
            unsafe { ValidateRect(window, null()) };
            give(Event::Expose)
        }
        0x14 => Some(1), // the background is painted by ourselves
        0x02 => {
            inside.gone.set(true);
            inside.reader.get().inspect(|reader| reader.close());
            // SAFETY: inside is not looked at after this
            unsafe { SetWindowLongPtrW(window, USER_DATA, 0) };
            Some(0)
        }
        _ => None,
    }
}

/// The keys that are not characters
fn key_of(code: usize) -> Option<Key> {
    Some(match code {
        0x08 => Key::Backspace,
        0x09 => Key::Tab,
        0x0d => Key::Enter,
        0x1b => Key::Escape,
        0x23 => Key::End,
        0x24 => Key::Home,
        0x25 => Key::Left,
        0x26 => Key::Up,
        0x27 => Key::Right,
        0x28 => Key::Down,
        0x2e => Key::Delete,
        _ => return None,
    })
}
