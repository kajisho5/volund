//! Windows の窓。OS からの知らせは窓が持つ時計で受け取り、溜めておいて、`poll()` で渡す

use super::{BEAT, Beat, Event};
use crate::runtime::instance::shielded;
use crate::view::canvas::{TILE, Tile};
use crate::view::piece::Key;
use std::cell::{Cell, RefCell};
use std::ffi::c_void;
use std::io::{Error, Result};
use std::ptr::{null, null_mut};

type Handle = *mut c_void;

#[link(name = "user32")]
unsafe extern "system" {
    fn RegisterClassExW(class: *const Class) -> u16;
    fn UnregisterClassW(name: *const u16, module: Handle) -> i32;
    fn CreateWindowExW(
        extended: u32, class: *const u16, title: *const u16, style: u32, x: i32, y: i32, width: i32, height: i32, parent: Handle, menu: Handle,
        module: Handle, data: *mut c_void,
    ) -> Handle;
    fn DestroyWindow(window: Handle) -> i32;
    fn IsWindow(window: Handle) -> i32;
    fn DefWindowProcW(window: Handle, message: u32, a: usize, b: isize) -> isize;
    fn GetWindowLongPtrW(window: Handle, place: i32) -> isize;
    fn SetWindowLongPtrW(window: Handle, place: i32, value: isize) -> isize;
    fn SetWindowPos(window: Handle, after: Handle, x: i32, y: i32, width: i32, height: i32, flags: u32) -> i32;
    fn ShowWindow(window: Handle, how: i32) -> i32;
    fn GetDC(window: Handle) -> Handle;
    fn ReleaseDC(window: Handle, dc: Handle) -> i32;
    fn ValidateRect(window: Handle, area: *const c_void) -> i32;
    fn SetTimer(window: Handle, id: usize, period_ms: u32, call: *const c_void) -> usize;
    fn SetCapture(window: Handle) -> Handle;
    fn ReleaseCapture() -> i32;
    fn GetFocus() -> Handle;
    fn SetFocus(window: Handle) -> Handle;
    fn GetKeyState(key: i32) -> i16;
    fn GetMessageTime() -> i32;
    fn ScreenToClient(window: Handle, point: *mut [i32; 2]) -> i32;
    fn LoadCursorW(module: Handle, name: *const u16) -> Handle;
}
#[link(name = "gdi32")]
unsafe extern "system" {
    fn GetDeviceCaps(dc: Handle, what: i32) -> i32;
    fn SetDIBitsToDevice(
        dc: Handle, x: i32, y: i32, width: u32, height: u32, from_x: i32, from_y: i32, first: u32, lines: u32, pixels: *const u32, shape: *const Shape,
        colors: u32,
    ) -> i32;
}
#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetModuleHandleExW(flags: u32, name: *const c_void, module: *mut Handle) -> i32;
}

