// 音の並びをまとめて調べる。小数を整数の形で比べると、NaN と ∞ も大きさも 1 回で分かる
#pragma once
#include "volund/volund.hpp"

namespace volund::detail {

inline constexpr std::uint32_t kInfinityBits = 0x7F800000u;  // これ以上は ∞ か NaN

inline std::uint32_t copyPeak(const float* from, float* to, int n) noexcept {
    std::int32_t peak = 0;
    for (int i = 0; i < n; ++i) {
        const std::uint32_t bits = asBits(from[i]);
        to[i] = asFloat(bits);
        const auto size = static_cast<std::int32_t>(bits & 0x7FFFFFFFu);
        peak = size > peak ? size : peak;
    }
    return static_cast<std::uint32_t>(peak);
}

inline std::uint32_t peakOf(const float* x, int n) noexcept {
    std::int32_t peak = 0;
    for (int i = 0; i < n; ++i) {
        const auto size = static_cast<std::int32_t>(asBits(x[i]) & 0x7FFFFFFFu);
        peak = size > peak ? size : peak;
    }
    return static_cast<std::uint32_t>(peak);
}

inline void removeBroken(float* x, int n) noexcept {
    for (int i = 0; i < n; ++i)
        if ((asBits(x[i]) & 0x7FFFFFFFu) >= kInfinityBits) x[i] = 0.0f;
}

inline void silence(float* x, int n) noexcept {
    for (int i = 0; i < n; ++i) x[i] = 0.0f;
}

}  // namespace volund::detail
