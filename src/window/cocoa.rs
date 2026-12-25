//! macOS の窓。NSView を親の中に置く。AppKit の関数は、窓を開くときに、その場で探す

use super::{BEAT, Beat, Event, pixels};
use crate::formats::au::mac::borrowed;
use crate::runtime::instance::shielded;
use crate::view::canvas::{TILE, Tile};
use crate::view::piece::Key;
use std::cell::{Cell, RefCell};
use std::ffi::{CStr, CString, c_char, c_void};
use std::io::{Error, Result};
use std::ptr::{null, null_mut};
use std::sync::OnceLock;

/// Objective-C の物、組、呼び名
pub(crate) type Id = *mut c_void;
type Name = *const c_void;

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Spot {
    pub x: f64,
    pub y: f64,
}
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Area {
    pub at: Spot,
    pub width: f64,
    pub height: f64,
}

borrowed! {
    Cocoa:
    fn objc_getClass(*const c_char) -> Id;
    fn sel_registerName(*const c_char) -> Name;
    fn objc_allocateClassPair(Id, *const c_char, usize) -> Id;
    fn objc_registerClassPair(Id);
    fn class_addIvar(Id, *const c_char, usize, u8, *const c_char) -> i8;
    fn class_addMethod(Id, Name, *const c_void, *const c_char) -> i8;
    fn object_setInstanceVariable(Id, *const c_char, *mut c_void) -> *mut c_void;
    fn object_getInstanceVariable(Id, *const c_char, *mut *mut c_void) -> *mut c_void;
    fn CFDataCreate(*const c_void, *const u8, isize) -> *const c_void;
    fn CFRelease(*const c_void);
    fn CGColorSpaceCreateDeviceRGB() -> *const c_void;
    fn CGDataProviderCreateWithCFData(*const c_void) -> *const c_void;
    fn CGImageCreate(usize, usize, usize, usize, usize, *const c_void, u32, *const c_void, *const f64, bool, i32) -> *const c_void;
    fn CGContextDrawImage(*mut c_void, Area, *const c_void);

    fn objc_getProtocol(*const c_char) -> *const c_void;
    fn class_getName(Id) -> *const c_char;
    fn class_addProtocol(Id, *const c_void) -> i8;

    static objc_msgSend;
    static objc_msgSendSuper;
    static NSRunLoopCommonModes;
}
// SAFETY: 中にあるのは、いつまでもある関数と値の場所だけ
unsafe impl Send for Cocoa {}
// SAFETY: 同じ
unsafe impl Sync for Cocoa {}

/// 物に頼む。`send!(mac, 物, c"呼び名", (値: 型)… => 答えの型)`。形は、呼ぶ人が macOS の決まりに合わせる
macro_rules! send {
    ($mac:expr, $to:expr, $name:expr $(, $arg:expr => $t:ty)* ; $r:ty) => {{
        let mac = $mac;
        let call: unsafe extern "C" fn($crate::window::cocoa::Id, *const ::std::ffi::c_void $(, $t)*) -> $r = ::std::mem::transmute(mac.objc_msgSend);
        call($to, mac.name($name) $(, $arg)*)
    }};
}
pub(crate) use send;

/// もとの組（NSView）の、同じ名前の関数を呼ぶ
macro_rules! send_up {
    ($mac:expr, $to:expr, $name:expr $(, $arg:expr => $t:ty)*) => {{
        let mac = $mac;
        let up = [$to, mac.class(c"NSView")];
        let call: unsafe extern "C" fn(*const [$crate::window::cocoa::Id; 2], *const ::std::ffi::c_void $(, $t)*) = ::std::mem::transmute(mac.objc_msgSendSuper);
        call(&raw const up, $name $(, $arg)*)
    }};
}
pub(crate) use send_up;

