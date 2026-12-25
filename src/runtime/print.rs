//! Fingerprints: short numbers made from sound and settings. With the same fingerprint, the same sound is taken to come out (docs/spec.md 8.3)

/// Multiplies two 64-bit numbers and lays the upper half over the lower half. A difference of one bit spreads over the whole
#[inline]
pub(crate) fn mix(a: u64, b: u64) -> u64 {
    let r = u128::from(a) * u128::from(b);
    r as u64 ^ (r >> 64) as u64
}

pub(crate) const SALT: [u64; 5] = [0x9E37_79B9_7F4A_7C15, 0xD1B5_4A32_D192_ED03, 0x8CB9_2BA7_2F3D_8DD7, 0xAEF1_7502_108E_F2D9, 0xF135_7AEA_2E62_A9C5];

#[inline]
pub(crate) fn print_of(x: &[f32], seed: u64) -> u64 {
    let (mut a, mut b) = (seed ^ SALT[0], seed ^ SALT[1]);
    let mut eight = |x: &[f32; 8]| {
        let pair = |i: usize| u64::from(x[i].to_bits()) | u64::from(x[i + 1].to_bits()) << 32;
        a = mix(pair(0) ^ SALT[2], pair(2) ^ a);
        b = mix(pair(4) ^ SALT[3], pair(6) ^ b);
    };
    let (whole, rest) = x.as_chunks::<8>();
    whole.iter().for_each(&mut eight);
    if !rest.is_empty() {
        let mut last = [0.0; 8];
        last[..rest.len()].copy_from_slice(rest);
        eight(&last);
    }
    mix(a ^ x.len() as u64, b ^ SALT[4])
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Stamp([u64; 2]);

impl Stamp {
    pub(crate) const EMPTY: Stamp = Stamp([0; 2]);

    #[inline]
    pub(crate) fn is_empty(self) -> bool {
        self == Stamp::EMPTY
    }
}

/// The number that gives 1 when multiplied (among the remainders of dividing by 2^64)
const fn under(odd: u64) -> u64 {
    let (mut x, mut i) = (odd, 0);
    while i < 6 {
        x = x.wrapping_mul(2_u64.wrapping_sub(odd.wrapping_mul(x)));
        i += 1;
    }
    x
}

const BASE: [u64; 2] = [0xE703_7ED1_A0B4_28DB, 0xA076_1D64_78BD_642F];
const UNDER: [u64; 2] = [under(BASE[0]), under(BASE[1])];

/// The fingerprints of cells in a row, put together into one. A new cell can be added, and the oldest one taken off.
/// The remainder of Σ fingerprint × BASE^(how many cells ago) divided by 2^64. Two of them are kept to make 128 bits
#[derive(Default)]
pub(crate) struct Chain {
    sum: [u64; 2],
    top: [u64; 2], // the number the oldest cell is multiplied by
    mark: Option<u64>,
}

impl Chain {
    /// Starts counting in the middle
    pub(crate) fn start() -> Self {
        Chain { sum: [0; 2], top: UNDER, mark: None }
    }
    /// Starts counting from the empty state. With another `mark` the result is different, even if all that follows is the same
    pub(crate) fn start_from(mark: u64) -> Self {
        Chain { sum: [mark ^ SALT[0], mark ^ SALT[1]], top: UNDER, mark: Some(mark) }
    }
    pub(crate) fn add(&mut self, print: u64) {
        for i in 0..2 {
            self.sum[i] = self.sum[i].wrapping_mul(BASE[i]).wrapping_add(print);
            self.top[i] = self.top[i].wrapping_mul(BASE[i]);
        }
    }
    pub(crate) fn drop_oldest(&mut self, print: u64) {
        for i in 0..2 {
            self.sum[i] = self.sum[i].wrapping_sub(print.wrapping_mul(self.top[i]));
            if let Some(mark) = self.mark {
                self.sum[i] = self.sum[i].wrapping_sub((mark ^ SALT[i]).wrapping_mul(self.top[i]).wrapping_mul(BASE[i]));
            }
            self.top[i] = self.top[i].wrapping_mul(UNDER[i]);
        }
        self.mark = None;
    }
    /// Whether everything since the beginning is in it
    pub(crate) fn is_marked(&self) -> bool {
        self.mark.is_some()
    }
    pub(crate) fn stamp(&self) -> Stamp {
        Stamp(self.sum)
    }
}
