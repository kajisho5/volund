//! Files on macOS: dropped on the window (NSDraggingDestination), and chosen in the window of the OS (NSOpenPanel)

use super::{Cocoa, Id, Method, Name, Spot, send, with};
use crate::runtime::instance::shielded;
use crate::window::brought::{Basket, Brought};
use std::ffi::{CStr, CString, OsStr, c_char, c_void};
use std::os::unix::ffi::OsStrExt;
use std::path::PathBuf;
use std::ptr::{null, null_mut};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

const COPY: usize = 1; // NSDragOperationCopy
const FILE: &CStr = c"public.file-url"; // NSPasteboardTypeFileURL

/// What the class of the window needs for it
pub(super) const OF_WINDOW: [Method; 3] = [
    (c"draggingEntered:", over as *const c_void, c"Q@:@"),
    (c"draggingUpdated:", over as *const c_void, c"Q@:@"),
    (c"performDragOperation:", dropped as *const c_void, c"c@:@"),
];

unsafe fn text(mac: &Cocoa, text: &CStr) -> Id {
    // SAFETY: the same as in the rest of this file
    unsafe { send!(mac, mac.class(c"NSString"), c"stringWithUTF8String:", text.as_ptr() => *const c_char; Id) }
}
unsafe fn list_of(mac: &Cocoa, one: Id) -> Id {
    // SAFETY: the same
    unsafe { send!(mac, mac.class(c"NSArray"), c"arrayWithObject:", one => Id; Id) }
}
/// The path of an NSURL. None if it is not a file
unsafe fn path_of(mac: &Cocoa, url: Id) -> Option<PathBuf> {
    // SAFETY: the same. Asked of null, the answer is null. The text lives until the end of this turn of the main thread
    unsafe {
        if url.is_null() || send!(mac, url, c"isFileURL"; i8) == 0 {
            return None;
        }
        let path = send!(mac, url, c"fileSystemRepresentation"; *const c_char);
        (!path.is_null()).then(|| OsStr::from_bytes(CStr::from_ptr(path).to_bytes()).into())
    }
}

pub(super) fn welcome(mac: &Cocoa, view: Id) {
    // SAFETY: the same. The view is alive
    unsafe { send!(mac, view, c"registerForDraggedTypes:", list_of(mac, text(mac, FILE)) => Id; ()) };
}

// SAFETY (of both): AppKit calls them on the main thread, with an object that follows NSDraggingInfo

unsafe extern "C" fn over(_view: Id, _: Name, _info: Id) -> usize {
    COPY // only files come here, because nothing else was registered
}
unsafe extern "C" fn dropped(view: Id, _: Name, info: Id) -> i8 {
    with(view, |inside| {
        let mac = inside.mac;
        // SAFETY: as written above
        let (path, at) = unsafe {
            let board = send!(mac, info, c"draggingPasteboard"; Id);
            let url = send!(mac, mac.class(c"NSURL"), c"URLFromPasteboard:", board => Id; Id);
            let at = send!(mac, info, c"draggingLocation"; Spot);
            (path_of(mac, url), send!(mac, view, c"convertPoint:fromView:", at => Spot, null_mut() => Id; Spot))
        };
        let dots = f64::from(inside.dots.get());
        let (x, y) = ((at.x * dots) as f32, ((f64::from(inside.height.get()) - at.y) * dots) as f32);
        let taken = path.is_some();
        path.into_iter().for_each(|path| inside.basket.put(Brought::Dropped { x, y, path }));
        taken
    })
    .into()
}

// ---- The window for choosing --------------------------------------------------

/// A function with values of its own, in the form of Apple's blocks (Block_private.h). AppKit copies it, and frees the copy
#[repr(C)]
struct Block {
    class: *const c_void,
    flags: i32,
    spare: i32,
    call: unsafe extern "C" fn(*const Block, isize),
    about: *const About,
    answer: *const c_void, // one count of an Arc<Answer>
}
#[repr(C)]
struct About {
    spare: usize,
    size: usize,
    copy: unsafe extern "C" fn(*mut Block, *const Block),
    free: unsafe extern "C" fn(*const Block),
}
static ABOUT: About = About { spare: 0, size: size_of::<Block>(), copy, free };

/// Where the answer goes
struct Answer {
    panel: Id,
    who: usize,
    basket: Basket,
    over: AtomicBool,
}
// SAFETY: messages to the panel are only sent on the main thread. Elsewhere, at most the last count is given back
unsafe impl Send for Answer {}
// SAFETY: the same
unsafe impl Sync for Answer {}