impl Cocoa {
    pub(crate) fn here() -> Result<&'static Self> {
        unsafe extern "C" {
            fn dlopen(path: *const c_char, mode: i32) -> *mut c_void;
            fn dlsym(library: *mut c_void, name: *const c_char) -> *mut c_void;
        }
        static HERE: OnceLock<Option<Cocoa>> = OnceLock::new();
        HERE.get_or_init(|| {
            // SAFETY: 終わりに 0 のある文字を渡す。窓のあるホストなら、もう読み込んでいる。CoreGraphics なども、ここから見つかる
            unsafe {
                let library = dlopen(c"/System/Library/Frameworks/AppKit.framework/AppKit".as_ptr(), 1);
                (!library.is_null()).then(|| Cocoa::new(|name| dlsym(library, name.as_ptr()))).flatten()
            }
        })
        .as_ref()
        .ok_or_else(|| Error::other("AppKit の関数が見つからない"))
    }
    pub(crate) fn name(&self, name: &CStr) -> Name {
        // SAFETY: 終わりに 0 のある文字を渡す。この下も同じ
        unsafe { (self.sel_registerName)(name.as_ptr()) }
    }
    pub(crate) fn class(&self, name: &CStr) -> Id {
        // SAFETY: 同じ
        unsafe { (self.objc_getClass)(name.as_ptr()) }
    }

    /// 自分の組（クラス）を作る。1 度作ったら、アプリが終わるまで残る。作れなければ null。
    /// `mark` は、このファイルの中の関数か値の場所。同じ名前の組は、アプリの中で 1 つしか作れないので、ほかのファイルと重ならないように、名前に入れる
    ///
    /// # Safety
    /// `methods` の関数と形は、呼び名ごとの、macOS の決まりのとおりであること
    pub(crate) unsafe fn make_class(&self, parent: &CStr, title: &str, mark: *const c_void, methods: &[Method]) -> Id {
        keep_this_file();
        let name = CString::new(format!("{title}_{:x}", mark.addr())).unwrap_or_default();
        // SAFETY: 呼ぶ側の約束どおり。関数は、keep_this_file() のおかげで、いつまでもある
        unsafe {
            let class = (self.objc_allocateClassPair)(self.class(parent), name.as_ptr(), 0);
            if !class.is_null() {
                (self.class_addIvar)(class, INSIDE.as_ptr(), 8, 3, c"^v".as_ptr());
                for (name, call, shape) in methods {
                    (self.class_addMethod)(class, self.name(name), *call, shape.as_ptr());
                }
            }
            class
        }
    }
    /// 自分の組の物に、値を 1 つ持たせる
    ///
    /// # Safety
    /// `to` は、make_class() の組の物。この下も同じ
    pub(crate) unsafe fn put_inside(&self, to: Id, inside: *mut c_void) {
        // SAFETY: 呼ぶ側の約束どおり
        unsafe { (self.object_setInstanceVariable)(to, INSIDE.as_ptr(), inside) };
    }
    pub(crate) unsafe fn inside(&self, of: Id) -> *mut c_void {
        let mut inside = null_mut();
        // SAFETY: 呼ぶ側の約束どおり
        unsafe { (self.object_getInstanceVariable)(of, INSIDE.as_ptr(), &raw mut inside) };
        inside
    }
}

/// 呼び名、関数、引数と答えの形
pub(crate) type Method<'a> = (&'a CStr, *const c_void, &'a CStr);

const INSIDE: &CStr = c"volund";

pub(crate) struct Surface {
    mac: &'static Cocoa,
    view: Id,
    timer: Id,
    before: Id, // キーの、前の行き先
    size: (u32, u32),
    dots: f32,
    changed: Option<[usize; 4]>, // 描いた範囲（左、上、右、下）。画素
    inside: Box<Inside>,
}
// SAFETY: 窓を開いたスレッド（メインスレッド）だけが使う。どの形式も、窓の口はメインスレッドから呼ぶと決めている
unsafe impl Send for Surface {}

