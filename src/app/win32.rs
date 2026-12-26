//! The window of the program on Windows: the frame with the title around the window of the product

use super::Program;
use crate::runtime::instance::shielded;
use crate::window::win32::{
    Class, CreateWindowExW, DefWindowProcW, DestroyWindow, GetModuleHandleExW, GetWindowLongPtrW, LoadCursorW, RegisterClassExW, SetWindowLongPtrW, SetWindowPos,
    ShowWindow, USER_DATA,
};
use crate::window::{Beat, Window};
use std::ffi::c_void;
use std::io::{Error, Result};
use std::ptr::{null, null_mut};

type Handle = *mut c_void;

#[link(name = "user32")]
unsafe extern "system" {
    fn GetMessageW(message: *mut Mail, window: Handle, first: u32, last: u32) -> i32;
    fn TranslateMessage(message: *const Mail) -> i32;
    fn DispatchMessageW(message: *const Mail) -> isize;
    fn PostQuitMessage(code: i32);
    fn GetDpiForWindow(window: Handle) -> u32;
    fn GetWindow(window: Handle, which: u32) -> Handle;
    fn GetFocus() -> Handle;
    fn SetFocus(window: Handle) -> Handle;
    fn AdjustWindowRectExForDpi(area: *mut Area, style: u32, menu: i32, extended: u32, dots: u32) -> i32;
}
#[link(name = "gdi32")]
unsafe extern "system" {
    fn GetStockObject(which: i32) -> Handle;
}

/// MSG
#[repr(C)]
struct Mail {
    window: Handle,
    what: u32,
    a: usize,
    b: isize,
    time: u32,
    place: [i32; 2],
}
/// RECT
type Area = [i32; 4];
const _: () = assert!(size_of::<Mail>() == 48);

/// A window with a title that can be made larger, and does not draw over what is in it
const STYLE: u32 = 0x00cf_0000 | 0x0200_0000;

/// Until the user closes it
pub(super) fn run(program: &mut Program) -> Result<()> {
    if program.window.is_none() {
        return Ok(());
    }
    // From here on, the program is reached through this address only: by the clock and by the messages, which Windows both brings on this thread
    let program: *mut Program = program;
    let frame = Frame::open(program)?;
    let mut mail = Mail { window: null_mut(), what: 0, a: 0, b: 0, time: 0, place: [0; 2] };
    // SAFETY: mail can be written. It returns 0 for the message with which the program ends, and less for an error
    while unsafe { GetMessageW(&raw mut mail, null_mut(), 0, 0) } > 0 {
        // SAFETY: it is a message that Windows gave
        unsafe {
            TranslateMessage(&raw const mail);
            DispatchMessageW(&raw const mail);
        }
    }
    // When the window goes away, Windows tells the frame at once that it has the keys. By then the frame must not look at the program any more
    frame.forget();
    // SAFETY: nothing else has it now
    if let Some(window) = unsafe { &mut (*program).window } {
        window.detach();
    }
    Ok(())
}

struct Frame(Handle);
impl Drop for Frame {
    fn drop(&mut self) {
        self.forget();
        // SAFETY: if Windows has destroyed it already, it is just refused
        unsafe { DestroyWindow(self.0) };
    }
}

impl Frame {
    /// From here on it does not look at the program, whatever Windows tells it
    fn forget(&self) {
        // SAFETY: if Windows has destroyed it already, it is just refused
        unsafe { SetWindowLongPtrW(self.0, USER_DATA, 0) };
    }
    /// The frame, with the window of the product in it, at the size of the last time
    fn open(program: *mut Program) -> Result<Frame> {
        const ARROW: *const u16 = std::ptr::without_provenance(32512);
        const ANYWHERE: i32 = i32::MIN;
        const BLACK: i32 = 4;
        const BY_ADDRESS: u32 = 4 | 2;
        const KEEP_PLACE: u32 = 2 | 4 | 0x10; // and not to the front yet: the keys would go to a frame with nothing in it
        let wide = |text: &str| text.encode_utf16().chain([0]).collect::<Vec<u16>>();
        // SAFETY: the program lives until run() ends
        let title = wide(&unsafe { &*program }.player.it().info().name.to_string_lossy());
        let class = wide("volund program");
        // SAFETY: everything that is passed lives until the call ends. The program lives longer than the frame, and nothing else holds a reference to it while Windows is called
        unsafe {
            let mut module = null_mut();
            GetModuleHandleExW(BY_ADDRESS, receive as *const c_void, &raw mut module);
            RegisterClassExW(&Class {
                size: size_of::<Class>() as u32, style: 0, receive, class_extra: 0, window_extra: 0, module, icon: null_mut(),
                cursor: LoadCursorW(null_mut(), ARROW), ground: GetStockObject(BLACK), menu: null(), name: class.as_ptr(), small_icon: null_mut(),
            });
            let window = CreateWindowExW(
                0, class.as_ptr(), title.as_ptr(), STYLE, ANYWHERE, ANYWHERE, ANYWHERE, ANYWHERE, null_mut(), null_mut(), module, null_mut(),
            );
            if window.is_null() {
                return Err(Error::last_os_error());
            }
            let frame = Frame(window);
            let dots = GetDpiForWindow(window);
            let (width, height) = {
                let Some(inner) = &mut (*program).window else { return Ok(frame) };
                inner.scale(dots as f32 / 96.0);
                inner.size()
            };
            let [left, top, right, bottom] = border(dots);
            SetWindowPos(window, null_mut(), 0, 0, width as i32 + right - left, height as i32 + bottom - top, KEEP_PLACE);
            {
                let Some(inner) = &mut (*program).window else { return Ok(frame) };
                let beat = Beat { call: beat, to: program.cast_const().cast() };
                if GetFocus() == window {
                    inner.framed();
                }
                inner.attach(window.expose_provenance(), beat).map_err(Error::other)?;
                inner.show();
            }
            SetWindowLongPtrW(window, USER_DATA, program.expose_provenance() as isize);
            ShowWindow(window, 1);
            Ok(frame)
        }
    }
}

