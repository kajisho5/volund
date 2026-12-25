//! AU の、窓の口。ホストは、組（クラス）の名前を聞いて、その組に NSView を作らせる。閉じる知らせはなく、ホストが NSView を放したら終わり

use super::mac::Mac;
use super::{Au, abi, lock};
use crate::formats::complain;
use crate::runtime::instance::shielded;
use crate::runtime::room::Room;
use crate::view::screen::Act;
use crate::window::cocoa::{Area, Cocoa, Id, Method, Spot, send, send_up, this_file};
use crate::window::{Beat, Window};
use std::ffi::{CString, c_char, c_void};
use std::path::Path;
use std::ptr::{null, null_mut};
use std::sync::{Arc, OnceLock, Weak};

/// 開いた窓 1 枚。ホストに渡した NSView と、AU の両方が持つ。どちらが先になくなってもよい
pub(super) struct Opened {
    au: Weak<Au>,
    window: Room<Option<Window>>,
}

impl Opened {
    /// 窓を 1 回分動かす
    fn beat(&self) {
        let Some(au) = self.au.upgrade() else { return };
        let acts = match self.window.try_enter() {
            Some(mut window) => window.as_mut().map_or(Vec::new(), |window| window.tick(au.it())),
            None => return, // 窓を動かしている途中で、ホストがまた呼んだ
        };
        au.act(&acts);
    }
    fn resize(&self, size: Spot) {
        if let Some(mut window) = self.window.try_enter()
            && let Some(window) = window.as_mut()
        {
            window.resize(size.x as u32, size.y as u32);
        }
    }
    fn close(&self) {
        let Some(mut room) = self.window.enter() else { return };
        let Some(mut window) = room.take() else { return };
        drop(room);
        let acts = window.lost();
        drop(window);
        if let Some(au) = self.au.upgrade() {
            au.act(&acts);
        }
    }
}

impl Au {
    /// 利用者がしたことを、音とホストに届ける
    fn act(&self, acts: &[Act]) {
        for act in acts {
            match *act {
                Act::Grab(i) => self.tell(i, abi::BEGIN_GESTURE),
                Act::Turn(i, x) => {
                    self.it().show(i, x);
                    self.turned.set(i, x);
                    self.tell(i, abi::VALUE_CHANGE);
                }
                Act::Free(i) => self.tell(i, abi::END_GESTURE),
                Act::Press(i) => self.it().press(i),
            }
        }
        if !acts.is_empty() {
            self.ring_if_asked();
        }
    }
    pub(super) fn close_windows(&self) {
        let windows = std::mem::take(&mut *lock(&self.windows));
        windows.iter().for_each(|opened| opened.close());
    }

    /// ホストに渡す NSView を作る
    fn open_window(&self) -> Result<Id, String> {
        let mac = Cocoa::here().map_err(|why| why.to_string())?;
        let class = holder_class(mac);
        if class.is_null() {
            return Err("窓の種類を登録できない".into());
        }
        let mut window = Window::new(self.it(), false);
        let size = window.size();
        let area = Area { at: Spot::default(), width: size.0.into(), height: size.1.into() };
        let opened = Arc::new(Opened { au: self.own.clone(), window: Room::new(None) });
        // SAFETY: 呼び名と形は、AppKit の決まりのとおり。holder が持つ数えは、gone() が返す
        unsafe {
            let holder = send!(mac, class, c"alloc"; Id);
            let holder = send!(mac, holder, c"initWithFrame:", area => Area; Id);
            if holder.is_null() {
                return Err("NSView を作れない".into());
            }
            mac.put_inside(holder, Arc::into_raw(opened.clone()).cast_mut().cast());
            let beat = Beat {
                // 窓は、opened が消える前に閉じる。動かしている途中で放されてもよいように、数えを 1 つ増やしておく
                call: |to| {
                    Arc::increment_strong_count(to.cast::<Opened>());
                    Arc::from_raw(to.cast::<Opened>()).beat();
                },
                to: Arc::as_ptr(&opened).cast(),
            };
            if let Err(why) = window.attach(holder.expose_provenance(), beat) {
                send!(mac, holder, c"release"; ());
                return Err(why);
            }
            window.show(true);
            if let Some(mut room) = opened.window.enter() {
                *room = Some(window);
            }
            lock(&self.windows).push(opened);
            Ok(send!(mac, holder, c"autorelease"; Id))
        }
    }
}

