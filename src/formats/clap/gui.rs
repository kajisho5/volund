//! CLAP の、窓の口

use super::{Plugin, abi};
use crate::runtime::instance::shielded;
use crate::view::screen::Act;
use crate::window::{Beat, KIND, Window};
use std::ffi::{CStr, c_char, c_void};

/// 開いている窓と、それを動かす時計
pub(super) struct Opened {
    window: Window,
    #[cfg(target_os = "linux")]
    clock: clock::Clock,
}

#[cfg(target_os = "linux")]
mod clock {
    use super::{Plugin, abi};
    use crate::window::BEAT;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::thread::JoinHandle;
    use std::time::Duration;

    pub enum Clock {
        None,
        /// ホストの時計の番号
        Host(u32),
        /// 時計を持たないホストでは、自分のスレッドから、メインスレッドで呼んでもらう
        Own(Arc<AtomicBool>, Option<JoinHandle<()>>),
    }

    /// 別のスレッドへ渡す、ホストの場所
    struct Caller(*const abi::Host);
    // SAFETY: 呼ぶのは request_callback() だけで、CLAP の決まりで、どのスレッドから呼んでもよい。Clock::Own は、プラグインが消える前に終わる
    unsafe impl Send for Caller {}

    impl Plugin {
        pub(super) fn start_clock(&self) -> Clock {
            // SAFETY: init() でホストからもらったもの
            let timer = unsafe { self.known().timer.as_ref() };
            let mut id = abi::NOTHING;
            if let Some(register) = timer.and_then(|timer| timer.register)
                // SAFETY: 同じく。id には書ける
                && unsafe { register(self.host, BEAT, &raw mut id) }
            {
                return Clock::Host(id);
            }
            let (on, caller) = (Arc::new(AtomicBool::new(true)), Caller(self.host));
            let run = {
                let on = on.clone();
                move || {
                    let caller = caller;
                    // SAFETY: Caller に書いたとおり
                    let Some(call) = (unsafe { (*caller.0).request_callback }) else { return };
                    while on.load(Ordering::Relaxed) {
                        // SAFETY: 同じく
                        unsafe { call(caller.0) };
                        std::thread::sleep(Duration::from_millis(BEAT.into()));
                    }
                }
            };
            std::thread::Builder::new().name("volund window".into()).spawn(run).map_or(Clock::None, |thread| Clock::Own(on, Some(thread)))
        }

        pub(super) fn stop_clock(&self, clock: &mut Clock) {
            match std::mem::replace(clock, Clock::None) {
                Clock::None => {}
                Clock::Host(id) => {
                    // SAFETY: init() でホストからもらったもの
                    if let Some(unregister) = unsafe { self.known().timer.as_ref() }.and_then(|timer| timer.unregister) {
                        // SAFETY: 同じく
                        unsafe { unregister(self.host, id) };
                    }
                }
                Clock::Own(on, thread) => {
                    on.store(false, Ordering::Relaxed);
                    let _ = thread.map(JoinHandle::join);
                }
            }
        }
    }
}

impl Plugin {
    /// 窓を 1 回分動かす
    pub(super) fn beat(&self) {
        let acts = match self.window.try_enter() {
            Some(mut opened) => opened.as_mut().map_or(Vec::new(), |opened| opened.window.tick(&self.unit.it)),
            None => return, // 窓を動かしている途中で、ホストがまた呼んだ
        };
        self.act(&acts);
    }

    /// 利用者がしたことを、音とホストに届ける
    fn act(&self, acts: &[Act]) {
        if acts.is_empty() {
            return;
        }
        let it = &self.unit.it;
        for act in acts {
            match *act {
                Act::Grab(i) => it.hold(i, true),
                Act::Turn(i, x) => it.turn(i, x),
                Act::Free(i) => it.hold(i, false),
                Act::Press(i) => it.press(i),
            }
        }
        self.serve();
        // SAFETY: init() でホストからもらったもの
        if let Some(flush) = unsafe { self.known().params.as_ref() }.and_then(|x| x.request_flush) {
            // SAFETY: 同じく
            unsafe { flush(self.host) };
        }
    }

    fn close(&self) {
        let Some(mut room) = self.window.enter() else { return };
        let Some(mut opened) = room.take() else { return };
        drop(room);
        #[cfg(target_os = "linux")]
        self.stop_clock(&mut opened.clock);
        self.act(&opened.window.lost());
    }

    /// 開いている窓に、何かをする
    fn with<R>(&self, f: impl FnOnce(&mut Opened) -> R) -> Option<R> {
        self.window.enter()?.as_mut().map(f)
    }
}

impl Drop for Plugin {
    /// 窓を閉じずに捨てるホストでも、時計を残さない
    fn drop(&mut self) {
        let _ = shielded(|| self.close());
    }
}