unsafe extern "C" fn copy(_to: *mut Block, from: *const Block) {
    // SAFETY: the original holds one count, and the values were already copied as they are
    unsafe { Arc::increment_strong_count((*from).answer.cast::<Answer>()) };
}
unsafe extern "C" fn free(block: *const Block) {
    // SAFETY: the count that copy() added
    unsafe { Arc::decrement_strong_count((*block).answer.cast::<Answer>()) };
}
/// The user has chosen, or closed it
unsafe extern "C" fn answered(block: *const Block, how: isize) {
    const CHOSEN: isize = 1; // NSModalResponseOK
    // SAFETY: the block is alive while it is called
    let answer = unsafe { &*(*block).answer.cast::<Answer>() };
    let _ = shielded(|| {
        answer.over.store(true, Ordering::Release);
        let Some(mac) = Cocoa::here().ok().filter(|_| how == CHOSEN) else { return };
        // SAFETY: the panel is retained until Asking goes away, and calls this while it is there
        let path = unsafe { path_of(mac, send!(mac, answer.panel, c"URL"; Id)) };
        answer.basket.put(path.map_or(Brought::Failed, |path| Brought::Chosen(answer.who, path)));
    });
}

/// The window for choosing is open. Going away closes it
pub(super) struct Asking {
    mac: &'static Cocoa,
    answer: Arc<Answer>,
}

impl Asking {
    pub(super) fn new(mac: &'static Cocoa, who: usize, title: &str, basket: Basket) -> Option<Self> {
        const COPIES_AND_FREES: i32 = 1 << 25;
        let title = CString::new(title).ok()?;
        let asking = Asking { mac, answer: Arc::new(Answer { panel: Self::panel(mac, &title)?, who, basket, over: AtomicBool::new(false) }) };
        let block = Block { class: mac._NSConcreteStackBlock, flags: COPIES_AND_FREES, spare: 0, call: answered, about: &raw const ABOUT, answer: Arc::as_ptr(&asking.answer).cast() };
        // SAFETY: AppKit copies the block before this call is over. Until then, asking holds the count
        unsafe { send!(mac, asking.answer.panel, c"beginWithCompletionHandler:", &raw const block => *const Block; ()) };
        Some(asking)
    }
    /// Ready to be shown, and retained
    fn panel(mac: &Cocoa, title: &CStr) -> Option<Id> {
        // SAFETY: the same as in the rest of this file
        unsafe {
            let panel = send!(mac, mac.class(c"NSOpenPanel"), c"openPanel"; Id);
            if panel.is_null() {
                return None;
            }
            send!(mac, panel, c"retain"; Id);
            send!(mac, panel, c"setMessage:", text(mac, title) => Id; ());
            // Newer systems want another function for this, and still have this one
            if send!(mac, panel, c"respondsToSelector:", mac.name(c"setAllowedFileTypes:") => Name; i8) != 0 {
                send!(mac, panel, c"setAllowedFileTypes:", list_of(mac, text(mac, c"wav")) => Id; ());
            }
            Some(panel)
        }
    }
    pub(super) fn is_over(&self) -> bool {
        self.answer.over.load(Ordering::Acquire)
    }
}
impl Drop for Asking {
    fn drop(&mut self) {
        // SAFETY: the same. cancel: calls answered() before it comes back. The panel is given back last
        unsafe {
            if !self.is_over() {
                send!(self.mac, self.answer.panel, c"cancel:", null::<c_void>().cast_mut() => Id; ());
            }
            send!(self.mac, self.answer.panel, c"release"; ());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The block is in the form the system copies and frees, and hands the answer over once. Nothing is shown
    #[test]
    fn window_for_choosing_gets_its_answer() {
        unsafe extern "C" {
            fn _Block_copy(block: *const Block) -> *const Block;
            fn _Block_release(block: *const Block);
        }
        let mac = Cocoa::here().unwrap();
        let answer = Arc::new(Answer { panel: null_mut(), who: 3, basket: Basket::default(), over: AtomicBool::new(false) });
        let block = Block { class: mac._NSConcreteStackBlock, flags: 1 << 25, spare: 0, call: answered, about: &raw const ABOUT, answer: Arc::as_ptr(&answer).cast() };
        // SAFETY: the form is the one the system knows
        unsafe {
            let copied = _Block_copy(&raw const block);
            assert_eq!(Arc::strong_count(&answer), 2);
            ((*copied).call)(copied, 0);
            _Block_release(copied);
        }
        assert_eq!((Arc::strong_count(&answer), answer.over.load(Ordering::Acquire), answer.basket.empty()), (1, true, vec![]));
    }
}
