// 音の並びをまとめて調べる。
// 符号を除いたビットを全部重ねる（OR）と、0 なら無音、kLoud 未満なら全部が 2.0 未満（NaN も ∞ もない）と分かる。
// ほとんどのとき長さは kGrid ちょうどなので、その場合だけ長さを決め打ちにして、端数の処理をなくす
#pragma once
#include "volund/volund.hpp"

namespace volund::detail {

inline constexpr std::uint32_t kSign = 0x80000000u;
inline constexpr std::uint32_t kLoud = 0x40000000u;      // 大きさ 2.0 のビット
inline constexpr std::uint32_t kInfinity = 0x7F800000u;  // これ以上は ∞ か NaN

template <class Body>
inline auto wholeGrid(int n, Body body) noexcept {
    return n == kGrid ? body(kGrid) : body(n);
}

inline std::uint32_t copyBits(const float* __restrict from, float* __restrict to, int length) noexcept {
    return wholeGrid(length, [=](int n) {
        std::uint32_t all = 0;
        for (int i = 0; i < n; ++i) {
            const std::uint32_t bits = asBits(from[i]);
            to[i] = asFloat(bits);
            all |= bits;
        }
        return all & ~kSign;
    });
}

inline std::uint32_t bitsOf(const float* x, int length) noexcept {
    return wholeGrid(length, [=](int n) {
        std::uint32_t all = 0;
        for (int i = 0; i < n; ++i) all |= asBits(x[i]);
        return all & ~kSign;
    });
}

// kLoud 以上だったときだけ使う、1 つずつの確かめ
inline bool hasBroken(const float* x, int n) noexcept {
    for (int i = 0; i < n; ++i)
        if ((asBits(x[i]) & ~kSign) >= kInfinity) return true;
    return false;
}

inline void removeBroken(float* x, int n) noexcept {
    for (int i = 0; i < n; ++i)
        if ((asBits(x[i]) & ~kSign) >= kInfinity) x[i] = 0.0f;
}

// other との平均にする。主がモノで、サイドチェーンがステレオのとき
inline std::uint32_t average(const float* other, float* x, int n) noexcept {
    std::uint32_t all = 0;
    for (int i = 0; i < n; ++i) {
        const std::uint32_t bits = asBits(other[i]) & ~kSign;
        x[i] = 0.5f * (x[i] + (bits < kInfinity ? other[i] : 0.0f));
        all |= bits;
    }
    return all;
}

inline void silence(float* x, int n) noexcept {
    for (int i = 0; i < n; ++i) x[i] = 0.0f;
}

}  // namespace volund::detail