/// 窓の関数が使うもの。窓が消えるまで、場所は変わらない
struct Inside {
    mac: &'static Cocoa,
    events: RefCell<Vec<Event>>,
    picture: RefCell<Picture>,
    dots: Cell<f32>,   // 1 点（ポイント）の中の画素の数
    height: Cell<u32>, // ポイント。macOS の縦の軸は、下が 0
    keys: Cell<bool>,  // キーを預かりたい
    beat: Beat,
}
#[derive(Default)]
struct Picture {
    width: usize,
    pixels: Vec<u32>,
}

impl Surface {
    /// 親の NSView の中に作る。まだ見えない
    pub(crate) fn open(parent: usize, width: u32, height: u32, beat: Beat) -> Result<Self> {
        let mac = Cocoa::here()?;
        let parent: Id = std::ptr::with_exposed_provenance_mut(parent);
        if parent.is_null() {
            return Err(Error::other("親の窓がない"));
        }
        let inside = Box::new(Inside {
            mac, events: RefCell::default(), picture: RefCell::default(), dots: Cell::new(1.0), height: Cell::new(height), keys: Cell::new(false), beat,
        });
        let area = Area { at: Spot::default(), width: width.into(), height: height.into() };
        // SAFETY: 呼び名と形は、AppKit の決まりのとおり。inside は、窓より長く生きる
        unsafe {
            let view = send!(mac, view_class(mac)?, c"alloc"; Id);
            let view = send!(mac, view, c"initWithFrame:", area => Area; Id);
            if view.is_null() {
                return Err(Error::other("NSView を作れない"));
            }
            mac.put_inside(view, (&raw const *inside).cast_mut().cast());
            let mut surface = Surface { mac, view, timer: null_mut(), before: null_mut(), size: (width, height), dots: 1.0, changed: None, inside };
            surface.show(false);

            // ボタンを押していないときの動きも、受け取る：入る・出る、動く、今のアプリで、見えている所の全部
            const WATCH: usize = 1 | 2 | 0x40 | 0x200;
            let watch = send!(mac, mac.class(c"NSTrackingArea"), c"alloc"; Id);
            let watch = send!(mac, watch, c"initWithRect:options:owner:userInfo:", area => Area, WATCH => usize, view => Id, null_mut() => Id; Id);
            send!(mac, view, c"addTrackingArea:", watch => Id; ());
            send!(mac, watch, c"release"; ());

            // つまみを引いている間や、メニューを開いている間も動く時計。時計は view を覚えているので、閉じるときに止める
            let every = f64::from(BEAT) / 1000.0;
            surface.timer = send!(
                mac, mac.class(c"NSTimer"), c"timerWithTimeInterval:target:selector:userInfo:repeats:",
                every => f64, view => Id, mac.name(c"volundBeat:") => Name, null_mut() => Id, true => bool; Id
            );
            let clock = send!(mac, mac.class(c"NSRunLoop"), c"currentRunLoop"; Id);
            send!(mac, clock, c"addTimer:forMode:", surface.timer => Id, *mac.NSRunLoopCommonModes.cast::<Id>() => Id; ());

            send!(mac, parent, c"addSubview:", view => Id; ());
            Ok(surface)
        }
    }
    /// 細かさは、窓が載っている画面から、いつも見る
    pub(crate) fn scale() -> Option<f32> {
        None
    }
    /// 1 点の中の画素の数。窓を別の画面へ動かすと、変わる
    pub(crate) fn dots(&mut self) -> f32 {
        // SAFETY: view は生きている。窓に載っていなければ、答えは 0
        let dots = unsafe {
            let window = send!(self.mac, self.view, c"window"; Id);
            if window.is_null() { 0.0 } else { send!(self.mac, window, c"backingScaleFactor"; f64) }
        };
        if dots >= 1.0 {
            self.dots = dots as f32;
        }
        self.dots
    }

