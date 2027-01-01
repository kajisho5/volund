//! Opens the file of a plugin. Each OS has its own functions for this

use crate::Result;
use std::ffi::{CStr, c_char, c_void};
use std::path::{Path, PathBuf};

pub struct Library(*mut c_void);

/// On macOS a plugin is a folder, and the program is the one file in Contents/MacOS
fn program(path: &Path) -> Result<PathBuf> {
    let path = path.canonicalize().map_err(|e| format!("{}: {e}", path.display()))?;
    let folder = path.join("Contents/MacOS");
    if !folder.is_dir() {
        return Ok(path);
    }
    let first = std::fs::read_dir(&folder).map_err(|e| e.to_string())?.next();
    Ok(first.ok_or("there is no program in Contents/MacOS")?.map_err(|e| e.to_string())?.path())
}

#[cfg(unix)]
mod os {
    use super::*;
    use std::ffi::{CString, c_int};
    use std::os::unix::ffi::OsStrExt;
    unsafe extern "C" {
        fn dlopen(path: *const c_char, how: c_int) -> *mut c_void;
        fn dlsym(library: *mut c_void, name: *const c_char) -> *mut c_void;
        fn dlclose(library: *mut c_void) -> c_int;
        fn dlerror() -> *const c_char;
    }
    const NOW: c_int = 2; // RTLD_NOW. Its names stay its own, which is what happens without RTLD_GLOBAL

    pub fn open(path: &Path) -> Result<*mut c_void> {
        let name = CString::new(path.as_os_str().as_bytes()).map_err(|e| e.to_string())?;
        // SAFETY: the name ends with a 0. dlerror() is asked right after a failure, on the same thread
        unsafe {
            let it = dlopen(name.as_ptr(), NOW);
            if it.is_null() { Err(CStr::from_ptr(dlerror()).to_string_lossy().into_owned()) } else { Ok(it) }
        }
    }
    pub fn find(library: *mut c_void, name: &CStr) -> *mut c_void {
        // SAFETY: the library is open, and the name ends with a 0
        unsafe { dlsym(library, name.as_ptr()) }
    }
    pub fn close(library: *mut c_void) {
        // SAFETY: it was opened once, and nothing of it is used any more
        unsafe { dlclose(library) };
    }
}

#[cfg(windows)]
mod os {
    use super::*;
    use std::os::windows::ffi::OsStrExt;
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn LoadLibraryW(path: *const u16) -> *mut c_void;
        fn GetProcAddress(library: *mut c_void, name: *const c_char) -> *mut c_void;
        fn FreeLibrary(library: *mut c_void) -> i32;
    }

    pub fn open(path: &Path) -> Result<*mut c_void> {
        let name: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
        // SAFETY: the name ends with a 0
        let it = unsafe { LoadLibraryW(name.as_ptr()) };
        if it.is_null() { Err(std::io::Error::last_os_error().to_string()) } else { Ok(it) }
    }
    pub fn find(library: *mut c_void, name: &CStr) -> *mut c_void {
        // SAFETY: the library is open, and the name ends with a 0
        unsafe { GetProcAddress(library, name.as_ptr()) }
    }
    pub fn close(library: *mut c_void) {
        // SAFETY: it was opened once, and nothing of it is used any more
        unsafe { FreeLibrary(library) };
    }
}

impl Library {
    pub fn open(path: &Path) -> Result<Library> {
        os::open(&program(path)?).map(Library)
    }
    /// The place of a name. null if it is not there
    pub fn find(&self, name: &CStr) -> *mut c_void {
        os::find(self.0, name)
    }
}
impl Drop for Library {
    fn drop(&mut self) {
        os::close(self.0);
    }
}
