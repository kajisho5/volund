//! The interface that only the checks (S12 and S16–S20 of volund temper) and volund look use. Hosts do not know this name, so products work the same

use std::ffi::{c_char, c_int, c_void};

/// Used as the name of an extension in CLAP, and as a 16-byte number in VST3. When its form changes, give it another name, also of 16 characters
pub const INSPECTOR: &[u8; 16] = b"volund.inspect.A";
/// The most knobs one part moves: an equalizer of 8 bands has 3 for each
pub const MOVED: usize = 24;

#[repr(C)]
#[allow(missing_docs)]
pub struct Inspector {
    pub this: *mut c_void,
    /// From the next start on, always uses the replay memory. In the time of one cell, computes again up to `pace` cells. 0 means not to use it
    pub force: unsafe extern "C" fn(this: *mut c_void, pace: c_int),
    /// From the next start on, a Job of the product waits for its answer as in a bounce. The sound then does not depend on how fast this PC is
    pub patient: unsafe extern "C" fn(this: *mut c_void, on: c_int),
    /// memory() of the product (seconds)
    pub memory: unsafe extern "C" fn(this: *mut c_void) -> f64,
    /// The number of cells returned without computing since the start. −1 if the replay memory is not in use
    pub spared: unsafe extern "C" fn(this: *mut c_void) -> i64,
    /// Writes the place and the reason of the latest panic. Empty if there is none. Up to `size` bytes, with the 0 at the end
    pub trouble: unsafe extern "C" fn(this: *mut c_void, to: *mut c_char, size: usize),
    /// Draws the screen with the values now, without opening the window. Reads zoom, dark, page and open of look, and writes the rest.
    /// `to` is room for width × height values (each is 0x00RRGGBB). With null, only the size is written
    pub look: unsafe extern "C" fn(this: *mut c_void, look: *mut Look, to: *mut u32),
    /// Writes the parts of the screen in order, one per call. Returns 0 when there are no more
    pub part: unsafe extern "C" fn(this: *mut c_void, index: c_int, to: *mut Place) -> c_int,
    /// Writes the text drawn on the screen with the values now, in order, up to `room`. Returns the number of texts. look is read in the same way as above
    pub words: unsafe extern "C" fn(this: *mut c_void, look: *const Look, to: *mut Word, room: c_int) -> c_int,
    /// Presses a button of the window. Which `[[action]]` it is, from 0
    pub press: unsafe extern "C" fn(this: *mut c_void, index: c_int),
    /// The buttons the product has asked about even once since it was made. One bit each
    pub heeded: unsafe extern "C" fn(this: *mut c_void) -> u32,
    /// Puts these bytes, a WAV, into every `[[file]]`, as if the user had chosen it. With `all` = 0, only into those a project that was loaded has a file for
    pub lend: unsafe extern "C" fn(this: *mut c_void, data: *const u8, size: usize, all: c_int),
}

/// The size of the screen (pixels)
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
#[allow(missing_docs)]
pub struct Look {
    pub zoom: f32,
    pub dark: c_int, // 0 is a white background
    pub page: c_int, // which page, from 0
    pub open: c_int, // the list to show open. The number of the part plus 1. With 0, none is open
    pub width: c_int,
    pub height: c_int,
}

/// One part. The position is in pixels at 100 %
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
#[allow(missing_docs)]
pub struct Place {
    pub kind: c_int, // its place in KINDS
    pub param: u32,  // the number in volund.lock. For v-meter, which [[readout]] it is, for v-button, which [[action]], and for v-own, which [[place]], from 0
    pub page: c_int, // which page it is on, from 0. −1 if it can be seen on every page
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub scale: f32,        // how large it is drawn at 100 %: that of its [[place]], or what makes everything fit in ui.size
    pub count: c_int,      // for v-own, how many knobs it moves
    pub params: [u32; MOVED], // and which (the numbers in volund.lock)
}

/// One text that was drawn. The position is in pixels at 100 %, from the top of the capitals to the line under the letters
#[repr(C)]
#[derive(Clone, Copy, Debug)]
#[allow(missing_docs)]
pub struct Word {
    pub part: c_int, // the number of the part. −1 for the name of the product and the names of the pages
    pub cut: c_int,  // whether it does not fit and is cut off
    pub lost: c_int, // how many characters the font of the window does not have, so that they became □
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub text: [c_char; 160], // the text as it was drawn. 0 at the end
}

/// The names of the parts (docs/spec.md 11.1)
pub const KINDS: [&str; 9] = ["v-knob", "v-switch", "v-select", "v-meter", "v-button", "v-own", "v-title", "v-sounds", "v-pages"];
