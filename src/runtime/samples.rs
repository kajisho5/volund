//! 音の並びをまとめて調べる。
//! 符号を除いたビットを全部重ねる（OR）と、0 なら無音、LOUD 未満なら全部が 2.0 未満（NaN も ∞ もない）と分かる

use crate::effect::GRID;

const SIGN: u32 = 0x8000_0000;
pub(crate) const LOUD: u32 = 0x4000_0000; // 大きさ 2.0 のビット
const INFINITY: u32 = 0x7F80_0000; // これ以上は ∞ か NaN

/// 写しながら調べる
///
/// # Safety
/// `from` から `to.len()` 個を読める
#[inline]
pub(crate) unsafe fn copy_bits(from: *const f32, to: &mut [f32]) -> u32 {
    // ほとんどのとき長さは GRID ちょうどなので、その場合だけ長さを決め打ちにして、端数の処理をなくす
    if let Ok(to) = <&mut [f32; GRID]>::try_from(&mut *to) {
        // SAFETY: 呼ぶ側の約束どおり。そろっていない場所でもよい読み方をする
        let x = unsafe { from.cast::<[u32; GRID]>().read_unaligned() };
        *to = x.map(f32::from_bits);
        return x.iter().fold(0, |all, bits| all | bits) & !SIGN;
    }
    let mut all = 0;
    for (i, y) in to.iter_mut().enumerate() {
        // SAFETY: i は to.len() 未満
        let bits = unsafe { from.add(i).read_unaligned() }.to_bits();
        *y = f32::from_bits(bits);
        all |= bits;
    }
    all & !SIGN
}

#[inline]
pub(crate) fn bits_of(x: &[f32]) -> u32 {
    if let Ok(x) = <&[f32; GRID]>::try_from(x) {
        return x.iter().fold(0, |all, v| all | v.to_bits()) & !SIGN;
    }
    x.iter().fold(0, |all, v| all | v.to_bits()) & !SIGN
}

/// LOUD 以上だったときだけ使う、1 つずつの確かめ
pub(crate) fn has_broken(x: &[f32]) -> bool {
    x.iter().any(|v| v.to_bits() & !SIGN >= INFINITY)
}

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
