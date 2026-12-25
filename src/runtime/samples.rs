//! 音の並びをまとめて調べる。
//! 符号を除いたビットを全部重ねる（OR）と、0 なら無音、LOUD 未満なら全部が 2.0 未満（NaN も ∞ もない）と分かる

use crate::effect::GRID;

const SIGN: u32 = 0x8000_0000;
pub(crate) const LOUD: u32 = 0x4000_0000; // 大きさ 2.0 のビット
const INFINITY: u32 = 0x7F80_0000; // これ以上は ∞ か NaN

/// 写して、調べる。32 個の値を配列のまま持ち回ると、1 つずつの読み書きにほどかれて遅くなる
///
/// # Safety
/// `from` から `to.len()` 個を読める。`to` とは重ならない
#[inline(always)]
pub(crate) unsafe fn copy_bits(from: *const f32, to: &mut [f32]) -> u32 {
    let (from, bytes) = (from.cast::<u8>(), to.as_mut_ptr().cast::<u8>()); // そろっていない場所からでも読めるように、バイトで写す
    // SAFETY: 呼ぶ側の約束どおり。ほとんどのとき長さは GRID ちょうどなので、その場合だけ長さを決め打ちにする
    unsafe {
        if to.len() == GRID {
            from.copy_to_nonoverlapping(bytes, GRID * size_of::<f32>());
        } else {
            from.copy_to_nonoverlapping(bytes, size_of_val(to));
        }
    }
    bits_of(to)
}

/// 格子 1 つ分を調べる
///
/// # Safety
/// `from` から GRID 個を読める
#[inline(always)]
pub(crate) unsafe fn read_bits(from: *const f32) -> u32 {
    // SAFETY: 呼ぶ側の約束どおり。そろっていない場所からでも読める
    bits_of(&unsafe { from.cast::<[f32; GRID]>().read_unaligned() })
}

#[inline(always)]
pub(crate) fn bits_of(x: &[f32]) -> u32 {
    // 4 つの列に分けて重ねる。1 つの列にすると、コンパイラがまとめて計算してくれないことがある
    let (fours, rest) = x.as_chunks::<4>();
    let mut all = [0; 4];
    for four in fours {
        for (all, v) in all.iter_mut().zip(four) {
            *all |= v.to_bits();
        }
    }
    rest.iter().fold(all[0] | all[1] | all[2] | all[3], |all, v| all | v.to_bits()) & !SIGN
}

/// LOUD 以上だったときだけ使う、1 つずつの確かめ
#[cold]
#[inline(never)]
pub(crate) fn has_broken(x: &[f32]) -> bool {
    x.iter().any(|v| v.to_bits() & !SIGN >= INFINITY)
}

#[cold]
#[inline(never)]
pub(crate) fn remove_broken(x: &mut [f32]) {
    for v in x {
        if v.to_bits() & !SIGN >= INFINITY {
            *v = 0.0;
        }
    }
}

/// `other` との平均にする。主がモノで、サイドチェーンがステレオのとき
///
/// # Safety
/// `other` から `x.len()` 個を読める
pub(crate) unsafe fn average(other: *const f32, x: &mut [f32]) -> u32 {
    let mut all = 0;
    for (i, v) in x.iter_mut().enumerate() {
        // SAFETY: i は x.len() 未満
        let o = unsafe { other.add(i).read_unaligned() };
        let bits = o.to_bits() & !SIGN;
        *v = 0.5 * (*v + if bits < INFINITY { o } else { 0.0 });
        all |= bits;
    }
    all
}