    pub(crate) fn show(&mut self, on: bool) {
        // SAFETY: view は、drop() まで生きている。この下も同じ
        unsafe { send!(self.mac, self.view, c"setHidden:", !on => bool; ()) };
    }
    /// 大きさは、ポイント
    pub(crate) fn resize(&mut self, width: u32, height: u32) {
        self.size = (width, height);
        self.inside.height.set(height);
        // SAFETY: 同じ
        unsafe { send!(self.mac, self.view, c"setFrameSize:", Spot { x: width.into(), y: height.into() } => Spot; ()) };
    }
    /// キーを、この窓へ。終わったら、前の行き先（DAW の部品）へ返す
    pub(crate) fn take_keys(&mut self, on: bool) {
        let mac = self.mac;
        self.inside.keys.set(on);
        // SAFETY: 同じ。before は、覚えている間、数を増やしてある
        unsafe {
            let window = send!(mac, self.view, c"window"; Id);
            if window.is_null() {
                return;
            }
            let now = send!(mac, window, c"firstResponder"; Id);
            if on {
                self.before = send!(mac, now, c"retain"; Id);
                send!(mac, window, c"makeFirstResponder:", self.view => Id; i8);
                return;
            }
            let before = std::mem::replace(&mut self.before, null_mut());
            if now == self.view {
                // 覚えている間に、窓から外されていたら、窓そのものへ
                let is_there = !before.is_null()
                    && send!(mac, before, c"respondsToSelector:", mac.name(c"window") => Name; i8) != 0
                    && send!(mac, before, c"window"; Id) == window;
                send!(mac, window, c"makeFirstResponder:", if is_there { before } else { null_mut() } => Id; i8);
            }
            send!(mac, before, c"release"; ());
        }
    }

    pub(crate) fn put(&mut self, tile: &Tile) {
        let mut picture = self.inside.picture.borrow_mut();
        let (width, height) = pixels(self.size, self.dots);
        if picture.width != width || picture.pixels.len() != width * height {
            *picture = Picture { width, pixels: vec![0; width * height] };
        }
        self.inside.dots.set(self.dots);
        for (row, line) in picture.pixels.chunks_exact_mut(width).skip(tile.y).take(tile.height).enumerate() {
            line[tile.x..tile.x + tile.width].copy_from_slice(&tile.pixels[row * TILE..][..tile.width]);
        }
        let [left, top, right, bottom] = self.changed.unwrap_or([usize::MAX, usize::MAX, 0, 0]);
        self.changed = Some([left.min(tile.x), top.min(tile.y), right.max(tile.x + tile.width), bottom.max(tile.y + tile.height)]);
    }
    pub(crate) fn flush(&mut self) -> Result<()> {
        if let Some([left, top, right, bottom]) = self.changed.take() {
            let [left, top, right, bottom] = [left, top, right, bottom].map(|x| x as f64 / f64::from(self.dots));
            let area = Area { at: Spot { x: left, y: f64::from(self.size.1) - bottom }, width: right - left, height: bottom - top };
            // SAFETY: 同じ
            unsafe { send!(self.mac, self.view, c"setNeedsDisplayInRect:", area => Area; ()) };
        }
        Ok(())
    }

    #[expect(clippy::unnecessary_wraps, reason = "ほかの OS と、形をそろえる")]
    pub(crate) fn poll(&mut self, give: impl FnMut(Event)) -> Result<()> {
        self.inside.events.take().into_iter().for_each(give);
        Ok(())
    }
}

impl Drop for Surface {
    fn drop(&mut self) {
        let mac = self.mac;
        self.take_keys(false);
        // SAFETY: 窓の関数が inside を見ないようにしてから、放す。ほかの人がまだ view を覚えていてもよい
        unsafe {
            mac.put_inside(self.view, null_mut());
            send!(mac, self.timer, c"invalidate"; ());
            send!(mac, self.view, c"removeFromSuperview"; ());
            send!(mac, self.view, c"release"; ());
        }
    }
}

// ---- 窓の関数。メインスレッドで、AppKit が呼ぶ --------------------------------

