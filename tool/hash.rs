//! The math that makes the numbers of a product

/// SHA-256 (FIPS 180-4)
pub fn sha256(data: &[u8]) -> [u8; 32] {
    let mut hash = Sha256::default();
    hash.add(data);
    hash.end()
}

/// SHA-256 of data that comes in pieces, so that it does not have to be there as a whole
pub struct Sha256 {
    hash: [u32; 8],
    block: [u8; 64], // what has come since the last whole block
    count: u64,
}
impl Default for Sha256 {
    fn default() -> Self {
        Sha256 { hash: [0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19], block: [0; 64], count: 0 }
    }
}
impl Sha256 {
    pub fn add(&mut self, mut data: &[u8]) {
        while !data.is_empty() {
            let from = (self.count % 64) as usize;
            let (now, later) = data.split_at(data.len().min(64 - from));
            self.block[from..from + now.len()].copy_from_slice(now);
            self.count += now.len() as u64;
            data = later;
            if self.count.is_multiple_of(64) {
                self.turn();
            }
        }
    }
    pub fn end(mut self) -> [u8; 32] {
        let bits = self.count * 8;
        self.add(&[0x80]);
        while self.count % 64 != 56 {
            self.add(&[0]);
        }
        self.add(&bits.to_be_bytes());
        std::array::from_fn(|i| self.hash[i / 4].to_be_bytes()[i % 4])
    }
    fn turn(&mut self) {
        const K: [u32; 64] = [
            0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be,
            0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa,
            0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85,
            0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3,
            0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f,
            0x682e6ff3, 0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
        ];
        let mut w = [0_u32; 64];
        w[..16].copy_from_slice(&words(&self.block));
        for i in 16..64 {
            let (x, y) = (w[i - 15], w[i - 2]);
            let x = x.rotate_right(7) ^ x.rotate_right(18) ^ (x >> 3);
            let y = y.rotate_right(17) ^ y.rotate_right(19) ^ (y >> 10);
            w[i] = sum([w[i - 16], x, w[i - 7], y]);
        }
        let mut now = self.hash;
        for (k, w) in K.into_iter().zip(w) {
            let [a, b, c, d, e, f, g, h] = now;
            let x = sum([h, e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25), (e & f) ^ (!e & g), k, w]);
            let y = sum([a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22), (a & b) ^ (a & c) ^ (b & c)]);
            now = [sum([x, y]), a, b, c, sum([d, x]), e, f, g];
        }
        self.hash = std::array::from_fn(|i| sum([self.hash[i], now[i]]));
    }
}

/// SHA-1 (FIPS 180-4). Only used because the rules of UUIDs ask for it, not to protect anything
fn sha1(data: &[u8]) -> [u8; 20] {
    let mut hash = [0x67452301_u32, 0xefcdab89, 0x98badcfe, 0x10325476, 0xc3d2e1f0];
    for block in blocks(data) {
        let mut w = [0_u32; 80];
        w[..16].copy_from_slice(&block);
        for i in 16..80 {
            w[i] = (w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16]).rotate_left(1);
        }
        let mut now = hash;
        for (i, w) in w.into_iter().enumerate() {
            let [a, b, c, d, e] = now;
            let (f, k) = match i / 20 {
                0 => ((b & c) | (!b & d), 0x5a827999),
                1 => (b ^ c ^ d, 0x6ed9eba1),
                2 => ((b & c) | (b & d) | (c & d), 0x8f1bbcdc),
                _ => (b ^ c ^ d, 0xca62c1d6),
            };
            now = [sum([a.rotate_left(5), f, e, k, w]), a, b.rotate_left(30), c, d];
        }
        hash = std::array::from_fn(|i| sum([hash[i], now[i]]));
    }
    std::array::from_fn(|i| hash[i / 4].to_be_bytes()[i % 4])
}

fn sum<const N: usize>(all: [u32; N]) -> u32 {
    all.into_iter().fold(0, u32::wrapping_add)
}

/// Adds the end mark and the length, and cuts it into 64-byte pieces. Copies it, so only for what is short
fn blocks(data: &[u8]) -> Vec<[u32; 16]> {
    let mut all = data.to_vec();
    all.push(0x80);
    all.resize((all.len() + 8).next_multiple_of(64) - 8, 0);
    all.extend((data.len() as u64 * 8).to_be_bytes());
    all.as_chunks().0.iter().map(words).collect()
}
fn words(block: &[u8; 64]) -> [u32; 16] {
    std::array::from_fn(|i| u32::from_be_bytes(block.as_chunks().0[i]))
}

/// A UUID of version 5 in the URL namespace (RFC 9562)
pub fn uuid(name: &str) -> [u8; 16] {
    let mut seed = vec![0x6b, 0xa7, 0xb8, 0x11, 0x9d, 0xad, 0x11, 0xd1, 0x80, 0xb4, 0x00, 0xc0, 0x4f, 0xd4, 0x30, 0xc8];
    seed.extend(name.as_bytes());
    let hash = sha1(&seed);
    let mut out: [u8; 16] = std::array::from_fn(|i| hash[i]);
    out[6] = (out[6] & 0x0f) | 0x50;
    out[8] = (out[8] & 0x3f) | 0x80;
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hex(bytes: &[u8]) -> String {
        bytes.iter().map(|b| format!("{b:02x}")).collect()
    }

    #[test]
    fn matches_the_published_examples() {
        assert_eq!(hex(&sha256(b"abc")), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
        assert_eq!(hex(&sha256(b"")), "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855");
        assert_eq!(
            hex(&sha256(b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq")), // spans 2 pieces
            "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1"
        );
        // In pieces of any length
        let data: Vec<u8> = (0..1000_u32).map(|i| (i * 7 % 251) as u8).collect();
        for size in [1, 4, 55, 56, 63, 64, 65, 128, 999] {
            let mut hash = Sha256::default();
            data.chunks(size).for_each(|piece| hash.add(piece));
            assert_eq!(hash.end(), sha256(&data), "{size}");
        }
        assert_eq!(hex(&sha256(&data)), "59425e4412e296fc74736673ce067027f384203f59c0d2c3e6be7b13347b3ffc");
        assert_eq!(hex(&sha1(b"abc")), "a9993e364706816aba3e25717850c26c9cd0d89d");
        assert_eq!(hex(&uuid("www.example.com")), "b63cdfa43df9568e97ae006c5b8fd652"); // the answer of uuid.uuid5 in Python
    }
}
