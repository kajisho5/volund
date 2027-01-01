//! Files on Windows: dropped on the window (WM_DROPFILES), and chosen in the window of the OS (IFileOpenDialog)

use super::{GetModuleHandleExW, Handle};
use crate::runtime::instance::shielded;
use crate::window::brought::{Basket, Brought};
use std::ffi::{OsString, c_void};
use std::os::windows::ffi::OsStringExt;
use std::path::PathBuf;
use std::ptr::null_mut;
use std::thread::JoinHandle;

#[link(name = "shell32")]
unsafe extern "system" {
    fn DragAcceptFiles(window: Handle, on: i32);
    fn DragQueryFileW(drop: Handle, which: u32, to: *mut u16, size: u32) -> u32;
    fn DragQueryPoint(drop: Handle, to: *mut [i32; 2]) -> i32;
    fn DragFinish(drop: Handle);
}
#[link(name = "user32")]
unsafe extern "system" {
    fn GetAncestor(window: Handle, which: u32) -> Handle;
}
#[link(name = "ole32")]
unsafe extern "system" {
    fn CoInitializeEx(nothing: *const c_void, way: u32) -> i32;
    fn CoUninitialize();
    fn CoCreateInstance(class: *const Guid, outer: Handle, place: u32, kind: *const Guid, made: *mut Handle) -> i32;
    fn CoTaskMemFree(at: *const c_void);
}

#[repr(C)]
struct Guid(u32, u16, u16, [u8; 8]);
/// CLSID_FileOpenDialog
const DIALOG: Guid = Guid(0xDC1C_5A9C, 0xE88A, 0x4DDE, [0xA5, 0xA1, 0x60, 0xF8, 0x2A, 0x20, 0xAE, 0xF7]);
/// IID_IFileOpenDialog
const DIALOG_KIND: Guid = Guid(0xD57C_7288, 0xD4AD, 0x4768, [0xBE, 0x02, 0x9D, 0x96, 0x95, 0x32, 0xD9, 0x60]);

pub(super) fn welcome(window: Handle) {
    // SAFETY: the window is alive
    unsafe { DragAcceptFiles(window, 1) };
}

/// The first of the files that were dropped. `drop` came with the message and is given back here
pub(super) fn dropped(drop: Handle) -> Option<Brought> {
    let mut at = [0; 2];
    // SAFETY: the OS handed drop over, and it is valid until DragFinish(). text has one more place than the length it was told
    let path = unsafe {
        DragQueryPoint(drop, &raw mut at);
        let size = DragQueryFileW(drop, 0, null_mut(), 0);
        let mut text = vec![0; size as usize + 1];
        let size = DragQueryFileW(drop, 0, text.as_mut_ptr(), size + 1);
        DragFinish(drop);
        text.truncate(size as usize);
        text
    };
    (!path.is_empty()).then(|| Brought::Dropped { x: at[0] as f32, y: at[1] as f32, path: PathBuf::from(OsString::from_wide(&path)) })
}

/// An object of COM. Given back when it goes away
struct Object(Handle);
impl Object {
    /// The function with this number in its table
    ///
    /// # Safety
    /// `F` is the form of that function
    unsafe fn call<F: Copy>(&self, number: usize) -> F {
        const { assert!(size_of::<F>() == size_of::<Handle>()) };
        // SAFETY: an object begins with the address of its table. The caller promised the form
        unsafe { self.0.cast::<*const F>().read().add(number).read() }
    }
}
impl Drop for Object {
    fn drop(&mut self) {
        // SAFETY: IUnknown::Release
        unsafe { self.call::<unsafe extern "system" fn(Handle) -> u32>(2)(self.0) };
    }
}

/// Opens the window for choosing on a thread of its own. The host's thread does not stop, and nobody waits for the thread:
/// if our window goes away first, Windows closes the other one with it
pub(super) fn choose(window: Handle, who: usize, title: &str, basket: Basket) -> Option<JoinHandle<()>> {
    const ROOT: u32 = 2;
    const FOREVER: u32 = 4 | 1; // by address, and never out of memory again. The thread may be the last one that uses this file
    let mut module = null_mut();
    // SAFETY: the window is alive, and the address is in this file
    let (owner, kept) = unsafe { (GetAncestor(window, ROOT).expose_provenance(), GetModuleHandleExW(FOREVER, dropped as *const c_void, &raw mut module) != 0) };
    let title: Vec<u16> = title.encode_utf16().chain([0]).collect();
    let work = move || match shielded(|| ask(owner, &title)) {
        Ok(Some(path)) => path.into_iter().for_each(|path| basket.put(Brought::Chosen(who, path))),
        _ => basket.put(Brought::Failed),
    };
    if kept { std::thread::Builder::new().name("volund choose".into()).spawn(work).ok() } else { None }
}