/// 窓の組（クラス）。1 度だけ作り、あとは残す
fn view_class(mac: &'static Cocoa) -> Result<Id> {
    static MADE: OnceLock<usize> = OnceLock::new();
    let class = *MADE.get_or_init(|| {
        const ONE: &CStr = c"v@:@";
        const YES: &CStr = c"c@:";
        let methods: [Method; 16] = [
            (c"drawRect:", draw as *const c_void, c"v@:{CGRect={CGPoint=dd}{CGSize=dd}}"),
            (c"volundBeat:", beat as *const c_void, ONE),
            (c"mouseDown:", down as *const c_void, ONE),
            (c"mouseUp:", up as *const c_void, ONE),
            (c"mouseDragged:", moved as *const c_void, ONE),
            (c"mouseMoved:", moved as *const c_void, ONE),
            (c"mouseEntered:", moved as *const c_void, ONE),
            (c"mouseExited:", moved as *const c_void, ONE),
            (c"scrollWheel:", wheel as *const c_void, ONE),
            (c"keyDown:", key as *const c_void, ONE),
            (c"keyUp:", nothing as *const c_void, ONE),
            (c"isOpaque", yes as *const c_void, YES),
            (c"acceptsFirstMouse:", yes_to as *const c_void, c"c@:@"),
            (c"mouseDownCanMoveWindow", no as *const c_void, YES),
            (c"acceptsFirstResponder", wants_keys as *const c_void, YES),
            (c"resignFirstResponder", keys_gone as *const c_void, YES),
        ];
        // SAFETY: 名前と形は、AppKit の決まりのとおり
        unsafe {
            let class = mac.make_class(c"NSView", "VolundView", draw as *const c_void, &methods);
            if !class.is_null() {
                (mac.objc_registerClassPair)(class);
            }
            class.expose_provenance()
        }
    });
    if class == 0 { Err(Error::other("窓の種類を登録できない")) } else { Ok(std::ptr::with_exposed_provenance_mut(class)) }
}

/// このファイルを、アプリが終わるまで外させない。AppKit は、閉じた窓をしばらく覚えていることがあり、その間にファイルが外れると落ちる
fn keep_this_file() {
    unsafe extern "C" {
        fn dlopen(path: *const c_char, mode: i32) -> *mut c_void;
    }
    const LOADED: i32 = 1 | 0x10 | 0x80; // もう読み込んであるものを、外せなくする
    if let Some(path) = this_file() {
        // SAFETY: path は、終わりに 0 のある文字
        unsafe { dlopen(path.as_ptr(), LOADED) };
    }
}

/// このコードが入っているファイル
pub(crate) fn this_file() -> Option<CString> {
    #[repr(C)]
    struct Found {
        path: *const c_char,
        base: *const c_void,
        name: *const c_char,
        address: *const c_void,
    }
    unsafe extern "C" {
        fn dladdr(address: *const c_void, to: *mut Found) -> i32;
    }
    let mut found = Found { path: null(), base: null(), name: null(), address: null() };
    // SAFETY: found には書ける。見つかれば、path は、終わりに 0 のある文字
    unsafe { (dladdr(draw as *const c_void, &raw mut found) != 0 && !found.path.is_null()).then(|| CStr::from_ptr(found.path).to_owned()) }
}

/// 窓の関数の中身を呼ぶ。閉じたあとなら、何もしない。途中で panic しても、AppKit へ漏らさない
fn with<R: Default>(view: Id, f: impl FnOnce(&Inside) -> R) -> R {
    let Ok(mac) = Cocoa::here() else { return R::default() };
    // SAFETY: view は、view_class() の組の物。値は、生きている Inside か、0
    let inside = unsafe { mac.inside(view).cast::<Inside>().as_ref() };
    inside.map_or_else(R::default, |inside| shielded(|| f(inside)).unwrap_or_default())
}

