//! VST3 の、窓の口

use super::{Component, Handler, abi, complain, lock, release, to_normal};
use crate::runtime::instance::shielded;
use crate::runtime::room::Room;
use crate::view::screen::Act;
#[cfg(target_os = "linux")]
use crate::window::BEAT;
use crate::window::{Beat, KIND, Window};
use abi::{Answer, Object, Rect};
use std::ffi::{CStr, c_char, c_void};
use std::mem::offset_of;
use std::ptr::{NonNull, null_mut};
use std::sync::atomic::{AtomicU32, Ordering};

/// 頭に、部品ごとの関数の表が並ぶ
#[repr(C)]
pub(super) struct View {
    view: *const abi::View,
    scaling: *const abi::Scaling,
    #[cfg(target_os = "linux")]
    timer: *const abi::Timer,
    references: AtomicU32,
    owner: *const Component, // 参照の数を 1 つ増やしてある
    inside: Room<Inside>,    // メインスレッドだけが使う
}

struct Inside {
    window: Window,
    frame: Option<Held<abi::Frame>>,
    #[cfg(target_os = "linux")]
    clock: Option<Held<abi::RunLoop>>, // Linux では、時計はホストから借りる
}

const VIEW: usize = offset_of!(View, view);
const SCALING: usize = offset_of!(View, scaling);
#[cfg(target_os = "linux")]
const TIMER: usize = offset_of!(View, timer);

/// ホストの部品。参照の数は、作るときに増やし、消えるときに減らす
struct Held<T>(NonNull<Object<T>>);

impl<T> Held<T> {
    /// # Safety
    /// `raw` は、null か、ホストが用意した正しいもの
    unsafe fn new(raw: *mut Object<T>) -> Option<Self> {
        let raw = NonNull::new(raw)?;
        // SAFETY: どの表も、頭は Unknown
        unsafe { ((*raw.cast::<Object<abi::Unknown>>().as_ref().table).add_ref)(raw.as_ptr().cast()) };
        Some(Held(raw))
    }
    fn table(&self) -> &T {
        // SAFETY: 参照の数を増やしてあるので、生きている
        unsafe { &*self.0.as_ref().table }
    }
    fn this(&self) -> *mut c_void {
        self.0.as_ptr().cast()
    }
    /// 同じものの、別の口
    fn query<U>(&self, id: &abi::Id) -> Option<Held<U>> {
        let mut to = null_mut();
        // SAFETY: table() と同じ。もらった口は、もう参照の数が増えている
        let answer = unsafe { ((*self.0.cast::<Object<abi::Unknown>>().as_ref().table).query)(self.this(), id, &raw mut to) };
        NonNull::new(to.cast()).filter(|_| answer == Answer::OK).map(Held)
    }
}
impl<T> Drop for Held<T> {
    fn drop(&mut self) {
        // SAFETY: 作ったときに増やした分を返す
        unsafe { ((*self.0.cast::<Object<abi::Unknown>>().as_ref().table).release)(self.this()) };
    }
}

impl View {
    /// 参照の数は 1
    pub(super) fn make(owner: &Component) -> *mut View {
        owner.references.fetch_add(1, Ordering::Relaxed);
        let inside = Inside {
            window: Window::new(&owner.unit.it, false),
            frame: None,
            #[cfg(target_os = "linux")]
            clock: None,
        };
        Box::into_raw(Box::new(View {
            view: &raw const VIEW_TABLE,
            scaling: &raw const SCALING_TABLE,
            #[cfg(target_os = "linux")]
            timer: &raw const TIMER_TABLE,
            references: AtomicU32::new(1),
            owner,
            inside: Room::new(inside),
        }))
    }

    fn owner(&self) -> &Component {
        // SAFETY: make() で参照の数を増やしてあるので、生きている
        unsafe { &*self.owner }
    }
    fn with<R>(&self, f: impl FnOnce(&mut Inside) -> R) -> Option<R> {
        self.inside.try_enter().map(|mut inside| f(&mut inside))
    }

    fn attach(&self, parent: *mut c_void) -> Answer {
        let owner = self.owner();
        let Some(mut inside) = self.inside.try_enter() else { return Answer::NO };
        #[cfg(target_os = "linux")]
        let Some(clock) = inside.frame.as_ref().and_then(|frame| frame.query::<abi::RunLoop>(&abi::RUN_LOOP)) else {
            complain(&format!("{}: 窓を開けなかった（ホストが IRunLoop を持っていない）", owner.unit.it.info().name.to_string_lossy()));
            return Answer::NO;
        };
        // SAFETY: 窓は、View が消える前に閉じる
        let beat = Beat { call: |to| unsafe { &*to.cast::<View>() }.beat(), to: std::ptr::from_ref(self).cast() };
        if let Err(why) = inside.window.attach(parent.addr(), beat) {
            complain(&format!("{}: 窓を開けなかった（{why}）", owner.unit.it.info().name.to_string_lossy()));
            return Answer::NO;
        }
        inside.window.show(true);
        #[cfg(target_os = "linux")]
        {
            // SAFETY: 時計は生きている。自分は、removed() で外すまで生きている
            let answer = unsafe { (clock.table().register_timer)(clock.this(), self.as_timer(), BEAT.into()) };
            inside.clock = Some(clock);
            if answer != Answer::OK {
                return answer;
            }
        }
        Answer::OK
    }
    #[cfg(target_os = "linux")]
    fn as_timer(&self) -> *mut Object<abi::Timer> {
        (&raw const self.timer).cast_mut().cast()
    }

