//! 文字の受け渡し。入りきらないときは、文字の途中で切らない

use std::ffi::c_char;

/// 終わりに 0 を付けて写す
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

/// UTF-16 にして、終わりに 0 を付けて写す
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