/// The clock of the window
///
/// # Safety
/// `program` is what was given to `Beat`
unsafe fn beat(program: *const c_void) {
    // SAFETY: only the main thread is here, and Frame::open() lets nothing else hold the program while messages come
    unsafe { &mut *program.cast_mut().cast::<Program>() }.beat();
}

/// How far the frame reaches over what is in it: left, top (both negative), right and bottom
fn border(dots: u32) -> Area {
    let mut area = [0; 4];
    // SAFETY: area can be written
    unsafe { AdjustWindowRectExForDpi(&raw mut area, STYLE, 0, 0, dots) };
    area
}

/// Windows calls it on the main thread
unsafe extern "system" fn receive(frame: Handle, message: u32, a: usize, b: isize) -> isize {
    // SAFETY: what Frame::open() put there and is alive, or 0
    let program = std::ptr::with_exposed_provenance_mut::<Program>(unsafe { GetWindowLongPtrW(frame, USER_DATA) } as usize);
    let answer = if program.is_null() {
        None
    } else {
        // SAFETY: a and b belong to this message
        shielded(|| unsafe { tell(program, frame, message, a, b) }).unwrap_or_default()
    };
    // SAFETY: what was received is passed on as it is
    answer.unwrap_or_else(|| unsafe { DefWindowProcW(frame, message, a, b) })
}

/// Returns the answer to Windows. With None, it is left to what Windows does by itself
///
/// # Safety
/// `program` is alive, and `a` and `b` came with the message
unsafe fn tell(program: *mut Program, frame: Handle, message: u32, a: usize, b: isize) -> Option<isize> {
    const SMALLEST: usize = 6; // the place in MINMAXINFO
    // SAFETY: as the caller promised. A reference to the window ends before Windows is called again
    let inner = || unsafe { (*program).window.as_mut() };
    // SAFETY: the same
    let dots = || unsafe { GetDpiForWindow(frame) };
    match message {
        0x07 => {
            const CHILD: u32 = 5;
            if inner()?.framed() {
                // SAFETY: the frame is alive, and the table asks for this only once there is a window in it
                unsafe { SetFocus(GetWindow(frame, CHILD)) };
            }
            Some(0)
        }
        0x05 => {
            let (width, height) = (b as u16, (b >> 16) as u16);
            // SAFETY: the same
            let player = unsafe { (*program).player.clone() };
            // while it is minimized, the size is 0, and that is not to be remembered
            if width > 0 && height > 0 {
                inner()?.resize(player.it(), width.into(), height.into());
            }
            Some(0)
        }
        // While the user pulls at an edge or a corner: it keeps its shape
        0x214 => {
            // SAFETY: b is the place of a RECT that can be changed
            let area = unsafe { &mut *std::ptr::with_exposed_provenance_mut::<Area>(b as usize) };
            shaped(inner()?, a, border(dots()), area);
            Some(1)
        }
        0x24 => {
            let [left, top, right, bottom] = border(dots());
            let (width, height) = inner()?.fit(1, 1);
            // SAFETY: b is the place of a MINMAXINFO, which is 10 numbers that can be changed
            unsafe {
                let all = std::ptr::with_exposed_provenance_mut::<i32>(b as usize);
                all.add(SMALLEST).write(width as i32 + right - left);
                all.add(SMALLEST + 1).write(height as i32 + bottom - top);
            }
            Some(0)
        }
        // It was moved to a screen with another scale. Windows tells which place it should take there
        0x2e0 => {
            inner()?.scale(f32::from(a as u16) / 96.0);
            // SAFETY: b is the place of a RECT
            let [left, top, right, bottom] = unsafe { *std::ptr::with_exposed_provenance::<Area>(b as usize) };
            // SAFETY: the frame is alive
            unsafe { SetWindowPos(frame, null_mut(), left, top, right - left, bottom - top, 4) };
            Some(0)
        }
        // The computer is being shut down. After this there is no time any more
        0x16 if a != 0 => {
            // SAFETY: as the caller promised
            unsafe { (*program).save() };
            Some(0)
        }
        0x10 | 0x02 => {
            // SAFETY: it may be called at any time. run() ends, and closes everything in its order
            unsafe { PostQuitMessage(0) };
            Some(0)
        }
        _ => None,
    }
}

/// Gives the area the shape of the window. `edge` says where it is pulled: 1 left, 2 right, 3 top, 6 bottom, and for the corners their sum (top 3, bottom 6)
fn shaped(window: &Window, edge: usize, border: Area, area: &mut Area) {
    const MOST: u32 = 1 << 14;
    let [wide, high] = [border[2] - border[0], border[3] - border[1]];
    let [width, height] = [area[2] - area[0] - wide, area[3] - area[1] - high].map(|x| x.max(1) as u32);
    let (by_width, by_height) = (window.fit(width, MOST), window.fit(MOST, height));
    let (width, height) = match edge {
        1 | 2 => by_width,
        3 | 6 => by_height,
        _ => by_width.max(by_height), // at a corner, it follows the one that is pulled further
    };
    let (width, height) = (width as i32 + wide, height as i32 + high);
    if matches!(edge, 1 | 4 | 7) {
        area[0] = area[2] - width;
    } else {
        area[2] = area[0] + width;
    }
    if matches!(edge, 3..=5) {
        area[1] = area[3] - height;
    } else {
        area[3] = area[1] + height;
    }
}