/// 使える種類の窓か。浮かぶ窓は作らない
///
/// # Safety
/// `kind` は、null か、終わりに 0 のある文字
unsafe fn suits(kind: *const c_char, floating: bool) -> bool {
    // SAFETY: 呼ぶ側の約束どおり
    !floating && !kind.is_null() && unsafe { CStr::from_ptr(kind) } == KIND.0
}

// SAFETY（ここから下の answer! の中）：渡されるポインターは、CLAP の決まりのとおり、ホストが用意した正しいもの

static GUI: abi::Gui = abi::Gui {
    is_supported: answer!(|_me, kind: *const c_char, floating: bool| -> bool {
        // SAFETY: 上に書いたとおり
        unsafe { suits(kind, floating) }
    }),
    preferred: answer!(|_me, kind: *mut *const c_char, floating: *mut bool| -> bool {
        // SAFETY: 上に書いたとおり
        unsafe {
            kind.write(KIND.0.as_ptr());
            floating.write(false);
        }
        true
    }),
    create: answer!(|me, kind: *const c_char, floating: bool| -> bool {
        // SAFETY: 上に書いたとおり
        if !unsafe { suits(kind, floating) } {
            return false;
        }
        let Some(mut room) = me.window.enter() else { return false };
        if room.is_none() {
            *room = Some(Opened {
                window: Window::new(&me.unit.it, false),
                #[cfg(target_os = "linux")]
                clock: clock::Clock::None,
            });
        }
        true
    }),
    destroy: answer!(|me| -> () { me.close() }),
    set_scale: answer!(|me, scale: f64| -> bool { me.with(|opened| opened.window.scale(scale as f32)).unwrap_or(false) }),
    size: answer!(|me, width: *mut u32, height: *mut u32| -> bool {
        let Some(size) = me.with(|opened| opened.window.size()) else { return false };
        // SAFETY: 上に書いたとおり
        unsafe {
            width.write(size.0);
            height.write(size.1);
        }
        true
    }),
    can_resize: answer!(|_me| -> bool { true }),
    resize_hints: answer!(|me, to: *mut abi::ResizeHints| -> bool {
        let hints = me.with(|opened| opened.window.shape()).map(|(width, height)| abi::ResizeHints { across: true, down: true, keep_shape: true, width, height });
        // SAFETY: 上に書いたとおり
        unsafe { super::give(to, hints) }
    }),
    adjust_size: answer!(|me, width: *mut u32, height: *mut u32| -> bool {
        // SAFETY: 上に書いたとおり。width と height は、読み書きできる
        unsafe {
            let Some(size) = me.with(|opened| opened.window.fit(width.read(), height.read())) else { return false };
            width.write(size.0);
            height.write(size.1);
        }
        true
    }),
    set_size: answer!(|me, width: u32, height: u32| -> bool { me.with(|opened| opened.window.resize(width, height)).is_some() }),
    set_parent: answer!(|me, parent: *const abi::Window| -> bool {
        // SAFETY: 上に書いたとおり
        let parent = unsafe { parent.read() };
        // SAFETY: 同じく
        if !unsafe { suits(parent.kind, false) } {
            return false;
        }
        // 前の親の中で、つかんでいたつまみを離す
        let Some(acts) = me.with(|opened| opened.window.lost()) else { return false };
        me.act(&acts);
        let Some(mut room) = me.window.enter() else { return false };
        let Some(opened) = room.as_mut() else { return false };
        // SAFETY: 窓は、プラグインが消える前に閉じる
        let beat = Beat { call: |to| unsafe { &*to.cast::<Plugin>() }.beat(), to: std::ptr::from_ref(me).cast() };
        if let Err(why) = opened.window.attach(parent.handle.addr(), beat) {
            super::complain(&format!("{}: 窓を開けなかった（{why}）", me.unit.it.info().name.to_string_lossy()));
            return false;
        }
        #[cfg(target_os = "linux")]
        if matches!(opened.clock, clock::Clock::None) {
            opened.clock = me.start_clock();
        }
        true
    }),
    set_transient: answer!(|_me, _window: *const abi::Window| -> bool { false }),
    suggest_title: answer!(|_me, _title: *const c_char| -> () {}),
    show: answer!(|me| -> bool { me.with(|opened| opened.window.show()).is_some() }),
    hide: answer!(|me| -> bool {
        let Some(acts) = me.with(|opened| opened.window.hide()) else { return false };
        me.act(&acts);
        true
    }),
};

static TIMER: abi::Timer = abi::Timer { on_timer: answer!(|me, _id: u32| -> () { me.beat() }) };

pub(super) fn tables() -> [(&'static CStr, *const c_void); 2] {
    [(abi::GUI, (&raw const GUI).cast()), (abi::TIMER, (&raw const TIMER).cast())]
}
