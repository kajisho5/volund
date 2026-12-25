//! Loads the file of a plug-in. The differences between systems are only here

use super::plugin::{Done, Stop};
use std::ffi::{CStr, c_void};
use std::path::Path;

pub struct Library {
    /// On macOS, this is passed to the entry of VST3
    pub native: *mut c_void,
}

impl Library {
    pub fn open(path: &Path) -> Done<Self> {
        os::open(path).map(|native| Library { native }).map_err(Stop::Refused)
    }
    /// The place of `name` among what is visible from outside. None if there is none
    ///
    /// # Safety
    /// `T` must be the type of what has that name, and the size of one pointer. It can be used only while `self` exists
    pub unsafe fn find<T: Copy>(&self, name: &CStr) -> Option<T> {
        const { assert!(size_of::<T>() == size_of::<*mut c_void>()) };
        let at = os::find(self.native, name);
        // SAFETY: as the caller promised
        (!at.is_null()).then(|| unsafe { std::mem::transmute_copy(&at) })
    }
}
impl Drop for Library {
    fn drop(&mut self) {
        os::close(self.native);
    }
}

/// A .vst3 can be a folder. Returns the file inside it for this system and CPU
#[cfg(not(target_os = "macos"))]
fn binary(path: &Path) -> std::path::PathBuf {
    let cpu = std::env::consts::ARCH;
    let (Some(name), Some(stem)) = (path.file_name(), path.file_stem()) else { return path.into() };
    match path.is_dir() {
        false => path.into(),
        true if cfg!(windows) => path.join("Contents").join(if cpu == "aarch64" { "arm64-win" } else { "x86_64-win" }).join(name),
        true => {
            let mut file = stem.to_os_string();
            file.push(".so");
            path.join("Contents").join(format!("{cpu}-linux")).join(file)
        }
    }
}

#[cfg(all(unix, not(target_os = "macos")))]
mod os {
    use std::ffi::{CStr, CString, c_char, c_int, c_void};
    use std::os::unix::ffi::OsStrExt;
    use std::path::Path;

    unsafe extern "C" {
        fn dlopen(path: *const c_char, mode: c_int) -> *mut c_void;
        fn dlsym(library: *mut c_void, name: *const c_char) -> *mut c_void;
        fn dlclose(library: *mut c_void) -> c_int;
        fn dlerror() -> *const c_char;
    }
    const NOW: c_int = 2;

    pub fn open(path: &Path) -> Result<*mut c_void, String> {
        let path = CString::new(super::binary(path).as_os_str().as_bytes()).map_err(|e| e.to_string())?;
        // SAFETY: the text ends with a 0. The text of dlerror() exists until the next call of a dl function
        unsafe {
            let library = dlopen(path.as_ptr(), NOW);
            if library.is_null() { Err(CStr::from_ptr(dlerror()).to_string_lossy().into_owned()) } else { Ok(library) }
        }
    }
    pub fn find(library: *mut c_void, name: &CStr) -> *mut c_void {
        // SAFETY: library has not been closed yet
        unsafe { dlsym(library, name.as_ptr()) }
    }
    pub fn close(library: *mut c_void) {
        // SAFETY: the owner calls this only once
        unsafe { dlclose(library) };
    }
}

#[cfg(windows)]
mod os {
    use std::ffi::{CStr, c_char, c_void};
    use std::os::windows::ffi::OsStrExt;
    use std::path::Path;

    unsafe extern "system" {
        fn LoadLibraryW(path: *const u16) -> *mut c_void;
        fn GetProcAddress(library: *mut c_void, name: *const c_char) -> *mut c_void;
        fn FreeLibrary(library: *mut c_void) -> i32;
    }

    pub fn open(path: &Path) -> Result<*mut c_void, String> {
        let path: Vec<u16> = super::binary(path).as_os_str().encode_wide().chain([0]).collect();
        // SAFETY: the text ends with a 0
        let library = unsafe { LoadLibraryW(path.as_ptr()) };
        if library.is_null() { Err(format!("LoadLibrary: {}", std::io::Error::last_os_error())) } else { Ok(library) }
    }
    pub fn find(library: *mut c_void, name: &CStr) -> *mut c_void {
        // SAFETY: library has not been closed yet
        unsafe { GetProcAddress(library, name.as_ptr()) }
    }
    pub fn close(library: *mut c_void) {
        // SAFETY: the owner calls this only once
        unsafe { FreeLibrary(library) };
    }
}

#[cfg(target_os = "macos")]
mod os {
    use std::ffi::{CStr, c_char, c_void};
    use std::os::unix::ffi::OsStrExt;
    use std::path::Path;
    use std::ptr::null;

    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        fn CFURLCreateFromFileSystemRepresentation(allocator: *const c_void, path: *const u8, size: isize, is_folder: u8) -> *mut c_void;
        fn CFBundleCreate(allocator: *const c_void, url: *mut c_void) -> *mut c_void;
        fn CFBundleLoadExecutable(bundle: *mut c_void) -> u8;
        fn CFBundleUnloadExecutable(bundle: *mut c_void);
        fn CFBundleGetFunctionPointerForName(bundle: *mut c_void, name: *mut c_void) -> *mut c_void;
        fn CFBundleGetDataPointerForName(bundle: *mut c_void, name: *mut c_void) -> *mut c_void;
        fn CFStringCreateWithCString(allocator: *const c_void, text: *const c_char, encoding: u32) -> *mut c_void;
        fn CFRelease(object: *mut c_void);
    }
    const UTF8: u32 = 0x0800_0100;

    pub fn open(path: &Path) -> Result<*mut c_void, String> {
        let path = path.as_os_str().as_bytes();
        // SAFETY: what is made is used only after checking that it is not null, and is released once each
        unsafe {
            let url = CFURLCreateFromFileSystemRepresentation(null(), path.as_ptr(), path.len() as isize, 1);
            if !url.is_null() {
                let bundle = CFBundleCreate(null(), url);
                CFRelease(url);
                if !bundle.is_null() {
                    if CFBundleLoadExecutable(bundle) != 0 {
                        return Ok(bundle);
                    }
                    CFRelease(bundle);
                }
            }
        }
        Err("CFBundleLoadExecutable".into())
    }
    pub fn find(bundle: *mut c_void, name: &CStr) -> *mut c_void {
        // SAFETY: bundle has not been closed yet. The text ends with a 0
        unsafe {
            let name = CFStringCreateWithCString(null(), name.as_ptr(), UTF8);
            let mut at = CFBundleGetFunctionPointerForName(bundle, name);
            if at.is_null() {
                at = CFBundleGetDataPointerForName(bundle, name);
            }
            CFRelease(name);
            at
        }
    }
    pub fn close(bundle: *mut c_void) {
        // SAFETY: the owner calls this only once
        unsafe {
            CFBundleUnloadExecutable(bundle);
            CFRelease(bundle);
        }
    }
}
