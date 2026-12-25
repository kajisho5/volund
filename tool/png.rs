//! Writes PNG. An image of the window has long runs of the same color, so looking only for repeats of the pixel on the left and of the row above makes it small enough

/// `pixels` is a row of 0x00RRGGBB, from the top left to the right
pub fn write(width: usize, pixels: &[u32]) -> Vec<u8> {
    let height = pixels.len() / width.max(1);
    let mut raw = Vec::with_capacity((width * 3 + 1) * height);
    for row in pixels.chunks_exact(width.max(1)) {
        raw.push(0); // how the row is changed: not at all
        raw.extend(row.iter().flat_map(|p| [(p >> 16) as u8, (p >> 8) as u8, *p as u8]));
    }
    let mut head = Vec::new();
    head.extend((width as u32).to_be_bytes());
    head.extend((height as u32).to_be_bytes());
    head.extend([8, 2, 0, 0, 0]); // 8 bits, RGB
    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    chunk(&mut out, b"IHDR", &head);
    chunk(&mut out, b"IDAT", &squeezed(&raw, width * 3 + 1));
    chunk(&mut out, b"IEND", &[]);
    out
}

fn chunk(out: &mut Vec<u8>, name: &[u8; 4], data: &[u8]) {
    out.extend((data.len() as u32).to_be_bytes());
    let from = out.len();
    out.extend(name);
    out.extend(data);
    let mut crc = !0_u32;
    for &byte in &out[from..] {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            crc = (crc >> 1) ^ (0xEDB8_8320 & (crc & 1).wrapping_neg());
        }
    }
    out.extend((!crc).to_be_bytes());
}

struct Bits {
    out: Vec<u8>,
    hold: u64,
    count: u32,
}

impl Bits {
    /// The lowest bit first
    fn put(&mut self, value: u32, count: u32) {
        self.hold |= u64::from(value) << self.count;
        self.count += count;
        while self.count >= 8 {
            self.out.push(self.hold as u8);
            self.hold >>= 8;
            self.count -= 8;
        }
    }
    /// The highest bit first (codes go this way)
    fn code(&mut self, value: u32, count: u32) {
        self.put(value.reverse_bits() >> (32 - count), count);
    }
    /// The fixed codes (3.2.6 of RFC 1951)
    fn symbol(&mut self, n: u32) {
        match n {
            0..=143 => self.code(0x30 + n, 8),
            144..=255 => self.code(0x190 + n - 144, 9),
            256..=279 => self.code(n - 256, 7),
            _ => self.code(0xC0 + n - 280, 8),
        }
    }
    /// Copies `length` (3 to 258) bytes from `back` bytes earlier
    fn copy(&mut self, length: usize, back: usize) {
        if length == 258 {
            self.symbol(285);
        } else {
            let (n, extra) = split(length as u32 - 3, 2);
            self.symbol(257 + n);
            self.put((length as u32 - 3) & ((1 << extra) - 1), extra);
        }
        let (n, extra) = split(back as u32 - 1, 1);
        self.code(n, 5);
        self.put((back as u32 - 1) & ((1 << extra) - 1), extra);
    }
}

/// The number of the code for a length or a distance, and how many bits follow it. `fine` is how finely each doubling is divided
fn split(x: u32, fine: u32) -> (u32, u32) {
    let extra = (31 - (x | 1).leading_zeros()).saturating_sub(fine);
    ((extra << fine) + (x >> extra), extra)
}

fn squeezed(raw: &[u8], stride: usize) -> Vec<u8> {
    let mut bits = Bits { out: vec![0x78, 0x01], hold: 0, count: 0 };
    bits.put(0b011, 3); // this is the last block, fixed codes
    let mut at = 0;
    while at < raw.len() {
        let same = |back: usize| {
            if back > at || back > 32768 {
                return 0;
            }
            raw[at..].iter().zip(&raw[at - back..]).take(258).take_while(|(a, b)| a == b).count()
        };
        let (length, back) = [3, stride].map(|back| (same(back), back)).into_iter().max_by_key(|one| one.0).unwrap_or_default();
        if length >= 3 {
            bits.copy(length, back);
            at += length;
        } else {
            bits.symbol(raw[at].into());
            at += 1;
        }
    }
    bits.symbol(256);
    bits.put(0, 7); // pushes out what is left
    let (mut a, mut b) = (1_u32, 0_u32);
    for &byte in raw {
        a = (a + u32::from(byte)) % 65521;
        b = (b + a) % 65521;
    }
    bits.out.extend((b << 16 | a).to_be_bytes());
    bits.out
}