/// `Some(None)` if the user closed it without choosing
fn ask(owner: usize, title: &[u16]) -> Option<Option<PathBuf>> {
    struct Here;
    impl Drop for Here {
        fn drop(&mut self) {
            // SAFETY: CoInitializeEx() succeeded on this thread
            unsafe { CoUninitialize() };
        }
    }
    const APARTMENT: u32 = 2 | 4; // as windows need it, and without the old DDE
    // SAFETY: once per thread, given back by Here
    let _here = (unsafe { CoInitializeEx(null_mut(), APARTMENT) } >= 0).then_some(Here)?;
    let dialog = dialog(title)?;
    const CANCELLED: i32 = 0x8007_04C7_u32 as i32;
    const AS_PATH: u32 = 0x8005_8000;
    type Get = unsafe extern "system" fn(Handle, *mut Handle) -> i32;
    type Show = unsafe extern "system" fn(Handle, Handle) -> i32;
    type Name = unsafe extern "system" fn(Handle, u32, *mut *mut u16) -> i32;
    // SAFETY: the numbers and forms follow IFileDialog and IShellItem in shobjidl_core.h. What is handed out is given back
    unsafe {
        match dialog.call::<Show>(3)(dialog.0, std::ptr::with_exposed_provenance_mut(owner)) {
            CANCELLED => return Some(None),
            failed if failed < 0 => return None,
            _ => {}
        }
        let mut item = null_mut();
        let failed = dialog.call::<Get>(20)(dialog.0, &raw mut item) < 0 || item.is_null();
        let item = (!failed).then(|| Object(item))?;
        let mut text = null_mut();
        if item.call::<Name>(5)(item.0, AS_PATH, &raw mut text) < 0 || text.is_null() {
            return None; // it is not a file on a disk
        }
        let path = std::slice::from_raw_parts(text, (0..).take_while(|&i| *text.add(i) != 0).count());
        let path = PathBuf::from(OsString::from_wide(path));
        CoTaskMemFree(text.cast());
        Some(Some(path))
    }
}

/// The window for choosing, ready to be shown
fn dialog(title: &[u16]) -> Option<Object> {
    const IN_THIS_PROGRAM: u32 = 1;
    type Kinds = unsafe extern "system" fn(Handle, u32, *const [*const u16; 2]) -> i32;
    type Text = unsafe extern "system" fn(Handle, *const u16) -> i32;
    let text = |text: &str| text.encode_utf16().chain([0]).collect::<Vec<_>>();
    let (name, pattern) = (text("WAV"), text("*.wav"));
    let kinds = [[name.as_ptr(), pattern.as_ptr()]];
    let mut made = null_mut();
    // SAFETY: the same. The texts end in 0, and the dialog copies them
    unsafe {
        let failed = CoCreateInstance(&DIALOG, null_mut(), IN_THIS_PROGRAM, &DIALOG_KIND, &raw mut made) < 0 || made.is_null();
        let dialog = (!failed).then(|| Object(made))?;
        let all_well = dialog.call::<Kinds>(4)(dialog.0, 1, kinds.as_ptr()) >= 0 && dialog.call::<Text>(17)(dialog.0, title.as_ptr()) >= 0;
        all_well.then_some(dialog)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The numbers of the functions are right: what was written can be read again. It is not shown, because nobody is there to close it
    #[test]
    fn window_for_choosing_can_be_made() {
        std::thread::spawn(|| {
            // SAFETY: once on this thread
            assert!(unsafe { CoInitializeEx(null_mut(), 2) } >= 0);
            let text = |text: &str| text.encode_utf16().chain([0]).collect::<Vec<_>>();
            let dialog = dialog(&text("Sample")).expect("it cannot be made");
            type Set = unsafe extern "system" fn(Handle, *const u16) -> i32;
            type Get = unsafe extern "system" fn(Handle, *mut *mut u16) -> i32;
            let mut back = null_mut();
            // SAFETY: SetFileName and GetFileName
            unsafe {
                assert!(dialog.call::<Set>(15)(dialog.0, text("a.wav").as_ptr()) >= 0);
                assert!(dialog.call::<Get>(16)(dialog.0, &raw mut back) >= 0);
                let name: Vec<u16> = (0..).map(|i| *back.add(i)).take_while(|c| *c != 0).collect();
                assert_eq!(String::from_utf16_lossy(&name), "a.wav");
                CoTaskMemFree(back.cast());
                drop(dialog);
                CoUninitialize();
            }
        })
        .join()
        .unwrap();
    }
}