    fn detach(&self) {
        #[cfg(target_os = "linux")]
        if let Some(clock) = self.with(|inside| inside.clock.take()).flatten() {
            // SAFETY: attach() と同じ
            unsafe { (clock.table().unregister_timer)(clock.this(), self.as_timer()) };
        }
        let acts = self.with(|inside| {
            let acts = inside.window.lost();
            inside.window.detach();
            acts
        });
        self.act(&acts.unwrap_or_default());
    }

    /// 窓を 1 回分動かす
    fn beat(&self) {
        let owner = self.owner();
        let acts = self.with(|inside| inside.window.tick(&owner.unit.it)).unwrap_or_default();
        self.act(&acts);
        owner.serve();
    }

    /// 利用者がしたことを、ホストに伝える。音には、ホストから process() で届く
    fn act(&self, acts: &[Act]) {
        if acts.is_empty() {
            return;
        }
        let owner = self.owner();
        let it = &owner.unit.it;
        let handler: Option<Handler> = lock(&owner.handler).clone();
        for act in acts {
            match *act {
                Act::Turn(i, x) => it.show(i, x),
                Act::Press(i) => it.press(i),
                Act::Grab(_) | Act::Free(_) => {}
            }
            let Some(handler) = &handler else { continue };
            // SAFETY: 参照の数を増やしてあるので、生きている
            unsafe {
                match *act {
                    Act::Grab(i) => (handler.table().begin_edit)(handler.this(), it.param(i).n),
                    Act::Turn(i, x) => (handler.table().perform_edit)(handler.this(), it.param(i).n, to_normal(it.param(i), x)),
                    Act::Free(i) => (handler.table().end_edit)(handler.this(), it.param(i).n),
                    Act::Press(_) => continue, // つまみではないので、ホストには知らせない
                }
            };
        }
    }
}

impl Drop for View {
    fn drop(&mut self) {
        self.detach();
        // SAFETY: make() で増やした分を返す
        unsafe { release::<{ super::COMPONENT }>(self.owner.cast_mut().cast()) };
    }
}

fn rect((width, height): (u32, u32)) -> Rect {
    Rect { left: 0, top: 0, right: width as i32, bottom: height as i32 }
}
fn size_of(rect: &Rect) -> (u32, u32) {
    let long = |from: i32, to: i32| to.saturating_sub(from).max(1) as u32;
    (long(rect.left, rect.right), long(rect.top, rect.bottom))
}

/// `this` は、View の頭から FACE バイトの所を指している。途中で panic しても、ホストへ漏らさない
macro_rules! methods {
    ($(fn $name:ident($me:ident $(, $arg:ident: $t:ty)*) -> $r:ty $body:block)*) => { $(
        unsafe extern "system" fn $name<const FACE: usize>(this: *mut c_void $(, $arg: $t)*) -> $r {
            // SAFETY: ホストは、create_view() か query() が返したものを、最後の release() までの間だけ渡す
            let $me = unsafe { &*this.byte_sub(FACE).cast::<View>() };
            shielded(|| $body).unwrap_or_default()
        }
    )* };
}

unsafe extern "system" fn query<const FACE: usize>(this: *mut c_void, id: *const abi::Id, to: *mut *mut c_void) -> Answer {
    // SAFETY: methods! と同じ。id と to は、ホストが用意した正しいもの
    unsafe {
        let face = match id.read_unaligned() {
            abi::UNKNOWN | abi::VIEW => VIEW,
            abi::SCALING => SCALING,
            #[cfg(target_os = "linux")]
            abi::TIMER => TIMER,
            _ => {
                to.write(null_mut());
                return Answer::NO_INTERFACE;
            }
        };
        let me = this.byte_sub(FACE).cast::<View>();
        (*me).references.fetch_add(1, Ordering::Relaxed);
        to.write(me.byte_add(face).cast());
    }
    Answer::OK
}
unsafe extern "system" fn let_go<const FACE: usize>(this: *mut c_void) -> u32 {
    // SAFETY: methods! と同じ
    unsafe {
        let me = this.byte_sub(FACE).cast::<View>();
        let left = (*me).references.fetch_sub(1, Ordering::AcqRel) - 1;
        if left == 0 {
            // make() の Box を元に戻す。もう、だれも使っていない
            let _ = shielded(|| drop(Box::from_raw(me)));
        }
        left
    }
}