/// `COCOA_UI` の答え
pub(super) fn class(mac: &Mac) -> Option<abi::CocoaUi> {
    let cocoa = Cocoa::here().ok()?;
    let class = maker_class(cocoa);
    let path = this_file()?;
    // 「製品.component/Contents/MacOS/製品」の、いちばん上のフォルダ
    let folder = Path::new(path.to_str().ok()?).ancestors().nth(3)?.to_str()?;
    if class.is_null() {
        return None;
    }
    // SAFETY: 呼び名と形は、macOS の決まりのとおり。folder は、終わりに 0 のある文字にして渡す
    unsafe {
        let folder = CString::new(folder).ok()?;
        let folder = send!(cocoa, cocoa.class(c"NSString"), c"stringWithUTF8String:", folder.as_ptr() => *const c_char; Id);
        let bundle = send!(cocoa, cocoa.class(c"NSURL"), c"fileURLWithPath:isDirectory:", folder => Id, true => bool; Id);
        let bundle = send!(cocoa, bundle, c"retain"; Id);
        let name = std::ffi::CStr::from_ptr((cocoa.class_getName)(class)).to_str().ok()?;
        (!bundle.is_null()).then(|| abi::CocoaUi { bundle: bundle.cast_const(), class: mac.text(name) })
    }
}

fn once(place: &OnceLock<usize>, make: impl FnOnce() -> Id) -> Id {
    std::ptr::with_exposed_provenance_mut(*place.get_or_init(|| make().expose_provenance()))
}

/// NSView を作る組。ホストは、名前で見つけて、1 個作って使う
fn maker_class(mac: &'static Cocoa) -> Id {
    static MADE: OnceLock<usize> = OnceLock::new();
    once(&MADE, || {
        let methods: [Method; 2] = [
            (c"interfaceVersion", version as *const c_void, c"I@:"),
            (c"uiViewForAudioUnit:withSize:", open as *const c_void, c"@@:^{ComponentInstanceRecord=[1q]}{CGSize=dd}"),
        ];
        // SAFETY: 名前と形は、AUCocoaUIBase の決まりのとおり
        unsafe {
            let class = mac.make_class(c"NSObject", "VolundAu", open as *const c_void, &methods);
            if !class.is_null() {
                // この決まりを守る組かどうかを、先に確かめるホストがある。その名前を知っているのは、確かめるホストのほう
                let rules = (mac.objc_getProtocol)(c"AUCocoaUIBase".as_ptr());
                if !rules.is_null() {
                    (mac.class_addProtocol)(class, rules);
                }
                (mac.objc_registerClassPair)(class);
            }
            class
        }
    })
}
unsafe extern "C" fn version(_me: Id, _: *const c_void) -> u32 {
    0
}
unsafe extern "C" fn open(_me: Id, _: *const c_void, instance: *mut c_void, _size: Spot) -> Id {
    let made = shielded(|| {
        let mut au: *const Au = null();
        let mut size = size_of::<*const Au>() as u32;
        let mac = Mac::here()?;
        // SAFETY: instance は、ホストが作った、この製品の AU。答えは、この製品の AU だけが知っている番号なので、必ず自分の場所
        let au = unsafe {
            let done = (mac.AudioUnitGetProperty)(instance, abi::SELF, abi::GLOBAL, 0, (&raw mut au).cast(), &raw mut size);
            (done == abi::Answer::OK).then_some(au)?.as_ref()?
        };
        au.open_window().map_err(|why| complain(&format!("{}: 窓を開けなかった（{why}）", au.it().info().name.to_string_lossy()))).ok()
    });
    made.ok().flatten().unwrap_or(null_mut())
}

/// ホストに渡す、入れ物の NSView の組
fn holder_class(mac: &'static Cocoa) -> Id {
    static MADE: OnceLock<usize> = OnceLock::new();
    once(&MADE, || {
        let methods: [Method; 2] = [(c"dealloc", gone as *const c_void, c"v@:"), (c"setFrameSize:", resized as *const c_void, c"v@:{CGSize=dd}")];
        // SAFETY: 名前と形は、AppKit の決まりのとおり
        unsafe {
            let class = mac.make_class(c"NSView", "VolundHolder", gone as *const c_void, &methods);
            if !class.is_null() {
                (mac.objc_registerClassPair)(class);
            }
            class
        }
    })
}
/// ホストが放した。窓を閉じる
unsafe extern "C" fn gone(holder: Id, name: *const c_void) {
    let Ok(mac) = Cocoa::here() else { return };
    // SAFETY: holder は、holder_class() の組の物。中にあるのは、open_window() で増やした数えか、0
    unsafe {
        let opened = mac.inside(holder).cast::<Opened>().cast_const();
        if !opened.is_null() {
            mac.put_inside(holder, null_mut());
            let _ = shielded(|| {
                let opened = Arc::from_raw(opened);
                opened.close();
                if let Some(au) = opened.au.upgrade() {
                    lock(&au.windows).retain(|other| !Arc::ptr_eq(other, &opened));
                }
            });
        }
        send_up!(mac, holder, name);
    }
}
unsafe extern "C" fn resized(holder: Id, name: *const c_void, size: Spot) {
    let Ok(mac) = Cocoa::here() else { return };
    // SAFETY: 同じ
    unsafe {
        send_up!(mac, holder, name, size => Spot);
        if let Some(opened) = mac.inside(holder).cast::<Opened>().as_ref() {
            let _ = shielded(|| opened.resize(size));
        }
    }
}
