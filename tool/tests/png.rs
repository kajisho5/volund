//! Writing PNG. Read back, is it the same image?

use crate::png;

/// How to unpack compression that uses only the fixed codes (RFC 1951)
fn inflate(data: &[u8]) -> Vec<u8> {
    let mut at = 0;
    let mut bit = || {
        at += 1;
        usize::from(data[(at - 1) / 8] >> ((at - 1) % 8) & 1)
    };
    assert_eq!([bit(), bit(), bit()], [1, 1, 0]);
    let mut out: Vec<u8> = Vec::new();
    let extra = |bit: &mut dyn FnMut() -> usize, count: usize| (0..count).map(|i| bit() << i).sum::<usize>();
    loop {
        let mut code = (0..7).fold(0, |code, _| code * 2 + bit());
        let symbol = if code < 24 {
            256 + code
        } else {
            code = code * 2 + bit();
            match code {
                0x30..=0xBF => code - 0x30,
                0xC0..=0xC7 => code - 0xC0 + 280,
                _ => code * 2 + bit() - 0x190 + 144,
            }
        };
        match symbol {
            256 => return out,
            0..256 => out.push(symbol as u8),
            _ => {
                let length = match symbol - 257 {
                    n @ 0..8 => n + 3,
                    28 => 258,
                    n => ((4 + n % 4) << (n / 4 - 1)) + 3 + extra(&mut bit, n / 4 - 1),
                };
                let n = (0..5).fold(0, |code, _| code * 2 + bit());
                let back = if n < 4 { n + 1 } else { ((2 + n % 2) << (n / 2 - 1)) + 1 + extra(&mut bit, n / 2 - 1) };
                for _ in 0..length {
                    out.push(out[out.len() - back]);
                }
            }
        }
    }
}

#[test]
fn png_round_trip() {
    let mut seed = 1_u32;
    let mut noise = || {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        seed >> 8
    };
    let flat = vec![0x00ff_ffff; 700 * 40];
    let rough: Vec<u32> = (0..129 * 37).map(|_| noise()).collect();
    let mixed: Vec<u32> = (0..300 * 50).map(|i| if i / 7 % 5 == 0 { noise() } else { 0x0016_181b }).collect();
    for (width, pixels) in [(700, flat), (129, rough), (300, mixed), (1, vec![0x0001_0203])] {
        let file = png::write(width, &pixels);
        assert_eq!(file[..8], *b"\x89PNG\r\n\x1a\n");
        assert_eq!(file[16..24], [(width as u32).to_be_bytes(), ((pixels.len() / width) as u32).to_be_bytes()].concat());
        let size = u32::from_be_bytes(file[33..37].try_into().unwrap()) as usize;
        assert_eq!(file[37..41], *b"IDAT");
        let raw = inflate(&file[43..41 + size]);
        let read: Vec<u32> = raw.chunks(width * 3 + 1).flat_map(|row| row[1..].chunks(3).map(|p| u32::from_be_bytes([0, p[0], p[1], p[2]]))).collect();
        assert!(read == pixels, "width {width}");
        assert_eq!(file[file.len() - 12..], *b"\0\0\0\0IEND\xae\x42\x60\x82"); // fixed values
    }
    assert!(png::write(700, &vec![0x00ff_ffff; 700 * 400]).len() < 10_000);
}