/// WNDCLASSEXW
#[repr(C)]
struct Class {
    size: u32,
    style: u32,
    receive: unsafe extern "system" fn(Handle, u32, usize, isize) -> isize,
    class_extra: i32,
    window_extra: i32,
    module: Handle,
    icon: Handle,
    cursor: Handle,
    ground: Handle,
    menu: *const u16,
    name: *const u16,
    small_icon: Handle,
}
/// BITMAPINFOHEADER
#[repr(C)]
struct Shape {
    size: u32,
    width: i32,
    height: i32, // 負なら、上の行から並ぶ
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

const USER_DATA: i32 = -21;

pub(crate) struct Surface {
    window: Handle,
    inside: Box<Inside>,
    dc: Handle,     // 描いている間だけ
    before: Handle, // キーの、前の行き先
    class: Vec<u16>,
    module: Handle,
}
// SAFETY: 窓を開いたスレッド（ホストのメインスレッド）だけが使う。どの形式も、窓の口はメインスレッドから呼ぶと決めている
unsafe impl Send for Surface {}

/// 窓の関数（receive）が使うもの。窓が消えるまで、場所は変わらない
struct Inside {
    events: RefCell<Vec<Event>>,
    held: Cell<bool>, // ボタンが押されている
    gone: Cell<bool>, // 窓が消えた
    beat: Beat,
}

impl Surface {
    /// 親の窓の中に作る。まだ見えない
    pub(crate) fn open(parent: usize, width: u32, height: u32, beat: Beat) -> Result<Self> {
        const CHILD: u32 = 0x4000_0000 | 0x0400_0000 | 0x0200_0000; // 親の中に置く。ほかの窓に重ねて描かない
        const ARROW: *const u16 = std::ptr::without_provenance(32512);
        const BY_ADDRESS: u32 = 4 | 2; // 番地で探す。数は増やさない
        let parent: Handle = std::ptr::without_provenance_mut(parent);
        // SAFETY: どんな値を渡してもよい
        if unsafe { IsWindow(parent) } == 0 {
            return Err(Error::other("親の窓がない"));
        }
        // 名前は、同じ DAW の中のどのファイルとも重ならない
        let class: Vec<u16> = format!("volund {:x}", receive as *const () as usize).encode_utf16().chain([0]).collect();
        let mut module = null_mut();
        let inside = Box::new(Inside { events: RefCell::default(), held: Cell::new(false), gone: Cell::new(false), beat });
        // SAFETY: 渡すものは、どれも呼び終わるまで生きている。inside は、窓より長く生きる
        unsafe {
            GetModuleHandleExW(BY_ADDRESS, receive as *const c_void, &raw mut module);
            // 2 枚目からは「もうある」と断られる。それでよい
            RegisterClassExW(&Class {
                size: size_of::<Class>() as u32, style: 0, receive, class_extra: 0, window_extra: 0, module, icon: null_mut(),
                cursor: LoadCursorW(null_mut(), ARROW), ground: null_mut(), menu: null(), name: class.as_ptr(), small_icon: null_mut(),
            });
            let window =
                CreateWindowExW(0, class.as_ptr(), null(), CHILD, 0, 0, width as i32, height as i32, parent, null_mut(), module, null_mut());
            if window.is_null() {
                return Err(Error::last_os_error());
            }
            let surface = Surface { window, inside, dc: null_mut(), before: null_mut(), class, module };
            SetWindowLongPtrW(window, USER_DATA, (&raw const *surface.inside).expose_provenance() as isize);
            if SetTimer(window, 1, BEAT, null()) == 0 {
                return Err(Error::last_os_error());
            }
            Ok(surface)
        }
    }

    /// 利用者が決めた、画面の細かさ。1 が 96 dpi。細かさを知らないと言っているホストでは、OS が引き伸ばすので 1
    pub(crate) fn scale() -> Option<f32> {
        const DOTS: i32 = 88; // 1 インチの画素の数
        // SAFETY: null は、画面全体。借りたものは返す
        let dots = unsafe {
            let dc = GetDC(null_mut());
            let dots = GetDeviceCaps(dc, DOTS);
            ReleaseDC(null_mut(), dc);
            dots
        };
        (48..=768).contains(&dots).then(|| dots as f32 / 96.0)
    }

    pub(crate) fn show(&mut self, on: bool) {
        const SHOW: i32 = 8; // 前の窓から、キーの行き先を取らない
        // SAFETY: 消えた窓でも、断られるだけ。この下も同じ
        unsafe { ShowWindow(self.window, if on { SHOW } else { 0 }) };
    }
    pub(crate) fn resize(&mut self, width: u32, height: u32) {
        const SIZE_ONLY: u32 = 2 | 4 | 0x10;
        // SAFETY: 同じ
        unsafe { SetWindowPos(self.window, null_mut(), 0, 0, width as i32, height as i32, SIZE_ONLY) };
    }
    /// キーを、この窓へ。終わったら、前の行き先（DAW の窓）へ返す
    pub(crate) fn take_keys(&mut self, on: bool) {
        // SAFETY: 同じ
        unsafe {
            if on {
                self.before = GetFocus();
                SetFocus(self.window);
            } else if GetFocus() == self.window {
                SetFocus(self.before);
            }
        }
    }

    pub(crate) fn put(&mut self, tile: &Tile) {
        if self.dc.is_null() {
            // SAFETY: 同じ。flush() で返す
            self.dc = unsafe { GetDC(self.window) };
        }
        let (width, height) = (tile.width as u32, tile.height as u32);
        let shape = Shape {
            size: size_of::<Shape>() as u32, width: TILE as i32, height: -(height as i32), planes: 1, bits: 32, compression: 0, bytes: 0, across: 0,
            down: 0, used: 0, important: 0,
        };
        // SAFETY: pixels は、shape に書いた大きさより短くない
        unsafe { SetDIBitsToDevice(self.dc, tile.x as i32, tile.y as i32, width, height, 0, 0, 0, height, tile.pixels.as_ptr(), &raw const shape, 0) };
    }
    pub(crate) fn flush(&mut self) -> Result<()> {
        if !self.dc.is_null() {
            // SAFETY: put() で借りたもの
            unsafe { ReleaseDC(self.window, std::mem::replace(&mut self.dc, null_mut())) };
        }
        Ok(())
    }