impl Inside {
    fn give(&self, e: Event) {
        self.events.borrow_mut().push(e);
    }
    /// 起きた場所（画素。左上が 0）と、Shift が押されているか
    ///
    /// # Safety
    /// `view` と `e` は、AppKit がくれたもの
    unsafe fn place(&self, view: Id, e: Id) -> (f32, f32, bool) {
        let mac = self.mac;
        // SAFETY: 呼ぶ側の約束どおり
        let (at, fine) = unsafe {
            let at = send!(mac, e, c"locationInWindow"; Spot);
            (send!(mac, view, c"convertPoint:fromView:", at => Spot, null_mut() => Id; Spot), send!(mac, e, c"modifierFlags"; usize) & SHIFT != 0)
        };
        let dots = f64::from(self.dots.get());
        ((at.x * dots) as f32, ((f64::from(self.height.get()) - at.y) * dots) as f32, fine)
    }
}
const SHIFT: usize = 1 << 17;
const COMMAND: usize = 1 << 20;
const CONTROL: usize = 1 << 18;

// SAFETY（ここから下）：引数は、AppKit がくれたもの。呼び名と形は、AppKit の決まりのとおり

unsafe extern "C" fn draw(view: Id, _: Name, area: Area) {
    with(view, |inside| {
        let (mac, picture) = (inside.mac, inside.picture.borrow());
        let Picture { width, pixels } = &*picture;
        let (dots, height) = (f64::from(inside.dots.get()), pixels.len() / (*width).max(1));
        // 頼まれた範囲を含む行だけを渡す。macOS の縦の軸は、下が 0
        let row = |y: f64| ((f64::from(inside.height.get()) - y) * dots).clamp(0.0, height as f64);
        let (top, bottom) = (row(area.at.y + area.height).floor() as usize, row(area.at.y).ceil() as usize);
        if top >= bottom {
            return;
        }
        let part = &pixels[top * width..bottom * width];
        let place = Area {
            at: Spot { x: 0.0, y: f64::from(inside.height.get()) - bottom as f64 / dots }, width: *width as f64 / dots, height: (bottom - top) as f64 / dots,
        };
        const BYTES: u32 = 6 | 2 << 12; // 青・緑・赤・使わない、の順
        // SAFETY: 上に書いたとおり。作ったものは、どれも放す。CFDataCreate() は、中身を写す
        unsafe {
            let context = send!(mac, mac.class(c"NSGraphicsContext"), c"currentContext"; Id);
            let context = send!(mac, context, c"CGContext"; Id);
            let data = (mac.CFDataCreate)(null(), part.as_ptr().cast(), size_of_val(part) as isize);
            let source = (mac.CGDataProviderCreateWithCFData)(data);
            let colors = (mac.CGColorSpaceCreateDeviceRGB)();
            let image = (mac.CGImageCreate)(*width, bottom - top, 8, 32, width * 4, colors, BYTES, source, null(), false, 0);
            if !context.is_null() && !image.is_null() {
                (mac.CGContextDrawImage)(context, place, image);
            }
            [image, colors, source, data].into_iter().filter(|x| !x.is_null()).for_each(|x| (mac.CFRelease)(x));
        }
    });
}
unsafe extern "C" fn beat(view: Id, _: Name, _timer: Id) {
    // このあと inside を使わない。呼んだ先で、窓が閉じるかもしれない
    // SAFETY: 窓を開いた人が、窓より長く生きるものを渡している
    with(view, |inside| unsafe { (inside.beat.call)(inside.beat.to) });
}
unsafe extern "C" fn down(view: Id, _: Name, e: Id) {
    with(view, |inside| {
        // SAFETY: 上に書いたとおり。この下も同じ
        let ((x, y, fine), seconds) = unsafe { (inside.place(view, e), send!(inside.mac, e, c"timestamp"; f64)) };
        inside.give(Event::Down { x, y, fine, time: (seconds * 1000.0) as u64 as u32 });
    });
}
unsafe extern "C" fn up(view: Id, _: Name, e: Id) {
    with(view, |inside| {
        // SAFETY: 同じ
        let (x, y, fine) = unsafe { inside.place(view, e) };
        inside.give(Event::Up { x, y, fine });
    });
}
unsafe extern "C" fn moved(view: Id, _: Name, e: Id) {
    with(view, |inside| {
        // SAFETY: 同じ
        let (x, y, fine) = unsafe { inside.place(view, e) };
        inside.give(Event::Move { x, y, fine });
    });
}
unsafe extern "C" fn wheel(view: Id, _: Name, e: Id) {
    with(view, |inside| {
        let mac = inside.mac;
        // SAFETY: 同じ
        let ((x, y, fine), right, up, is_smooth, is_turned) = unsafe {
            (
                inside.place(view, e), send!(mac, e, c"scrollingDeltaX"; f64), send!(mac, e, c"scrollingDeltaY"; f64),
                send!(mac, e, c"hasPreciseScrollingDeltas"; i8) != 0, send!(mac, e, c"isDirectionInvertedFromDevice"; i8) != 0,
            )
        };
        // Shift を押していると、macOS が、縦の回転を横に変えて届ける
        let (right, up) = if fine && up == 0.0 { (0.0, right) } else { (right, up) };
        // なめらかに動くものは、1 刻みを 10 画素とみなす。指の向きのとおりに、値が動くようにする
        let by = if is_smooth { 0.1 } else { 1.0 } * if is_turned { -1.0 } else { 1.0 };
        inside.give(Event::Wheel { x, y, right: (-right * by) as f32, down: (-up * by) as f32, fine });
    });
}
unsafe extern "C" fn key(view: Id, _: Name, e: Id) {
    let used = with(view, |inside| {
        let mac = inside.mac;
        // SAFETY: 同じ。文字は、この関数が終わるまで生きている
        let (code, held, text) = unsafe {
            let text = send!(mac, e, c"characters"; Id);
            let text = if text.is_null() { null() } else { send!(mac, text, c"UTF8String"; *const c_char) };
            let text = if text.is_null() { "" } else { CStr::from_ptr(text).to_str().unwrap_or_default() };
            (send!(mac, e, c"keyCode"; u16), send!(mac, e, c"modifierFlags"; usize), text)
        };
        if held & (COMMAND | CONTROL) != 0 {
            return false;
        }
        let (fine, known) = (held & SHIFT != 0, key_of(code));
        if let Some(key) = known {
            inside.give(Event::Key { key, fine });
        }
        // 矢印などの「文字」は、Unicode の、使われていない所にある
        for c in text.chars().filter(|c| known.is_none() && !c.is_control() && !('\u{f700}'..='\u{f8ff}').contains(c)) {
            inside.give(Event::Key { key: Key::Char(c), fine });
        }
        true
    });
    if let (false, Ok(mac)) = (used, Cocoa::here()) {
        // SAFETY: 同じ。使わなかったキーは、次の人へ
        unsafe { send!(mac, send!(mac, view, c"nextResponder"; Id), c"keyDown:", e => Id; ()) };
    }
}
unsafe extern "C" fn keys_gone(view: Id, _: Name) -> i8 {
    with(view, |inside| inside.give(Event::KeysGone));
    1
}
/// ふだんは預からない。押されるたびに預かると、DAW の再生のキーなどが効かなくなる
unsafe extern "C" fn wants_keys(view: Id, _: Name) -> i8 {
    with(view, |inside| inside.keys.get()).into()
}
unsafe extern "C" fn nothing(_view: Id, _: Name, _: Id) {}
unsafe extern "C" fn yes(_view: Id, _: Name) -> i8 {
    1
}
unsafe extern "C" fn yes_to(_view: Id, _: Name, _: Id) -> i8 {
    1
}
unsafe extern "C" fn no(_view: Id, _: Name) -> i8 {
    0
}

/// 文字でないキー
fn key_of(code: u16) -> Option<Key> {
    Some(match code {
        51 => Key::Backspace,
        48 => Key::Tab,
        36 | 76 => Key::Enter,
        53 => Key::Escape,
        119 => Key::End,
        115 => Key::Home,
        123 => Key::Left,
        126 => Key::Up,
        124 => Key::Right,
        125 => Key::Down,
        117 => Key::Delete,
        _ => return None,
    })
}