/// # Safety
/// `kind` は、null か、終わりに 0 のある文字
unsafe fn suits(kind: *const c_char) -> bool {
    // SAFETY: 呼ぶ側の約束どおり
    !kind.is_null() && unsafe { CStr::from_ptr(kind) } == KIND.1
}

// SAFETY（ここから下の methods! の中）：渡されるポインターは、VST3 の決まりのとおり、ホストが用意した正しいもの
methods! {
    fn add_ref(me) -> u32 { me.references.fetch_add(1, Ordering::Relaxed) + 1 }

    // SAFETY: 上に書いたとおり
    fn is_supported(_me, kind: *const c_char) -> Answer { unsafe { suits(kind) }.into() }
    fn attached(me, parent: *mut c_void, kind: *const c_char) -> Answer {
        // SAFETY: 上に書いたとおり
        if unsafe { suits(kind) } { me.attach(parent) } else { Answer::INVALID }
    }
    fn removed(me) -> Answer {
        me.detach();
        Answer::OK
    }
    // 窓は、マウスもキーも OS から直接受け取る
    fn on_wheel(_me, _distance: f32) -> Answer { Answer::NO }
    fn on_key(_me, _key: u16, _code: i16, _modifiers: i16) -> Answer { Answer::NO }
    fn on_focus(_me, _on: u8) -> Answer { Answer::NO }
    fn size(me, to: *mut Rect) -> Answer {
        let size = me.with(|inside| rect(inside.window.size()));
        // SAFETY: 上に書いたとおり
        unsafe { super::give(to, size) }
    }
    fn on_size(me, new: *mut Rect) -> Answer {
        // SAFETY: 上に書いたとおり
        let Some(new) = (unsafe { new.as_ref() }) else { return Answer::INVALID };
        let (width, height) = size_of(new);
        me.with(|inside| inside.window.resize(width, height)).is_some().into()
    }
    fn set_frame(me, frame: *mut Object<abi::Frame>) -> Answer {
        // SAFETY: 上に書いたとおり
        let frame = unsafe { Held::new(frame) };
        // 前のものは、部屋を出てから放す。ホストが、この中でまた呼ぶことがある
        let before = me.with(|inside| std::mem::replace(&mut inside.frame, frame));
        before.is_some().into()
    }
    fn can_resize(_me) -> Answer { Answer::OK }
    fn check_size(me, wanted: *mut Rect) -> Answer {
        // SAFETY: 上に書いたとおり
        let Some(wanted) = (unsafe { wanted.as_mut() }) else { return Answer::INVALID };
        let (width, height) = size_of(wanted);
        let Some((width, height)) = me.with(|inside| inside.window.fit(width, height)) else { return Answer::NO };
        (wanted.right, wanted.bottom) = (wanted.left + width as i32, wanted.top + height as i32);
        Answer::OK
    }

    fn set_scale(me, factor: f32) -> Answer {
        let Some((true, open, frame)) = me.with(|inside| {
            // 開いたあとの大きさは、ホストの枠が決める
            let frame = inside.frame.as_ref().and_then(|frame| frame.query::<abi::Frame>(&abi::FRAME));
            (inside.window.scale(factor), inside.window.is_open(), frame)
        }) else {
            return Answer::NO;
        };
        if let Some(frame) = frame.filter(|_| open) {
            let mut wanted = me.with(|inside| rect(inside.window.size())).unwrap_or_default();
            // SAFETY: 枠は生きている。自分の頭は、窓の表
            unsafe { (frame.table().resize)(frame.this(), std::ptr::from_ref(me).cast_mut().cast(), &raw mut wanted) };
        }
        Answer::OK
    }
}
#[cfg(target_os = "linux")]
methods! {
    fn on_timer(me) -> () { me.beat() }
}

const fn unknown<const FACE: usize>() -> abi::Unknown {
    abi::Unknown { query: query::<FACE>, add_ref: add_ref::<FACE>, release: let_go::<FACE> }
}
static VIEW_TABLE: abi::View = abi::View {
    unknown: unknown::<VIEW>(),
    is_supported: is_supported::<VIEW>,
    attached: attached::<VIEW>,
    removed: removed::<VIEW>,
    on_wheel: on_wheel::<VIEW>,
    on_key_down: on_key::<VIEW>,
    on_key_up: on_key::<VIEW>,
    size: size::<VIEW>,
    on_size: on_size::<VIEW>,
    on_focus: on_focus::<VIEW>,
    set_frame: set_frame::<VIEW>,
    can_resize: can_resize::<VIEW>,
    check_size: check_size::<VIEW>,
};
static SCALING_TABLE: abi::Scaling = abi::Scaling { unknown: unknown::<SCALING>(), set: set_scale::<SCALING> };
#[cfg(target_os = "linux")]
static TIMER_TABLE: abi::Timer = abi::Timer { unknown: unknown::<TIMER>(), on_timer: on_timer::<TIMER> };