    /// 届いたことを渡す。窓が消えていたら Err
    pub(crate) fn poll(&mut self, give: impl FnMut(Event)) -> Result<()> {
        if self.inside.gone.get() {
            return Err(Error::other("窓が、ホストに消された"));
        }
        self.inside.events.take().into_iter().for_each(give);
        Ok(())
    }
}

impl Drop for Surface {
    fn drop(&mut self) {
        let _ = self.flush();
        // SAFETY: 窓の関数が inside を見ないようにしてから、窓を消す。もう消えていれば、断られるだけ
        unsafe {
            if !self.inside.gone.get() {
                SetWindowLongPtrW(self.window, USER_DATA, 0);
                DestroyWindow(self.window);
            }
            // ほかにも窓があれば、断られる。最後の 1 枚で消える
            UnregisterClassW(self.class.as_ptr(), self.module);
        }
    }
}

/// 窓の関数。ホストのメインスレッドで、OS が呼ぶ
unsafe extern "system" fn receive(window: Handle, message: u32, a: usize, b: isize) -> isize {
    // SAFETY: open() が置いた、生きている Inside か、0
    let inside = unsafe { std::ptr::with_exposed_provenance::<Inside>(GetWindowLongPtrW(window, USER_DATA) as usize).as_ref() };
    let answer = inside.and_then(|inside| shielded(|| tell(inside, window, message, a, b)).unwrap_or_default());
    // SAFETY: 受け取ったものを、そのまま渡す
    answer.unwrap_or_else(|| unsafe { DefWindowProcW(window, message, a, b) })
}

/// 戻り値は、OS への答え。None なら、OS の決まった動きに任せる
fn tell(inside: &Inside, window: Handle, message: u32, a: usize, b: isize) -> Option<isize> {
    const SHIFT: usize = 4;
    const ALL_KEYS: isize = 4 | 0x80;
    let give = |e| {
        inside.events.borrow_mut().push(e);
        Some(0)
    };
    let (x, y, fine) = (f32::from(b as i16), f32::from((b >> 16) as i16), a & SHIFT != 0);
    match message {
        // このあと inside を使わない。呼んだ先で、窓が閉じるかもしれない
        0x113 => {
            // SAFETY: 窓を開いた人が、窓より長く生きるものを渡している
            unsafe { (inside.beat.call)(inside.beat.to) };
            Some(0)
        }
        0x200 => give(Event::Move { x, y, fine }),
        0x201 => {
            inside.held.set(true);
            // SAFETY: 窓は生きている。この下も同じ
            let time = unsafe {
                SetCapture(window); // 窓の外まで引いても、届くように
                GetMessageTime()
            };
            give(Event::Down { x, y, fine, time: time as u32 })
        }
        0x202 => {
            if inside.held.replace(false) {
                // SAFETY: 同じ
                unsafe { ReleaseCapture() };
            }
            give(Event::Up { x, y, fine })
        }
        // ボタンを押している途中で、ほかの窓に取り上げられた
        0x215 if inside.held.replace(false) => give(Event::Taken),
        0x20a | 0x20e => {
            let mut place = [x as i32, y as i32]; // 画面の左上から
            // SAFETY: place には書ける
            unsafe { ScreenToClient(window, &raw mut place) };
            let turn = f32::from((a >> 16) as i16) / 120.0;
            let (right, down) = if message == 0x20a { (0.0, -turn) } else { (turn, 0.0) };
            give(Event::Wheel { x: place[0] as f32, y: place[1] as f32, right, down, fine })
        }
        0x87 => Some(ALL_KEYS),
        0x100 => {
            // SAFETY: いつ呼んでもよい
            let fine = unsafe { GetKeyState(0x10) } < 0;
            give(Event::Key { key: key_of(a)?, fine })
        }
        // 1 つの文字が 2 つに分かれる絵文字などは、つまみの値には出てこない
        0x102 => match char::from_u32(a as u32).filter(|c| !c.is_control()) {
            Some(c) => give(Event::Key { key: Key::Char(c), fine: false }),
            None => Some(0),
        },
        0x08 => give(Event::KeysGone),
        0x0f => {
            // SAFETY: 窓は生きている。null は、窓の全部
            unsafe { ValidateRect(window, null()) };
            give(Event::Expose)
        }
        0x14 => Some(1), // 地は、自分で塗る
        0x02 => {
            inside.gone.set(true);
            // SAFETY: このあと、inside を見ない
            unsafe { SetWindowLongPtrW(window, USER_DATA, 0) };
            Some(0)
        }
        _ => None,
    }
}

/// 文字でないキー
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
