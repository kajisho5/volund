//! Handing over text. When it does not fit, it is not cut in the middle of a character

use std::ffi::c_char;

/// Copies it with a 0 at the end
pub(crate) fn copy_text(to: &mut [c_char], from: &str) {
    let Some(room) = to.len().checked_sub(1) else { return };
    let mut n = from.len().min(room);
    while !from.is_char_boundary(n) {
        n -= 1;
    }
    for (to, byte) in to.iter_mut().zip(from[..n].bytes().chain([0])) {
        *to = byte as c_char;
    }
}

/// Turns it into UTF-16 and copies it with a 0 at the end
pub(crate) fn to_utf16(to: &mut [u16], from: &str) {
    let mut n = 0;
    for c in from.chars() {
        let mut pair = [0; 2];
        let units = c.encode_utf16(&mut pair);
        if n + units.len() >= to.len() {
            break;
        }
        to[n..n + units.len()].copy_from_slice(units);
        n += units.len();
    }
    if let Some(end) = to.get_mut(n) {
        *end = 0;
    }
}
